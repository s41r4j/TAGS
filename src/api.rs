//! The app's API, independent of transport. The native window routes its `tags://`
//! requests here; nothing listens on a network port.
use crate::{ai, config, db, edits, media, organize, worker::State};
use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};
pub struct Req {
    pub method: String,
    pub url: url::Url,
    pub range: Option<String>,
    pub body: Vec<u8>,
}
pub struct Resp {
    pub status: u16,
    pub kind: String,
    pub cache: &'static str,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
impl Resp {
    pub fn new(status: u16, kind: &str, body: Vec<u8>) -> Self {
        Self {
            status,
            kind: kind.into(),
            cache: "no-store",
            headers: vec![],
            body,
        }
    }
}
pub const CSP: &str = "default-src 'self'; img-src 'self' data: blob:; media-src 'self'; style-src 'self'; script-src 'self'; connect-src 'self'; font-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";
fn query(u: &url::Url, k: &str) -> String {
    u.query_pairs()
        .find(|(a, _)| a == k)
        .map(|(_, b)| b.into_owned())
        .unwrap_or_default()
}
fn body(b: &[u8]) -> Result<Value> {
    if b.len() > 1024 * 1024 {
        return Err(anyhow!("Request too large"));
    }
    let s = std::str::from_utf8(b)?;
    if s.trim().is_empty() {
        Ok(json!({}))
    } else {
        Ok(serde_json::from_str(s)?)
    }
}
fn strv<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().with_context(|| format!("Missing {k}"))
}
fn static_file(path: &str) -> Option<(&'static str, &'static [u8])> {
    Some(match path {
        "/" | "/index.html" => ("text/html; charset=utf-8", include_bytes!("../ui/index.html").as_slice()),
        "/app.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/app.js").as_slice()),
        "/editor.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/editor.js").as_slice()),
        "/video.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/video.js").as_slice()),
        "/style.css" => ("text/css; charset=utf-8", include_bytes!("../ui/style.css").as_slice()),
        "/theme.js" => ("text/javascript; charset=utf-8", include_bytes!("../ui/theme.js").as_slice()),
        "/favicon.svg" => ("image/svg+xml", include_bytes!("../ui/favicon.svg").as_slice()),
        "/fonts/geist.woff2" => ("font/woff2", include_bytes!("../ui/fonts/geist.woff2").as_slice()),
        _ => return None,
    })
}
pub fn handle(st: &State, r: Req) -> Resp {
    let u = r.url.clone();
    let path = u.path().to_string();
    if r.method == "GET" {
        if let Some((kind, b)) = static_file(&path) {
            return Resp::new(200, kind, b.to_vec());
        }
    }
    if path == "/api/video/strip" && r.method == "GET" {
        let res = db::open(&st.data).and_then(|c| db::best_path(&c, &query(&u, "hash"))).and_then(|p| {
            crate::video_edit::strip(&st.assets, Path::new(&p), query(&u, "n").parse().unwrap_or(8), query(&u, "h").parse().unwrap_or(72))
        });
        return match res {
            Ok(b) => {
                let mut x = Resp::new(200, "image/jpeg", b);
                x.cache = "private, max-age=86400";
                x
            }
            Err(e) => Resp::new(404, "text/plain", e.to_string().into_bytes()),
        };
    }
    if path == "/api/file" && r.method == "GET" {
        return match stream_video(&r, st, &query(&u, "hash"), query(&u, "proxy") == "1") {
            Ok(x) => x,
            Err(e) => Resp::new(404, "text/plain", e.to_string().into_bytes()),
        };
    }
    let res = (|| -> Result<(String, Vec<u8>)> {
        let c = db::open(&st.data)?;
        let get = r.method == "GET";
        // Photo editor: these carry picture bytes, not JSON.
        if !get && path.starts_with("/api/edit/") {
            return edit_route(st, &c, &u, &path, &r.body);
        }
        let v = if get {
            json!({})
        } else if r.method == "POST" {
            body(&r.body)?
        } else {
            return Err(anyhow!("Unsupported method"));
        };
        let response = match (get, path.as_str()) {
            (true, "/api/status") => {
                json!({"stats":st.stats(&c)?,"worker":st.status.lock().unwrap().clone(),"data_dir":st.data,"version":env!("CARGO_PKG_VERSION"),"ai_assets":ai::available(&st.assets),"text":st.progress(&c).map(|p|json!({"read":p["text"]["read"],"total":p["text"]["total"],"available":crate::ocr::available(&st.assets)})).unwrap_or_default(),"left":st.progress(&c).map(|p|p["left"].clone()).unwrap_or_default(),"video_tools":config::tool(&st.assets,"ffmpeg").is_some()&&config::tool(&st.assets,"ffprobe").is_some(),"update":crate::update::info(),"drive_offer":st.drive_offer.lock().unwrap().clone(),"meaning":crate::meaning::available(&st.assets)})
            }
            (true, "/api/config") => {
                let mut v = serde_json::to_value(st.config())?;
                v["device_id"] = json!("hidden");
                v
            }
            (false, "/api/config") => {
                let mut cfg = st.cfg.lock().unwrap();
                let mut current = serde_json::to_value(&*cfg)?;
                let obj = current.as_object_mut().unwrap();
                for (k, val) in v.as_object().context("Config object expected")? {
                    if k != "device_id" && obj.contains_key(k) {
                        obj.insert(k.clone(), val.clone());
                    }
                }
                let mut next: config::Config = serde_json::from_value(current)?;
                next.max_cpu = next.max_cpu.clamp(15., 90.);
                next.min_available_mb = next.min_available_mb.clamp(512, 4096);
                next.video_frames = next.video_frames.clamp(3, 9);
                next.event_gap_minutes = next.event_gap_minutes.clamp(5, 180);
                next.scan_interval_secs = next.scan_interval_secs.clamp(60, 86400);
                if !matches!(
                    next.caption_mode.as_str(),
                    "off" | "smolvlm" | "external" | "florence"
                ) {
                    return Err(anyhow!("Unknown caption mode"));
                }
                for p in &next.roots {
                    if !p.is_absolute() || !p.is_dir() {
                        return Err(anyhow!("Invalid root: {}", p.display()));
                    }
                }
                next.save(&st.data)?;
                *cfg = next;
                st.requested.store(true, Ordering::Relaxed);
                json!({"ok":true})
            }
            (false, "/api/scan") => {
                st.requested.store(true, Ordering::Relaxed);
                json!({"ok":true})
            }
            (false, "/api/pause") => {
                st.paused
                    .store(v["paused"].as_bool().unwrap_or(true), Ordering::Relaxed);
                json!({"ok":true})
            }
            (false, "/api/search") => json!(db::search(&c, &serde_json::from_value(v)?)?),
            (true, "/api/detail") => {
                let mut a = db::detail(&c, &query(&u, "hash"))?;
                // Copies on an external drive say which drive, and whether it's plugged in.
                let now = st.drives.lock().unwrap().clone();
                for p in a["paths"].as_array_mut().into_iter().flatten() {
                    if let Some((name, mount)) = crate::drives::of_path(&c, p["path"].as_str().unwrap_or(""))? {
                        p["drive"] = json!(name);
                        p["connected"] = json!(now.iter().any(|v| v.mount.to_string_lossy() == mount));
                    }
                }
                a
            }
            (true, "/api/drives") => {
                let now = st.drives.lock().unwrap().clone();
                json!(crate::drives::list(&c, &now)?)
            }
            // "yes", "no", "ask" (asked again next time), or "later" (not while it stays plugged in).
            (false, "/api/drives/decide") => {
                let id = v["id"].as_str().unwrap_or("");
                match v["decision"].as_str().unwrap_or("") {
                    "later" => st.drive_snoozed.lock().unwrap().push(id.to_string()),
                    d => crate::drives::decide(&c, id, d)?,
                }
                *st.drive_offer.lock().unwrap() = None;
                crate::worker::watch_drives(&c, st, &st.config())?;
                json!({"ok":true})
            }
            // Take a drive's photos out of the library (the files are untouched) and stop
            // indexing it.
            (false, "/api/drives/remove") => {
                let id = v["id"].as_str().unwrap_or("");
                let mount: String = c.query_row("SELECT mount FROM drives WHERE id=?1", [id], |r| r.get(0))?;
                crate::drives::decide(&c, id, "no")?;
                let n = db::forget_under(&c, &mount)?;
                crate::worker::watch_drives(&c, st, &st.config())?;
                st.invalidate();
                json!({"removed": n})
            }
            (true, "/api/metadata") => {
                let h = query(&u, "hash");
                let p = PathBuf::from(db::best_path(&c, &h)?);
                let md = std::fs::metadata(&p).ok();
                let time = |t: Option<std::time::SystemTime>| {
                    t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs())
                };
                let camera: Vec<Value> = media::camera_details(&p)
                    .into_iter()
                    .map(|(k, v)| json!([k, v]))
                    .collect();
                json!({
                    "path": p,
                    "name": p.file_name().map(|x| x.to_string_lossy().to_string()),
                    "format": p.extension().map(|x| x.to_string_lossy().to_uppercase()),
                    "modified": time(md.as_ref().and_then(|m| m.modified().ok())),
                    "created": time(md.as_ref().and_then(|m| m.created().ok())),
                    "camera": camera,
                })
            }
            (true, "/api/albums") => crate::albums::list(&c)?,
            (false, "/api/albums/save") => {
                let id = crate::albums::save(&c, v["id"].as_i64(), v["name"].as_str().unwrap_or(""), v.get("filter").filter(|f| !f.is_null()))?;
                json!({"id": id})
            }
            (false, "/api/albums/remove") => json!({"removed": crate::albums::remove(&c, v["id"].as_i64().unwrap_or(-1))?}),
            (true, "/api/memories") => crate::albums::memories(&c, &query(&u, "today"))?,
            (true, "/api/similar") => {
                let h = query(&u, "hash");
                let ix = crate::vindex::get(st, &c)?;
                let mut list = match ix.position(&h) {
                    Some(i) => json!(ix.similar(i, 100)),
                    // Not analysed yet: only near-identical pictures can be found, the slow way.
                    None => json!(db::similar(&c, &h)?),
                };
                // How good each looks, so the viewer can point out the best of a burst.
                let mut q = c.prepare_cached("SELECT quality FROM assets WHERE hash=?1")?;
                for it in list.as_array_mut().into_iter().flatten() {
                    let hh = it["hash"].as_str().unwrap_or_default().to_string();
                    it["quality"] = json!(q.query_row([hh], |r| r.get::<_, Option<f64>>(0)).ok().flatten());
                }
                list
            }
            (false, "/api/meaning") => {
                let q = strv(&v, "q")?.trim().to_string();
                if q.is_empty() {
                    return Err(anyhow!("Type what you're looking for"));
                }
                if !crate::meaning::available(&st.assets) {
                    return Err(anyhow!("Search by meaning isn't turned on (Settings › More AI)"));
                }
                let (ranked, near) = crate::meaning::rank(st, &c, &q, v["kind"].as_str().unwrap_or(""))?;
                let offset = v["offset"].as_u64().unwrap_or(0) as usize;
                let limit = (v["limit"].as_u64().unwrap_or(60) as usize).clamp(1, 200);
                let page: Vec<&Value> = ranked.iter().skip(offset).take(limit).collect();
                let hashes: Vec<&str> = page.iter().filter_map(|x| x["hash"].as_str()).collect();
                let mut items = db::rows(&c, &hashes)?;
                for it in items.iter_mut() {
                    if let Some(m) = page.iter().find(|x| x["hash"] == it["hash"]) {
                        it["score"] = m["score"].clone();
                        it["moment"] = m["moment"].clone();
                    }
                }
                json!({"items": items, "total": ranked.len(), "near": near})
            }
            (true, "/api/models") => crate::models::list(&st.assets),
            (false, "/api/models/download") => {
                crate::models::start(&st.assets, strv(&v, "id")?, |_| {})?;
                crate::models::list(&st.assets)
            }
            (false, "/api/models/stop") => {
                crate::models::stop();
                crate::models::list(&st.assets)
            }
            (false, "/api/models/remove") => {
                crate::models::remove(strv(&v, "id")?)?;
                crate::models::list(&st.assets)
            }
            (true, "/api/preview") => {
                let h = query(&u, "hash");
                let plain = query(&u, "frame").is_empty()
                    && query(&u, "face").is_empty()
                    && query(&u, "size").is_empty();
                // Grid thumbnails come straight from the on-disk cache written at index time.
                if plain {
                    if let Some(p) = media::thumb_path(&st.data, &h) {
                        if let Ok(b) = fs::read(&p) {
                            return Ok(("image/jpeg".into(), b));
                        }
                    }
                }
                let max = if query(&u, "size") == "large" {
                    1600
                } else {
                    media::THUMB_MAX
                };
                let key = format!("{}:{}:{}:{}", h, query(&u, "frame"), query(&u, "face"), max);
                if let Some((_, b)) = st
                    .preview_cache
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(k, _)| k == &key)
                {
                    return Ok(("image/jpeg".into(), b.clone()));
                }
                let p = db::best_path(&c, &h)?;
                let at = query(&u, "frame")
                    .parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite() && *x >= 0.);
                // When the original can't be read (macOS privacy, a disconnected drive), fall back
                // to the thumbnail saved at index time rather than showing a broken picture.
                let thumb = || media::thumb_path(&st.data, &h).and_then(|t| fs::read(t).ok());
                let face = query(&u, "face").parse::<i64>().ok();
                let mut bytes = if face.is_some() {
                    vec![]
                } else {
                    match media::preview(Path::new(&p), &st.assets, at, max) {
                        Ok(b) => b,
                        Err(e) => thumb().ok_or(e)?,
                    }
                };
                if let Some(id) = face {
                    let (bbox, frame): (String, f64) = c.query_row(
                        "SELECT bbox,frame FROM faces WHERE hash=?1 AND id=?2",
                        rusqlite::params![h, id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    let b: [f32; 4] = serde_json::from_str(&bbox)?;
                    // The saved thumbnail is enough when the face is large in it, and needs no
                    // access to the original (which macOS may hold while it asks for permission).
                    let small = thumb()
                        .filter(|_| frame == 0. || media::kind(Path::new(&p)) != Some("video"))
                        .and_then(|b| image::load_from_memory(&b).ok())
                        .filter(|t| b[2].max(0.) * t.width() as f32 >= 96. && b[3].max(0.) * t.height() as f32 >= 96.);
                    let im = match small {
                        Some(t) => t,
                        None => {
                            let original = if media::kind(Path::new(&p)) == Some("video") {
                                media::frame(Path::new(&p), &st.assets, frame)
                            } else {
                                media::read_image(Path::new(&p), &st.assets)
                            };
                            match original {
                                Ok(im) => im,
                                Err(e) => thumb()
                                    .and_then(|b| image::load_from_memory(&b).ok())
                                    .ok_or(e)?,
                            }
                        }
                    };
                    let w = im.width();
                    let h = im.height();
                    let x = (b[0] * w as f32) as u32;
                    let y = (b[1] * h as f32) as u32;
                    let x = x.min(w.saturating_sub(1));
                    let y = y.min(h.saturating_sub(1));
                    let ww = ((b[2] * w as f32) as u32).max(1).min(w - x);
                    let hh = ((b[3] * h as f32) as u32).max(1).min(h - y);
                    // Square, padded crop so face portraits sit centred in round avatars.
                    let side = ww.max(hh) as f32 * 1.5;
                    let cx = x as f32 + ww as f32 / 2.;
                    let cy = y as f32 + hh as f32 / 2.;
                    let side = side.min(w as f32).min(h as f32).max(1.);
                    let sx = (cx - side / 2.).clamp(0., w as f32 - side) as u32;
                    let sy = (cy - side / 2.).clamp(0., h as f32 - side) as u32;
                    let im = im.crop_imm(sx, sy, side as u32, side as u32).resize(
                        320,
                        320,
                        image::imageops::FilterType::CatmullRom,
                    );
                    bytes = media::encode_jpeg(&im, 84)?;
                }
                if plain {
                    // Backfill items indexed before thumbnails were stored.
                    let _ = media::save_thumb(&st.data, &h, &bytes);
                }
                {
                    let mut cache = st.preview_cache.lock().unwrap();
                    if bytes.len() < 2 * 1024 * 1024 {
                        while cache.iter().map(|(_, b)| b.len()).sum::<usize>() + bytes.len()
                            > 32 * 1024 * 1024
                            || cache.len() >= 128
                        {
                            cache.pop_front();
                        }
                        cache.push_back((key, bytes.clone()));
                    }
                }
                return Ok(("image/jpeg".into(), bytes));
            }
            (false, "/api/tag") => {
                let h = strv(&v, "hash")?.to_string();
                let n = strv(&v, "name")?.to_string();
                if v["remove"].as_bool().unwrap_or(false) {
                    edits::edit_tags(&c, &[h], &[], &[n])?;
                } else {
                    edits::edit_tags(&c, &[h], &[n], &[])?;
                }
                st.invalidate();
                json!({"ok":true,"undo":edits::peek(&c)?})
            }
            (false, "/api/tags/edit") => {
                let list = |k: &str| -> Vec<String> {
                    v[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
                };
                let n = edits::edit_tags(&c, &list("hashes"), &list("add"), &list("remove"))?;
                st.invalidate();
                json!({"ok":true,"items":n,"undo":edits::peek(&c)?})
            }
            (true, "/api/tags/common") => {
                // Tags on the selected pictures, with how many of them carry each.
                let hashes: Vec<String> = query(&u, "hashes").split(',').filter(|x| x.len() == 64).map(String::from).collect();
                let mut counts: std::collections::BTreeMap<String, (i64, String)> = Default::default();
                let mut s = c.prepare_cached("SELECT name, source FROM tags WHERE hash=?1 AND source IN ('ai','detail','user','color','event-inferred','format','place','scene') AND name NOT IN ('no detected faces')")?;
                for h in &hashes {
                    for r in s.query_map([h], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
                        let (n, src) = r?;
                        let e = counts.entry(n).or_insert((0, src));
                        e.0 += 1;
                    }
                }
                let mut out: Vec<Value> = counts.into_iter().map(|(n, (k, src))| json!({"name":n,"count":k,"source":src})).collect();
                out.sort_by(|a, b| b["count"].as_i64().cmp(&a["count"].as_i64()));
                json!({"items":hashes.len(),"tags":out})
            }
            (true, "/api/tags/vocabulary") => {
                // Everything Tags can recognise, plus tags people already use, for autocomplete.
                let mut all: std::collections::BTreeSet<String> = crate::vocab::LABELS.iter().map(|x| x.to_string()).collect();
                all.extend(crate::vocab::PARENTS.iter().map(|x| x.0.to_string()));
                all.extend(crate::scene::TAGS.iter().map(|x| x.to_string()));
                all.extend(crate::vocab::PEOPLE_DETAILS.iter().map(|x| x.to_string()));
                for (n, _, _) in st.tags(&c)?.iter() {
                    all.insert(n.clone());
                }
                json!(all.into_iter().collect::<Vec<_>>())
            }
            (true, "/api/undo") => json!({"label":edits::peek(&c)?}),
            (false, "/api/undo") => {
                let label = edits::undo(&c)?;
                st.invalidate();
                json!({"ok":label.is_some(),"label":label,"next":edits::peek(&c)?})
            }
            (true, "/api/colors") => {
                // Colours measured from pixels, by how many items show each.
                let mut s = c.prepare_cached(
                    "SELECT t.name, count(*) FROM tags t JOIN assets a ON a.hash=t.hash AND a.copies>0 WHERE t.source='color' GROUP BY t.name ORDER BY count(*) DESC",
                )?;
                let rows = s.query_map([], |r| Ok(json!({"name":r.get::<_,String>(0)?,"count":r.get::<_,i64>(1)?})))?;
                json!(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            }
            (true, "/api/tags") => {
                // The 60 most used descriptive tags, then every file type (they sort last).
                let all = st.tags(&c)?;
                let (types, meaning): (Vec<_>, Vec<_>) = all.iter().partition(|(n, _, _)| db::FORMAT_TAGS.contains(&n.as_str()));
                json!(meaning
                    .into_iter()
                    .take(60)
                    .chain(types)
                    .map(|(n, k, u)| json!({"name":n,"count":k,"user":u}))
                    .collect::<Vec<_>>())
            }
            (true, "/api/suggest") => {
                // Instant search: one round trip returns people, tags, events and items.
                let raw = query(&u, "q");
                let q = raw.trim();
                if q.is_empty() {
                    json!({"people":[],"tags":[],"events":[],"items":[]})
                } else {
                    let lower = q.to_lowercase();
                    let all = st.tags(&c)?;
                    // The last word may also mean a tag ("outside" → outdoors).
                    let last = lower.split_whitespace().last().unwrap_or("").to_string();
                    let syn = crate::scene::synonyms(&last);
                    let tags: Vec<_> = all
                        .iter()
                        .filter(|(n, _, _)| {
                            let n = n.to_lowercase();
                            n.starts_with(&lower) || n.split(' ').any(|w| w.starts_with(&lower)) || syn.iter().any(|s| n == *s || n.split(' ').any(|w| w == *s))
                        })
                        .take(8)
                        .map(|(n, k, u)| json!({"name":n,"count":k,"user":u}))
                        .collect();
                    let items = db::search(
                        &c,
                        &db::Filter {
                            q: q.to_string(),
                            limit: 24,
                            ..Default::default()
                        },
                    )?;
                    json!({"people":db::suggest_people(&c, q)?,"tags":tags,"events":db::suggest_events(&c, q)?,"items":items})
                }
            }
            (true, "/api/people") => (*st.people(&c)?).clone(),
            (true, "/api/events") => json!(db::lists(&c, "events")?),
            (false, "/api/person") => {
                db::rename_person(
                    &c,
                    v["id"].as_i64().context("Missing id")?,
                    strv(&v, "name")?,
                )?;
                st.invalidate();
                json!({"ok":true})
            }
            (false, "/api/event") => {
                db::rename_event(
                    &c,
                    v["id"].as_i64().context("Missing id")?,
                    strv(&v, "name")?,
                )?;
                st.invalidate();
                json!({"ok":true})
            }
            (false, "/api/face-reassign") => {
                let id = v["face_id"].as_i64().context("Missing face_id")?;
                let new = v["person_id"].as_i64().unwrap_or(0);
                let tx = c.unchecked_transaction()?;
                let (h, e, was): (String, Vec<u8>, i64) =
                    tx.query_row("SELECT hash,embedding,person_id FROM faces WHERE id=?1", [id], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                    })?;
                let person = if new == 0 {
                    tx.execute(
                        "INSERT INTO people(exemplar,name) VALUES (?1,?2)",
                        rusqlite::params![e, v["name"].as_str().unwrap_or("")],
                    )?;
                    tx.last_insert_rowid()
                } else {
                    new
                };
                tx.execute(
                    "UPDATE faces SET person_id=?1 WHERE id=?2",
                    rusqlite::params![person, id],
                )?;
                edits::face_moved(&tx, id, was, (new == 0).then_some(person))?;
                db::refresh(&tx, &h)?;
                tx.commit()?;
                st.invalidate();
                json!({"ok":true,"person_id":person})
            }
            (false, "/api/verify") => db::verify(&c, strv(&v, "hash")?)?,
            (false, "/api/retry-ai") => {
                if let Some(h) = v["hash"].as_str() {
                    c.execute(
                        "UPDATE assets SET ai_state='pending',ai_error='' WHERE hash=?1",
                        [h],
                    )?;
                } else {
                    c.execute(
                        "UPDATE assets SET ai_state='pending',ai_error='' WHERE ai_state='error'",
                        [],
                    )?;
                }
                json!({"ok":true})
            }
            // {"hashes":[...]} and/or {"paths":[...]}; "execute": true to move them, otherwise
            // the list of files and their total size for the confirmation.
            (false, "/api/trash") => {
                let list = |k: &str| -> Vec<String> { v[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() };
                let plan = organize::trash_plan(&c, &list("hashes"), &list("paths"))?;
                if v["execute"].as_bool().unwrap_or(false) {
                    organize::trash(&c, &plan)?
                } else {
                    plan
                }
            }
            (false, "/api/organize") => {
                let cfg = st.config();
                let req: organize::Request = serde_json::from_value(v)?;
                let x = organize::run(
                    &c,
                    &req,
                    &cfg.device_id,
                    cfg.device_marker,
                    &[&st.data, &st.assets],
                )?;
                if req.execute {
                    st.requested.store(true, Ordering::Relaxed);
                }
                x
            }
            (true, "/api/dirs") => {
                let p = query(&u, "path");
                let p = if p.is_empty() {
                    directories::BaseDirs::new()
                        .context("No home")?
                        .home_dir()
                        .to_path_buf()
                } else {
                    PathBuf::from(p)
                };
                let p = p.canonicalize()?;
                if !p.is_dir() {
                    return Err(anyhow!("Not a directory"));
                }
                let mut dirs = vec![];
                for e in fs::read_dir(&p)?.flatten() {
                    if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                        dirs.push(e.path());
                    }
                }
                dirs.sort();
                json!({"path":p,"parent":p.parent(),"dirs":dirs.into_iter().take(1000).collect::<Vec<_>>()})
            }
            (true, "/api/errors") => {
                // Unreadable files and folders, analysis failures, and what the user ignores.
                let mut s = c.prepare(
                    "SELECT path,message,updated FROM errors ORDER BY updated DESC LIMIT 200",
                )?;
                let files = s.query_map([], |r| {
                    let message: String = r.get(1)?;
                    Ok(json!({"path":r.get::<_,String>(0)?,"protected":message.contains("Operation not permitted")||message.contains("os error 1)"),"message":message,"updated":r.get::<_,i64>(2)?}))
                })?.collect::<rusqlite::Result<Vec<_>>>()?;
                let mut s = c.prepare(
                    "SELECT a.hash, COALESCE((SELECT path FROM locations l WHERE l.hash=a.hash AND l.present=1 LIMIT 1),''), a.ai_error
                     FROM assets a WHERE a.ai_state='error' AND a.copies>0 ORDER BY a.created DESC LIMIT 200",
                )?;
                let analysis = s.query_map([], |r| {
                    let path: String = r.get(1)?;
                    let folder = ignore_root(&path);
                    Ok(json!({"hash":r.get::<_,String>(0)?,"path":path,"folder":folder,"message":r.get::<_,String>(2)?}))
                })?.collect::<rusqlite::Result<Vec<_>>>()?;
                json!({"files":files,"analysis":analysis,"ignored":st.config().ignored})
            }
            (false, "/api/errors/retry") => {
                // Forget the failure and look again: files on the next scan (started now),
                // analysis failures straight away.
                // {"path"}: one file or folder; {"hash"}: one analysis; {"files"|"analysis": true}: all.
                if let Some(p) = v["path"].as_str().filter(|p| !p.is_empty()) {
                    let p = p.trim_end_matches('/');
                    c.execute("DELETE FROM errors WHERE path=?1 OR substr(path,1,length(?2))=?2", rusqlite::params![p, format!("{p}/")])?;
                }
                if v["files"].as_bool() == Some(true) {
                    c.execute("DELETE FROM errors", [])?;
                }
                let mut ai = 0;
                if let Some(h) = v["hash"].as_str() {
                    ai += c.execute("UPDATE assets SET ai_state='pending',ai_error='' WHERE hash=?1 AND ai_state='error'", [h])?;
                }
                if v["analysis"].as_bool() == Some(true) {
                    ai += c.execute("UPDATE assets SET ai_state='pending',ai_error='' WHERE ai_state='error'", [])?;
                }
                st.requested.store(true, Ordering::Relaxed);
                st.invalidate();
                json!({"ok":true,"analysis":ai})
            }
            (false, "/api/errors/ignore") => {
                let p = PathBuf::from(strv(&v, "path")?);
                if !p.is_absolute() {
                    return Err(anyhow!("Absolute path expected"));
                }
                let undo = v["undo"].as_bool().unwrap_or(false);
                let mut cfg = st.cfg.lock().unwrap();
                let mut next = cfg.clone();
                next.ignored.retain(|x| x != &p);
                let mut removed = 0;
                if !undo {
                    // Covers its subfolders too; ignoring a folder inside an ignored one is a no-op.
                    if !next.ignored.iter().any(|x| p.starts_with(x)) {
                        next.ignored.retain(|x| !x.starts_with(&p));
                        next.ignored.push(p.clone());
                    }
                    removed = db::forget_under(&c, &p.to_string_lossy())?;
                }
                next.save(&st.data)?;
                *cfg = next;
                drop(cfg);
                st.requested.store(true, Ordering::Relaxed);
                st.invalidate();
                json!({"ok":true,"removed":removed})
            }
            (false, "/api/privacy") => {
                // macOS keeps Photos and Photo Booth libraries private unless the app has Full
                // Disk Access; open that page of System Settings for the user.
                #[cfg(target_os = "macos")]
                std::process::Command::new("open")
                    .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
                    .spawn()?;
                json!({"ok":true})
            }
            (true, "/api/people/similar") => {
                let id: i64 = query(&u, "id").parse().context("Missing id")?;
                json!(db::similar_people(&c, id)?)
            }
            (true, "/api/people/suggestions") => {
                json!(db::merge_suggestions(&c, st.config().face_threshold)?)
            }
            (false, "/api/people/not-same") => {
                edits::not_same(&c, v["a"].as_i64().context("Missing a")?, v["b"].as_i64().context("Missing b")?)?;
                json!({"ok":true,"undo":edits::peek(&c)?})
            }
            (false, "/api/people/merge") => {
                let into = v["into"].as_i64().context("Missing into")?;
                let from: Vec<i64> = v["from"]
                    .as_array()
                    .context("Missing from")?
                    .iter()
                    .filter_map(|x| x.as_i64())
                    .collect();
                let m = db::merge_people(&c, into, &from)?;
                edits::merged(&c, if from.len() > 1 { "Merge people" } else { "Merge" }, &m.records)?;
                st.invalidate();
                json!({"ok":true,"faces":m.faces,"person_id":into,"undo":edits::peek(&c)?})
            }
            (false, "/api/face/remove") => {
                let h = edits::remove_face(&c, v["face_id"].as_i64().context("Missing face_id")?)?;
                st.invalidate();
                json!({"ok":true,"hash":h,"undo":edits::peek(&c)?})
            }
            (true, "/api/people/merges") => {
                let id: i64 = query(&u, "id").parse().context("Missing id")?;
                json!(edits::merges_into(&c, id)?)
            }
            (false, "/api/people/unmerge") => {
                let person = edits::unmerge(&c, v["merge"].as_i64().context("Missing merge")?)?;
                st.invalidate();
                json!({"ok":true,"person_id":person})
            }
            (true, "/api/queue") => {
                let mut q = db::queue_view(&c, 40)?;
                let p = st.progress.lock().unwrap().clone();
                q["progress"] = serde_json::to_value(&p)?;
                q["worker"] = st.status.lock().unwrap().clone();
                q["ai_pending"] = json!(st.stats(&c)?["ai_pending"]);
                q["ai_enabled"] = json!(st.config().auto_ai && ai::available(&st.assets));
                q
            }
            (true, "/api/edit/tools") => crate::tools::available(&st.assets),
            (true, "/api/edit/progress") => crate::tools::progress(),
            (true, "/api/edit/estimate") => {
                let n = |k: &str| query(&u, k).parse::<u32>().unwrap_or(0);
                match crate::tools::estimate(n("w"), n("h"), n("scale")) {
                    Some((tiles, secs)) => json!({"ok": true, "tiles": tiles, "seconds": secs}),
                    None => json!({"ok": false}),
                }
            }
            (false, "/api/inspect") => {
                let h = strv(&v, "hash")?;
                let p = PathBuf::from(db::best_path(&c, h)?);
                let r = crate::stego::inspect(&p, &st.assets)?;
                crate::stego::store(&c, h, &r)?;
                r
            }
            (false, "/api/inspect/extract") => {
                // Saves one finding (as the check returned it) into a chosen folder.
                let h = strv(&v, "hash")?;
                let p = PathBuf::from(db::best_path(&c, h)?);
                let dir = PathBuf::from(strv(&v, "dir")?);
                let out = crate::stego::extract(&p, &v["finding"], &dir)?;
                crate::reveal(&out);
                json!({"ok":true,"path":out})
            }
            (false, "/api/hidden/scan") => {
                // Check many items in the background: the given hashes, or everything a
                // search filter finds.
                let hashes: Vec<String> = match v["hashes"].as_array() {
                    Some(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
                    None => {
                        let mut f: db::Filter = serde_json::from_value(v["filter"].clone()).unwrap_or_default();
                        f.offset = 0;
                        f.limit = 1_000_000;
                        db::search(&c, &f)?.iter().filter_map(|x| x["hash"].as_str().map(String::from)).collect()
                    }
                };
                let n = crate::stego::start(st.data.clone(), st.assets.clone(), hashes, v["again"].as_bool().unwrap_or(false))?;
                json!({"ok":true,"total":n})
            }
            (true, "/api/hidden/progress") => crate::stego::progress(),
            (true, "/api/video/progress") => crate::video_edit::progress(),
            (false, "/api/video/stop") => json!({"stopping": crate::video_edit::stop()}),
            (true, "/api/video/tools") => {
                let f = config::tool(&st.assets, "ffmpeg");
                json!({"available": f.is_some() && config::tool(&st.assets, "ffprobe").is_some(),
                    "encoder": f.map(|f| crate::video_edit::encoder(&f).0)})
            }
            (false, "/api/video/info") => {
                let h = v["hash"].as_str().unwrap_or("");
                let p = PathBuf::from(db::best_path(&c, h)?);
                let fp = config::tool(&st.assets, "ffprobe").context("The video tools aren't installed")?;
                let s = crate::video_edit::probe(&fp, &p)?;
                json!({"width": s.width, "height": s.height, "fps": s.fps, "audio": s.audio, "duration": s.duration,
                    "playable": matches!(p.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref(), Some("mp4" | "m4v" | "mov")),
                    "proxy": crate::video_edit::proxy_path(&st.data, h).exists()})
            }
            (false, "/api/video/proxy") => {
                let h = v["hash"].as_str().unwrap_or("");
                let p = PathBuf::from(db::best_path(&c, h)?);
                crate::video_edit::proxy(&st.assets, &st.data, h, &p)?;
                json!({"ok": true})
            }
            (false, "/api/video/export") => {
                let r = crate::video_edit::parse(&v["recipe"])?;
                let mut items = vec![];
                for cl in &r.clips {
                    let (kind, taken, lat, lon): (String, Option<i64>, Option<f64>, Option<f64>) = c
                        .query_row("SELECT kind, capture_ts, lat, lon FROM assets WHERE hash=?1", [&cl.hash], |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)))
                        .context("A clip is no longer in the library")?;
                    if kind != cl.kind {
                        return Err(anyhow!("A clip isn't the kind the edit says"));
                    }
                    let path = PathBuf::from(db::best_path(&c, &cl.hash)?);
                    items.push(crate::video_edit::Item { path, taken, place: lat.zip(lon) });
                }
                let out = if v["to"] == "chosen" {
                    let p = crate::tools::SAVE_AS.lock().map_err(|_| anyhow!("Busy"))?.take().context("Choose where to save first")?;
                    Some(if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")) { p } else { p.with_extension("mp4") })
                } else {
                    None
                };
                crate::video_edit::start(&st.assets, r, items, out)?;
                json!({"started": true})
            }
            (true, "/api/hidden/summary") => c.query_row(
                "SELECT count(*), COALESCE(sum(likelihood >= 0.5), 0) FROM hidden WHERE v=?1 AND hash IN (SELECT hash FROM assets WHERE copies>0)",
                [crate::stego::VERSION],
                |r| Ok(json!({"checked": r.get::<_, i64>(0)?, "flagged": r.get::<_, i64>(1)?, "left": crate::stego::unchecked(&c)})),
            )?,
            (false, "/api/hidden/stop") => json!({"stopping": crate::stego::stop()}),
            (true, "/api/hidden/result") => {
                let h = query(&u, "hash");
                c.query_row("SELECT likelihood, verdict, methods, checked FROM hidden WHERE hash=?1 AND v=?2", rusqlite::params![h, crate::stego::VERSION], |r| {
                    Ok(json!({"likelihood": r.get::<_, f64>(0)?, "verdict": r.get::<_, String>(1)?, "methods": r.get::<_, String>(2)?, "checked": r.get::<_, i64>(3)?}))
                })
                .unwrap_or(Value::Null)
            }
            (false, "/api/reveal") => {
                // Show an indexed file in Finder / Explorer. Only paths in the library.
                let p = strv(&v, "path")?;
                let known: bool = c.query_row("SELECT EXISTS(SELECT 1 FROM locations WHERE path=?1 AND present=1)", [p], |r| r.get(0))?;
                if !known && !crate::tools::was_saved(Path::new(p)) {
                    return Err(anyhow!("Not an indexed file"));
                }
                crate::reveal(Path::new(p));
                json!({"ok":true})
            }
            (true, "/api/update") => json!(crate::update::info()),
            (false, "/api/update/check") => {
                crate::update::check_now();
                json!({"ok":true})
            }
            (false, "/api/update/restart") => {
                crate::update::restart(st)?;
                json!({"ok":true})
            }
            (true, "/api/autostart") => json!({"on": crate::autostart_on()}),
            (false, "/api/autostart") => {
                crate::autostart(strv(&v, "action")?)?;
                json!({"ok":true})
            }
            (false, "/api/stop") => {
                st.stopping.store(true, Ordering::Relaxed);
                if let Some(f) = st.on_quit.get() {
                    f()
                }
                json!({"ok":true})
            }
            _ => return Err(anyhow!("Unknown API route")),
        };
        Ok((
            "application/json; charset=utf-8".into(),
            serde_json::to_vec(&response)?,
        ))
    })();
    match res {
        Ok((kind, b)) if path == "/api/preview" => {
            let mut x = Resp::new(200, &kind, b);
            x.cache = "private, max-age=86400";
            x
        }
        Ok((kind, b)) => Resp::new(200, &kind, b),
        Err(e) => Resp::new(
            400,
            "application/json",
            serde_json::to_vec(&json!({"error":e.to_string()})).unwrap_or_default(),
        ),
    }
}

/// Editor routes. `enhance` and `cutout` take the editor's current picture (PNG or JPEG) and
/// return a PNG; `save` writes the finished picture as a new file beside the original.
fn edit_route(st: &State, c: &rusqlite::Connection, u: &url::Url, path: &str, b: &[u8]) -> Result<(String, Vec<u8>)> {
    if b.len() > 400 << 20 {
        return Err(anyhow!("Picture too large"));
    }
    match path {
        "/api/edit/stop" => Ok(("application/json".into(), serde_json::to_vec(&json!({"stopping": crate::tools::stop()}))?)),
        "/api/edit/enhance" => {
            let scale = query(u, "scale").parse().unwrap_or(2);
            let im = crate::tools::decode(b)?;
            Ok(("image/png".into(), crate::tools::png(&crate::tools::enhance(&st.assets, &im, scale)?)?))
        }
        "/api/edit/cutout" => {
            let im = crate::tools::decode(b)?;
            Ok(("image/png".into(), crate::tools::png(&crate::tools::cutout(&st.assets, &im)?)?))
        }
        "/api/edit/copy" => {
            // The editor sends its picture; the viewer names an item and its file is copied.
            let h = query(u, "hash");
            let im = if b.is_empty() && !h.is_empty() {
                crate::media::read_image(Path::new(&db::best_path(c, &h)?), &st.assets)?
            } else {
                crate::tools::decode(b).context("Expected a picture")?
            };
            crate::tools::copy_image(&im)?;
            Ok(("application/json; charset=utf-8".into(), serde_json::to_vec(&json!({"ok":true,"width":im.width(),"height":im.height()}))?))
        }
        "/api/edit/save" => {
            let h = query(u, "hash");
            let ext = match (query(u, "ext").as_str(), b) {
                ("jpg", [0xFF, 0xD8, ..]) => "jpg",
                ("png", [0x89, b'P', b'N', b'G', ..]) => "png",
                _ => return Err(anyhow!("Expected a JPEG or PNG picture")),
            };
            crate::tools::decode(b).context("The edited picture couldn't be read back")?;
            let orig = PathBuf::from(db::best_path(c, &h)?);
            // Keep the original's date, camera and place; orientation is already applied.
            let head = {
                use std::io::Read;
                let mut buf = vec![];
                fs::File::open(&orig).and_then(|f| f.take(1 << 20).read_to_end(&mut buf)).ok();
                buf
            };
            let bytes = match crate::tools::exif_for_copy(&head) {
                Some(t) => crate::tools::attach_exif(b, &t),
                None => b.to_vec(),
            };
            let out = if query(u, "to") == "chosen" {
                crate::tools::save_as(&bytes, ext)?
            } else {
                crate::tools::save_beside(&orig, &bytes, ext, &query(u, "suffix"))?
            };
            // The folder watcher indexes the new file when it's inside the library.
            let indexed = st.config().roots.iter().any(|r| out.starts_with(r));
            Ok((
                "application/json; charset=utf-8".into(),
                serde_json::to_vec(&json!({"ok":true,"path":out,"name":out.file_name().map(|n| n.to_string_lossy()),"indexed":indexed}))?,
            ))
        }
        _ => Err(anyhow!("Unknown editor action")),
    }
}

/// Serve an indexed video's bytes with HTTP Range support, so browsers (Safari in
/// particular) can play and seek it in the viewer. Only indexed videos are served.
fn stream_video(r: &Req, st: &State, hash: &str, proxy: bool) -> Result<Resp> {
    use std::io::{Seek, SeekFrom};
    let c = db::open(&st.data)?;
    let kind: String = c.query_row("SELECT kind FROM assets WHERE hash=?1", [hash], |x| {
        x.get(0)
    })?;
    let p = PathBuf::from(db::best_path(&c, hash)?);
    // The video editor's playable copy, made by /api/video/proxy.
    let p = if proxy && kind == "video" { crate::video_edit::proxy_path(&st.data, hash) } else { p };
    if kind == "image" {
        // Full-resolution original for zooming in the viewer, when the web view can draw it.
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        let mime = match ext.as_str() {
            "jpg" | "jpeg" => "image/jpeg",
            "png" => "image/png",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "heic" | "heif" => "image/heic",
            "avif" => "image/avif",
            "tif" | "tiff" => "image/tiff",
            "bmp" => "image/bmp",
            _ => return Ok(Resp::new(415, "text/plain", b"Format not drawable".to_vec())),
        };
        if fs::metadata(&p)?.len() > 256 * 1024 * 1024 {
            return Ok(Resp::new(413, "text/plain", b"Too large to show".to_vec()));
        }
        let mut res = Resp::new(200, mime, fs::read(&p)?);
        res.cache = "private, max-age=3600";
        return Ok(res);
    }
    if kind != "video" {
        return Ok(Resp::new(404, "text/plain", b"Not a video".to_vec()));
    }
    let mime = match p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        _ => "application/octet-stream",
    };
    let mut f = fs::File::open(&p)?;
    let len = f.metadata()?.len();
    let range = r
        .range
        .as_deref()
        .and_then(|h| h.strip_prefix("bytes=").map(str::to_string));
    let (start, end) = match range.as_deref().and_then(|v| v.split_once('-')) {
        Some((a, b)) => {
            let start = if a.is_empty() {
                len.saturating_sub(b.parse::<u64>().unwrap_or(0))
            } else {
                a.parse::<u64>().unwrap_or(0)
            };
            let end = if a.is_empty() || b.is_empty() {
                len.saturating_sub(1)
            } else {
                b.parse::<u64>()
                    .unwrap_or(len - 1)
                    .min(len.saturating_sub(1))
            };
            (start, end)
        }
        None => (0, len.saturating_sub(1)),
    };
    if len == 0 || start > end || start >= len {
        let mut res = Resp::new(416, "text/plain", vec![]);
        res.headers.push(("Content-Range".into(), format!("bytes */{len}")));
        return Ok(res);
    }
    let partial = range.is_some();
    // Cap ranged responses so one request never holds a huge read; players ask again.
    let end = if partial {
        end.min(start + 8 * 1024 * 1024 - 1)
    } else {
        end
    };
    f.seek(SeekFrom::Start(start))?;
    let mut body = Vec::with_capacity((end - start + 1) as usize);
    f.take(end - start + 1).read_to_end(&mut body)?;
    let mut res = Resp::new(if partial { 206 } else { 200 }, mime, body);
    res.headers.push(("Accept-Ranges".into(), "bytes".into()));
    if partial {
        res.headers.push(("Content-Range".into(), format!("bytes {start}-{end}/{len}")));
    }
    Ok(res)
}

/// The folder to offer for "Ignore folder": a macOS library package (Photos, Photo Booth,
/// iPhoto, Aperture) as a whole, since everything inside one shares its permission; otherwise
/// the file's own folder.
fn ignore_root(path: &str) -> String {
    let p = Path::new(path);
    for a in p.ancestors() {
        let n = a.file_name().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
        if n.ends_with(".photoslibrary") || n.ends_with(".photolibrary") || n.ends_with(".aplibrary") || n == "photo booth library" {
            return a.to_string_lossy().into_owned();
        }
    }
    p.parent().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()
}
#[cfg(test)]
mod ignore_tests {
    #[test]
    fn libraries_are_ignored_whole() {
        assert_eq!(
            super::ignore_root("/Users/a/Pictures/Photos Library.photoslibrary/resources/renders/7/x.jpeg"),
            "/Users/a/Pictures/Photos Library.photoslibrary"
        );
        assert_eq!(super::ignore_root("/Users/a/Pictures/Photo Booth Library/Pictures/p.jpg"), "/Users/a/Pictures/Photo Booth Library");
        assert_eq!(super::ignore_root("/Users/a/Pictures/trip/p.jpg"), "/Users/a/Pictures/trip");
    }
}

#[cfg(test)]
mod editor_tests {
    use super::*;
    use crate::{config::Config, media::Meta};
    fn req(method: &str, url: &str, body: Vec<u8>) -> Req {
        Req { method: method.into(), url: url::Url::parse(url).unwrap(), range: None, body }
    }
    /// The editor's routes end to end: tools list, saving a copy next to the original (with
    /// its EXIF), the hidden-content check and extraction. The original is never changed.
    #[test]
    fn editor_and_inspector_routes() {
        let d = tempfile::tempdir().unwrap();
        let (data, photos) = (d.path().join("data"), d.path().join("photos"));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&photos).unwrap();
        // An original JPEG with EXIF orientation 6, and a zip appended after it.
        let im = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(40, 30, |x, y| image::Rgb([(x * 6) as u8, (y * 8) as u8, 90])));
        let jpeg = crate::media::encode_jpeg(&im, 90).unwrap();
        let mut tiff = b"II*\0\x08\0\0\0".to_vec();
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0]);
        tiff.extend_from_slice(&0u32.to_le_bytes());
        let mut original = crate::tools::attach_exif(&jpeg, &tiff);
        let zip_at = original.len();
        original.extend_from_slice(b"PK\x03\x04\x14\x00\x00\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x05\x00\x00\x00a.txt");
        let path = photos.join("IMG_1.jpg");
        fs::write(&path, &original).unwrap();
        let c = db::open(&data).unwrap();
        db::init(&c).unwrap();
        let h = format!("{:064x}", 7);
        db::insert_asset(&c, &h, &Meta { kind: "image".into(), size: original.len() as u64, width: 40, height: 30, ..Default::default() }).unwrap();
        db::link(&c, &path.to_string_lossy(), &h, 1, 1, &photos.to_string_lossy(), 1).unwrap();
        let mut cfg = Config::default();
        cfg.roots = vec![photos.clone()];
        let st = State::new(data.clone(), Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"), cfg);
        let json = |r: Resp| -> Value {
            assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
            serde_json::from_slice(&r.body).unwrap()
        };

        let tools = json(handle(&st, req("GET", "tags://x/api/edit/tools", vec![])));
        assert!(tools["enhance"].is_boolean() && tools["cutout"].is_boolean());

        // Save: the edited PNG lands beside the original, carrying its EXIF with orientation 1.
        let edited = crate::tools::png(&im).unwrap();
        let v = json(handle(&st, req("POST", &format!("tags://x/api/edit/save?hash={h}&ext=png&suffix=edited"), edited)));
        assert_eq!(v["name"], "IMG_1 (edited).png");
        assert_eq!(v["indexed"], true);
        let saved = fs::read(v["path"].as_str().unwrap()).unwrap();
        let exif = crate::tools::exif_for_copy(&saved).expect("EXIF kept");
        assert_eq!(&exif[18..20], &[1, 0]);
        assert_eq!(fs::read(&path).unwrap(), original, "original untouched");
        // Wrong format declared: refused.
        assert_eq!(handle(&st, req("POST", &format!("tags://x/api/edit/save?hash={h}&ext=jpg"), b"\x89PNG....".to_vec())).status, 400);
        // Revealing the new copy is allowed even before it's indexed.
        assert!(crate::tools::was_saved(Path::new(v["path"].as_str().unwrap())));

        // The automatic pass checks the original (and the saved copy, once indexed) by itself.
        assert!(crate::stego::pending(&c));
        let (n, flagged) = crate::stego::backfill(&c, &st.assets, std::time::Duration::from_secs(30)).unwrap();
        assert_eq!((n, flagged), (1, 1));
        assert!(!crate::stego::pending(&c));
        assert_eq!(crate::stego::backfill(&c, &st.assets, std::time::Duration::from_secs(30)).unwrap(), (0, 0));
        let summary = json(handle(&st, req("GET", "tags://x/api/hidden/summary", vec![])));
        assert_eq!((summary["checked"].as_i64(), summary["flagged"].as_i64(), summary["left"].as_i64()), (Some(1), Some(1), Some(0)));

        // Inspect finds the zip; extract writes it to a chosen folder.
        let body = serde_json::to_vec(&json!({ "hash": h })).unwrap();
        let r = json(handle(&st, req("POST", "tags://x/api/inspect", body)));
        assert_eq!(r["verdict"], "Hidden content found", "{r}");
        let f = &r["findings"][0];
        assert_eq!(f["offset"], zip_at as u64);
        let out = d.path().join("out");
        fs::create_dir_all(&out).unwrap();
        // The extract route also opens Finder, so the test calls the tool it uses directly.
        let p = crate::stego::extract(&path, f, &out).unwrap();
        assert!(fs::read(p).unwrap().starts_with(b"PK\x03\x04"));
        // The result is stored, so `hidden:yes` finds the item.
        let found = db::search(&c, &db::Filter { q: "hidden:yes".into(), limit: 10, ..Default::default() }).unwrap();
        assert_eq!(found.len(), 1);
        assert!(db::search(&c, &db::Filter { q: "hidden:no".into(), limit: 10, ..Default::default() }).unwrap().is_empty());
    }
}

/// The app's pages and API over plain HTTP on 127.0.0.1, for checking the UI in a browser
/// during development (the app itself serves them only inside its window). Runs the worker
/// too. `TAGS_PROBE_DATA=<library copy> TAGS_PROBE_PORT=8768 cargo test --release
/// serve_over_http -- --ignored --nocapture`.
#[cfg(test)]
mod http_probe {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    #[test]
    #[ignore]
    fn serve_over_http() {
        let data = PathBuf::from(std::env::var("TAGS_PROBE_DATA").unwrap());
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let cfg = crate::config::Config::load(&data).unwrap();
        crate::db::init(&crate::db::open(&data).unwrap()).unwrap();
        let st = std::sync::Arc::new(State::new(data, assets, cfg));
        let w = st.clone();
        std::thread::spawn(move || crate::worker::run(w));
        let port = std::env::var("TAGS_PROBE_PORT").unwrap_or_else(|_| "8768".into());
        let l = std::net::TcpListener::bind(format!("127.0.0.1:{port}")).unwrap();
        println!("serving on http://127.0.0.1:{port}/");
        for s in l.incoming().flatten() {
            let st = st.clone();
            std::thread::spawn(move || {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut line = String::new();
                if r.read_line(&mut line).is_err() {
                    return;
                }
                let mut parts = line.split_whitespace();
                let (method, target) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("/").to_string());
                let (mut len, mut range) = (0usize, None);
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() {
                        break;
                    }
                    let (k, v) = h.split_once(':').unwrap_or(("", ""));
                    match k.to_ascii_lowercase().as_str() {
                        "content-length" => len = v.trim().parse().unwrap_or(0),
                        "range" => range = Some(v.trim().to_string()),
                        _ => {}
                    }
                }
                let mut body = vec![0; len];
                let _ = r.read_exact(&mut body);
                let url = url::Url::parse(&format!("tags://localhost{target}")).unwrap();
                let resp = handle(&st, Req { method, url, range, body });
                let mut out = s;
                let mut head = format!("HTTP/1.1 {} X\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n", resp.status, resp.kind, resp.body.len());
                for (k, v) in &resp.headers {
                    head += &format!("{k}: {v}\r\n");
                }
                let _ = out.write_all(head.as_bytes());
                let _ = out.write_all(b"\r\n");
                let _ = out.write_all(&resp.body);
            });
        }
    }
}
