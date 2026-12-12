//! The photo editor's server side and the experimental inspector.
//!
//! * AI tools, run only when the user clicks them: Enhance (Real-ESRGAN General x4v3) and
//!   Remove background (BiRefNet-lite).
//! * Saving an edit as a new file beside the original. The original is never written to.
//! * The hidden-content inspector: reads one file on request and reports data appended after
//!   the picture, embedded files, unusual chunks and metadata, and a chi-square estimate of
//!   pixel-level (LSB) hiding in lossless images.
use anyhow::{anyhow, Context, Result};
use image::DynamicImage;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const ESRGAN: &str = "real_esrgan_general_x4v3.onnx";
pub const BIREFNET: &str = "birefnet_lite.onnx";
/// Remove background's model isn't in the packages (it would make every download 224 MB
/// larger for a tool many never use): it is fetched the first time it's used, from the same
/// pinned file `scripts/setup.sh` takes, and kept in the data folder.
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
const BIREFNET_URL: &str = "https://huggingface.co/onnx-community/BiRefNet_lite-ONNX/resolve/de15b22ba131738a16dff04aab8bdf8dc32e3ac1/onnx/model.onnx";
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
const BIREFNET_SHA256: &str = "5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333";
const BIREFNET_BYTES: u64 = 224_005_088;

/// A model in the app's assets, or one downloaded into the data folder.
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
fn model_path(assets: &Path, file: &str) -> PathBuf {
    let p = assets.join("models").join(file);
    if p.is_file() {
        return p;
    }
    crate::config::data_dir().map(|d| d.join("models").join(file)).unwrap_or(p)
}

/// Which AI tools can run, and whether Remove background needs its download first.
pub fn available(assets: &Path) -> Value {
    let ai = cfg!(feature = "ai") && crate::ai::runtime_present(assets);
    let cut_here = model_path(assets, BIREFNET).is_file();
    json!({"enhance": ai && model_path(assets, ESRGAN).is_file(), "cutout": ai,
        "cutout_download": if ai && !cut_here { BIREFNET_BYTES } else { 0 }})
}

/// Decode an image the editor sent (PNG or JPEG from a canvas).
pub fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut l = image::Limits::default();
    l.max_image_width = Some(20000);
    l.max_image_height = Some(20000);
    l.max_alloc = Some(1 << 30);
    r.limits(l);
    Ok(r.decode()?)
}
pub fn png(im: &DynamicImage) -> Result<Vec<u8>> {
    let mut out = vec![];
    im.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)?;
    Ok(out)
}

/* ---------- the running AI job: progress and Stop ---------- */

/// What the editor shows while an AI tool runs, and how Stop reaches it.
#[derive(Default)]
struct Job {
    kind: &'static str,
    done: u32,
    total: u32,
    started: Option<std::time::Instant>,
    cancel: bool,
    #[cfg(feature = "ai")]
    run: Option<std::sync::Arc<ort::session::RunOptions>>,
}
static JOB: std::sync::Mutex<Option<Job>> = std::sync::Mutex::new(None);

fn job<T>(f: impl FnOnce(&mut Job) -> T) -> Option<T> {
    JOB.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(f)
}
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
fn stopped() -> bool {
    job(|j| j.cancel).unwrap_or(false)
}
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
const STOPPED: &str = "Stopped";

/// `{running, kind, done, total, seconds}` for the editor's progress bar.
pub fn progress() -> Value {
    match JOB.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        Some(j) => json!({"running": true, "kind": j.kind, "done": j.done, "total": j.total,
            "seconds": j.started.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.), "stopping": j.cancel}),
        None => json!({"running": false}),
    }
}
/// Stop the running tool: between Enhance tiles, or inside the model run itself.
pub fn stop() -> bool {
    job(|j| {
        j.cancel = true;
        #[cfg(feature = "ai")]
        if let Some(r) = &j.run {
            let _ = r.terminate();
        }
    })
    .is_some()
}
#[cfg(feature = "ai")]
mod ml {
    use super::*;
    use image::{imageops::FilterType, GenericImageView, Rgb, RgbImage, RgbaImage};
    use ort::{
        session::{RunOptions, Session},
        value::Tensor,
    };
    use std::sync::{Arc, Mutex};

    /// One at a time: each tool uses every core.
    static BUSY: Mutex<()> = Mutex::new(());

    /// Load the model for this one request and drop it afterwards. A session kept in a static
    /// outlives ONNX Runtime at exit and aborts the process on quit. Registers the job so the
    /// editor can follow it and stop it.
    fn with<T>(assets: &Path, file: &str, kind: &'static str, total: u32, f: impl FnOnce(&mut Session, &RunOptions) -> Result<T>) -> Result<T> {
        let _g = BUSY.try_lock().map_err(|_| anyhow!("Another AI tool is still running"))?;
        let mut p = model_path(assets, file);
        if !p.is_file() && file == BIREFNET {
            p = fetch_birefnet()?;
        }
        if !p.is_file() {
            return Err(anyhow!("This tool's model isn't installed. Run scripts/setup.sh."));
        }
        crate::ai::init_runtime(&crate::ai::runtime_lib(assets))?;
        let run = Arc::new(RunOptions::new()?);
        *JOB.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(Job { kind, total, started: Some(std::time::Instant::now()), run: Some(run.clone()), ..Default::default() });
        struct Clear;
        impl Drop for Clear {
            fn drop(&mut self) {
                *JOB.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
        let _clear = Clear;
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let mut s = Session::builder()?.with_intra_threads(threads)?.with_inter_threads(1)?.commit_from_file(&p)?;
        if stopped() {
            return Err(anyhow!(STOPPED));
        }
        f(&mut s, &run).map_err(|e| if stopped() { anyhow!(STOPPED) } else { e })
    }

    /// Download Remove background's model into the data folder, with progress in megabytes
    /// and Stop. A stopped download resumes next time.
    fn fetch_birefnet() -> Result<PathBuf> {
        let dest = crate::config::data_dir()?.join("models").join(BIREFNET);
        *JOB.lock().unwrap_or_else(|e| e.into_inner()) = Some(Job {
            kind: "download",
            total: (BIREFNET_BYTES >> 20) as u32,
            started: Some(std::time::Instant::now()),
            ..Default::default()
        });
        let r = crate::net::download(BIREFNET_URL, &dest, Some(BIREFNET_SHA256), |done, _| {
            job(|j| j.done = (done >> 20) as u32);
            !stopped()
        });
        *JOB.lock().unwrap_or_else(|e| e.into_inner()) = None;
        r.map_err(|e| if e.to_string() == "Stopped" { anyhow!(STOPPED) } else { anyhow!("Couldn't download the model: {e}") })?;
        Ok(dest)
    }

    /// Pixels the model works on at most: about 40 s on a laptop CPU (0.16 s per 128 px tile).
    pub const WORK_PIXELS: f64 = 3.0e6;
    /// Largest picture Enhance returns.
    pub const MAX_OUT: f64 = 64.0e6;
    const T: u32 = 128;
    const P: u32 = 8;
    const STEP: u32 = T - 2 * P;

    pub type Plan = ((u32, u32), u32, (u32, u32));
    /// The plan for a request: the working size the model sees, its own output factor (1, 2
    /// or 4) and the final size. Big pictures are worked on smaller and scaled back up, so any
    /// photo can be enhanced in bounded time.
    pub fn plan(w: u32, h: u32, scale: u32) -> Result<Plan> {
        let scale = scale.clamp(1, 4);
        let (fw, fh) = (w * scale, h * scale);
        if fw as f64 * fh as f64 > MAX_OUT {
            return Err(anyhow!(
                "×{scale} would make a {:.0} MP picture, above the {:.0} MP limit. Crop it first or choose a smaller size.",
                fw as f64 * fh as f64 / 1e6,
                MAX_OUT / 1e6
            ));
        }
        let work = (WORK_PIXELS / (w as f64 * h as f64)).sqrt().min(1.0);
        let (ww, wh) = (((w as f64 * work).round() as u32).max(T.min(w)), ((h as f64 * work).round() as u32).max(T.min(h)));
        let need = fw as f64 / ww as f64;
        let k = [1u32, 2, 4].into_iter().find(|&k| k as f64 >= need - 1e-6).unwrap_or(4);
        Ok(((ww, wh), k, (fw, fh)))
    }
    fn tiles(w: u32, h: u32) -> u32 {
        w.div_ceil(STEP) * h.div_ceil(STEP)
    }
    pub fn estimate(w: u32, h: u32, scale: u32) -> Option<(u32, f64)> {
        let ((ww, wh), ..) = plan(w, h, scale).ok()?;
        let n = tiles(ww, wh);
        Some((n, n as f64 * 0.17))
    }

    /// Real-ESRGAN General x4v3: restores and upscales ×4 in 128 px tiles that overlap by
    /// 8 px of context on each side, so tile seams don't show. Each tile's output is brought
    /// to the needed factor with Lanczos before the overlap is cut away. `scale` 1 keeps the
    /// size (clean up and sharpen), 2 and 4 enlarge. Transparency is scaled separately.
    pub fn enhance(assets: &Path, im: &DynamicImage, scale: u32) -> Result<DynamicImage> {
        let (w, h) = im.dimensions();
        let ((ww, wh), k, (fw, fh)) = plan(w, h, scale)?;
        let src = if (ww, wh) == (w, h) { im.to_rgb8() } else { image::imageops::resize(&im.to_rgb8(), ww, wh, FilterType::Lanczos3) };
        let (w, h) = (ww, wh);
        let mut out = RgbImage::new(w * k, h * k);
        with(assets, ESRGAN, "enhance", tiles(w, h), |s, run| {
            let mut y = 0;
            while y < h {
                let mut x = 0;
                while x < w {
                    if stopped() {
                        return Err(anyhow!(STOPPED));
                    }
                    let y0 = y.saturating_sub(P).min(h.saturating_sub(T));
                    let x0 = x.saturating_sub(P).min(w.saturating_sub(T));
                    let n = (T * T) as usize;
                    let mut t = vec![0f32; 3 * n];
                    for ty in 0..T.min(h - y0) {
                        for tx in 0..T.min(w - x0) {
                            let p = src.get_pixel(x0 + tx, y0 + ty);
                            let i = (ty * T + tx) as usize;
                            for c in 0..3 {
                                t[c * n + i] = p[c] as f32 / 255.;
                            }
                        }
                    }
                    let o = s.run_with_options(ort::inputs![Tensor::from_array(([1usize, 3, T as usize, T as usize], t))?], run)?;
                    let (_, v) = o[0].try_extract_tensor::<f32>()?;
                    let big = (T * 4) as usize;
                    if v.len() != 3 * big * big {
                        return Err(anyhow!("Unexpected Enhance output"));
                    }
                    let mut tile = RgbImage::new(T * 4, T * 4);
                    for (i, px) in tile.pixels_mut().enumerate() {
                        let q = |c: usize| (v[c * big * big + i].clamp(0., 1.) * 255. + 0.5) as u8;
                        *px = Rgb([q(0), q(1), q(2)]);
                    }
                    let tile = if k == 4 { tile } else { image::imageops::resize(&tile, T * k, T * k, FilterType::Lanczos3) };
                    let (sy, sx) = (y - y0, x - x0);
                    let (hh, ww) = (STEP.min(h - y), STEP.min(w - x));
                    for yy in 0..hh * k {
                        for xx in 0..ww * k {
                            out.put_pixel(x * k + xx, y * k + yy, *tile.get_pixel(sx * k + xx, sy * k + yy));
                        }
                    }
                    job(|j| j.done += 1);
                    x += STEP;
                }
                y += STEP;
            }
            Ok(())
        })?;
        let out = if out.dimensions() == (fw, fh) {
            out
        } else {
            let f = if (fw as u64 * fh as u64) < (out.width() as u64 * out.height() as u64) { FilterType::CatmullRom } else { FilterType::Lanczos3 };
            image::imageops::resize(&out, fw, fh, f)
        };
        if im.color().has_alpha() {
            let a = image::imageops::resize(&im.to_rgba8(), fw, fh, FilterType::Lanczos3);
            let mut rgba = RgbaImage::new(fw, fh);
            for (o, (c, s)) in rgba.pixels_mut().zip(out.pixels().zip(a.pixels())) {
                *o = image::Rgba([c[0], c[1], c[2], s[3]]);
            }
            return Ok(DynamicImage::ImageRgba8(rgba));
        }
        Ok(DynamicImage::ImageRgb8(out))
    }

    /// BiRefNet-lite at 1024×1024 with ImageNet normalisation; the output logits go through a
    /// sigmoid and the mask is scaled back to full size as the alpha channel.
    pub fn cutout(assets: &Path, im: &DynamicImage) -> Result<DynamicImage> {
        const S: u32 = 1024;
        let (w, h) = im.dimensions();
        let small = im.resize_exact(S, S, FilterType::Triangle).to_rgb8();
        let n = (S * S) as usize;
        let (mean, std) = ([0.485f32, 0.456, 0.406], [0.229f32, 0.224, 0.225]);
        let mut t = vec![0f32; 3 * n];
        for (i, p) in small.pixels().enumerate() {
            for c in 0..3 {
                t[c * n + i] = (p[c] as f32 / 255. - mean[c]) / std[c];
            }
        }
        let mask = with(assets, BIREFNET, "cutout", 1, |s, run| {
            let o = s.run_with_options(ort::inputs![Tensor::from_array(([1usize, 3, S as usize, S as usize], t))?], run)?;
            let (_, v) = o[0].try_extract_tensor::<f32>()?;
            if v.len() != n {
                return Err(anyhow!("Unexpected Remove background output"));
            }
            let m: Vec<u8> = v.iter().map(|x| (255. / (1. + (-x).exp()) + 0.5) as u8).collect();
            job(|j| j.done = 1);
            image::GrayImage::from_raw(S, S, m).context("mask")
        })?;
        let mask = image::imageops::resize(&mask, w, h, FilterType::Triangle);
        let mut rgba = im.to_rgba8();
        for (p, m) in rgba.pixels_mut().zip(mask.pixels()) {
            p[3] = ((p[3] as u16 * m[0] as u16 + 127) / 255) as u8;
        }
        Ok(DynamicImage::ImageRgba8(rgba))
    }
}
#[cfg(feature = "ai")]
pub use ml::{cutout, enhance, estimate};
#[cfg(not(feature = "ai"))]
pub fn enhance(_: &Path, _: &DynamicImage, _: u32) -> Result<DynamicImage> {
    Err(anyhow!("Built without AI"))
}
#[cfg(not(feature = "ai"))]
pub fn cutout(_: &Path, _: &DynamicImage) -> Result<DynamicImage> {
    Err(anyhow!("Built without AI"))
}
#[cfg(not(feature = "ai"))]
pub fn estimate(_: u32, _: u32, _: u32) -> Option<(u32, f64)> {
    None
}

/* ---------- saving edits ---------- */

/// Inside a Photos / Aperture / Photo Booth library package: never write there.
pub fn in_library_package(p: &Path) -> bool {
    p.ancestors().any(|a| {
        let n = a.file_name().and_then(|x| x.to_str()).unwrap_or("").to_lowercase();
        n.ends_with(".photoslibrary") || n.ends_with(".photolibrary") || n.ends_with(".aplibrary") || n == "photo booth library"
    })
}
pub fn fallback_dir() -> PathBuf {
    directories::UserDirs::new()
        .map(|u| u.picture_dir().unwrap_or(u.home_dir()).to_path_buf())
        .unwrap_or_else(std::env::temp_dir)
        .join("Tags edits")
}

/* ---------- clipboard and Save as ---------- */

/// Put a picture on the system clipboard. The clipboard object lives as long as Tags: on
/// Linux the picture is served from this process, and dropping it would empty the clipboard.
pub fn copy_image(im: &DynamicImage) -> Result<()> {
    static CLIP: std::sync::Mutex<Option<arboard::Clipboard>> = std::sync::Mutex::new(None);
    let rgba = im.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut g = CLIP.lock().map_err(|_| anyhow!("Clipboard busy"))?;
    if g.is_none() {
        *g = Some(arboard::Clipboard::new().map_err(|e| anyhow!("Clipboard unavailable: {e}"))?);
    }
    g.as_mut()
        .unwrap()
        .set_image(arboard::ImageData { width: w as usize, height: h as usize, bytes: std::borrow::Cow::Owned(rgba.into_raw()) })
        .map_err(|e| anyhow!("Couldn't copy the picture: {e}"))
}

/// Where "Save as…" may write next: set only by the native save dialog (app.rs), used once.
/// The page never names a path itself.
pub static SAVE_AS: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Write to the path the user just chose in the save dialog, with `ext` as its extension.
pub fn save_as(bytes: &[u8], ext: &str) -> Result<PathBuf> {
    let p = SAVE_AS
        .lock()
        .map_err(|_| anyhow!("Busy"))?
        .take()
        .context("Choose where to save first")?;
    let p = if p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(ext) || (ext == "jpg" && e.eq_ignore_ascii_case("jpeg"))) {
        p
    } else {
        p.with_extension(ext)
    };
    // The dialog already asked before replacing an existing file.
    std::fs::write(&p, bytes)?;
    if let Ok(mut v) = SAVED.lock() {
        v.push(p.clone());
    }
    Ok(p)
}

static SAVED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
/// Whether the editor saved this file in this session (it may not be indexed yet).
pub fn was_saved(p: &Path) -> bool {
    SAVED.lock().map(|v| v.iter().any(|x| x == p)).unwrap_or(false)
}

/// Write `bytes` as a new file named after `original` ("IMG_1.jpg" → "IMG_1 (edited).jpg",
/// then "(edited 2)" …) in the same folder, or in ~/Pictures/Tags edits when that folder is
/// a library package or can't be written. Never replaces an existing file.
pub fn save_beside(original: &Path, bytes: &[u8], ext: &str, suffix: &str) -> Result<PathBuf> {
    use std::io::Write;
    let stem = original.file_stem().and_then(|s| s.to_str()).unwrap_or("Picture");
    let suffix: String = suffix.chars().filter(|c| c.is_alphanumeric() || *c == ' ').take(24).collect();
    let suffix = if suffix.trim().is_empty() { "edited".to_string() } else { suffix.trim().to_string() };
    let mut dirs = vec![];
    if let Some(d) = original.parent() {
        if !in_library_package(original) {
            dirs.push(d.to_path_buf());
        }
    }
    dirs.push(fallback_dir());
    let mut last = anyhow!("Couldn't save");
    for d in dirs {
        if let Err(e) = std::fs::create_dir_all(&d) {
            last = e.into();
            continue;
        }
        for n in 1..1000 {
            let name = if n == 1 { format!("{stem} ({suffix}).{ext}") } else { format!("{stem} ({suffix} {n}).{ext}") };
            let p = d.join(name);
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
                Ok(mut f) => {
                    let r = f.write_all(bytes).and_then(|_| f.sync_all());
                    if let Err(e) = r {
                        drop(f);
                        let _ = std::fs::remove_file(&p);
                        return Err(e.into());
                    }
                    if let Ok(mut v) = SAVED.lock() {
                        v.push(p.clone());
                    }
                    return Ok(p);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    last = e.into();
                    break;
                }
            }
        }
    }
    Err(last)
}

/// The original's EXIF block (TIFF bytes) with orientation reset to 1 and the embedded
/// thumbnail unlinked, ready to attach to an edited copy so it keeps its date, camera and place.
pub fn exif_for_copy(original: &[u8]) -> Option<Vec<u8>> {
    let mut tiff = if original.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2;
        let mut found = None;
        while i + 4 <= original.len() && original[i] == 0xFF {
            let m = original[i + 1];
            if m == 0xDA || m == 0xD9 {
                break;
            }
            let len = u16::from_be_bytes([original[i + 2], original[i + 3]]) as usize;
            let seg = original.get(i + 4..i + 2 + len)?;
            if m == 0xE1 && seg.starts_with(b"Exif\0\0") {
                found = Some(seg[6..].to_vec());
                break;
            }
            i += 2 + len;
        }
        found?
    } else if original.starts_with(b"\x89PNG") {
        let mut i = 8;
        let mut found = None;
        while i + 8 <= original.len() {
            let len = u32::from_be_bytes(original[i..i + 4].try_into().ok()?) as usize;
            if &original[i + 4..i + 8] == b"eXIf" {
                found = Some(original.get(i + 8..i + 8 + len)?.to_vec());
                break;
            }
            i += 12 + len;
        }
        found?
    } else {
        return None;
    };
    let le = match tiff.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let r16 = |b: &[u8], o: usize| -> Option<u16> {
        let x: [u8; 2] = b.get(o..o + 2)?.try_into().ok()?;
        Some(if le { u16::from_le_bytes(x) } else { u16::from_be_bytes(x) })
    };
    let r32 = |b: &[u8], o: usize| -> Option<u32> {
        let x: [u8; 4] = b.get(o..o + 4)?.try_into().ok()?;
        Some(if le { u32::from_le_bytes(x) } else { u32::from_be_bytes(x) })
    };
    let ifd = r32(&tiff, 4)? as usize;
    let count = r16(&tiff, ifd)? as usize;
    for k in 0..count {
        let e = ifd + 2 + k * 12;
        if r16(&tiff, e)? == 0x0112 {
            let one = if le { 1u16.to_le_bytes() } else { 1u16.to_be_bytes() };
            tiff.get_mut(e + 8..e + 10)?.copy_from_slice(&one);
        }
    }
    let next = ifd + 2 + count * 12;
    tiff.get_mut(next..next + 4)?.copy_from_slice(&[0; 4]);
    Some(tiff)
}
/// Attach EXIF (TIFF bytes) to a JPEG (APP1 after SOI) or a PNG (eXIf after IHDR).
pub fn attach_exif(file: &[u8], tiff: &[u8]) -> Vec<u8> {
    if file.starts_with(&[0xFF, 0xD8]) && tiff.len() + 8 < 65535 {
        let mut o = Vec::with_capacity(file.len() + tiff.len() + 10);
        o.extend_from_slice(&file[..2]);
        o.extend_from_slice(&[0xFF, 0xE1]);
        o.extend_from_slice(&((tiff.len() + 8) as u16).to_be_bytes());
        o.extend_from_slice(b"Exif\0\0");
        o.extend_from_slice(tiff);
        o.extend_from_slice(&file[2..]);
        return o;
    }
    if file.starts_with(b"\x89PNG") && file.len() > 33 {
        let ihdr_end = 8 + 12 + 13;
        let mut chunk = b"eXIf".to_vec();
        chunk.extend_from_slice(tiff);
        let mut o = file[..ihdr_end].to_vec();
        o.extend_from_slice(&(tiff.len() as u32).to_be_bytes());
        o.extend_from_slice(&chunk);
        o.extend_from_slice(&crc32(&chunk).to_be_bytes());
        o.extend_from_slice(&file[ihdr_end..]);
        return o;
    }
    file.to_vec()
}
fn crc32(b: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &x in b {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/* ---------- experimental: hidden-content inspector ---------- */

struct Finding {
    level: &'static str,
    title: String,
    detail: String,
    span: Option<(u64, u64)>,
    ext: &'static str,
    weight: f64,
}
impl Finding {
    fn new(level: &'static str, title: impl Into<String>, detail: impl Into<String>, weight: f64) -> Self {
        Self { level, title: title.into(), detail: detail.into(), span: None, ext: "bin", weight }
    }
    fn data(mut self, off: usize, len: usize, ext: &'static str) -> Self {
        self.span = Some((off as u64, len as u64));
        self.ext = ext;
        self
    }
}

/// Signatures of files that have no business inside a picture.
fn sniff(b: &[u8]) -> Option<(&'static str, &'static str)> {
    let s: &[(&[u8], &str, &str)] = &[
        (b"PK\x03\x04", "zip", "ZIP archive (or an Office, EPUB or APK file)"),
        (b"Rar!\x1a\x07", "rar", "RAR archive"),
        (b"7z\xbc\xaf\x27\x1c", "7z", "7-Zip archive"),
        (b"%PDF-", "pdf", "PDF document"),
        (b"\x89PNG\r\n\x1a\n", "png", "PNG picture"),
        (b"\xff\xd8\xff", "jpg", "JPEG picture"),
        (b"GIF8", "gif", "GIF picture"),
        (b"\x1f\x8b\x08", "gz", "gzip-compressed data"),
        (b"BZh", "bz2", "bzip2-compressed data"),
        (b"\xfd7zXZ\0", "xz", "xz-compressed data"),
        (b"\x7fELF", "elf", "Linux program"),
        (b"\xcf\xfa\xed\xfe", "macho", "Mac program"),
        (b"MZ", "exe", "Windows program"),
        (b"-----BEGIN PGP", "asc", "PGP block"),
        (b"OggS", "ogg", "Ogg audio or video"),
        (b"ID3", "mp3", "MP3 audio"),
        (b"fLaC", "flac", "FLAC audio"),
        (b"RIFF", "riff", "RIFF file (WAV, AVI or WebP)"),
        (b"SQLite format 3\0", "sqlite", "SQLite database"),
    ];
    for (sig, ext, what) in s {
        if b.starts_with(sig) {
            if *ext == "exe" && !pe(b) {
                continue;
            }
            return Some((ext, what));
        }
    }
    if b.get(4..8) == Some(b"ftyp") {
        return Some(("mp4", "MP4 or MOV video"));
    }
    None
}
fn pe(b: &[u8]) -> bool {
    let Some(o) = b.get(0x3c..0x40).map(|x| u32::from_le_bytes(x.try_into().unwrap()) as usize) else { return false };
    b.get(o..o + 4) == Some(b"PE\0\0")
}
/// Strong signatures anywhere in the file (archives, documents, programs) with a sanity check,
/// so random compressed bytes rarely match. Returns (offset, ext, description).
fn embedded(b: &[u8], from: usize, to: usize) -> Vec<(usize, &'static str, &'static str)> {
    let mut out = vec![];
    let mut i = from;
    while i + 8 <= to.min(b.len()) && out.len() < 20 {
        let w = &b[i..];
        let hit = match w[0] {
            b'P' if w.starts_with(b"PK\x03\x04") => {
                // Local file header: version needed ≤ 6.3, a plausible name length.
                let ver = u16::from_le_bytes([w[4], w[5]]);
                let name = w.get(26..28).map(|x| u16::from_le_bytes([x[0], x[1]])).unwrap_or(0);
                (ver <= 63 && (1..512).contains(&name)).then_some(("zip", "ZIP archive (or an Office, EPUB or APK file)"))
            }
            b'R' if w.starts_with(b"Rar!\x1a\x07") => Some(("rar", "RAR archive")),
            b'7' if w.starts_with(b"7z\xbc\xaf\x27\x1c") => Some(("7z", "7-Zip archive")),
            b'%' if w.starts_with(b"%PDF-1.") || w.starts_with(b"%PDF-2.") => Some(("pdf", "PDF document")),
            0x7f if w.starts_with(b"\x7fELF") && matches!(w[4], 1 | 2) && matches!(w[5], 1 | 2) => Some(("elf", "Linux program")),
            0xcf if w.starts_with(b"\xcf\xfa\xed\xfe") => Some(("macho", "Mac program")),
            b'M' if w.starts_with(b"MZ") && pe(w) => Some(("exe", "Windows program")),
            b'-' if w.starts_with(b"-----BEGIN PGP") => Some(("asc", "PGP block")),
            b'S' if w.starts_with(b"SQLite format 3\0") => Some(("sqlite", "SQLite database")),
            _ => None,
        };
        if let Some((e, d)) = hit {
            out.push((i, e, d));
            i += 64;
        } else {
            i += 1;
        }
    }
    out
}
fn preview(b: &[u8]) -> String {
    let s: String = String::from_utf8_lossy(&b[..b.len().min(160)]).chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if b.len() > 160 { format!("{}…", s.trim()) } else { s.trim().to_string() }
}
fn printable(b: &[u8]) -> f64 {
    if b.is_empty() {
        return 0.;
    }
    b.iter().filter(|c| c.is_ascii_graphic() || **c == b' ' || **c == b'\n').count() as f64 / b.len() as f64
}

/// Classify bytes after the end of the picture.
fn trailing(b: &[u8], end: usize, f: &mut Vec<Finding>, mpf: bool, motion: bool) {
    if end >= b.len() {
        return;
    }
    let t = &b[end..];
    let n = t.len();
    if t.iter().all(|x| *x == 0 || *x == 0xFF) {
        f.push(Finding::new("info", format!("{} bytes of padding after the picture", n), "Only zero or 0xFF bytes: written by some cameras and editors.", 0.02));
        return;
    }
    let pos = |needle: &[u8]| t.windows(needle.len()).position(|w| w == needle);
    if motion {
        if let Some(p) = pos(b"ftyp").filter(|p| *p >= 4) {
            f.push(
                Finding::new("info", "Motion photo video", "A short video saved by the phone's camera after the picture (Google/Samsung motion photo). This is normal.", 0.02)
                    .data(end + p - 4, n - (p - 4), "mp4"),
            );
            return;
        }
    }
    if mpf && t.starts_with(&[0xFF, 0xD8]) {
        f.push(
            Finding::new("info", "Extra pictures stored by the camera", "Depth map, HDR gain map or preview images, listed in the picture's MPF index. This is normal for phone photos.", 0.03)
                .data(end, n, "jpg"),
        );
        return;
    }
    if let Some(v) = phone_vendor(&t[..t.len().min(16)]).filter(|_| printable(t) > 0.85) {
        f.push(Finding::new("info", format!("{v} camera settings after the picture"), format!("“{}”", preview(t)), 0.03).data(end, n, "txt"));
        return;
    }
    if t.windows(4).rev().take(64).any(|w| w == b"SEFT") {
        f.push(Finding::new("info", "Samsung camera data after the picture", "Samsung phones keep edit history and capture details here.", 0.05).data(end, n, "bin"));
        return;
    }
    let what = sniff(t).map(|(e, d)| (e, format!("It starts like a {d}.")));
    let (ext, detail) = what.unwrap_or(("bin", if printable(t) > 0.85 { format!("It reads as text: “{}”", preview(t)) } else { "Unrecognised data; it could be appended by a tool, or something hidden on purpose.".into() }));
    let weight = if ext != "bin" { 0.92 } else if n > 1024 { 0.75 } else { 0.5 };
    f.push(Finding::new("warning", format!("{} after the end of the picture", size(n)), detail, weight).data(end, n, ext));
}
/// A phone maker's name at the start of a block of camera data.
fn phone_vendor(b: &[u8]) -> Option<&'static str> {
    let s = String::from_utf8_lossy(b).to_lowercase();
    [("vivo", "vivo"), ("mtk", "MediaTek"), ("mediatek", "MediaTek"), ("oppo", "OPPO"), ("xiaomi", "Xiaomi"), ("huawei", "Huawei"), ("oneplus", "OnePlus"), ("realme", "realme"), ("honor", "Honor"), ("qualcomm", "Qualcomm"), ("qcom", "Qualcomm")]
        .iter()
        .find(|(k, _)| s.contains(k))
        .map(|x| x.1)
}
fn size(n: usize) -> String {
    if n >= 1 << 20 {
        format!("{:.1} MB", n as f64 / (1 << 20) as f64)
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.)
    } else {
        format!("{n} bytes")
    }
}

fn scan_jpeg(b: &[u8], f: &mut Vec<Finding>) {
    let (mut i, mut end, mut mpf, mut motion) = (2usize, None, false, false);
    let mut seen_app = std::collections::BTreeMap::<String, usize>::new();
    let mut unknown: Vec<Finding> = vec![];
    let mut vendor = None;
    while i + 2 <= b.len() {
        if b[i] != 0xFF {
            break;
        }
        let m = b[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        if m == 0xD9 {
            end = Some(i + 2);
            break;
        }
        if (0xD0..=0xD7).contains(&m) || m == 0x01 {
            i += 2;
            continue;
        }
        if i + 4 > b.len() {
            break;
        }
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        let seg = &b[(i + 4).min(b.len())..(i + 2 + len).min(b.len())];
        match m {
            0xE0..=0xEF => {
                let id = seg.iter().take(32).take_while(|c| **c != 0).map(|c| *c as char).collect::<String>();
                let known = match (m, id.as_str()) {
                    (0xE0, "JFIF") | (0xE0, "JFXX") => Some("JFIF header"),
                    (0xE1, "Exif") => Some("EXIF"),
                    (0xE1, x) if x.starts_with("http://ns.adobe.com/xap/1.0/") || x.starts_with("http://ns.adobe.com/xmp/extension/") => {
                        let s = String::from_utf8_lossy(seg);
                        motion |= s.contains("MotionPhoto") || s.contains("MicroVideo");
                        Some("XMP")
                    }
                    (0xE2, "ICC_PROFILE") => Some("colour profile"),
                    (0xE2, "MPF") => {
                        mpf = true;
                        Some("multi-picture index")
                    }
                    (0xEB, _) if seg.windows(4).any(|w| w == b"c2pa" || w == b"jumb") => Some("Content Credentials (C2PA)"),
                    (0xED, x) if x.starts_with("Photoshop 3.0") => Some("Photoshop/IPTC"),
                    (0xEE, x) if x.starts_with("Adobe") => Some("Adobe colour info"),
                    (0xEC, "Ducky") => Some("Photoshop save-for-web"),
                    _ => None,
                };
                if vendor.is_none() {
                    vendor = phone_vendor(&seg[..seg.len().min(64)]);
                }
                match known {
                    Some(k) => *seen_app.entry(k.to_string()).or_default() += seg.len(),
                    None => unknown.push(
                        Finding::new(
                            "notice",
                            format!("Unusual APP{} segment ({})", m - 0xE0, size(seg.len())),
                            if id.is_empty() { "No identifier.".to_string() } else { format!("Identifier “{}”.", preview(id.as_bytes())) },
                            0.3,
                        )
                        .data(i + 4, seg.len(), "bin"),
                    ),
                }
            }
            0xFE => {
                let txt = printable(seg) > 0.85;
                f.push(
                    Finding::new(
                        if txt && seg.len() < 512 { "info" } else { "notice" },
                        format!("Comment ({})", size(seg.len())),
                        if txt { format!("“{}”", preview(seg)) } else { "Binary data stored as a comment.".into() },
                        if txt && seg.len() < 512 { 0.05 } else { 0.45 },
                    )
                    .data(i + 4, seg.len(), if txt { "txt" } else { "bin" }),
                );
            }
            _ => {}
        }
        i += 2 + len;
        if m == 0xDA {
            while i + 1 < b.len() {
                if b[i] == 0xFF && b[i + 1] != 0 && !(0xD0..=0xD7).contains(&b[i + 1]) && b[i + 1] != 0xFF {
                    break;
                }
                i += 1;
            }
        }
    }
    // Phones (vivo, OPPO, Xiaomi, MediaTek-based models…) store camera tuning data in spare
    // APP segments. Report that once as normal instead of each segment as unusual.
    if let Some(v) = vendor {
        let total: usize = unknown.iter().map(|x| x.span.map(|s| s.1 as usize).unwrap_or(0)).sum();
        if !unknown.is_empty() {
            *seen_app.entry(format!("{v} camera tuning data")).or_default() += total;
        }
    } else {
        f.extend(unknown);
    }
    if !seen_app.is_empty() {
        let list = seen_app.iter().map(|(k, n)| format!("{k} ({})", size(*n))).collect::<Vec<_>>().join(", ");
        f.push(Finding::new("info", "Metadata", list, 0.));
    }
    match end {
        Some(e) => trailing(b, e, f, mpf, motion),
        None => f.push(Finding::new("notice", "The picture has no proper end marker", "Truncated or damaged file.", 0.1)),
    }
}

fn scan_png(b: &[u8], f: &mut Vec<Finding>) {
    const KNOWN: &[&[u8; 4]] = &[
        b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"cHRM", b"gAMA", b"iCCP", b"sBIT", b"sRGB", b"cICP", b"mDCV", b"cLLI", b"bKGD", b"hIST",
        b"pHYs", b"sPLT", b"eXIf", b"tIME", b"acTL", b"fcTL", b"fdAT", b"iDOT", b"caBX", b"vpAg", b"oFFs", b"sCAL", b"pCAL", b"gIFg",
    ];
    let mut i = 8;
    let mut end = None;
    let mut bad_crc = 0;
    while i + 12 <= b.len() {
        let len = u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as usize;
        let typ: [u8; 4] = b[i + 4..i + 8].try_into().unwrap();
        let Some(data) = b.get(i + 8..i + 8 + len) else { break };
        if let Some(c) = b.get(i + 8 + len..i + 12 + len) {
            if u32::from_be_bytes(c.try_into().unwrap()) != crc32(&b[i + 4..i + 8 + len]) {
                bad_crc += 1;
            }
        }
        let name = String::from_utf8_lossy(&typ).to_string();
        match &typ {
            b"IEND" => {
                end = Some(i + 12 + len);
                break;
            }
            b"tEXt" | b"iTXt" | b"zTXt" => {
                let key = data.iter().take_while(|c| **c != 0).map(|c| *c as char).collect::<String>();
                let rest = data.get(key.len() + 1..).unwrap_or(&[]);
                let body = if &typ == b"iTXt" {
                    // compression flag, method, language\0, translated keyword\0, text
                    let mut r = rest.get(2..).unwrap_or(&[]);
                    for _ in 0..2 {
                        let z = r.iter().position(|c| *c == 0).map(|p| p + 1).unwrap_or(r.len());
                        r = &r[z..];
                    }
                    if rest.first() == Some(&1) { &[][..] } else { r }
                } else if &typ == b"zTXt" {
                    &[][..]
                } else {
                    rest
                };
                let big = data.len() > 4096;
                let normal = ["XML:com.adobe.xmp", "Software", "Creation Time", "Comment", "Title", "Author", "Description", "Copyright", "Raw profile type exif", "Raw profile type iptc", "date:create", "date:modify", "date:timestamp", "parameters", "prompt", "workflow"]
                    .contains(&key.as_str());
                f.push(
                    Finding::new(
                        if big || !normal { "notice" } else { "info" },
                        format!("Text “{}” ({})", preview(key.as_bytes()), size(data.len())),
                        if body.is_empty() { "Compressed text.".into() } else { format!("“{}”", preview(body)) },
                        if big && !normal { 0.5 } else if !normal { 0.2 } else { 0.03 },
                    )
                    .data(i + 8, len, "txt"),
                );
            }
            t if KNOWN.contains(&t) => {}
            _ => {
                let private = typ[1].is_ascii_lowercase();
                f.push(
                    Finding::new(
                        "notice",
                        format!("Unknown chunk “{}” ({})", preview(name.as_bytes()), size(len)),
                        if private { "A private chunk some program added. Viewers skip it, so data can travel inside unseen." } else { "Not a standard PNG chunk." },
                        if len > 4096 { 0.6 } else { 0.3 },
                    )
                    .data(i + 8, len, sniff(data).map(|x| x.0).unwrap_or("bin")),
                );
            }
        }
        i += 12 + len;
    }
    if bad_crc > 0 {
        f.push(Finding::new("notice", format!("{bad_crc} chunk(s) with a wrong checksum"), "Edited by hand or damaged.", 0.25));
    }
    match end {
        Some(e) => trailing(b, e, f, false, false),
        None => f.push(Finding::new("notice", "The picture has no proper end chunk", "Truncated or damaged file.", 0.1)),
    }
}

fn scan_gif(b: &[u8], f: &mut Vec<Finding>) {
    let sub = |mut i: usize| -> Option<usize> {
        loop {
            let n = *b.get(i)? as usize;
            i += 1 + n;
            if n == 0 {
                return Some(i);
            }
        }
    };
    let mut i = 13;
    let flags = *b.get(10).unwrap_or(&0);
    if flags & 0x80 != 0 {
        i += 3 * (1 << ((flags & 7) + 1));
    }
    let mut end = None;
    while i < b.len() {
        match b[i] {
            0x3B => {
                end = Some(i + 1);
                break;
            }
            0x21 => {
                let label = *b.get(i + 1).unwrap_or(&0);
                let start = i + 2;
                let Some(next) = sub(start) else { break };
                if label == 0xFE {
                    let mut txt = vec![];
                    let mut k = start;
                    while let Some(&n) = b.get(k) {
                        if n == 0 {
                            break;
                        }
                        txt.extend_from_slice(b.get(k + 1..k + 1 + n as usize).unwrap_or(&[]));
                        k += 1 + n as usize;
                    }
                    f.push(Finding::new("info", format!("Comment ({})", size(txt.len())), format!("“{}”", preview(&txt)), if txt.len() > 2048 { 0.4 } else { 0.05 }).data(start, next - start, "txt"));
                } else if label == 0xFF {
                    let id = b.get(start + 1..start + 12).map(|x| String::from_utf8_lossy(x).to_string()).unwrap_or_default();
                    if !["NETSCAPE2.0", "ANIMEXTS1.0", "XMP DataXMP", "ICCRGBG1012", "MGK8BIM0000", "MGKIPTC0000"].contains(&id.as_str()) {
                        f.push(Finding::new("notice", format!("Unknown application block “{}”", preview(id.as_bytes())), format!("{} of data.", size(next - start)), 0.35).data(start, next - start, "bin"));
                    }
                }
                i = next;
            }
            0x2C => {
                let pf = *b.get(i + 9).unwrap_or(&0);
                let mut j = i + 10;
                if pf & 0x80 != 0 {
                    j += 3 * (1 << ((pf & 7) + 1));
                }
                let Some(next) = sub(j + 1) else { break };
                i = next;
            }
            _ => break,
        }
    }
    match end {
        Some(e) => trailing(b, e, f, false, false),
        None => f.push(Finding::new("notice", "The GIF has no proper end", "Truncated, damaged or non-standard.", 0.15)),
    }
}

fn scan_riff(b: &[u8], f: &mut Vec<Finding>) {
    let n = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize + 8;
    trailing(b, n + (n & 1), f, false, false);
}

/// Walk an MP4/MOV's top-level boxes without reading the media.
fn mp4(p: &Path, f: &mut Vec<Finding>) -> Result<(u64, Vec<String>)> {
    use std::io::{Read, Seek, SeekFrom};
    const KNOWN: &[&[u8; 4]] = &[b"ftyp", b"moov", b"mdat", b"free", b"skip", b"wide", b"meta", b"pdin", b"moof", b"mfra", b"sidx", b"styp", b"emsg", b"prft", b"udta", b"pnot", b"uuid", b"ssix"];
    let mut file = std::fs::File::open(p)?;
    let len = file.metadata()?.len();
    let mut at = 0u64;
    let mut boxes = vec![];
    while at + 8 <= len && boxes.len() < 4096 {
        let mut h = [0u8; 16];
        file.seek(SeekFrom::Start(at))?;
        let got = file.read(&mut h)?;
        if got < 8 {
            break;
        }
        let mut size = u32::from_be_bytes(h[0..4].try_into().unwrap()) as u64;
        let typ: [u8; 4] = h[4..8].try_into().unwrap();
        if !typ.iter().all(|c| c.is_ascii_graphic() || *c == b' ' || *c == 0xA9) {
            break;
        }
        if size == 1 && got >= 16 {
            size = u64::from_be_bytes(h[8..16].try_into().unwrap());
        } else if size == 0 {
            size = len - at;
        }
        if size < 8 || at + size > len {
            break;
        }
        let name = String::from_utf8_lossy(&typ).to_string();
        if !KNOWN.contains(&&typ) {
            f.push(Finding::new("notice", format!("Unknown box “{}” ({})", preview(name.as_bytes()), size_u(size)), "Players skip boxes they don't know, so data can ride along unseen.", if size > 65536 { 0.6 } else { 0.3 }).data(at as usize, size as usize, "bin"));
        } else if (&typ == b"free" || &typ == b"skip") && size > 4096 {
            let mut buf = vec![0u8; (size - 8).min(1 << 20) as usize];
            file.seek(SeekFrom::Start(at + 8))?;
            file.read_exact(&mut buf)?;
            if buf.iter().any(|x| *x != 0) {
                f.push(Finding::new("notice", format!("Filler box with content ({})", size_u(size)), "“free” boxes are normally empty space.", 0.4).data(at as usize + 8, size as usize - 8, sniff(&buf).map(|x| x.0).unwrap_or("bin")));
            }
        }
        boxes.push(name);
        at += size;
    }
    if at < len {
        let n = (len - at).min(64 << 20) as usize;
        let mut buf = vec![0u8; n];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut buf)?;
        let mut sub = vec![];
        trailing(&buf, 0, &mut sub, false, false);
        for mut x in sub {
            x.title = x.title.replace("picture", "video");
            x.span = Some((at, len - at));
            f.push(x);
        }
    }
    Ok((len, boxes))
}
fn size_u(n: u64) -> String {
    size(n as usize)
}

/// Chi-square attack (Westfeld & Pfitzmann): sequential LSB embedding evens out the counts
/// of each value pair (2k, 2k+1). Returns the highest probability over growing prefixes of
/// the picture in scan order (5% … 100%), and the prefix where it was found.
fn lsb_probability(im: &DynamicImage) -> (f64, f64) {
    let rgb = im.to_rgb8();
    let px = rgb.as_raw();
    let total = px.len();
    let mut best = (0., 0.);
    for frac in [0.05, 0.1, 0.25, 0.5, 1.0] {
        let n = ((total as f64 * frac) as usize).max(3);
        let mut h = [0u64; 256];
        for &v in &px[..n.min(total)] {
            h[v as usize] += 1;
        }
        let (mut chi, mut df) = (0f64, 0i32);
        for k in 0..128 {
            let e = (h[2 * k] + h[2 * k + 1]) as f64 / 2.;
            if e < 5. {
                continue;
            }
            chi += (h[2 * k] as f64 - e).powi(2) / e;
            df += 1;
        }
        if df < 8 {
            continue;
        }
        let p = gamma_q((df - 1) as f64 / 2., chi / 2.);
        if p > best.0 {
            best = (p, frac);
        }
    }
    best
}
fn ln_gamma(x: f64) -> f64 {
    let g = [76.18009172947146, -86.50532032941677, 24.01409824083091, -1.231739572450155, 0.1208650973866179e-2, -0.5395239384953e-5];
    let mut y = x;
    let t = x + 5.5;
    let t = t - (x + 0.5) * t.ln();
    let mut s = 1.000000000190015;
    for c in g {
        y += 1.;
        s += c / y;
    }
    -t + (2.5066282746310005 * s / x).ln()
}
/// Upper regularised incomplete gamma Q(a, x).
fn gamma_q(a: f64, x: f64) -> f64 {
    if x <= 0. {
        return 1.;
    }
    if x < a + 1. {
        let (mut ap, mut sum) = (a, 1. / a);
        let mut del = sum;
        for _ in 0..500 {
            ap += 1.;
            del *= x / ap;
            sum += del;
            if del.abs() < sum.abs() * 1e-12 {
                break;
            }
        }
        1. - sum * (-x + a * x.ln() - ln_gamma(a)).exp()
    } else {
        let mut b = x + 1. - a;
        let mut c = 1. / 1e-300;
        let mut d = 1. / b;
        let mut h = d;
        for i in 1..500 {
            let an = -(i as f64) * (i as f64 - a);
            b += 2.;
            d = an * d + b;
            if d.abs() < 1e-300 {
                d = 1e-300;
            }
            c = b + an / c;
            if c.abs() < 1e-300 {
                c = 1e-300;
            }
            d = 1. / d;
            let del = d * c;
            h *= del;
            if (del - 1.).abs() < 1e-12 {
                break;
            }
        }
        (-x + a * x.ln() - ln_gamma(a)).exp() * h
    }
}

/// Inspect one file. Reads it, never changes it.
pub fn inspect(p: &Path, assets: &Path) -> Result<Value> {
    let meta = std::fs::metadata(p).with_context(|| format!("Couldn't open {}", p.display()))?;
    let mut f = vec![];
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let kind;
    let mut scanned = "the whole file";
    let mut lsb = Value::Null;
    if matches!(ext.as_str(), "mp4" | "mov" | "m4v" | "3gp") {
        kind = "MP4/MOV video";
        let (_, boxes) = mp4(p, &mut f)?;
        f.push(Finding::new("info", "Structure", boxes.iter().take(24).cloned().collect::<Vec<_>>().join(" · "), 0.));
        scanned = "the container structure (the video frames themselves aren't decoded)";
    } else if meta.len() > 512 << 20 {
        return Err(anyhow!("Inspecting is limited to files up to 512 MB, or MP4/MOV videos."));
    } else {
        let b = std::fs::read(p)?;
        kind = if b.starts_with(&[0xFF, 0xD8]) {
            scan_jpeg(&b, &mut f);
            "JPEG"
        } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
            scan_png(&b, &mut f);
            "PNG"
        } else if b.starts_with(b"GIF8") {
            scan_gif(&b, &mut f);
            "GIF"
        } else if b.starts_with(b"RIFF") && b.len() >= 12 {
            scan_riff(&b, &mut f);
            if &b[8..12] == b"WEBP" { "WebP" } else { "RIFF" }
        } else {
            "file"
        };
        // Programs, archives and documents inside the file but outside anything already reported.
        let reported: Vec<(u64, u64)> = f.iter().filter_map(|x| x.span).collect();
        for (off, e, d) in embedded(&b, 1, b.len()) {
            if reported.iter().any(|(s, l)| (off as u64) >= *s && (off as u64) < s + l) {
                continue;
            }
            f.push(Finding::new("warning", format!("{d} inside the file"), format!("Found at byte {off}, in the middle of the picture's data."), 0.85).data(off, b.len() - off, e));
        }
        // Pixel-level check, only meaningful for lossless pictures.
        if matches!(kind, "PNG") || matches!(ext.as_str(), "bmp" | "tif" | "tiff") {
            if let Ok(im) = crate::media::read_image(p, assets) {
                let (prob, frac) = lsb_probability(&im);
                lsb = json!({"probability": prob, "prefix": frac});
                if prob > 0.5 {
                    f.push(Finding::new(
                        if prob > 0.95 { "warning" } else { "notice" },
                        format!("Pixel colours look evened out ({:.0}% likely)", prob * 100.),
                        format!("The lowest bit of the colour values is unusually balanced in the first {:.0}% of the picture, a sign of LSB hiding. Flat graphics and some editors can also cause this.", frac * 100.),
                        prob * 0.9,
                    ));
                } else {
                    f.push(Finding::new("info", "Pixel check: nothing unusual", format!("Chi-square test on the lowest colour bit: {:.1}% likely.", prob * 100.), 0.));
                }
            }
        }
    }
    let likelihood = f.iter().map(|x| x.weight).fold(0.02f64, f64::max);
    let verdict = match likelihood {
        x if x >= 0.85 => "Hidden content found",
        x if x >= 0.5 => "Something unusual: worth a look",
        x if x >= 0.2 => "Probably nothing, a few oddities",
        _ => "Nothing hidden found",
    };
    f.sort_by(|a, b| b.weight.partial_cmp(&a.weight).unwrap_or(std::cmp::Ordering::Equal));
    Ok(json!({
        "kind": kind,
        "size": meta.len(),
        "scanned": scanned,
        "likelihood": likelihood,
        "verdict": verdict,
        "lsb": lsb,
        "limits": "Finds appended and embedded data, unusual chunks and evened-out pixel bits. It can't see hiding done inside JPEG compression (steghide, F5, OutGuess) or encrypted data spread through video frames.",
        "findings": f.iter().map(|x| json!({
            "level": x.level, "title": x.title, "detail": x.detail,
            "offset": x.span.map(|s| s.0), "length": x.span.map(|s| s.1), "ext": x.ext,
        })).collect::<Vec<_>>(),
    }))
}

/// Copy `length` bytes at `offset` of `p` into a new file in `dir`.
pub fn extract(p: &Path, offset: u64, length: u64, ext: &str, dir: &Path) -> Result<PathBuf> {
    use std::io::{Read, Seek, SeekFrom, Write};
    if !dir.is_dir() {
        return Err(anyhow!("Choose an existing folder"));
    }
    let len = std::fs::metadata(p)?.len();
    if offset >= len || length == 0 || offset + length > len || length > 2 << 30 {
        return Err(anyhow!("That part of the file is out of range"));
    }
    let ext: String = ext.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect();
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let mut src = std::fs::File::open(p)?;
    src.seek(SeekFrom::Start(offset))?;
    for n in 1..1000 {
        let name = if n == 1 { format!("{stem} hidden @{offset}.{ext}") } else { format!("{stem} hidden @{offset} {n}.{ext}") };
        let q = dir.join(name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&q) {
            Ok(mut out) => {
                std::io::copy(&mut (&mut src).take(length), &mut out)?;
                out.flush()?;
                return Ok(q);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(anyhow!("Couldn't name the extracted file"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tiny_png() -> Vec<u8> {
        let im = DynamicImage::ImageRgb8(image::RgbImage::from_fn(64, 64, |x, y| image::Rgb([(x * 4) as u8, (y * 4) as u8, ((x * y) % 251) as u8])));
        super::png(&im).unwrap()
    }
    #[test]
    fn finds_appended_zip_and_ignores_clean_files() {
        let d = tempfile::tempdir().unwrap();
        let clean = d.path().join("a.png");
        std::fs::write(&clean, tiny_png()).unwrap();
        let r = inspect(&clean, d.path()).unwrap();
        assert_eq!(r["verdict"], "Nothing hidden found", "{r}");
        let mut b = tiny_png();
        let at = b.len();
        b.extend_from_slice(b"PK\x03\x04\x14\x00\x00\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x08\x00\x00\x00secret.txt");
        let bad = d.path().join("b.png");
        std::fs::write(&bad, &b).unwrap();
        let r = inspect(&bad, d.path()).unwrap();
        assert_eq!(r["verdict"], "Hidden content found", "{r}");
        let hit = &r["findings"][0];
        assert_eq!(hit["ext"], "zip");
        assert_eq!(hit["offset"], at as u64);
        let out = extract(&bad, at as u64, hit["length"].as_u64().unwrap(), "zip", d.path()).unwrap();
        assert!(std::fs::read(out).unwrap().starts_with(b"PK\x03\x04"));
    }
    #[test]
    fn video_boxes_and_appended_data() {
        let d = tempfile::tempdir().unwrap();
        let bx = |t: &[u8], body: &[u8]| [&((body.len() + 8) as u32).to_be_bytes()[..], t, body].concat();
        let mut v = [bx(b"ftyp", b"isom\0\0\0\x01isom"), bx(b"moov", &[0; 32]), bx(b"mdat", &[7; 100])].concat();
        let p = d.path().join("clip.mp4");
        std::fs::write(&p, &v).unwrap();
        assert_eq!(inspect(&p, d.path()).unwrap()["verdict"], "Nothing hidden found");
        let at = v.len() as u64;
        v.extend_from_slice(b"%PDF-1.7 hidden document");
        std::fs::write(&p, &v).unwrap();
        let r = inspect(&p, d.path()).unwrap();
        assert_eq!(r["verdict"], "Hidden content found", "{r}");
        assert_eq!(r["findings"][0]["offset"], at);
        assert_eq!(r["findings"][0]["ext"], "pdf");
    }
    #[test]
    fn lsb_test_flags_sequential_embedding() {
        // A natural-ish gradient with noise, then the same with random bits written into every LSB.
        let mut seed = 7u32;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        // Photo-like: a gamma tone curve over a soft gradient, plus sensor-style noise.
        let mut noise = 99u32;
        let base = image::RgbImage::from_fn(256, 256, |x, y| {
            let mut v = |k: f32| {
                noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
                let n = ((noise >> 24) as f32 / 255. - 0.5) * 6.;
                let t = ((x as f32 + y as f32 * k) / (256. * (1. + k))).clamp(0., 1.);
                (255. * t.powf(2.2) + n).clamp(0., 255.) as u8
            };
            image::Rgb([v(0.5), v(1.), v(2.)])
        });
        let (clean, _) = lsb_probability(&DynamicImage::ImageRgb8(base.clone()));
        let mut stego = base;
        for p in stego.pixels_mut() {
            for c in 0..3 {
                p[c] = (p[c] & !1) | (rnd() & 1) as u8;
            }
        }
        let (hidden, _) = lsb_probability(&DynamicImage::ImageRgb8(stego));
        assert!(clean < 0.2, "clean {clean}");
        assert!(hidden > 0.9, "hidden {hidden}");
    }
    #[test]
    fn exif_survives_into_the_copy_with_orientation_reset() {
        // TIFF header (II), IFD0 with orientation = 6 and a next-IFD pointer of 26.
        let mut tiff = b"II*\0\x08\0\0\0".to_vec();
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0]);
        tiff.extend_from_slice(&26u32.to_le_bytes());
        let jpeg = attach_exif(&[0xFF, 0xD8, 0xFF, 0xD9], &tiff);
        let back = exif_for_copy(&jpeg).unwrap();
        assert_eq!(&back[18..20], &[1, 0]);
        assert_eq!(&back[22..26], &[0, 0, 0, 0]);
        let png = attach_exif(&tiny_png(), &back);
        assert_eq!(exif_for_copy(&png).unwrap(), back);
        assert!(image::load_from_memory(&png).is_ok());
    }
    /// TAGS_PROBE_AI=photo.jpg TAGS_OUT=dir cargo test --release probe_ai -- --ignored --nocapture
    #[test]
    #[ignore]
    #[cfg(feature = "ai")]
    fn probe_ai() {
        let im = image::open(std::env::var("TAGS_PROBE_AI").unwrap()).unwrap();
        let out = PathBuf::from(std::env::var("TAGS_OUT").unwrap());
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        for scale in [1, 2, 4] {
            let t = std::time::Instant::now();
            let e = match enhance(&assets, &im, scale) {
                Ok(e) => e,
                Err(e) => {
                    println!("enhance x{scale}: {e}");
                    continue;
                }
            };
            println!("enhance x{scale}: {}x{} -> {}x{} in {:.2?}", im.width(), im.height(), e.width(), e.height(), t.elapsed());
            e.save(out.join(format!("enh{scale}.png"))).unwrap();
        }
        let t = std::time::Instant::now();
        let c = cutout(&assets, &im).unwrap();
        println!("cutout {:.2?}", t.elapsed());
        c.save(out.join("cut.png")).unwrap();
    }
    /// TAGS_PROBE=list.txt cargo test --release probe_inspect -- --ignored --nocapture
    #[test]
    #[ignore]
    fn probe_inspect() {
        let list = std::fs::read_to_string(std::env::var("TAGS_PROBE").unwrap()).unwrap();
        for p in list.lines() {
            match inspect(Path::new(p), Path::new("assets")) {
                Ok(r) => {
                    let odd: Vec<String> = r["findings"].as_array().unwrap().iter().filter(|f| f["level"] != "info").map(|f| f["title"].as_str().unwrap().to_string()).collect();
                    println!("{:.2} {:<34} {} | {}", r["likelihood"].as_f64().unwrap(), r["verdict"].as_str().unwrap(), Path::new(p).file_name().unwrap().to_string_lossy(), odd.join("; "));
                }
                Err(e) => println!("ERR  {p}: {e}"),
            }
        }
    }
    #[test]
    #[cfg(feature = "ai")]
    fn enhance_plan_bounds_the_work_for_any_size() {
        use super::ml::{plan, WORK_PIXELS};
        // Small: worked on at full size, the model's own ×4 halved to ×2.
        assert_eq!(plan(500, 400, 2).unwrap(), ((500, 400), 2, (1000, 800)));
        // 12 MP photo, same size: worked on at half size, model output ×2 = original size.
        let ((w, h), k, out) = plan(4000, 3000, 1).unwrap();
        assert!((w as f64 * h as f64) <= WORK_PIXELS * 1.01);
        assert_eq!((k, out), (2, (4000, 3000)));
        // 12 MP ×2: half size ×4.
        assert_eq!(plan(4000, 3000, 2).unwrap().1, 4);
        // Too big a result is refused with a reason.
        assert!(plan(6000, 4000, 4).is_err());
    }
    /// Loads ONNX Runtime, whose teardown aborts the test process at exit (the app skips that
    /// step; tests can't), so it runs on request:
    /// cargo test --release stop_interrupts_enhance -- --ignored
    #[test]
    #[ignore]
    #[cfg(feature = "ai")]
    fn stop_interrupts_enhance() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        if !available(&assets)["enhance"].as_bool().unwrap_or(false) {
            return;
        }
        let im = DynamicImage::ImageRgb8(image::RgbImage::from_fn(1600, 1200, |x, y| image::Rgb([(x % 255) as u8, (y % 255) as u8, 90])));
        let a = assets.clone();
        let t = std::thread::spawn(move || enhance(&a, &im, 1));
        let t0 = std::time::Instant::now();
        while progress()["done"].as_u64().unwrap_or(0) < 2 && t0.elapsed().as_secs() < 30 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(progress()["running"].as_bool().unwrap());
        assert!(progress()["total"].as_u64().unwrap() > 100);
        assert!(stop());
        let t1 = std::time::Instant::now();
        let r = t.join().unwrap();
        assert_eq!(r.unwrap_err().to_string(), STOPPED);
        assert!(t1.elapsed().as_millis() < 1500, "stopped in {:?}", t1.elapsed());
        assert_eq!(progress()["running"], false);
    }
    #[test]
    fn saving_never_replaces_a_file() {
        let d = tempfile::tempdir().unwrap();
        let orig = d.path().join("IMG_1.jpg");
        std::fs::write(&orig, b"original").unwrap();
        let a = save_beside(&orig, b"one", "jpg", "edited").unwrap();
        let b = save_beside(&orig, b"two", "jpg", "edited").unwrap();
        assert_eq!(a.file_name().unwrap(), "IMG_1 (edited).jpg");
        assert_eq!(b.file_name().unwrap(), "IMG_1 (edited 2).jpg");
        assert_eq!(std::fs::read(&orig).unwrap(), b"original");
    }
}
