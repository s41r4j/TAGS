//! The photo editor's server side (the hidden-content check is in stego.rs).
//!
//! * AI tools, run only when the user clicks them: Enhance (Real-ESRGAN General x4v3) and
//!   Remove background (BiRefNet-lite).
//! * Saving an edit as a new file beside the original. The original is never written to.
use anyhow::{anyhow, Context, Result};
use image::DynamicImage;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const ESRGAN: &str = "real_esrgan_general_x4v3.onnx";
pub const BIREFNET: &str = "birefnet_lite.onnx";
/// Remove background's model isn't in the packages (it would make every download 224 MB
/// larger for a tool many never use): it is fetched the first time it's used (`models::CUTOUT`)
/// and kept in the data folder.
#[cfg_attr(not(feature = "ai"), allow(dead_code))]
fn model_path(assets: &Path, file: &str) -> PathBuf {
    crate::models::path(assets, file)
}

/// Which AI tools can run, and whether Remove background needs its download first.
pub fn available(assets: &Path) -> Value {
    let ai = cfg!(feature = "ai") && crate::ai::runtime_present(assets);
    let cut_here = model_path(assets, BIREFNET).is_file();
    json!({"enhance": ai && model_path(assets, ESRGAN).is_file(), "cutout": ai,
        "cutout_download": if ai && !cut_here { crate::models::CUTOUT.bytes() } else { 0 }})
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
        let f = &crate::models::CUTOUT.files[0];
        let dest = crate::models::dir().join(f.name);
        *JOB.lock().unwrap_or_else(|e| e.into_inner()) = Some(Job {
            kind: "download",
            total: (f.bytes >> 20) as u32,
            started: Some(std::time::Instant::now()),
            ..Default::default()
        });
        let r = crate::net::download(f.url, &dest, f.bytes, f.sha256, |done, _| {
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
                    // A picture smaller than a tile is padded with its own edge pixels, not
                    // black: the model darkens the border it sees next to black padding.
                    for ty in 0..T {
                        for tx in 0..T {
                            let p = src.get_pixel((x0 + tx).min(w - 1), (y0 + ty).min(h - 1));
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

pub fn remember_saved(p: &Path) {
    if let Ok(mut v) = SAVED.lock() {
        v.push(p.to_path_buf());
    }
}
/// The folder an edit of `original` is saved in: its own, or ~/Pictures/Tags edits when that
/// is inside a library package or can't be written.
pub fn save_dir(original: &Path) -> Result<PathBuf> {
    if let Some(d) = original.parent().filter(|_| !in_library_package(original)) {
        let probe = d.join(format!(".tags-write-test-{}", std::process::id()));
        if std::fs::write(&probe, b"").is_ok() {
            let _ = std::fs::remove_file(&probe);
            return Ok(d.to_path_buf());
        }
    }
    let d = fallback_dir();
    std::fs::create_dir_all(&d)?;
    Ok(d)
}
/// Move a finished file (in the folder `save_dir` gave) to the first free
/// "name (suffix).ext" there. Never replaces an existing file.
pub fn move_beside(original: &Path, file: &Path, ext: &str, suffix: &str) -> Result<PathBuf> {
    let stem = original.file_stem().and_then(|s| s.to_str()).unwrap_or("Video");
    let d = file.parent().context("No folder")?;
    for n in 1..1000 {
        let name = if n == 1 { format!("{stem} ({suffix}).{ext}") } else { format!("{stem} ({suffix} {n}).{ext}") };
        let p = d.join(name);
        // Hard-link then unlink: fails instead of replacing when the name is taken.
        match std::fs::hard_link(file, &p) {
            Ok(()) => {
                let _ = std::fs::remove_file(file);
                return Ok(p);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) if !p.exists() => {
                // A file system without hard links.
                std::fs::rename(file, &p)?;
                return Ok(p);
            }
            Err(_) => continue,
        }
    }
    Err(anyhow!("Couldn't find a free name"))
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

#[cfg(test)]
mod tests {
    use super::*;
    fn tiny_png() -> Vec<u8> {
        let im = DynamicImage::ImageRgb8(image::RgbImage::from_fn(64, 64, |x, y| image::Rgb([(x * 4) as u8, (y * 4) as u8, ((x * y) % 251) as u8])));
        super::png(&im).unwrap()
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
