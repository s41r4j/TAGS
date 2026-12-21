use crate::{config, fingerprint};
use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, NaiveDateTime, Utc};
use image::{DynamicImage, GenericImageView, ImageReader};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};
use wait_timeout::ChildExt;
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Meta {
    pub kind: String,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub duration: f64,
    pub codec: String,
    pub capture_ts: i64,
    pub date_source: String,
    pub device: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub colors: String,
    /// Named colours covering a noticeable share of the picture, largest first, comma-separated.
    pub color: String,
    /// The same colours with the share of the frame each covers (0–1).
    #[serde(default)]
    pub color_cover: Vec<(String, f32)>,
    pub phash: String,
    pub frame_hashes: Vec<String>,
    pub frame_times: Vec<f64>,
    pub fingerprint: String,
    pub warning: String,
    /// Grid thumbnail produced while the picture is decoded anyway; saved to disk by the worker.
    #[serde(skip)]
    pub thumb: Option<Vec<u8>>,
}
impl Meta {
    pub fn set_colors(&mut self, im: &DynamicImage) {
        let named = fingerprint::color_names(im);
        self.color = named.iter().map(|x| x.0).collect::<Vec<_>>().join(",");
        self.color_cover = named.into_iter().map(|(n, s)| (n.to_string(), s)).collect();
    }
}
/// Short quality label from pixel size, by the longer side: 8K, 4K, Full HD, HD or SD.
pub fn quality(width: u32, height: u32) -> &'static str {
    match width.max(height) {
        0 => "",
        7680.. => "8K",
        3840.. => "4K",
        1920.. => "Full HD",
        1280.. => "HD",
        _ => "SD",
    }
}
/// Longest side of stored grid thumbnails: sharp on Retina tiles up to ~256 px tall.
/// Longest side of grid thumbnails: sharp on Retina screens for tiles up to about 380 points.
pub const THUMB_MAX: u32 = 768;
pub fn thumb_path(data: &Path, hash: &str) -> Option<std::path::PathBuf> {
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(
        data.join("thumbs")
            .join(&hash[..2])
            .join(format!("{hash}.jpg")),
    )
}
pub fn save_thumb(data: &Path, hash: &str, bytes: &[u8]) -> Result<()> {
    let p = thumb_path(data, hash).context("Invalid hash")?;
    let dir = p.parent().unwrap();
    std::fs::create_dir_all(dir)?;
    let mut t = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut t, bytes)?;
    t.persist(&p).map_err(|e| e.error)?;
    Ok(())
}
pub fn small(im: &DynamicImage) -> Option<Vec<u8>> {
    let im = if im.width().max(im.height()) > THUMB_MAX {
        // Catmull-Rom keeps edges crisp where the old triangle filter blurred them.
        im.resize(THUMB_MAX, THUMB_MAX, image::imageops::FilterType::CatmullRom)
    } else {
        im.clone()
    };
    encode_jpeg(&im, 86).ok()
}
pub fn kind(p: &Path) -> Option<&'static str> {
    match p.extension()?.to_str()?.to_lowercase().as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "tiff" | "tif" | "ico" | "heic"
        | "heif" | "hif" | "avif" | "dng" | "cr2" | "cr3" | "nef" | "nrw" | "arw" | "orf"
        | "rw2" | "raf" | "srw" | "pef" => Some("image"),
        "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "mts" | "m2ts" | "mpg" | "mpeg"
        | "3gp" | "wmv" | "flv" => Some("video"),
        _ => None,
    }
}
pub fn mtime(p: &Path) -> Result<(u64, i64)> {
    let m = std::fs::metadata(p)?;
    let t = m
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    Ok((m.len(), t.as_nanos().min(i64::MAX as u128) as i64))
}
pub fn command_output(mut cmd: Command, timeout: u64, max: usize) -> Result<Vec<u8>> {
    let tmp = tempfile::tempfile()?;
    let mut rd = tmp.try_clone()?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::from(tmp))
        .stderr(Stdio::null())
        .spawn()?;
    let status = match child.wait_timeout(Duration::from_secs(timeout))? {
        Some(s) => s,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(anyhow!("Media tool timeout"));
        }
    };
    if !status.success() {
        return Err(anyhow!("Media tool failed: {status}"));
    }
    use std::io::{Seek, SeekFrom};
    rd.seek(SeekFrom::Start(0))?;
    let mut v = Vec::new();
    rd.take(max as u64 + 1).read_to_end(&mut v)?;
    if v.len() > max {
        return Err(anyhow!("Media tool output exceeds limit"));
    }
    Ok(v)
}
/// Like `command_output`, for tools that report on stderr.
fn command_stderr(mut cmd: Command, timeout: u64, max: usize) -> Result<Vec<u8>> {
    let tmp = tempfile::tempfile()?;
    let mut rd = tmp.try_clone()?;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::from(tmp)).spawn()?;
    match child.wait_timeout(Duration::from_secs(timeout))? {
        Some(s) if s.success() => {}
        Some(s) => return Err(anyhow!("Media tool failed: {s}")),
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(anyhow!("Media tool timeout"));
        }
    }
    use std::io::{Seek, SeekFrom};
    rd.seek(SeekFrom::Start(0))?;
    let mut v = Vec::new();
    rd.take(max as u64).read_to_end(&mut v)?;
    Ok(v)
}
fn ff(assets: &Path, name: &str) -> Result<Command> {
    Ok(config::command(
        config::tool(assets, name).with_context(|| format!("Bundled {name} unavailable"))?,
    ))
}
/// The first `secs` seconds of a video's sound, mono at 16 kHz, as samples from -1 to 1 (for
/// speech.rs). Empty when the video has no sound.
pub fn audio(p: &Path, assets: &Path, secs: u32) -> Result<Vec<f32>> {
    let mut c = ff(assets, "ffmpeg")?;
    c.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-threads", "1", "-i"])
        .arg(p)
        .args(["-map", "0:a:0?", "-vn", "-t", &secs.to_string(), "-ac", "1", "-ar", "16000", "-f", "f32le", "-"]);
    let bytes = match command_output(c, 300, secs as usize * 16_000 * 4 + 4096) {
        Ok(bytes) => bytes,
        Err(err) => {
            // ffmpeg also fails when a valid clip simply has no audio stream.
            let mut probe = ff(assets, "ffprobe")?;
            probe.args(["-v", "error", "-select_streams", "a", "-show_entries", "stream=index", "-of", "csv=p=0"]).arg(p);
            if command_output(probe, 30, 4096)?.is_empty() {
                return Ok(vec![]);
            }
            return Err(err);
        }
    };
    Ok(bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}
pub fn frame(p: &Path, assets: &Path, at: f64) -> Result<DynamicImage> {
    let mut c = ff(assets, "ffmpeg")?;
    c.args([
        "-nostdin",
        "-hide_banner",
        "-loglevel",
        "error",
        "-threads",
        "1",
        "-ss",
        &format!("{:.3}", at.max(0.)),
        "-i",
    ])
    .arg(p)
    .args([
        "-map",
        "0:v:0",
        "-frames:v",
        "1",
        "-an",
        "-sn",
        "-vf",
        "scale=640:640:force_original_aspect_ratio=decrease",
        "-threads",
        "1",
        "-f",
        "image2pipe",
        "-vcodec",
        "mjpeg",
        "pipe:1",
    ]);
    Ok(image::load_from_memory(&command_output(
        c,
        30,
        8 * 1024 * 1024,
    )?)?)
}
/// A still picture through ffmpeg, whole and at full size: HEIC and AVIF on Windows and Linux.
/// An HEIC from a phone is a grid of tiles; with no `-map` (and no filter, which a grid can't
/// take) ffmpeg joins them into the one picture instead of returning the first tile.
fn still(p: &Path, assets: &Path) -> Result<DynamicImage> {
    let mut c = ff(assets, "ffmpeg")?;
    c.args(["-nostdin", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(p)
        .args(["-frames:v", "1", "-an", "-sn", "-q:v", "2", "-f", "image2pipe", "-vcodec", "mjpeg", "pipe:1"]);
    Ok(image::load_from_memory(&command_output(c, 60, 96 * 1024 * 1024)?)?)
}
/// Some decoders fill in missing JPEG rows. Keep the preview available but never
/// label invented pixels. Accept trailing data (e.g. a motion photo's appended video).
pub fn check_jpeg(p: &Path) -> Result<()> {
    use std::io::{Seek, SeekFrom};
    if !p
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("jpg") || s.eq_ignore_ascii_case("jpeg"))
    {
        return Ok(());
    }
    let mut file = File::open(p)?;
    let mut pair = [0u8; 2];
    file.read_exact(&mut pair)?;
    if pair != [0xff, 0xd8] {
        return Ok(());
    }
    file.seek(SeekFrom::End(-2))?;
    file.read_exact(&mut pair)?;
    if pair == [0xff, 0xd9] {
        return Ok(());
    }
    file.rewind()?;
    let mut buf = [0u8; 16384];
    let mut ff = false;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Err(anyhow!("Truncated JPEG: no end marker"));
        }
        if (ff && buf[0] == 0xd9) || buf[..n].windows(2).any(|w| w == [0xff, 0xd9]) {
            return Ok(());
        }
        ff = buf[n - 1] == 0xff;
    }
}

pub fn read_image(p: &Path, assets: &Path) -> Result<DynamicImage> {
    let mut r = ImageReader::open(p)?.with_guessed_format()?;
    let mut l = image::Limits::default();
    l.max_image_width = Some(24000);
    l.max_image_height = Some(24000);
    l.max_alloc = Some(256 * 1024 * 1024);
    r.limits(l);
    match r.decode() {
        Ok(mut im) => {
            if let Ok(mut d) = ImageReader::open(p)?.with_guessed_format()?.into_decoder() {
                use image::ImageDecoder;
                if let Ok(o) = d.orientation() {
                    im.apply_orientation(o);
                }
            }
            Ok(im)
        }
        Err(e) => system_decode(p)
            .or_else(|_| still(p, assets))
            .or_else(|_| frame(p, assets, 0.))
            .map_err(|_| anyhow::anyhow!("{e}")),
    }
}
/// macOS decodes HEIC (iPhone photos), ProRAW/DNG and camera RAW natively. `sips` converts to
/// a temporary full-resolution JPEG that keeps the EXIF orientation, read like any JPEG.
#[cfg(target_os = "macos")]
fn system_decode(p: &Path) -> Result<DynamicImage> {
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("decoded.jpg");
    let status = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "jpeg", "-s", "formatOptions", "92"])
        .arg(p)
        .arg("--out")
        .arg(&out)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    anyhow::ensure!(status.success() && out.exists(), "sips could not decode this file");
    let mut im = ImageReader::open(&out)?.with_guessed_format()?.decode()?;
    if let Ok(mut d) = ImageReader::open(&out)?.with_guessed_format()?.into_decoder() {
        use image::ImageDecoder;
        if let Ok(o) = d.orientation() {
            im.apply_orientation(o);
        }
    }
    Ok(im)
}
#[cfg(not(target_os = "macos"))]
fn system_decode(_: &Path) -> Result<DynamicImage> {
    anyhow::bail!("No system image decoder on this platform")
}
fn parse_date(s: &str) -> Option<i64> {
    let s = s.trim_matches(['\0', ' ']);
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.timestamp())
        .or_else(|| {
            NaiveDateTime::parse_from_str(s, "%Y:%m:%d %H:%M:%S")
                .ok()
                .map(|d| d.and_utc().timestamp())
        })
}
fn exif_text(e: &exif::Exif, tag: exif::Tag) -> Option<String> {
    let f = e.get_field(tag, exif::In::PRIMARY)?;
    match &f.value {
        exif::Value::Ascii(v) => v.first().map(|b| {
            String::from_utf8_lossy(b)
                .trim_matches(['\0', ' '])
                .to_string()
        }),
        _ => None,
    }
}
fn gps(e: &exif::Exif, tag: exif::Tag, rf: exif::Tag) -> Option<f64> {
    let f = e.get_field(tag, exif::In::PRIMARY)?;
    if let exif::Value::Rational(v) = &f.value {
        if v.len() >= 3 && v.iter().all(|r| r.denom != 0) {
            let x = v[0].to_f64() + v[1].to_f64() / 60. + v[2].to_f64() / 3600.;
            let sign = match exif_text(e, rf)?.as_str() {
                "S" | "W" => -1.,
                "N" | "E" => 1.,
                _ => return None,
            };
            return Some(x * sign);
        }
    }
    None
}
fn exif(p: &Path, m: &mut Meta) {
    if let Ok(f) = File::open(p) {
        // Lenient parsing: many phones and editors write small structural quirks (such as a
        // stray next-IFD pointer). A strict read would discard date, device and GPS together.
        let parsed = exif::Reader::new()
            .continue_on_error(true)
            .read_from_container(&mut BufReader::new(f))
            .or_else(|e| e.distill_partial_result(|_| {}));
        if let Ok(e) = parsed {
            for tag in [
                exif::Tag::DateTimeOriginal,
                exif::Tag::DateTimeDigitized,
                exif::Tag::DateTime,
            ] {
                if let Some(t) = exif_text(&e, tag).and_then(|s| parse_date(&s)) {
                    m.capture_ts = t;
                    m.date_source = "exif (local wall time)".into();
                    break;
                }
            }
            m.device = [
                exif_text(&e, exif::Tag::Make).unwrap_or_default(),
                exif_text(&e, exif::Tag::Model).unwrap_or_default(),
            ]
            .join(" ")
            .trim()
            .to_string();
            m.latitude = gps(&e, exif::Tag::GPSLatitude, exif::Tag::GPSLatitudeRef);
            m.longitude = gps(&e, exif::Tag::GPSLongitude, exif::Tag::GPSLongitudeRef);
        }
    }
}
/// Camera and capture details for the viewer, read from the file on demand (nothing extra is
/// stored). Pairs of (label, value) in a fixed order; absent fields are left out.
pub fn camera_details(p: &Path) -> Vec<(String, String)> {
    use exif::{In, Tag};
    let Ok(f) = File::open(p) else { return vec![] };
    let parsed = exif::Reader::new()
        .continue_on_error(true)
        .read_from_container(&mut BufReader::new(f))
        .or_else(|e| e.distill_partial_result(|_| {}));
    let Ok(e) = parsed else { return vec![] };
    let show = |tag: Tag| -> Option<String> {
        let f = e.get_field(tag, In::PRIMARY)?;
        let v = f.display_value().with_unit(&e).to_string();
        let v = v.trim_matches(|c: char| c == '"' || c.is_whitespace()).to_string();
        (!v.is_empty() && v != "unknown").then_some(v)
    };
    let mut out = vec![];
    let mut push = |label: &str, v: Option<String>| {
        if let Some(v) = v {
            out.push((label.to_string(), v));
        }
    };
    push("Lens", show(Tag::LensModel).or_else(|| show(Tag::LensMake)));
    push("Aperture", show(Tag::FNumber));
    push("Shutter", show(Tag::ExposureTime));
    push("ISO", show(Tag::PhotographicSensitivity));
    let focal = show(Tag::FocalLength);
    let equiv = show(Tag::FocalLengthIn35mmFilm).map(|x| format!("{x} (35 mm equivalent)"));
    push("Focal length", match (focal, equiv) {
        (Some(f), Some(e)) => Some(format!("{f}, {e}")),
        (f, e) => f.or(e),
    });
    push("Exposure bias", show(Tag::ExposureBiasValue));
    push("Exposure program", show(Tag::ExposureProgram));
    push("Metering", show(Tag::MeteringMode));
    push("Flash", show(Tag::Flash));
    push("White balance", show(Tag::WhiteBalance));
    push("Scene", show(Tag::SceneCaptureType));
    push("Orientation", show(Tag::Orientation));
    push("Colour space", show(Tag::ColorSpace));
    push("Altitude", show(Tag::GPSAltitude));
    push("Direction", show(Tag::GPSImgDirection));
    push("Taken", show(Tag::DateTimeOriginal));
    push("Time zone", show(Tag::OffsetTimeOriginal));
    push("Software", show(Tag::Software));
    push("Artist", show(Tag::Artist));
    push("Copyright", show(Tag::Copyright));
    push("Description", show(Tag::ImageDescription));
    out
}
fn probe(p: &Path, assets: &Path, m: &mut Meta) -> Result<()> {
    let mut c = ff(assets, "ffprobe")?;
    c.args([
        "-v",
        "error",
        "-show_streams",
        "-show_format",
        "-of",
        "json",
    ])
    .arg(p);
    let v: Value = serde_json::from_slice(&command_output(c, 20, 4 * 1024 * 1024)?)?;
    let s = v["streams"]
        .as_array()
        .and_then(|a| a.iter().find(|s| s["codec_type"] == "video"))
        .context("No video stream")?;
    m.width = s["width"].as_u64().unwrap_or(0) as u32;
    m.height = s["height"].as_u64().unwrap_or(0) as u32;
    m.codec = s["codec_name"].as_str().unwrap_or("").into();
    m.duration = v["format"]["duration"]
        .as_str()
        .and_then(|x| x.parse::<f64>().ok())
        .filter(|x| x.is_finite() && *x >= 0.)
        .unwrap_or(0.);
    for tags in [&v["format"]["tags"], &s["tags"]] {
        if let Some(t) = tags["creation_time"].as_str().and_then(parse_date) {
            m.capture_ts = t;
            m.date_source = "container".into();
        }
        for key in ["com.apple.quicktime.model", "model", "make"] {
            if let Some(x) = tags[key].as_str() {
                if !m.device.contains(x) {
                    m.device.push_str(x);
                    m.device.push(' ');
                }
            }
        }
        if let Some(x) = tags["com.apple.quicktime.location.ISO6709"]
            .as_str()
            .or_else(|| tags["location"].as_str())
        {
            let p = x.trim_end_matches('/');
            if let Some(i) = p
                .char_indices()
                .skip(1)
                .find(|(_, c)| *c == '+' || *c == '-')
                .map(|(i, _)| i)
            {
                let end = p[i + 1..]
                    .find(['+', '-'])
                    .map(|j| i + 1 + j)
                    .unwrap_or(p.len());
                m.latitude = p[..i].parse().ok();
                m.longitude = p[i..end].parse().ok();
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod scene_tests {
    use super::*;
    #[test]
    fn one_frame_per_shot_then_even() {
        // Three shots in a 30 s video, five frames: each shot's middle, then two even ones.
        let t = ai_times(30., &[10., 20.], 5);
        assert_eq!(t.len(), 5);
        for mid in [5., 15., 25.] {
            assert!(t.contains(&mid), "{t:?}");
        }
        // Ten shots, three frames: the three longest shots.
        let cuts: Vec<f64> = (1..10).map(|i| i as f64 * 10.).collect();
        let mut long = cuts.clone();
        long[4] = 65.; // the shot 40-65 is the longest
        let t = ai_times(100., &long, 3);
        assert_eq!(t.len(), 3);
        assert!(t.contains(&52.5), "{t:?}");
        // No cuts: even spacing, as before.
        assert_eq!(ai_times(30., &[], 5), sample_times(30., 5));
    }
}
pub fn sample_times(duration: f64, n: usize) -> Vec<f64> {
    if duration <= 0.1 {
        return vec![0.];
    }
    let n = n.clamp(3, 9);
    (0..n)
        .map(|i| duration * (0.02 + 0.96 * (i as f64 / (n - 1) as f64)))
        .collect()
}
/// Where the picture changes: times of shot changes, judged on keyframes only (cheap: the
/// frames between them aren't decoded). Empty for very short or very long videos, or if
/// ffmpeg can't tell.
pub fn scene_cuts(p: &Path, assets: &Path, duration: f64) -> Vec<f64> {
    if !(4.0..=3600.0).contains(&duration) {
        return vec![];
    }
    let Ok(mut c) = ff(assets, "ffmpeg") else { return vec![] };
    c.args(["-nostdin", "-hide_banner", "-loglevel", "info", "-skip_frame", "nokey", "-i"])
        .arg(p)
        .args(["-an", "-sn", "-dn", "-vf", "scale=160:-2,select='gt(scene,0.3)',showinfo", "-f", "null", "-"]);
    let Ok(log) = command_stderr(c, 60, 4 * 1024 * 1024) else { return vec![] };
    let mut cuts: Vec<f64> = String::from_utf8_lossy(&log)
        .lines()
        .filter(|l| l.contains("Parsed_showinfo"))
        .filter_map(|l| l.split("pts_time:").nth(1)?.split_whitespace().next()?.parse().ok())
        .filter(|t: &f64| *t > 0.5 && *t < duration - 0.5)
        .collect();
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    cuts
}
/// The moments the AI looks at: one in the middle of each shot, the longest shots first when
/// there are more shots than frames, and even spacing to fill the rest.
pub fn ai_times(duration: f64, cuts: &[f64], n: usize) -> Vec<f64> {
    let even = sample_times(duration, n);
    if cuts.is_empty() || duration <= 0.1 {
        return even;
    }
    let n = even.len();
    let mut bounds = vec![0.];
    bounds.extend_from_slice(cuts);
    bounds.push(duration);
    let mut shots: Vec<(f64, f64)> = bounds.windows(2).map(|w| (w[1] - w[0], (w[0] + w[1]) / 2.)).collect();
    shots.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut picks: Vec<f64> = shots.iter().take(n).map(|s| s.1).collect();
    let gap = duration / (2 * n) as f64;
    for t in even {
        if picks.len() >= n {
            break;
        }
        if picks.iter().all(|p| (p - t).abs() >= gap) {
            picks.push(t);
        }
    }
    picks.sort_by(f64::total_cmp);
    picks
}
pub fn analyze(p: &Path, assets: &Path, k: &str, n: usize) -> Result<Meta> {
    let (size, mtime) = mtime(p)?;
    let mut m = Meta {
        kind: k.into(),
        size,
        capture_ts: mtime / 1_000_000_000,
        date_source: "filesystem modified (fallback)".into(),
        ..Default::default()
    };
    if k == "image" {
        exif(p, &mut m);
        match read_image(p, assets) {
            Ok(im) => {
                let (w, h) = im.dimensions();
                m.width = w;
                m.height = h;
                m.phash = fingerprint::phash(&im);
                (m.colors, _) = fingerprint::palette(&im);
                m.set_colors(&im);
                m.thumb = small(&im);
            }
            Err(e) => m.warning = e.to_string(),
        }
    } else {
        if let Err(e) = probe(p, assets, &mut m) {
            m.warning = e.to_string();
        } else {
            // Evenly spaced frames make the fingerprint (so duplicates match whatever version
            // indexed them); the AI looks at one frame per shot instead (ai.rs reads frame_times).
            for t in sample_times(m.duration, n) {
                if let Ok(im) = frame(p, assets, t) {
                    m.frame_hashes.push(fingerprint::phash(&im));
                    m.frame_times.push(t);
                    if m.phash.is_empty() {
                        m.phash = m.frame_hashes[0].clone();
                        (m.colors, _) = fingerprint::palette(&im);
                        m.set_colors(&im);
                        m.thumb = small(&im);
                    }
                }
            }
            if m.frame_hashes.is_empty() {
                m.warning = "No decodable video frames".into();
            } else {
                m.frame_times = ai_times(m.duration, &scene_cuts(p, assets, m.duration), n);
            }
        }
    }
    let f = serde_json::json!({"v":1,"kind":m.kind,"phash":m.phash,"frames":m.frame_hashes,"palette":m.colors,"width":m.width,"height":m.height,"capture":m.capture_ts,"device":m.device});
    m.fingerprint = blake3::hash(&serde_json::to_vec(&f)?).to_hex().to_string();
    Ok(m)
}
/// JPEG preview. `max` bounds the longest side: 480 for grid tiles, 1600 for the viewer.
pub fn preview(p: &Path, assets: &Path, at: Option<f64>, max: u32) -> Result<Vec<u8>> {
    let im = if kind(p) == Some("video") {
        frame(p, assets, at.unwrap_or(0.))?
    } else {
        read_image(p, assets)?
    };
    let im = if im.width().max(im.height()) > max {
        im.resize(max, max, image::imageops::FilterType::CatmullRom)
    } else {
        im
    };
    encode_jpeg(&im, if max > 600 { 86 } else { 80 })
}
pub fn encode_jpeg(im: &DynamicImage, quality: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    im.to_rgb8().write_with_encoder(enc)?;
    Ok(out)
}
pub fn date_string(ts: i64) -> String {
    DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}
#[cfg(test)]
mod tests {
    #[test]
    fn exif_with_stray_next_ifd_pointer_still_yields_date_and_device() {
        // Minimal JPEG: SOI + APP1 Exif whose Exif sub-IFD carries a non-zero next-IFD
        // pointer, which strict readers reject outright.
        let tiff: Vec<u8> = {
            let mut t = b"MM\0\x2a\0\0\0\x08".to_vec();
            // IFD0: 2 entries (Make, ExifIFDPointer)
            t.extend([0, 2]);
            t.extend([0x01, 0x0f, 0, 2, 0, 0, 0, 4]);
            t.extend(b"Acm\0");
            t.extend([0x87, 0x69, 0, 4, 0, 0, 0, 1, 0, 0, 0, 38]);
            t.extend([0, 0, 0, 0]);
            // Exif IFD at 38: DateTimeOriginal (20 bytes at offset 56), then bogus next pointer.
            t.extend([0, 1]);
            t.extend([0x90, 0x03, 0, 2, 0, 0, 0, 20, 0, 0, 0, 56]);
            t.extend([0, 0, 0, 8]);
            t.extend(b"2025:09:20 18:31:00\0");
            t
        };
        let mut jpg = vec![0xff, 0xd8, 0xff, 0xe1];
        let len = (tiff.len() + 8) as u16;
        jpg.extend(len.to_be_bytes());
        jpg.extend(b"Exif\0\0");
        jpg.extend(&tiff);
        jpg.extend([0xff, 0xd9]);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.jpg");
        std::fs::write(&p, jpg).unwrap();
        let mut m = super::Meta::default();
        super::exif(&p, &mut m);
        assert_eq!(m.date_source, "exif (local wall time)");
        assert_eq!(super::date_string(m.capture_ts), "2025-09-20");
        assert_eq!(m.device, "Acm");
    }
}
