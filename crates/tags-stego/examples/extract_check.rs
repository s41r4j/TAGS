//! Extracts everything the detector can get out of the test set's files with hidden data, so
//! scripts/stego_extract_check.py can compare it with what scripts/stego_test_set.py hid:
//!   cargo run -p tags-stego --release --example extract_check -- photos/test-set/stego OUT_DIR
//! One JSON line per file: the findings that have a way out, and the files written.
use std::path::Path;
use tags_stego::{extract, inspect, Bytes, Extra, Pixels};

fn main() {
    let dir = std::env::args().nth(1).expect("test-set folder");
    let out = std::env::args().nth(2).expect("output folder");
    let (dir, out) = (Path::new(&dir), Path::new(&out));
    std::fs::create_dir_all(out).unwrap();
    let exp: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("expected.json")).unwrap()).unwrap();
    for e in exp["files"].as_array().unwrap() {
        let rel = e["file"].as_str().unwrap();
        let method = e["method"].as_str().unwrap_or("");
        // Hidden on purpose, by a method that leaves something to read out (not the statistical
        // LSB and JPEG sets, whose payloads are random bits).
        let statistical = ["lsb_seq", "lsb_rand", "lsbm", "jsteg", "f5", "nsf5", "uerd", "juniward", "audio_lsb"];
        if e["hidden"] != true || statistical.contains(&method) {
            continue;
        }
        let p = dir.join(rel);
        let b = std::fs::read(&p).unwrap();
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
        let mut r = inspect(&Bytes(&b), &ext, &Extra::default());
        let mut buf = vec![];
        let mut dims = (0, 0, 0);
        if r.wants == Some("pixels") {
            if let Ok(im) = image::load_from_memory(&b) {
                let ch = if im.color().has_alpha() { 4 } else { 3 };
                buf = if ch == 4 { im.to_rgba8().into_raw() } else { im.to_rgb8().into_raw() };
                dims = (im.width() as usize, im.height() as usize, ch);
            }
            let px = Pixels { width: dims.0, height: dims.1, channels: dims.2, data: &buf };
            r = inspect(&Bytes(&b), &ext, &Extra { pixels: Some(px), ..Default::default() });
        }
        let px = (dims.0 > 0).then_some(Pixels { width: dims.0, height: dims.1, channels: dims.2, data: &buf });
        let stem = rel.replace('/', "_");
        let mut got = vec![];
        for (i, f) in r.findings.iter().enumerate() {
            if f.recipe.is_none() && f.offset.is_none() {
                continue;
            }
            let v = serde_json::to_value(f).unwrap();
            match extract(&Bytes(&b), &v, px.as_ref()) {
                Ok((tag, bytes, x)) => {
                    let name = format!("{stem}.{i}.{x}");
                    std::fs::write(out.join(&name), &bytes).unwrap();
                    got.push(serde_json::json!({"title": f.title, "tag": tag, "ext": x, "bytes": bytes.len(), "file": name}));
                }
                Err(err) => got.push(serde_json::json!({"title": f.title, "error": err})),
            }
        }
        println!("{}", serde_json::json!({"file": rel, "method": method, "verdict": r.verdict, "extracted": got}));
    }
}
