//! Search by meaning: "dog on a beach at sunset" finds the photos that show it, whatever their
//! tags say. The words go through SigLIP 2's text model (downloaded on request, `models.rs`),
//! which puts them in the same space as the image vector every analysed photo already has; the
//! closest photos are the answer (`vindex.rs`).
//!
//! Measured on the 1,000 Flickr30k test photos and their 5,000 captions: the right photo is the
//! first result for 78.6% of captions and in the top 5 for 94.1%. A cosine of 0.10 keeps 95.5%
//! of the right matches, so results start there.
//!
//! The text model takes about 1.6 GB of memory while loaded, so it's loaded on the first search
//! and dropped after 90 seconds without one.
use crate::{models, vindex, worker::State};
use anyhow::{anyhow, Result};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::path::Path;

/// Results start at this cosine; below it are photos that merely share a style.
pub const MIN_COS: f32 = 0.10;
/// With nothing above MIN_COS, the closest photos down to this are offered as near matches.
pub const NEAR_COS: f32 = 0.07;

/// SigLIP 2's own calibration (logit scale and bias of google/siglip2-base-patch16-224): the
/// chance that the words describe the picture.
pub fn probability(cos: f32) -> f32 {
    1. / (1. + (-(112.668_9 * cos - 16.771_725)).exp())
}

/// The phrase the model sees. Short queries read like the labels it was trained with best
/// ("a photo of dog"); longer ones are already descriptions.
pub fn phrase(q: &str) -> String {
    let q = q.trim().to_lowercase();
    if q.split_whitespace().count() <= 2 {
        format!("a photo of {q}")
    } else {
        q
    }
}

pub fn available(assets: &Path) -> bool {
    cfg!(feature = "ai") && crate::ai::runtime_present(assets) && models::installed(assets, &models::MEANING)
}

#[cfg(feature = "ai")]
mod encoder {
    use super::*;
    use ort::{session::Session, value::Tensor};
    use std::{
        collections::VecDeque,
        sync::Mutex,
        time::{Duration, Instant},
    };
    use tokenizers::Tokenizer;

    struct Encoder {
        tok: Tokenizer,
        s: Session,
        used: Instant,
    }
    static ENC: Mutex<Option<Encoder>> = Mutex::new(None);
    /// The last queries and their vectors: typing asks for the same words again and again.
    static RECENT: Mutex<VecDeque<(String, Vec<f32>)>> = Mutex::new(VecDeque::new());

    pub fn encode(assets: &Path, text: &str) -> Result<Vec<f32>> {
        if let Some((_, v)) = RECENT.lock().unwrap().iter().find(|(t, _)| t == text) {
            return Ok(v.clone());
        }
        let mut g = ENC.lock().unwrap();
        if g.is_none() {
            crate::ai::init_runtime(&crate::ai::runtime_lib(assets))?;
            let tok = Tokenizer::from_file(models::path(assets, "siglip_tokenizer.json")).map_err(|e| anyhow!("Tokenizer: {e}"))?;
            let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 4);
            let s = Session::builder()?
                .with_intra_threads(threads)?
                .with_inter_threads(1)?
                .commit_from_file(models::path(assets, "siglip_text_fp16.onnx"))?;
            *g = Some(Encoder { tok, s, used: Instant::now() });
            std::thread::spawn(|| loop {
                std::thread::sleep(Duration::from_secs(15));
                let mut g = ENC.lock().unwrap();
                if g.as_ref().is_none_or(|e| e.used.elapsed() > Duration::from_secs(90)) {
                    *g = None;
                    return;
                }
            });
        }
        let e = g.as_mut().unwrap();
        e.used = Instant::now();
        // The tokenizer pads to 64; the end marker goes last, as for the tag labels (placing it
        // right after the words instead scored the same on Flickr30k: 78.5% vs 78.6%).
        let enc = e.tok.encode(text, false).map_err(|e| anyhow!("Tokenize: {e}"))?;
        let mut ids: Vec<i64> = enc.get_ids().iter().take(63).map(|&x| x as i64).collect();
        ids.push(e.tok.token_to_id("<eos>").unwrap_or(1) as i64);
        ids.resize(64, e.tok.token_to_id("<pad>").unwrap_or(0) as i64);
        let out = e.s.run(ort::inputs!["input_ids" => Tensor::from_array(([1usize, 64], ids))?])?;
        let (_, v) = out["pooler_output"].try_extract_tensor::<f32>()?;
        let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
        let v: Vec<f32> = v.iter().map(|x| x / n).collect();
        drop(out);
        drop(g);
        let mut r = RECENT.lock().unwrap();
        r.push_front((text.to_string(), v.clone()));
        r.truncate(64);
        Ok(v)
    }
}
#[cfg(feature = "ai")]
pub use encoder::encode;
#[cfg(not(feature = "ai"))]
pub fn encode(_: &Path, _: &str) -> Result<Vec<f32>> {
    Err(anyhow!("Built without AI"))
}

/// Items ranked by how well they match the words: `[{hash, score, moment}]`, best first, and
/// whether these are only near matches (nothing reached MIN_COS).
pub fn rank(st: &State, c: &Connection, q: &str, kind: &str) -> Result<(Vec<Value>, bool)> {
    let v = encode(&st.assets, &phrase(q))?;
    let ix = vindex::get(st, c)?;
    let (scores, best) = ix.scores(&v);
    let mut order: Vec<usize> = (0..ix.len())
        .filter(|&i| match kind {
            "image" => !ix.video[i],
            "video" => ix.video[i],
            _ => true,
        })
        .filter(|&i| scores[i] >= NEAR_COS)
        .collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
    let near = order.first().is_none_or(|&i| scores[i] < MIN_COS);
    if near {
        order.truncate(24);
    } else {
        order.retain(|&i| scores[i] >= MIN_COS);
        order.truncate(2000);
    }
    Ok((
        order
            .into_iter()
            .map(|i| {
                json!({"hash": ix.hashes[i], "score": scores[i], "p": probability(scores[i]),
                    "moment": best[i].filter(|(s, _)| *s >= scores[i] - 1e-6).map(|(_, t)| t)})
            })
            .collect(),
        near,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Searches a library by meaning: TAGS_PROBE_DATA is its data folder, TAGS_PROBE the
    /// queries (one per line). `cargo test --release probe_meaning -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn probe_meaning() {
        let data = std::path::PathBuf::from(std::env::var("TAGS_PROBE_DATA").unwrap());
        std::env::set_var("TAGS_DATA", &data);
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let st = State::new(data.clone(), assets, crate::config::Config::default());
        let c = crate::db::open(&data).unwrap();
        crate::db::init(&c).unwrap();
        for q in std::env::var("TAGS_PROBE").unwrap().lines().filter(|l| !l.is_empty()) {
            let t = std::time::Instant::now();
            let (r, near) = rank(&st, &c, q, "").unwrap();
            let ms = t.elapsed().as_millis();
            let top: Vec<String> = r.iter().take(5).map(|x| {
                let p = crate::db::best_path(&c, x["hash"].as_str().unwrap()).unwrap_or_default();
                format!("{} {:.3}", Path::new(&p).file_name().unwrap().to_string_lossy(), x["score"].as_f64().unwrap())
            }).collect();
            println!("{q:30} {ms:>4} ms {:>4} results{} | {}", r.len(), if near { " (near)" } else { "" }, top.join(", "));
        }
    }
    #[test]
    fn calibration_and_phrasing() {
        assert!((probability(0.148_86) - 0.5).abs() < 0.01);
        assert!(probability(0.05) < 0.001 && probability(0.2) > 0.99);
        assert_eq!(phrase(" Dog "), "a photo of dog");
        assert_eq!(phrase("dog on a beach"), "dog on a beach");
    }
}
