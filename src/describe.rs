//! Photo descriptions, written on this computer: "a woman sitting on a boat and holding a
//! paddle, with trees and sky behind". Florence-2 base (Microsoft, MIT licence), downloaded
//! once as the "Describe photos" pack (models.rs). Descriptions are searched like tags and
//! shown in the viewer, and serve as the picture's alternative text.
//!
//! Runs as its own background stage after tagging and text reading, newest photos first:
//! about 2.5 s a photo on 4 cores, so it never holds up the tags.
//!
//! Precision: the 16-bit vision encoder (ONNX Runtime has no 8-bit convolution on the CPU)
//! with the 8-bit text parts, 367 MB in all. On 12 test photos its descriptions matched the
//! full-precision model's in substance (1.08 GB).
#![cfg_attr(not(feature = "ai"), allow(dead_code))]
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

/// Stored with each description, to describe again when this changes.
pub const VERSION: i64 = 1;
const PROMPT: &str = "Describe in detail what is shown in the image.";

pub fn available(assets: &Path) -> bool {
    crate::models::installed(assets, &crate::models::DESCRIBE)
}

/// The model's habitual openers ("In this image we can see …") add nothing: drop them and
/// start with what is in the picture.
pub fn tidy(s: &str) -> String {
    let mut t = s.trim().to_string();
    let lower = t.to_lowercase();
    for p in [
        "in this image we can see ",
        "in this image i can see ",
        "in this picture we can see ",
        "in this picture i can see ",
        "in this image, we can see ",
        "in this image ",
        "in this picture ",
    ] {
        if lower.starts_with(p) {
            t = t[p.len()..].to_string();
            break;
        }
    }
    t = t
        .replace(". In the background, we can also see ", ". Behind: ")
        .replace(". In the background we can also see ", ". Behind: ")
        .replace(". In the background of the image there are ", ". Behind: ")
        .replace(". In the background of the image there is ", ". Behind: ")
        .replace(". In the background there are ", ". Behind: ")
        .replace(". In the background there is ", ". Behind: ")
        .replace(". At the bottom of the picture there are ", ". Below: ")
        .replace(". At the bottom of the image there are ", ". Below: ")
        .replace(". We can also see ", ". Also ")
        .replace(". I can also see ", ". Also ")
        .replace(". And we can also see ", ". Also ")
        .replace(". In the background of the images there is ", ". Behind: ")
        .replace(" we can see ", " ");
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => t,
    }
}

#[cfg(feature = "ai")]
mod native {
    use super::*;
    use crate::seq2seq::{argmax, no_repeat_3, Cache};
    use image::{imageops::FilterType, DynamicImage};
    use ort::{session::Session, value::Tensor};
    use tokenizers::Tokenizer;

    pub struct Describer {
        vision: Session,
        embed: Session,
        encoder: Session,
        decoder: Session,
        tok: Tokenizer,
    }
    impl Describer {
        pub fn new(assets: &Path) -> Result<Self> {
            crate::ai::init_runtime(&crate::ai::runtime_lib(assets))?;
            let f = crate::models::DESCRIBE.files;
            let p = |i: usize| crate::models::path(assets, f[i].name);
            Ok(Self {
                vision: crate::ai::session(&p(0))?,
                embed: crate::ai::session(&p(1))?,
                encoder: crate::ai::session(&p(2))?,
                decoder: crate::ai::session(&p(3))?,
                tok: Tokenizer::from_file(p(4)).map_err(|e| anyhow::anyhow!("{e}"))?,
            })
        }
        fn embed(&mut self, ids: &[i64]) -> Result<Vec<f32>> {
            let out = self.embed.run(ort::inputs!["input_ids" => Tensor::from_array(([1usize, ids.len()], ids.to_vec()))?])?;
            Ok(out[0].try_extract_tensor::<f32>()?.1.to_vec())
        }
        pub fn describe(&mut self, im: &DynamicImage) -> Result<String> {
            // 768 × 768, bicubic, ImageNet mean and deviation (the model's preprocessor).
            let rgb = im.resize_exact(768, 768, FilterType::CatmullRom).to_rgb8();
            let n = 768 * 768;
            let mut x = vec![0f32; 3 * n];
            let (mean, std) = ([0.485, 0.456, 0.406], [0.229, 0.224, 0.225]);
            for (i, p) in rgb.pixels().enumerate() {
                for c in 0..3 {
                    x[c * n + i] = (p[c] as f32 / 255. - mean[c]) / std[c];
                }
            }
            let img = {
                let o = self.vision.run(ort::inputs!["pixel_values" => Tensor::from_array(([1usize, 3, 768, 768], x))?])?;
                o[0].try_extract_tensor::<f32>()?.1.to_vec()
            };
            let ids: Vec<i64> = self.tok.encode(PROMPT, true).map_err(|e| anyhow::anyhow!("{e}"))?.get_ids().iter().map(|&i| i as i64).collect();
            let mut seq = img;
            seq.extend(self.embed(&ids)?);
            let len = seq.len() / 768;
            let mask = vec![1i64; len];
            let enc = {
                let o = self.encoder.run(ort::inputs![
                    "inputs_embeds" => Tensor::from_array(([1usize, len, 768], seq))?,
                    "attention_mask" => Tensor::from_array(([1usize, len], mask.clone()))?,
                ])?;
                o[0].try_extract_tensor::<f32>()?.1.to_vec()
            };
            let enc = Tensor::from_array(([1usize, len, 768], enc))?;
            let mask = Tensor::from_array(([1usize, len], mask))?;
            let mut cache = Cache::new(&self.decoder, 12);
            // Decoding starts with </s>; the first word is forced to <s>; </s> ends it.
            let mut out: Vec<u32> = vec![2];
            for step in 0..96 {
                let e = self.embed(&[*out.last().unwrap() as i64])?;
                let mut logits = cache.step(
                    &mut self.decoder,
                    vec![
                        ("inputs_embeds".into(), Tensor::from_array(([1usize, 1, 768], e))?.into()),
                        ("encoder_hidden_states".into(), (&enc).into()),
                        ("encoder_attention_mask".into(), (&mask).into()),
                    ],
                    step == 0,
                )?;
                let next = if step == 0 {
                    0
                } else {
                    no_repeat_3(&out, &mut logits);
                    argmax(&logits)
                };
                out.push(next);
                if next == 2 {
                    break;
                }
            }
            let text = self.tok.decode(&out, true).map_err(|e| anyhow::anyhow!("{e}"))?;
            Ok(tidy(&text))
        }
    }
}
#[cfg(feature = "ai")]
pub use native::Describer;
#[cfg(not(feature = "ai"))]
pub struct Describer;
#[cfg(not(feature = "ai"))]
impl Describer {
    pub fn new(_: &Path) -> Result<Self> {
        Err(anyhow::anyhow!("Built without AI feature"))
    }
    pub fn describe(&mut self, _: &image::DynamicImage) -> Result<String> {
        Ok(String::new())
    }
}

/// Describe the next photo that has no description, newest first. Returns its hash, or None
/// when every photo is described.
pub fn next(c: &Connection, d: &mut Describer, assets: &Path) -> Result<Option<String>> {
    let h: Option<String> = c
        .query_row(
            "SELECT hash FROM assets WHERE kind='image' AND copies>0 AND ai_state='done' AND described<?1 AND NOT EXISTS(SELECT 1 FROM stage_retry r WHERE r.hash=assets.hash AND r.stage='describe' AND r.due>unixepoch())
             ORDER BY capture_ts DESC LIMIT 1",
            [VERSION],
            |r| r.get(0),
        )
        .optional()?;
    let Some(h) = h else { return Ok(None) };
    let text = match crate::db::best_path(c, &h)
        .and_then(|p| crate::media::read_image(Path::new(&p), assets))
        .and_then(|im| d.describe(&crate::ai::working_copy(&im)))
    {
        Ok(value) => value,
        Err(e) => {
            crate::db::defer(c, &h, "describe", &e)?;
            return Ok(Some(h));
        }
    };
    let tx = c.unchecked_transaction()?;
    tx.execute("DELETE FROM stage_retry WHERE hash=?1 AND stage='describe'", [&h])?;
    if !text.is_empty() {
        tx.execute("UPDATE assets SET caption=?1 WHERE hash=?2", params![text, h])?;
    }
    tx.execute("UPDATE assets SET described=?1 WHERE hash=?2", params![VERSION, h])?;
    crate::db::refresh(&tx, &h)?;
    tx.commit()?;
    Ok(Some(h))
}

/// Whether any photo is waiting for a description.
/// Photos still to describe.
pub fn left(c: &Connection) -> Result<i64> {
    Ok(c.query_row(
        "SELECT count(*) FROM assets WHERE kind='image' AND copies>0 AND ai_state='done' AND described<?1 AND NOT EXISTS(SELECT 1 FROM stage_retry r WHERE r.hash=assets.hash AND r.stage='describe' AND r.due>unixepoch())",
        [VERSION],
        |r| r.get(0),
    )?)
}
pub fn pending(c: &Connection) -> Result<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM assets WHERE kind='image' AND copies>0 AND ai_state='done' AND described<?1 AND NOT EXISTS(SELECT 1 FROM stage_retry r WHERE r.hash=assets.hash AND r.stage='describe' AND r.due>unixepoch()))",
        [VERSION],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn openers_are_dropped() {
        assert_eq!(tidy("In this image we can see a deer on the ground. In the background, we can also see the trees."), "A deer on the ground. Behind: the trees.");
        assert_eq!(tidy("In this image there is a woman standing on the grass."), "There is a woman standing on the grass.");
        assert_eq!(tidy("A dog."), "A dog.");
        assert_eq!(tidy("In this image we can see a boy. In the background there is grass."), "A boy. Behind: grass.");
    }

    /// Describe TAGS_PROBE's files with the pack in TAGS_DATA/models.
    #[cfg(feature = "ai")]
    #[test]
    #[ignore]
    fn probe_describe() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        crate::ai::THREADS.store(4, std::sync::atomic::Ordering::Relaxed);
        let mut d = Describer::new(&assets).unwrap();
        for p in std::env::var("TAGS_PROBE").unwrap().lines() {
            let t = std::time::Instant::now();
            let im = crate::media::read_image(Path::new(p), &assets).unwrap();
            let s = d.describe(&crate::ai::working_copy(&im)).unwrap();
            println!("{:.2}s {}: {s}", t.elapsed().as_secs_f64(), p.rsplit('/').next().unwrap());
        }
    }
}
