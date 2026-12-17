//! Hidden-content check: the desktop's side of `tags-stego`. It decodes what the detector
//! asks for (pixels of lossless pictures with the `image` crate; keyframes of lossless video
//! and lossless audio tracks with the bundled ffmpeg), saves what it finds, and scans many
//! items in the background, storing results so a search can list the flagged ones.
use crate::{config, db, media};
use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tags_stego::{audio::Pcm, Extra, FileSource, Pixels};

/// Bumped when the detector changes enough that stored results should be redone.
pub const VERSION: i64 = tags_stego::VERSION;

struct Decoded {
    px: Option<(Vec<u8>, usize, usize, usize)>,
    frames: Vec<(Vec<u8>, usize, usize)>,
    pcm: Option<(Vec<i32>, usize, u32)>,
    codec: Option<String>,
    note: Option<String>,
}

/// 8-bit pixels exactly as stored (no orientation turn: embedders write in stored order).
fn pixels(p: &Path) -> Result<(Vec<u8>, usize, usize, usize)> {
    let mut r = image::ImageReader::open(p)?.with_guessed_format()?;
    let mut l = image::Limits::default();
    l.max_alloc = Some(1 << 30);
    r.limits(l);
    let im = r.decode()?;
    if im.color().bytes_per_pixel() / im.color().channel_count() > 1 {
        return Err(anyhow!("16-bit picture"));
    }
    let (w, h) = (im.width() as usize, im.height() as usize);
    Ok(match im.color().channel_count() {
        1 => (im.to_luma8().into_raw(), w, h, 1),
        2 => (im.to_luma_alpha8().into_raw(), w, h, 2),
        4 => (im.to_rgba8().into_raw(), w, h, 4),
        _ => (im.to_rgb8().into_raw(), w, h, 3),
    })
}

/// Video and audio codecs that keep every bit, so LSB tests mean something.
const LOSSLESS_VIDEO: &[&str] = &["ffv1", "png", "qtrle", "rawvideo", "utvideo", "huffyuv", "ffvhuff", "magicyuv", "r210", "v210", "zlib", "zmbv", "rpza", "lagarith", "apng", "gif", "bmp", "tiff"];

fn video_parts(p: &Path, assets: &Path) -> Decoded {
    let mut d = Decoded { px: None, frames: vec![], pcm: None, codec: None, note: None };
    let (Some(probe), Some(ff)) = (config::tool(assets, "ffprobe"), config::tool(assets, "ffmpeg")) else {
        d.note = Some("The video tools aren't installed, so the frames and sound weren't decoded.".into());
        return d;
    };
    let mut c = config::command(probe);
    c.args(["-v", "error", "-show_streams", "-show_format", "-of", "json"]).arg(p);
    let Ok(v) = media::command_output(c, 20, 4 << 20).and_then(|b| Ok(serde_json::from_slice::<Value>(&b)?)) else { return d };
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let duration: f64 = v["format"]["duration"].as_str().and_then(|x| x.parse().ok()).unwrap_or(0.);
    if let Some(s) = streams.iter().find(|s| s["codec_type"] == "video") {
        let codec = s["codec_name"].as_str().unwrap_or("").to_string();
        let (w, h) = (s["width"].as_u64().unwrap_or(0) as usize, s["height"].as_u64().unwrap_or(0) as usize);
        if LOSSLESS_VIDEO.contains(&codec.as_str()) && w > 0 && h > 0 && w * h <= 4096 * 2304 {
            for t in media::sample_times(duration, 4) {
                let mut c = config::command(ff.clone());
                c.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-ss", &format!("{t:.3}"), "-i"]).arg(p).args(["-map", "0:v:0", "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]);
                if let Ok(b) = media::command_output(c, 60, w * h * 3 + 16) {
                    if b.len() == w * h * 3 {
                        d.frames.push((b, w, h));
                    }
                }
            }
        }
        d.codec = Some(codec);
    }
    if let Some(s) = streams.iter().find(|s| s["codec_type"] == "audio") {
        let codec = s["codec_name"].as_str().unwrap_or("");
        let lossless = codec.starts_with("pcm_s") || matches!(codec, "flac" | "alac" | "wavpack" | "tta" | "mlp" | "truehd" | "ape");
        if lossless {
            let raw_bits = s["bits_per_raw_sample"].as_str().and_then(|x| x.parse::<u32>().ok()).or_else(|| s["bits_per_sample"].as_u64().map(|x| x as u32)).unwrap_or(16);
            let wide = raw_bits > 16;
            let channels = s["channels"].as_u64().unwrap_or(1).max(1) as usize;
            let mut c = config::command(ff);
            c.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-i"]).arg(p).args(["-map", "0:a:0", "-t", "60", "-f", if wide { "s32le" } else { "s16le" }, "pipe:1"]);
            if let Ok(b) = media::command_output(c, 120, 60 * 192_000 * 8 * channels) {
                let samples: Vec<i32> = if wide {
                    b.chunks_exact(4).map(|x| i32::from_le_bytes(x.try_into().unwrap()) >> (32 - raw_bits.min(32))).collect()
                } else {
                    b.chunks_exact(2).map(|x| i16::from_le_bytes([x[0], x[1]]) as i32).collect()
                };
                d.pcm = Some((samples, channels, raw_bits));
            }
        }
    }
    d
}

fn run(p: &Path, assets: &Path, d: &Decoded) -> Result<tags_stego::Report> {
    let src = FileSource::open(p).with_context(|| format!("Couldn't open {}", p.display()))?;
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let _ = assets;
    let extra = Extra {
        pixels: d.px.as_ref().map(|(b, w, h, c)| Pixels { width: *w, height: *h, channels: *c, data: b }),
        frames: d.frames.iter().map(|(b, w, h)| Pixels { width: *w, height: *h, channels: 3, data: b }).collect(),
        pcm: d.pcm.as_ref().map(|(s, c, bits)| Pcm { samples: s, channels: *c, bits: *bits }),
        codec: d.codec.clone(),
    };
    Ok(tags_stego::inspect(&src, &ext, &extra))
}

/// Checks one file; the report as JSON (see `tags_stego::Report`).
pub fn inspect(p: &Path, assets: &Path) -> Result<Value> {
    let mut d = Decoded { px: None, frames: vec![], pcm: None, codec: None, note: None };
    let mut r = run(p, assets, &d)?;
    if r.wants == Some("pixels") {
        match pixels(p) {
            Ok(px) => {
                d.px = Some(px);
                r = run(p, assets, &d)?;
            }
            Err(e) => r.limits = format!("{} The pixels couldn't be read ({e}).", r.limits),
        }
    } else if r.kind.contains("video") {
        d = video_parts(p, assets);
        if !d.frames.is_empty() || d.pcm.is_some() || d.codec.is_some() {
            r = run(p, assets, &d)?;
        }
        if let Some(n) = &d.note {
            r.limits = format!("{} {n}", r.limits);
        }
    }
    let mut v = serde_json::to_value(&r)?;
    v["version"] = json!(VERSION);
    Ok(v)
}

/// Saves a finding: a span of the file's bytes, or bits read again from its recipe.
pub fn extract(p: &Path, f: &Value, dir: &Path) -> Result<PathBuf> {
    use std::io::Write;
    if !dir.is_dir() {
        return Err(anyhow!("Choose an existing folder"));
    }
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let src = FileSource::open(p)?;
    let px = if f["recipe"].as_str().is_some_and(|r| r.starts_with("px:")) { Some(pixels(p)?) } else { None };
    let pxv = px.as_ref().map(|(b, w, h, c)| Pixels { width: *w, height: *h, channels: *c, data: b });
    let (tag, bytes, ext) = tags_stego::extract(&src, f, pxv.as_ref()).map_err(|e| anyhow!(e))?;
    for n in 1..1000 {
        let name = if n == 1 { format!("{stem} hidden {tag}.{ext}") } else { format!("{stem} hidden {tag} {n}.{ext}") };
        let q = dir.join(name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&q) {
            Ok(mut out) => {
                out.write_all(&bytes)?;
                out.flush()?;
                return Ok(q);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(anyhow!("Couldn't name the extracted file"))
}

/* ---------- background scan of many items ---------- */

#[derive(Default, Clone, serde::Serialize)]
pub struct Scan {
    pub running: bool,
    pub total: usize,
    pub done: usize,
    pub flagged: usize,
    pub current: String,
    pub stopping: bool,
}
static SCAN: std::sync::Mutex<Option<Scan>> = std::sync::Mutex::new(None);

pub fn progress() -> Value {
    json!(SCAN.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default())
}
pub fn stop() -> bool {
    let mut g = SCAN.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_mut() {
        Some(s) if s.running => {
            s.stopping = true;
            true
        }
        _ => false,
    }
}
fn stopping() -> bool {
    SCAN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.stopping)
}

/// Stores one result; `hidden:yes` searches read it.
pub fn store(c: &rusqlite::Connection, hash: &str, r: &Value) -> Result<()> {
    let methods: Vec<&str> = r["findings"].as_array().map(|a| a.iter().filter(|f| f["level"] != "info").filter_map(|f| f["method"].as_str()).collect()).unwrap_or_default();
    c.execute(
        "INSERT OR REPLACE INTO hidden(hash, likelihood, verdict, methods, v, checked) VALUES(?1, ?2, ?3, ?4, ?5, unixepoch())",
        rusqlite::params![hash, r["likelihood"].as_f64().unwrap_or(0.), r["verdict"].as_str().unwrap_or(""), methods.join(","), VERSION],
    )?;
    Ok(())
}

const UNCHECKED: &str = "FROM assets WHERE copies>0 AND kind IN ('image','video') AND hash NOT IN (SELECT hash FROM hidden WHERE v=?1)";

/// Items the automatic check hasn't reached yet.
pub fn pending(c: &rusqlite::Connection) -> bool {
    c.query_row(&format!("SELECT EXISTS(SELECT 1 {UNCHECKED})"), [VERSION], |r| r.get(0)).unwrap_or(false)
}

/// How many items are left for the automatic check.
pub fn unchecked(c: &rusqlite::Connection) -> i64 {
    c.query_row(&format!("SELECT count(*) {UNCHECKED}"), [VERSION], |r| r.get(0)).unwrap_or(0)
}

/// The automatic check, while the indexer is idle: items never checked by this version of the
/// detector, newest first, for up to `budget`. Returns how many were checked and how many of
/// those were flagged. Skipped while a check the user started is running.
pub fn backfill(c: &rusqlite::Connection, assets: &Path, budget: std::time::Duration) -> Result<(usize, usize)> {
    if SCAN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|s| s.running) {
        return Ok((0, 0));
    }
    let t = std::time::Instant::now();
    let (mut n, mut flagged) = (0, 0);
    let mut st = c.prepare(&format!("SELECT hash {UNCHECKED} ORDER BY COALESCE(capture_ts, 0) DESC LIMIT 16"))?;
    let hashes: Vec<String> = st.query_map([VERSION], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    for h in hashes {
        if t.elapsed() > budget {
            break;
        }
        let r = db::best_path(c, &h).map_err(|e| anyhow!(e)).and_then(|p| inspect(Path::new(&p), assets));
        let r = match r {
            Ok(r) => r,
            // Unreadable now (a drive unplugged, a file gone): noted as checked with nothing
            // found, so the pass doesn't stall on it; checking it by hand reads it again.
            Err(e) => json!({"likelihood": 0.0, "verdict": format!("Couldn't be read: {e}"), "findings": []}),
        };
        flagged += (r["likelihood"].as_f64().unwrap_or(0.) >= 0.5) as usize;
        store(c, &h, &r)?;
        n += 1;
    }
    Ok((n, flagged))
}

/// Starts checking `hashes` in the background at low priority. Items already checked with
/// this version of the detector are skipped unless `again`.
pub fn start(data: PathBuf, assets: PathBuf, hashes: Vec<String>, again: bool) -> Result<usize> {
    {
        let mut g = SCAN.lock().unwrap_or_else(|e| e.into_inner());
        if g.as_ref().is_some_and(|s| s.running) {
            return Err(anyhow!("A check is already running"));
        }
        *g = Some(Scan { running: true, total: hashes.len(), ..Default::default() });
    }
    let n = hashes.len();
    std::thread::Builder::new().name("hidden-scan".into()).spawn(move || {
        config::background_priority();
        let res = (|| -> Result<()> {
            let c = db::open(&data)?;
            for h in hashes {
                if stopping() {
                    break;
                }
                let done_before: bool = !again && c.query_row("SELECT EXISTS(SELECT 1 FROM hidden WHERE hash=?1 AND v=?2)", rusqlite::params![h, VERSION], |r| r.get(0))?;
                let mut flagged = false;
                if !done_before {
                    if let Ok(p) = db::best_path(&c, &h) {
                        if let Some(s) = SCAN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                            s.current = Path::new(&p).file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
                        }
                        if let Ok(r) = inspect(Path::new(&p), &assets) {
                            flagged = r["likelihood"].as_f64().unwrap_or(0.) >= 0.5;
                            store(&c, &h, &r)?;
                        }
                    }
                } else {
                    flagged = c.query_row("SELECT likelihood >= 0.5 FROM hidden WHERE hash=?1", [&h], |r| r.get(0)).unwrap_or(false);
                }
                if let Some(s) = SCAN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
                    s.done += 1;
                    s.flagged += flagged as usize;
                }
            }
            Ok(())
        })();
        if let Some(s) = SCAN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            s.running = false;
            s.current = res.err().map(|e| e.to_string()).unwrap_or_default();
        }
    })?;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lossless_picture_with_lsb_message_is_found_and_saved() {
        let d = tempfile::tempdir().unwrap();
        let (w, h) = (200u32, 150u32);
        let mut seed = 11u32;
        let mut im = image::RgbImage::from_fn(w, h, |x, y| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = (seed >> 29) as i32 - 4;
            image::Rgb([((x * 255 / w) as i32 + n).clamp(0, 255) as u8, ((y * 255 / h) as i32 + n).clamp(0, 255) as u8, (((x + y) * 128 / (w + h)) as i32 + 60 + n).clamp(0, 255) as u8])
        });
        let msg = b"\x00\x00\x00\x40Coordinates for the drop: forty-two north, by the old lighthouse gate";
        let bits: Vec<u8> = msg.iter().flat_map(|b| (0..8).rev().map(move |k| (b >> k) & 1)).collect();
        for (i, b) in bits.iter().enumerate() {
            let (x, y, c) = ((i / 3) as u32 % w, (i / 3) as u32 / w, i % 3);
            let p = im.get_pixel_mut(x, y);
            p[c] = (p[c] & !1) | b;
        }
        let path = d.path().join("cat.png");
        im.save(&path).unwrap();
        let r = inspect(&path, Path::new("assets")).unwrap();
        let f = r["findings"].as_array().unwrap().iter().find(|f| f["method"] == "message").expect("found");
        let out = extract(&path, f, d.path()).unwrap();
        let saved = std::fs::read(out).unwrap();
        assert!(saved.windows(12).any(|w| w == b"Coordinates "), "{}", String::from_utf8_lossy(&saved));
    }
}
