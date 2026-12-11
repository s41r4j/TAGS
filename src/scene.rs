//! Scene tags worked out from what is already stored for an item, so the whole library gets
//! them without re-analysing a single file:
//!
//! * **indoors / outdoors** and the photo's subject (**people / place / object / animal
//!   photo**), by comparing the stored SigLIP 2 image embedding with averaged prompt vectors
//!   from `assets/models/scene.json` (`scripts/precompute_scene.py`, which records how they
//!   were measured). Given to photographs only: a photo-vs-graphic check comes first, and
//!   logos, banners, screenshots and artwork are tagged **graphic** instead.
//! * **orientation**: vertical, horizontal, square or panoramic, from the pixel size.
//! * **how many people**: 1 person, 2 people or 3+ people, from the detected faces (people,
//!   not faces: a photo strip of one person is one person).
//! * **time of day**: morning, afternoon, evening or night time, from the camera's own clock
//!   (EXIF), never from file dates.
//!
//! * **people details** (vocab::PEOPLE_DETAILS: "person riding a horse", "chef", "sports
//!   jersey"…), up to two per photo with people, from the same embedding and labels.json.
//!
//! Scene tags use source `scene` and people details `detail`; removed ones stay removed
//! (rejected_tags), like every other tag.
use crate::db;
use anyhow::Result;
use rusqlite::{params, Connection};
use serde_json::Value;
use std::{collections::HashMap, path::Path, sync::OnceLock};

/// Bump to recompute every item's scene tags. 2: people details.
pub const VERSION: i64 = 2;
/// |indoors − outdoors| below this is left untagged (1.8% of the benchmark, 98.2% right above).
const UNSURE: f32 = 0.005;
/// Tags that already say "this isn't a photograph".
const NOT_PHOTO: &[&str] = &[
    "screenshot", "document", "text", "chart", "artwork", "logo", "icon", "illustration", "cartoon",
    "anime", "3D render", "digital art", "wallpaper", "meme", "comic", "drawing", "sketch",
    "infographic", "QR code", "barcode", "web page", "app interface", "presentation slide",
];
/// Every tag this module can give, so they can be replaced as a set.
pub const TAGS: &[&str] = &[
    "indoors", "outdoors", "graphic", "people photo", "place photo", "object photo", "animal photo",
    "vertical", "horizontal", "square", "panoramic", "1 person", "2 people", "3+ people", "morning",
    "afternoon", "evening", "night time",
];

struct Vectors(HashMap<String, Vec<f32>>);
static VECTORS: OnceLock<Option<Vectors>> = OnceLock::new();

fn vectors(assets: &Path) -> Option<&'static Vectors> {
    VECTORS
        .get_or_init(|| {
            let v: Value = serde_json::from_slice(&std::fs::read(assets.join("models/scene.json")).ok()?).ok()?;
            let map = v["vectors"]
                .as_object()?
                .iter()
                .map(|(k, x)| (k.clone(), x.as_array().map(|a| a.iter().filter_map(Value::as_f64).map(|f| f as f32).collect()).unwrap_or_default()))
                .collect();
            Some(Vectors(map))
        })
        .as_ref()
}

/// labels.json split into the main vocabulary (for the picture's strongest match) and the
/// people details with their reference means.
struct Labels {
    main: Vec<(&'static str, Vec<f32>)>,
    details: Vec<(&'static str, Vec<f32>, f32)>,
}
static LABELS: OnceLock<Option<Labels>> = OnceLock::new();

fn labels(assets: &Path) -> Option<&'static Labels> {
    LABELS
        .get_or_init(|| {
            let v: Value = serde_json::from_slice(&std::fs::read(assets.join("models/labels.json")).ok()?).ok()?;
            let map = v.get("labels")?;
            let get = |k: &str| -> Option<(Vec<f32>, f32)> {
                let e = map.get(k)?;
                let vec: Vec<f32> = e.get("v")?.as_array()?.iter().filter_map(Value::as_f64).map(|f| f as f32).collect();
                Some((vec, e.get("mean").and_then(Value::as_f64).unwrap_or(0.) as f32))
            };
            let main = crate::vocab::LABELS.iter().filter_map(|l| get(l).map(|x| (*l, x.0))).collect();
            let details: Vec<_> = crate::vocab::PEOPLE_DETAILS.iter().filter_map(|l| get(l).map(|(v, m)| (*l, v, m))).collect();
            (details.len() == crate::vocab::PEOPLE_DETAILS.len()).then_some(Labels { main, details })
        })
        .as_ref()
}

/// The stored int8 embedding as a unit vector.
fn unit(e: &[u8]) -> Vec<f32> {
    let mut v: Vec<f32> = e.iter().map(|&x| x as i8 as f32).collect();
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    v.iter_mut().for_each(|x| *x /= n);
    v
}

/// Pictures that show a face up close rarely show what anyone is doing: a hand near the mouth
/// in a selfie scored "person eating". No details for these.
const CLOSE_UP: &[&str] = &["selfie", "mirror selfie", "close-up of a face", "passport photo", "portrait"];
/// What has to be in view for a detail: one of these main labels within 0.025 of the
/// picture's strongest match ("person on a boat" needs a boat, "chef" a kitchen or food).
const NEEDS: &[(&str, &[&str])] = &[
    ("person eating", &["food", "meal", "breakfast", "pizza", "burger", "sandwich", "noodles", "ice cream", "snacks", "street food", "buffet", "people eating together", "restaurant"]),
    ("person drinking", &["coffee", "tea", "juice", "beer", "wine", "cocktail", "soft drink", "cup", "mug", "glass", "wine glass", "bottle", "water bottle", "bar", "cafe"]),
    ("person on a boat", &["boat", "ship", "sailboat", "kayak"]),
    ("person in the water", &["ocean", "sea waves", "lake", "river", "pond", "swimming pool", "person swimming", "surfing", "beach", "waterfall"]),
    ("person riding a horse", &["horse"]),
    ("person with a dog", &["dog", "puppy", "pet"]),
    ("person holding a baby", &["baby", "child"]),
    ("person playing football", &["football match", "ball", "sports event", "stadium", "grass field"]),
    ("person playing basketball", &["basketball game", "ball"]),
    ("person playing drums", &["drums", "concert", "stage"]),
    ("performer on stage", &["stage", "concert", "microphone", "theater"]),
    ("audience", &["concert", "stage", "crowd", "conference", "sports event", "stadium", "theater"]),
    ("musician", &["guitar", "piano", "drums", "violin", "microphone", "concert", "person playing guitar", "person singing"]),
    ("athlete", &["sports event", "marathon", "football match", "basketball game", "tennis", "stadium", "sportswear", "person running", "gym workout"]),
    ("sports jersey", &["sportswear", "uniform", "sports event", "football match", "basketball game"]),
    ("chef", &["kitchen", "person cooking", "food", "restaurant"]),
    ("apron", &["kitchen", "person cooking", "food", "restaurant"]),
    ("police officer", &["uniform"]),
    ("soldier", &["uniform"]),
    ("construction worker", &["construction site", "helmet", "factory"]),
    ("hard hat", &["construction site", "helmet", "factory"]),
    ("cowboy hat", &["hat"]),
    ("graduation gown", &["graduation", "ceremony"]),
    ("person climbing", &["mountains", "hills", "cave", "person hiking", "hiking", "canyon"]),
    ("silhouette of a person", &["silhouette", "sunset", "sunrise", "golden hour"]),
];

/// People details for a picture with people: ranked like the main tags (cos − ½·mean), at
/// most two, within 0.01 of the best detail and within 0.02 of the picture's strongest main
/// label, with what they need in view (NEEDS). Measured on the Flickr30k 1k test photos whose
/// captions name people: 0.48 details a photo, 72.6% of them named in the captions (which
/// often leave such details out); none on a library of 53 selfies and portraits, where the
/// ungated version gave 10 wrong ones.
fn details(l: &Labels, e: &[f32], tags: &[String]) -> Vec<(&'static str, f32)> {
    if tags.iter().any(|t| CLOSE_UP.contains(&t.as_str())) {
        return vec![];
    }
    let main: HashMap<&str, f32> = l.main.iter().filter(|(_, v)| v.len() == e.len()).map(|(n, v)| (*n, cos(e, v))).collect();
    let top = main.values().copied().fold(f32::MIN, f32::max);
    let seen = |n: &str| match NEEDS.iter().find(|x| x.0 == n) {
        Some((_, need)) => need.iter().filter_map(|c| main.get(c)).any(|&c| c >= top - 0.025),
        None => true,
    };
    let mut ranked: Vec<(&'static str, f32, f32)> = l
        .details
        .iter()
        .filter(|(_, v, _)| v.len() == e.len())
        .map(|(n, v, m)| {
            let c = cos(e, v);
            (*n, c - 0.5 * m, c)
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let Some(best) = ranked.first().map(|x| x.1) else { return vec![] };
    ranked
        .into_iter()
        .take(2)
        .filter(|(n, r, c)| *r >= best - 0.01 && *c >= top - 0.02 && seen(n))
        .map(|(n, r, _)| (n, (1. - (best - r) / 0.02).clamp(0.5, 1.)))
        .collect()
}

/// Cosine between a stored int8 embedding and a unit text vector.
fn cos(e: &[f32], v: &[f32]) -> f32 {
    e.iter().zip(v).map(|(a, b)| a * b).sum()
}

/// What the stored facts say, before any tag is written.
#[derive(Debug, Default, PartialEq)]
pub struct Facts {
    pub photo: Option<bool>,
    pub io: Option<&'static str>,
    pub subject: Option<&'static str>,
    pub shape: Option<&'static str>,
    pub people: Option<&'static str>,
    pub time: Option<&'static str>,
}

/// Pure decision from the inputs; `derive` reads them from the database and writes the tags.
pub fn decide(vecs: Option<&HashMap<String, Vec<f32>>>, embedding: Option<&[u8]>, w: i64, h: i64, faces: i64, tags: &[String], exif_hour: Option<u32>) -> Facts {
    let mut f = Facts::default();
    if w > 0 && h > 0 {
        let r = w as f64 / h as f64;
        f.shape = Some(if r >= 2.0 || r <= 0.5 {
            "panoramic"
        } else if r > 1.05 {
            "horizontal"
        } else if r < 1.0 / 1.05 {
            "vertical"
        } else {
            "square"
        });
    }
    let said_not_photo = tags.iter().any(|t| NOT_PHOTO.contains(&t.as_str()));
    if let (Some(v), Some(e)) = (vecs, embedding.filter(|e| !e.is_empty())) {
        let e = unit(e);
        let s = |k: &str| v.get(k).filter(|x| x.len() == e.len()).map(|x| cos(&e, x));
        if let (Some(p), Some(g)) = (s("photo"), s("graphic")) {
            let photo = p > g && !said_not_photo;
            f.photo = Some(photo);
            if photo {
                if let (Some(i), Some(o)) = (s("indoors"), s("outdoors")) {
                    // A plain studio backdrop says nothing about indoors or out.
                    if (i - o).abs() >= UNSURE && !tags.iter().any(|t| t == "passport photo") {
                        f.io = Some(if i > o { "indoors" } else { "outdoors" });
                    }
                }
                f.subject = if faces > 0 {
                    Some("people photo")
                } else {
                    [("people", "people photo"), ("place", "place photo"), ("object", "object photo"), ("animal", "animal photo")]
                        .into_iter()
                        .filter_map(|(k, t)| s(k).map(|x| (x, t)))
                        .max_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|x| x.1)
                };
            }
        }
    } else if said_not_photo {
        f.photo = Some(false);
    }
    if f.photo != Some(false) {
        f.people = match faces {
            0 => None,
            1 => Some("1 person"),
            2 => Some("2 people"),
            _ => Some("3+ people"),
        };
        f.time = exif_hour.map(|h| match h {
            5..=11 => "morning",
            12..=16 => "afternoon",
            17..=20 => "evening",
            _ => "night time",
        });
    }
    f
}

/// Recompute one item's scene tags.
pub fn derive(c: &Connection, assets: &Path, h: &str) -> Result<()> {
    let row = c.query_row(
        "SELECT embedding, COALESCE(width,0), COALESCE(height,0), capture_ts, COALESCE(date_source,'') FROM assets WHERE hash=?1",
        [h],
        |r| Ok((r.get::<_, Option<Vec<u8>>>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, Option<i64>>(3)?, r.get::<_, String>(4)?)),
    );
    let Ok((emb, w, hh, ts, src)) = row else { return Ok(()) };
    // People, not faces: a photo strip of one person is "1 person".
    let faces: i64 = c.query_row("SELECT count(DISTINCT COALESCE(person_id, -id)) FROM faces WHERE hash=?1", [h], |r| r.get(0))?;
    let tags: Vec<String> = c
        .prepare_cached("SELECT name FROM tags WHERE hash=?1 AND source IN ('ai','user')")?
        .query_map([h], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    // EXIF time is the camera's local wall time stored as if it were UTC.
    let hour = (src.starts_with("exif")).then_some(ts).flatten().map(|t| (t.rem_euclid(86400) / 3600) as u32);
    let f = decide(vectors(assets).map(|v| &v.0), emb.as_deref(), w, hh, faces, &tags, hour);
    c.execute("DELETE FROM tags WHERE hash=?1 AND source='scene'", [h])?;
    let graphic = (f.photo == Some(false) && !tags.iter().any(|t| t == "screenshot")).then_some("graphic");
    for t in [f.io, f.subject, f.shape, f.people, f.time, graphic].into_iter().flatten() {
        c.execute(
            "INSERT OR IGNORE INTO tags(hash,name,source,confidence) SELECT ?1,?2,'scene',1 WHERE NOT EXISTS(SELECT 1 FROM rejected_tags WHERE hash=?1 AND name=?2)",
            params![h, t],
        )?;
    }
    // People details, for photographs with people in them.
    c.execute("DELETE FROM tags WHERE hash=?1 AND source='detail'", [h])?;
    let people = faces > 0 || tags.iter().any(|t| t == "person" || t == "people");
    if let (true, Some(l), Some(e)) = (f.photo != Some(false) && people, labels(assets), emb.as_deref().filter(|e| !e.is_empty())) {
        let add = |name: &str, conf: f32| -> Result<()> {
            // Not over a tag the picture already has, nor one the user removed.
            c.execute(
                "INSERT OR IGNORE INTO tags(hash,name,source,confidence) SELECT ?1,?2,'detail',?3
                 WHERE NOT EXISTS(SELECT 1 FROM rejected_tags WHERE hash=?1 AND name=?2)
                   AND NOT EXISTS(SELECT 1 FROM tags WHERE hash=?1 AND name=?2)",
                params![h, name, conf],
            )?;
            Ok(())
        };
        for (name, conf) in details(l, &unit(e), &tags) {
            add(name, conf)?;
            for (parent, children) in crate::vocab::PARENTS {
                if children.contains(&name) {
                    add(parent, conf)?;
                }
            }
        }
    }
    c.execute("INSERT OR REPLACE INTO scene_v(hash,v) VALUES (?1,?2)", params![h, VERSION])?;
    db::refresh(c, h)?;
    Ok(())
}

/// Give scene tags to up to `n` analysed items that don't have the current ones yet.
pub fn backfill(c: &Connection, assets: &Path, n: usize) -> Result<usize> {
    let todo: Vec<String> = c
        .prepare(
            "SELECT a.hash FROM assets a LEFT JOIN scene_v s ON s.hash=a.hash
             WHERE a.ai_state='done' AND a.copies>0 AND (s.v IS NULL OR s.v<?1) LIMIT ?2",
        )?
        .query_map(params![VERSION, n as i64], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if todo.is_empty() {
        return Ok(0);
    }
    let tx = c.unchecked_transaction()?;
    for h in &todo {
        derive(&tx, assets, h)?;
    }
    tx.commit()?;
    Ok(todo.len())
}

/// Search words that mean the same as a tag: "outside" finds outdoors, "inside" indoors.
pub fn synonyms(word: &str) -> &'static [&'static str] {
    match word {
        "outside" | "outdoor" | "exterior" | "outdoors" => &["outdoors"],
        "inside" | "indoor" | "interior" | "indoors" => &["indoors"],
        "scenery" | "scenic" | "location" | "locations" => &["place"],
        "thing" | "things" | "product" | "products" | "item" | "items" => &["object"],
        "person" | "persons" | "human" | "humans" => &["people", "person"],
        "portrait" | "portraits" => &["people", "portrait"],
        "pets" => &["pet"],
        "night" | "nighttime" => &["night"],
        "landscape" | "landscapes" => &["horizontal", "landscape"],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn people_details_add_at_most_two_close_matches() {
        let l = Labels {
            main: vec![("kitchen", vec![1., 0., 0.])],
            details: vec![("chef", vec![0.99, 0.141, 0.], 0.), ("apron", vec![0.985, 0.17, 0.], 0.), ("athlete", vec![0.98, 0.199, 0.], 0.)],
        };
        let d = details(&l, &[1., 0., 0.], &[]);
        assert_eq!(d.iter().map(|x| x.0).collect::<Vec<_>>(), vec!["chef", "apron"]);
        // Nothing on a selfie.
        assert!(details(&l, &[1., 0., 0.], &["selfie".to_string()]).is_empty());
        // "athlete" needs sport in view; a kitchen isn't.
        let l2 = Labels { main: l.main.clone(), details: vec![("athlete", vec![0.99, 0.141, 0.], 0.)] };
        assert!(details(&l2, &[1., 0., 0.], &[]).is_empty());
        // A detail far below the picture's strongest match is not given.
        let l3 = Labels { main: l.main.clone(), details: vec![("blonde hair", vec![0.9, 0.436, 0.], 0.)] };
        assert!(details(&l3, &[1., 0., 0.], &[]).is_empty());
    }
    fn vecs() -> HashMap<String, Vec<f32>> {
        // Toy 4-d space: axis 0 photo, 1 graphic, 2 indoors, 3 outdoors.
        let mut m = HashMap::new();
        let unit = |i: usize| (0..4).map(|j| if i == j { 1. } else { 0. }).collect::<Vec<f32>>();
        m.insert("photo".into(), unit(0));
        m.insert("graphic".into(), unit(1));
        m.insert("indoors".into(), unit(2));
        m.insert("outdoors".into(), unit(3));
        m.insert("place".into(), unit(3));
        m.insert("people".into(), unit(2));
        m
    }
    fn emb(x: [i8; 4]) -> Vec<u8> {
        x.iter().map(|&v| v as u8).collect()
    }
    #[test]
    fn photos_get_scene_tags_and_graphics_dont() {
        let v = vecs();
        let f = decide(Some(&v), Some(&emb([90, 10, 10, 60])), 4000, 3000, 0, &[], Some(8));
        assert_eq!(f, Facts { photo: Some(true), io: Some("outdoors"), subject: Some("place photo"), shape: Some("horizontal"), people: None, time: Some("morning") });
        // Faces make it a people photo whatever the scene says.
        let f = decide(Some(&v), Some(&emb([90, 10, 60, 10])), 3000, 4000, 2, &[], Some(22));
        assert_eq!((f.io, f.subject, f.shape, f.people, f.time), (Some("indoors"), Some("people photo"), Some("vertical"), Some("2 people"), Some("night time")));
        // A graphic gets neither indoor/outdoor nor a subject nor a time.
        let f = decide(Some(&v), Some(&emb([10, 90, 60, 10])), 1000, 1000, 0, &[], Some(8));
        assert_eq!((f.photo, f.io, f.subject, f.time, f.shape), (Some(false), None, None, None, Some("square")));
        // So does anything the image model already called a screenshot.
        let f = decide(Some(&v), Some(&emb([90, 10, 60, 10])), 1000, 2200, 0, &["screenshot".into()], None);
        assert_eq!((f.photo, f.io, f.shape), (Some(false), None, Some("panoramic")));
        // Too close to call: no indoor/outdoor tag. Passport photos: none either.
        let f = decide(Some(&v), Some(&emb([90, 10, 40, 40])), 10, 10, 0, &[], None);
        assert_eq!(f.io, None);
        let f = decide(Some(&v), Some(&emb([90, 10, 10, 60])), 10, 10, 1, &["passport photo".into()], None);
        assert_eq!(f.io, None);
    }
    #[test]
    fn outside_finds_outdoors() {
        assert_eq!(synonyms("outside"), &["outdoors"]);
        assert!(synonyms("beach").is_empty());
    }
}
#[cfg(test)]
mod probe {
    /// TAGS_DB=<copy of library.sqlite3> cargo test --release probe_scene -- --ignored --nocapture
    #[test]
    #[ignore]
    fn probe_scene() {
        let c = rusqlite::Connection::open(std::env::var("TAGS_DB").unwrap()).unwrap();
        crate::db::init(&c).unwrap();
        let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        println!("{:?}", super::backfill(&c, &assets, 100));
        let mut s = c.prepare("SELECT name, count(*) FROM tags WHERE source='scene' GROUP BY name ORDER BY 2 DESC").unwrap();
        for r in s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).unwrap() {
            println!("{:?}", r.unwrap());
        }
    }
}
