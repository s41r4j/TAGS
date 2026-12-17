//! Runs the detector over the test set made by scripts/stego_test_set.py and writes one JSON
//! line per file (what it holds, what was found, the raw measures) for the evaluation:
//!   cargo run -p tags-stego --release --example eval -- photos/test-set/stego > results.jsonl
use std::path::Path;
use tags_stego::{inspect, Bytes, Extra, Pixels};

fn main() {
    let dir = std::env::args().nth(1).expect("test-set folder");
    let dir = Path::new(&dir);
    let listed = std::fs::read(dir.join("expected.json")).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).is_some_and(|v| v["files"].is_array());
    if !listed {
        // A plain folder: one line per file with its verdict.
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let b = std::fs::read(&p).unwrap();
            let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
            let mut r = inspect(&Bytes(&b), &ext, &Extra::default());
            if r.wants == Some("pixels") {
                if let Ok(im) = image::load_from_memory(&b) {
                    let ch = if im.color().has_alpha() { 4 } else { 3 };
                    let buf = if ch == 4 { im.to_rgba8().into_raw() } else { im.to_rgb8().into_raw() };
                    let px = Pixels { width: im.width() as usize, height: im.height() as usize, channels: ch, data: &buf };
                    r = inspect(&Bytes(&b), &ext, &Extra { pixels: Some(px), ..Default::default() });
                }
            }
            let odd: Vec<String> = r.findings.iter().filter(|f| f.level != "info").map(|f| f.title.clone()).collect();
            println!("{:.2} {:<34} {} | {}", r.likelihood, r.verdict, p.file_name().unwrap().to_string_lossy(), odd.join("; "));
        }
        return;
    }
    let exp: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("expected.json")).unwrap()).unwrap();
    let files = exp["files"].as_array().unwrap();
    let only = std::env::args().nth(2);
    for e in files {
        let rel = e["file"].as_str().unwrap();
        if only.as_deref().is_some_and(|o| !rel.contains(o)) {
            continue;
        }
        let p = dir.join(rel);
        let Ok(b) = std::fs::read(&p) else {
            eprintln!("unreadable: {rel}");
            continue;
        };
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
        let t = std::time::Instant::now();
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
        let top: Vec<_> = r.findings.iter().filter(|f| f.level != "info").map(|f| serde_json::json!({"method": f.method, "level": f.level, "title": f.title, "w": f.weight, "payload": f.payload})).collect();
        println!(
            "{}",
            serde_json::json!({"file": rel, "hidden": e["hidden"], "method": e["method"], "payload": e["payload"], "group": e["group"],
                "likelihood": r.likelihood, "verdict": r.verdict, "found": top, "measures": r.measures, "ms": t.elapsed().as_millis()})
        );
    }
}
