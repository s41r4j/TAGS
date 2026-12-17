//! The video editor's server side: it turns an edit recipe (clips, trims, speed, volume,
//! frame, colour, crossfades, cover) into one FFmpeg run and saves the result as a new MP4
//! next to the first clip ("name (edited).mp4"), keeping its date and place. The originals
//! are only read.
//!
//! The recipe is the same JSON on desktop and Android (see `Recipe`). Colour uses the photo
//! editor's own maths (ui/editor.js `colourPlan`, ported below and checked against it), baked
//! into a 3D LUT; blur, sharpening, vignette and grain use FFmpeg filters tuned to match.
//!
//! The H.264 encoder is the system's: VideoToolbox on macOS, Media Foundation on Windows,
//! OpenH264 on Linux (see scripts/build_ffmpeg.sh), with FFmpeg's own MPEG-4 as the fallback.

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Mutex;

pub const RECIPE_VERSION: u32 = 1;
/// Pictures added as clips last this long unless trimmed.
pub const STILL_SECONDS: f64 = 3.0;

#[derive(Deserialize, Debug, Clone)]
#[serde(default)]
pub struct Clip {
    /// The library item (content hash); desktop resolves it to its file.
    pub hash: String,
    /// "video" or "image".
    pub kind: String,
    /// Trim, in seconds of the source (a picture: 0 to its length on screen).
    #[serde(rename = "in")]
    pub start: f64,
    #[serde(rename = "out")]
    pub end: f64,
    /// 0.25 to 4.
    pub speed: f64,
    /// 0 (muted) to 2.
    pub volume: f64,
}
impl Default for Clip {
    fn default() -> Self {
        Clip { hash: String::new(), kind: "video".into(), start: 0., end: STILL_SECONDS, speed: 1., volume: 1. }
    }
}
impl Clip {
    /// Length in the finished video.
    pub fn length(&self) -> f64 {
        ((self.end - self.start) / self.speed.clamp(0.25, 4.)).max(0.)
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default)]
pub struct Recipe {
    pub v: u32,
    pub clips: Vec<Clip>,
    /// "original", "9:16", "1:1", "4:5", "16:9" or "4:3".
    pub aspect: String,
    /// "fill" crops to the frame, "fit" adds black bars.
    pub fit: String,
    /// Quarter turns clockwise: 0–3.
    pub rotate: u32,
    pub filter: String,
    pub adj: HashMap<String, f64>,
    /// "none" or "crossfade" between every pair of clips.
    pub transition: String,
    /// Crossfade length in seconds.
    pub fade: f64,
    /// Seconds into the finished video for the cover picture; negative for none.
    pub cover: f64,
    /// Short side of the output in pixels at most (keeps the first clip's when smaller).
    pub size: u32,
    /// Mute everything.
    pub mute: bool,
}
impl Default for Recipe {
    fn default() -> Self {
        Recipe {
            v: RECIPE_VERSION,
            clips: vec![],
            aspect: "original".into(),
            fit: "fill".into(),
            rotate: 0,
            filter: "none".into(),
            adj: HashMap::new(),
            transition: "none".into(),
            fade: 0.5,
            cover: -1.,
            size: 1080,
            mute: false,
        }
    }
}
impl Recipe {
    /// The crossfade used, shortened so no clip is shorter than two of them.
    pub fn fade(&self) -> f64 {
        if self.transition != "crossfade" || self.clips.len() < 2 {
            return 0.;
        }
        let shortest = self.clips.iter().map(Clip::length).fold(f64::MAX, f64::min);
        self.fade.clamp(0.1, 2.).min(shortest / 2.).max(0.)
    }
    pub fn length(&self) -> f64 {
        let total: f64 = self.clips.iter().map(Clip::length).sum();
        total - self.fade() * self.clips.len().saturating_sub(1) as f64
    }
}

/* ---------- the photo editor's colour maths ---------- */

/// `ADJUST` in ui/editor.js: name, low, high.
const ADJUST: [(&str, f64, f64); 12] = [
    ("exposure", -100., 100.),
    ("brightness", -100., 100.),
    ("contrast", -100., 100.),
    ("highlights", -100., 100.),
    ("shadows", -100., 100.),
    ("saturation", -100., 100.),
    ("warmth", -100., 100.),
    ("tint", -100., 100.),
    ("sharpness", 0., 100.),
    ("blur", 0., 100.),
    ("grain", 0., 100.),
    ("vignette", 0., 100.),
];
/// `FILTERS` in ui/editor.js: adjustments, mono, sepia.
fn filter(name: &str) -> (&'static [(&'static str, f64)], f64, f64) {
    match name {
        "vivid" => (&[("saturation", 35.), ("contrast", 15.)], 0., 0.),
        "warm" => (&[("warmth", 35.), ("saturation", 5.)], 0., 0.),
        "cool" => (&[("warmth", -35.), ("tint", -5.)], 0., 0.),
        "chrome" => (&[("contrast", 20.), ("saturation", 15.), ("highlights", -15.)], 0., 0.),
        "drama" => (&[("contrast", 35.), ("shadows", 20.), ("highlights", -30.), ("saturation", -10.), ("vignette", 25.)], 0., 0.),
        "fade" => (&[("contrast", -25.), ("shadows", 25.), ("saturation", -20.)], 0., 0.),
        "matte" => (&[("shadows", 30.), ("contrast", -10.), ("saturation", -10.)], 0., 0.),
        "vintage" => (&[("contrast", -10.), ("warmth", 20.), ("vignette", 30.), ("grain", 20.)], 0., 0.35),
        "sepia" => (&[], 0., 1.),
        "mono" => (&[("contrast", 10.)], 1., 0.),
        "noir" => (&[("contrast", 45.), ("exposure", -10.), ("vignette", 35.)], 1., 0.),
        _ => (&[], 0., 0.),
    }
}
/// `effective()`: adjustments plus the filter's, each −1…1 (0…1 for the one-sided ones).
pub fn effective(r: &Recipe) -> HashMap<&'static str, f64> {
    let (fadj, mono, sepia) = filter(&r.filter);
    let mut v = HashMap::new();
    for (k, lo, hi) in ADJUST {
        let f = fadj.iter().find(|(n, _)| *n == k).map(|x| x.1).unwrap_or(0.);
        v.insert(k, (r.adj.get(k).copied().unwrap_or(0.) + f).clamp(lo, hi) / 100.);
    }
    v.insert("mono", mono);
    v.insert("sepia", sepia);
    v
}
fn to_lin(x: f64) -> f64 {
    if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
}
fn to_srgb(x: f64) -> f64 {
    if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1. / 2.4) - 0.055 }
}
/// `colourPlan()`: one 256-entry table per channel, then a 3×3 matrix.
pub fn colour_plan(v: &HashMap<&str, f64>) -> ([[u8; 256]; 3], [f64; 9]) {
    let g = |k: &str| v.get(k).copied().unwrap_or(0.);
    let gain = [1. + 0.22 * g("warmth") + 0.08 * g("tint"), 1. - 0.18 * g("tint"), 1. - 0.22 * g("warmth") + 0.08 * g("tint")];
    let ev = 2f64.powf(g("exposure") * 2.);
    let gamma = 2f64.powf(-g("brightness") * 0.8);
    let c = g("contrast");
    let mut luts = [[0u8; 256]; 3];
    for (ch, gn) in gain.iter().enumerate() {
        for (i, out) in luts[ch].iter_mut().enumerate() {
            let mut x = to_srgb((to_lin(i as f64 / 255.) * ev * gn).min(1.));
            x = x.powf(gamma);
            x += g("shadows") * 1.5 * x * (1. - x) * (1. - x);
            x += g("highlights") * 1.5 * x * x * (1. - x);
            x = (x - 0.5) * (if c >= 0. { 1. + c * 1.2 } else { 1. + c * 0.8 }) + 0.5;
            // JS Math.round: halves go up.
            *out = (x.clamp(0., 1.) * 255. + 0.5).floor() as u8;
        }
    }
    let s = 1. + g("saturation");
    let (lr, lg, lb) = (0.2126, 0.7152, 0.0722);
    let mut m = [
        lr * (1. - s) + s, lg * (1. - s), lb * (1. - s),
        lr * (1. - s), lg * (1. - s) + s, lb * (1. - s),
        lr * (1. - s), lg * (1. - s), lb * (1. - s) + s,
    ];
    let mix = |a: [f64; 9], b: [f64; 9], t: f64| -> [f64; 9] { std::array::from_fn(|i| a[i] * (1. - t) + b[i] * t) };
    let mul = |a: [f64; 9], b: [f64; 9]| -> [f64; 9] {
        std::array::from_fn(|i| {
            let (r, c) = (i / 3, i % 3);
            a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c]
        })
    };
    const I: [f64; 9] = [1., 0., 0., 0., 1., 0., 0., 0., 1.];
    if g("mono") != 0. {
        m = mul(mix(I, [lr, lg, lb, lr, lg, lb, lr, lg, lb], g("mono")), m);
    }
    if g("sepia") != 0. {
        m = mul(mix(I, [0.393, 0.769, 0.189, 0.349, 0.686, 0.168, 0.272, 0.534, 0.131], g("sepia")), m);
    }
    (luts, m)
}
/// The colour plan as a 33-point .cube LUT for FFmpeg's lut3d; `None` when it changes nothing.
pub fn cube(v: &HashMap<&str, f64>) -> Option<String> {
    let (luts, m) = colour_plan(v);
    let flat = luts.iter().all(|t| t.iter().enumerate().all(|(i, &x)| x as usize == i))
        && m.iter().zip([1., 0., 0., 0., 1., 0., 0., 0., 1.]).all(|(a, b)| (a - b).abs() < 1e-9);
    if flat {
        return None;
    }
    const N: usize = 33;
    let lerp = |t: &[u8; 256], x: f64| {
        let i = (x.floor() as usize).min(254);
        let f = x - i as f64;
        t[i] as f64 * (1. - f) + t[i + 1] as f64 * f
    };
    let mut s = format!("TITLE \"Tags\"\nLUT_3D_SIZE {N}\n");
    for b in 0..N {
        for g in 0..N {
            for r in 0..N {
                let at = |k: usize| k as f64 * 255. / (N - 1) as f64;
                let (x, y, z) = (lerp(&luts[0], at(r)), lerp(&luts[1], at(g)), lerp(&luts[2], at(b)));
                let o = [m[0] * x + m[1] * y + m[2] * z, m[3] * x + m[4] * y + m[5] * z, m[6] * x + m[7] * y + m[8] * z];
                s += &format!("{:.6} {:.6} {:.6}\n", (o[0] / 255.).clamp(0., 1.), (o[1] / 255.).clamp(0., 1.), (o[2] / 255.).clamp(0., 1.));
            }
        }
    }
    Some(s)
}
/// The photo editor's vignette (`develop()`), as a grey picture to multiply with.
fn vignette_mask(w: u32, h: u32, amount: f64) -> image::GrayImage {
    let (cx, cy) = (w as f64 / 2., h as f64 / 2.);
    let r0 = cx.hypot(cy);
    image::GrayImage::from_fn(w, h, |x, y| {
        let r = (x as f64 - cx).hypot(y as f64 - cy) / r0;
        let t = ((r - 0.4) / 0.6).clamp(0., 1.);
        let f = 1. - amount * 0.8 * t * t * (3. - 2. * t);
        image::Luma([(f * 255.).round() as u8])
    })
}

/* ---------- sources ---------- */

/// What the export needs to know about a clip's file.
#[derive(Debug, Clone)]
pub struct Source {
    pub path: PathBuf,
    /// Shown size (after the file's rotation).
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub audio: bool,
    pub duration: f64,
}

pub fn probe(ffprobe: &Path, p: &Path) -> Result<Source> {
    let mut cmd = crate::config::command(ffprobe);
    cmd.args(["-v", "error", "-print_format", "json", "-show_streams", "-show_format"]).arg(p);
    let out = crate::media::command_output(cmd, 30, 4 << 20)?;
    let v: Value = serde_json::from_slice(&out).context("ffprobe")?;
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_i64() != Some(1))
        .context("No picture in this file")?;
    let (mut w, mut h) = (video["width"].as_u64().unwrap_or(0) as u32, video["height"].as_u64().unwrap_or(0) as u32);
    let rot = video["side_data_list"]
        .as_array()
        .and_then(|l| l.iter().find_map(|d| d["rotation"].as_f64()))
        .or_else(|| video["tags"]["rotate"].as_str().and_then(|r| r.parse().ok()))
        .unwrap_or(0.);
    if (rot.abs() as i64) % 180 == 90 {
        std::mem::swap(&mut w, &mut h);
    }
    let rate = |k: &str| {
        let s = video[k].as_str().unwrap_or("0/1");
        let (a, b) = s.split_once('/').unwrap_or((s, "1"));
        a.parse::<f64>().unwrap_or(0.) / b.parse::<f64>().unwrap_or(1.).max(1e-9)
    };
    // A variable-rate clip (phones in low light) averages an odd rate, e.g. 21.8: export it at
    // its nominal rate (r_frame_rate, 30) so no frame falls between the output's frames.
    let (avg, nominal) = (rate("avg_frame_rate"), rate("r_frame_rate"));
    let fps = if (1.0..=120.).contains(&nominal) && nominal >= avg * 0.99 { Some(nominal) } else { None }
        .into_iter()
        .chain([avg, nominal])
        .find(|f| (1.0..=240.).contains(f))
        .unwrap_or(30.);
    let duration = v["format"]["duration"].as_str().and_then(|d| d.parse().ok()).unwrap_or(0.);
    Ok(Source { path: p.to_path_buf(), width: w, height: h, fps, audio: streams.iter().any(|s| s["codec_type"] == "audio"), duration })
}

/* ---------- the FFmpeg run ---------- */

/// Output size: the frame's shape at `size` on the short side (never more than the first
/// clip has), even numbers, at most 3840 on the long side.
pub fn frame_size(r: &Recipe, first: (u32, u32)) -> (u32, u32) {
    let (mut w, mut h) = first;
    if r.rotate % 2 == 1 {
        std::mem::swap(&mut w, &mut h);
    }
    let shape = match r.aspect.as_str() {
        "9:16" => 9. / 16.,
        "1:1" => 1.,
        "4:5" => 4. / 5.,
        "16:9" => 16. / 9.,
        "4:3" => 4. / 3.,
        "3:4" => 3. / 4.,
        _ => w.max(1) as f64 / h.max(1) as f64,
    };
    let short = (w.min(h).max(2) as f64).min(r.size.clamp(240, 2160) as f64);
    let (mut ow, mut oh) = if shape >= 1. { (short * shape, short) } else { (short, short / shape) };
    let long = ow.max(oh);
    if long > 3840. {
        ow *= 3840. / long;
        oh *= 3840. / long;
    }
    let even = |x: f64| ((x / 2.).round() as u32 * 2).max(2);
    (even(ow), even(oh))
}

/// `atempo` takes 0.5–2 at a time (and 100 in newer builds): chain it.
fn atempo(speed: f64) -> String {
    let mut parts = vec![];
    let mut s = speed;
    while s > 2. {
        parts.push("atempo=2".to_string());
        s /= 2.;
    }
    while s < 0.5 {
        parts.push("atempo=0.5".to_string());
        s /= 0.5;
    }
    if (s - 1.).abs() > 1e-6 {
        parts.push(format!("atempo={}", (s * 1e6).round() / 1e6));
    }
    parts.join(",")
}

/// The FFmpeg inputs and filter graph for a recipe. `stills` are the pictures, already
/// written out upright as JPEG; `work` is a folder for the LUT and the vignette.
pub struct Plan {
    pub inputs: Vec<String>,
    pub graph: String,
    pub size: (u32, u32),
    pub fps: f64,
    pub length: f64,
}
pub fn plan(r: &Recipe, sources: &[Source], work: &Path) -> Result<Plan> {
    if r.clips.is_empty() || r.clips.len() != sources.len() {
        bail!("Add a clip first");
    }
    let (w, h) = frame_size(r, (sources[0].width, sources[0].height));
    let fps = sources.iter().zip(&r.clips).find(|(_, c)| c.kind == "video").map(|(s, _)| s.fps).unwrap_or(30.).clamp(15., 60.);
    let fps = (fps * 1000.).round() / 1000.;
    let v = effective(r);
    let mut inputs = vec![];
    let mut graph = vec![];
    let num = |x: f64| format!("{x:.4}");
    for (i, (c, s)) in r.clips.iter().zip(sources).enumerate() {
        let speed = c.speed.clamp(0.25, 4.);
        let len = c.length();
        if len < 0.05 {
            bail!("Clip {} is too short", i + 1);
        }
        let mut chain = vec![];
        if c.kind == "image" {
            inputs.extend(["-loop".into(), "1".into(), "-framerate".into(), num(fps), "-t".into(), num(len + 0.5)]);
            chain.push(format!("trim=duration={}", num(len)));
            chain.push("setpts=PTS-STARTPTS".into());
        } else {
            // Seek near the start (fast), then trim exactly.
            let pre = (c.start - 2.).max(0.);
            inputs.extend(["-ss".into(), num(pre)]);
            chain.push(format!("trim=start={}:end={}", num(c.start - pre), num(c.end - pre)));
            chain.push(format!("setpts=(PTS-STARTPTS)/{}", num(speed)));
        }
        inputs.extend(["-i".into(), s.path.to_string_lossy().into_owned()]);
        match r.rotate % 4 {
            1 => chain.push("transpose=clock".into()),
            2 => chain.push("hflip,vflip".into()),
            3 => chain.push("transpose=cclock".into()),
            _ => {}
        }
        if r.fit == "fit" {
            chain.push(format!("scale={w}:{h}:force_original_aspect_ratio=decrease:flags=bicubic"));
            chain.push(format!("pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:black"));
        } else {
            chain.push(format!("scale={w}:{h}:force_original_aspect_ratio=increase:flags=bicubic"));
            chain.push(format!("crop={w}:{h}"));
        }
        chain.push(format!("fps={},setsar=1,format=yuv420p,settb=AVTB", num(fps)));
        graph.push(format!("[{i}:v]{}[c{i}]", chain.join(",")));
        let vol = if r.mute { 0. } else { c.volume.clamp(0., 2.) };
        if c.kind == "video" && s.audio && vol > 0. {
            let pre = (c.start - 2.).max(0.);
            let mut a = vec![format!("atrim=start={}:end={}", num(c.start - pre), num(c.end - pre)), "asetpts=PTS-STARTPTS".into()];
            let t = atempo(speed);
            if !t.is_empty() {
                a.push(t);
            }
            if (vol - 1.).abs() > 1e-3 {
                a.push(format!("volume={}", num(vol)));
            }
            a.push("aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo".into());
            // Pad, then cut: the sound is exactly as long as the picture.
            a.push(format!("apad,atrim=duration={}", num(len)));
            graph.push(format!("[{i}:a]{}[s{i}]", a.join(",")));
        } else {
            graph.push(format!("aevalsrc=0|0:s=48000:d={},aformat=sample_fmts=fltp:channel_layouts=stereo[s{i}]", num(len)));
        }
    }
    // Join.
    let n = r.clips.len();
    let fade = r.fade();
    let (mut vl, mut al) = ("c0".to_string(), "s0".to_string());
    if n > 1 && fade > 0. {
        let mut offset = 0.;
        for i in 1..n {
            offset += r.clips[i - 1].length() - fade;
            let (vo, ao) = (format!("x{i}"), format!("y{i}"));
            graph.push(format!("[{vl}][c{i}]xfade=transition=fade:duration={}:offset={}[{vo}]", num(fade), num(offset)));
            graph.push(format!("[{al}][s{i}]acrossfade=d={}:c1=tri:c2=tri[{ao}]", num(fade)));
            vl = vo;
            al = ao;
        }
    } else if n > 1 {
        let pads: String = (0..n).map(|i| format!("[c{i}][s{i}]")).collect();
        graph.push(format!("{pads}concat=n={n}:v=1:a=1[cv][ca]"));
        vl = "cv".into();
        al = "ca".into();
    }
    // Looks, on the joined picture at its final size (as the photo editor does).
    let mut look = vec![];
    if let Some(cube) = cube(&v) {
        let p = work.join("look.cube");
        std::fs::write(&p, cube)?;
        look.push(format!("lut3d=file='{}':interp=tetrahedral", filter_path(&p)));
    }
    let diag = (w as f64).hypot(h as f64);
    let blur = v["blur"];
    if blur > 0. {
        // Three box blurs of radius r ≈ a Gaussian of σ = √(r(r+1)).
        let rad = (blur * 0.012 * diag / 2.).max(1.);
        look.push(format!("gblur=sigma={}", num((rad * (rad + 1.)).sqrt())));
    }
    if v["sharpness"] > 0. {
        let amount = (v["sharpness"] * 1.6 * 1.35).min(5.);
        look.push(format!("unsharp=5:5:{}:5:5:{}", num(amount), num(amount)));
    }
    let mut extra_inputs = vec![];
    let vig = v["vignette"];
    if vig > 0. {
        let p = work.join("vignette.png");
        vignette_mask(w, h, vig).save(&p)?;
        // Read once; the `loop` filter repeats it (with `-loop 1` it was decoded every frame).
        extra_inputs = vec!["-i".to_string(), p.to_string_lossy().into_owned()];
    }
    if v["grain"] > 0. {
        look.push(format!("noise=alls={}:allf=t+u", ((v["grain"] * 23.).round() as u32).max(1)));
    }
    // The look and the vignette in RGB, converted there and back once: each conversion is a
    // single-threaded pass over every frame, the slowest part of a 4K export.
    let mut last = vl.clone();
    if !look.is_empty() || vig > 0. {
        let mut chain = vec!["format=gbrp".to_string()];
        chain.extend(look);
        if vig > 0. {
            let m = n; // the mask is the input after the clips, already w × h
            graph.push(format!("[{m}:v]format=gray,format=gbrp,loop=loop=-1:size=1:start=0[vm]"));
            graph.push(format!("[{last}]{}[vb]", chain.join(",")));
            graph.push("[vb][vm]blend=all_mode=multiply:shortest=1,format=yuv420p[vg]".into());
        } else {
            chain.push("format=yuv420p".into());
            graph.push(format!("[{last}]{}[vg]", chain.join(",")));
        }
        last = "vg".into();
    }
    graph.push(format!("[{last}]null[vout]"));
    graph.push(format!("[{al}]anull[aout]"));
    inputs.extend(extra_inputs);
    Ok(Plan { inputs, graph: graph.join(";"), size: (w, h), fps, length: r.length() })
}
/// A path inside a filter graph option: forward slashes, `:` and `'` escaped.
fn filter_path(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").replace(':', "\\\\:").replace('\'', "\\\\'")
}

/// The H.264 encoder this FFmpeg has (best first), and whether it is FFmpeg 7 or newer
/// (which reads an option's value from a file with `-/option`).
pub fn encoder(ffmpeg: &Path) -> (&'static str, bool) {
    static FOUND: Mutex<Option<(PathBuf, &'static str, bool)>> = Mutex::new(None);
    let mut g = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, n, new)) = g.as_ref() {
        if p == ffmpeg {
            return (n, *new);
        }
    }
    let out = |args: &[&str]| {
        let mut cmd = crate::config::command(ffmpeg);
        cmd.args(args);
        crate::media::command_output(cmd, 20, 1 << 20).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
    };
    let list = out(&["-hide_banner", "-encoders"]);
    let has = |n: &str| list.lines().any(|l| l.split_whitespace().nth(1) == Some(n));
    let n = ["h264_videotoolbox", "h264_mf", "libopenh264", "libx264"].into_iter().find(|n| has(n)).unwrap_or("mpeg4");
    // "ffmpeg version 9.0.3 …", "ffmpeg version n7.1 …"; a git build ("N-…") is new.
    let v = out(&["-version"]);
    let ver = v.split_whitespace().nth(2).unwrap_or("").trim_start_matches(['n', 'N']);
    let major: u32 = ver.split(['.', '-']).next().and_then(|x| x.parse().ok()).unwrap_or(99);
    let new = major >= 7;
    *g = Some((ffmpeg.to_path_buf(), n, new));
    (n, new)
}
fn encoder_args(name: &str, size: (u32, u32), fps: f64) -> Vec<String> {
    let bits = ((size.0 * size.1) as f64 * fps * 0.12).clamp(1.5e6, 40e6) as u64;
    let rate = format!("{}k", bits / 1000);
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let mut a = match name {
        "h264_videotoolbox" => s(&["-c:v", "h264_videotoolbox", "-allow_sw", "1", "-profile:v", "high", "-b:v", &rate]),
        "h264_mf" => s(&["-c:v", "h264_mf", "-b:v", &rate, "-rate_control", "quality"]),
        "libopenh264" => s(&["-c:v", "libopenh264", "-b:v", &rate, "-profile:v", "high"]),
        "libx264" => s(&["-c:v", "libx264", "-crf", "20", "-preset", "medium", "-profile:v", "high"]),
        _ => s(&["-c:v", "mpeg4", "-q:v", "3"]),
    };
    a.extend(s(&["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"]));
    a
}

/* ---------- the export job ---------- */

#[derive(Default)]
struct Job {
    done: f64,
    total: f64,
    stage: &'static str,
    stopping: bool,
    child: Option<Child>,
    result: Option<std::result::Result<Value, String>>,
    running: bool,
}
static JOB: Mutex<Option<Job>> = Mutex::new(None);

pub fn progress() -> Value {
    let g = JOB.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_ref() {
        None => json!({"running": false}),
        Some(j) => {
            let mut v = json!({"running": j.running, "done": j.done, "total": j.total, "stage": j.stage, "stopping": j.stopping});
            match &j.result {
                Some(Ok(r)) => v["result"] = r.clone(),
                Some(Err(e)) => v["error"] = json!(e),
                None => {}
            }
            v
        }
    }
}
pub fn stop() -> bool {
    let mut g = JOB.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_mut() {
        Some(j) if j.running => {
            j.stopping = true;
            if let Some(c) = j.child.as_mut() {
                let _ = c.kill();
            }
            true
        }
        _ => false,
    }
}

/// One item: its file and what the library knows about when and where.
pub struct Item {
    pub path: PathBuf,
    pub taken: Option<i64>,
    pub place: Option<(f64, f64)>,
}

/// Start exporting in the background. `items` are the clips' files, in recipe order;
/// `out` is a chosen path, or None for "name (edited).mp4" beside the first clip.
pub fn start(assets: &Path, r: Recipe, items: Vec<Item>, out: Option<PathBuf>) -> Result<()> {
    let ffmpeg = crate::config::tool(assets, "ffmpeg").context("The video tools aren't installed")?;
    let ffprobe = crate::config::tool(assets, "ffprobe").context("The video tools aren't installed")?;
    if r.clips.is_empty() {
        bail!("Add a clip first");
    }
    if r.length() > 3. * 3600. {
        bail!("Edits are limited to three hours");
    }
    {
        let mut g = JOB.lock().unwrap_or_else(|e| e.into_inner());
        if g.as_ref().is_some_and(|j| j.running) {
            bail!("Another video is being saved");
        }
        *g = Some(Job { running: true, stage: "Preparing", total: r.length(), ..Default::default() });
    }
    let assets = assets.to_path_buf();
    std::thread::spawn(move || {
        let res = export(&assets, &ffmpeg, &ffprobe, &r, &items, out).map_err(|e| e.to_string());
        let mut g = JOB.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(j) = g.as_mut() {
            j.running = false;
            j.child = None;
            j.result = Some(if j.stopping { Err("Stopped".into()) } else { res });
        }
    });
    Ok(())
}
fn set(f: impl FnOnce(&mut Job)) {
    if let Some(j) = JOB.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        f(j)
    }
}
fn stopping() -> bool {
    JOB.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|j| j.stopping)
}

/// Run FFmpeg, following `-progress`; `total` seconds of output make 100%.
fn run(mut cmd: std::process::Command, total: f64, base: f64) -> Result<()> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().context("Couldn't start ffmpeg")?;
    let out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let errs = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut err, &mut s);
        s
    });
    set(|j| j.child = Some(child));
    for line in BufReader::new(out).lines().map_while(|l| l.ok()) {
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|x| x.trim().parse::<f64>().ok()) {
            set(|j| j.done = (base + us / 1e6).min(total));
        }
    }
    let mut child = JOB.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|j| j.child.take()).context("lost ffmpeg")?;
    let status = child.wait()?;
    let log = errs.join().unwrap_or_default();
    if stopping() {
        bail!("Stopped");
    }
    if !status.success() {
        // The usual causes in plain words; anything else with ffmpeg's last lines.
        if log.contains("No space left on device") {
            bail!("The disk is full: there wasn't room to save the video. Nothing was saved.");
        }
        if log.contains("Permission denied") || log.contains("Read-only file system") {
            bail!("Tags can't write in that folder. Choose another one.");
        }
        let tail: Vec<&str> = log.lines().filter(|l| !l.trim().is_empty()).rev().take(4).collect();
        bail!("ffmpeg failed: {}", tail.into_iter().rev().collect::<Vec<_>>().join(" / "));
    }
    Ok(())
}

fn export(assets: &Path, ffmpeg: &Path, ffprobe: &Path, r: &Recipe, items: &[Item], out: Option<PathBuf>) -> Result<Value> {
    let work = tempfile::tempdir()?;
    // Sources: pictures are written out upright first (any format Tags reads).
    let mut sources = vec![];
    for (i, (c, it)) in r.clips.iter().zip(items).enumerate() {
        if c.kind == "image" {
            let im = crate::media::read_image(&it.path, assets).with_context(|| format!("Couldn't read {}", it.path.display()))?;
            let im = im.resize(3840, 3840, image::imageops::FilterType::Lanczos3).to_rgb8();
            let p = work.path().join(format!("still{i}.png"));
            im.save(&p)?;
            sources.push(Source { path: p, width: im.width(), height: im.height(), fps: 30., audio: false, duration: STILL_SECONDS });
        } else {
            let s = probe(ffprobe, &it.path).with_context(|| format!("Couldn't read {}", it.path.display()))?;
            if c.end > s.duration + 0.5 && s.duration > 0. {
                bail!("Clip {} ends after its video does", i + 1);
            }
            sources.push(s);
        }
    }
    let p = plan(r, &sources, work.path())?;
    let (enc, new) = encoder(ffmpeg);
    // Written under a hidden name in the destination folder, then renamed: the library never
    // sees a half-written file.
    let first = &items[0].path;
    let (dir, final_path) = match &out {
        Some(o) => (o.parent().map(Path::to_path_buf).unwrap_or_default(), Some(o.clone())),
        None => (crate::tools::save_dir(first)?, None),
    };
    let tmp = dir.join(format!(".tags-export-{}.mp4", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let graph_file = work.path().join("graph.txt");
    std::fs::write(&graph_file, &p.graph)?;
    let mut cmd = crate::config::command(ffmpeg);
    cmd.args(["-hide_banner", "-nostats", "-loglevel", "error", "-y", "-progress", "pipe:1"]);
    cmd.args(&p.inputs);
    cmd.arg(if new { "-/filter_complex" } else { "-filter_complex_script" }).arg(&graph_file);
    cmd.args(["-map", "[vout]", "-map", "[aout]", "-map_metadata", "-1", "-r"]).arg(format!("{}", p.fps));
    cmd.args(encoder_args(enc, p.size, p.fps));
    // Date and place of the first clip.
    if let Some(t) = items[0].taken {
        if let Some(d) = chrono::DateTime::from_timestamp(t, 0) {
            cmd.args(["-metadata", &format!("creation_time={}", d.format("%Y-%m-%dT%H:%M:%S%.6fZ"))]);
        }
    }
    if let Some((lat, lon)) = items[0].place {
        cmd.args(["-metadata", &format!("location={lat:+08.4}{lon:+09.4}/")]);
    }
    cmd.args(["-metadata", "encoder=Tags", "-t"]).arg(format!("{:.3}", p.length));
    cmd.arg(&tmp);
    set(|j| j.stage = "Saving");
    let res = run(cmd, p.length, 0.).and_then(|_| {
        if r.cover >= 0. && !stopping() {
            set(|j| j.stage = "Adding the cover");
            cover(ffmpeg, &tmp, r.cover.min(p.length - 0.05).max(0.), work.path())?;
        }
        if let Some((lat, lon)) = items[0].place {
            add_place(&tmp, lat, lon)?;
        }
        Ok(())
    });
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let dest = match final_path {
        Some(f) => {
            std::fs::rename(&tmp, &f).or_else(|_| std::fs::copy(&tmp, &f).map(|_| ()))?;
            let _ = std::fs::remove_file(&tmp);
            f
        }
        None => crate::tools::move_beside(first, &tmp, "mp4", "edited")?,
    };
    crate::tools::remember_saved(&dest);
    Ok(json!({"path": dest, "name": dest.file_name().map(|n| n.to_string_lossy()), "encoder": enc,
        "width": p.size.0, "height": p.size.1, "seconds": p.length}))
}

/// MP4 boxes in `b[from..to]`: (start, header length, size, type).
fn boxes(b: &[u8], from: usize, to: usize) -> Vec<(usize, usize, usize, [u8; 4])> {
    let mut out = Vec::new();
    let mut o = from;
    while o + 8 <= to {
        let mut n = u32::from_be_bytes(b[o..o + 4].try_into().unwrap()) as usize;
        let t: [u8; 4] = b[o + 4..o + 8].try_into().unwrap();
        let mut h = 8;
        if n == 1 && o + 16 <= to {
            n = u64::from_be_bytes(b[o + 8..o + 16].try_into().unwrap()) as usize;
            h = 16;
        } else if n == 0 {
            n = to - o;
        }
        if n < h || o + n > to {
            break;
        }
        out.push((o, h, n, t));
        o += n;
    }
    out
}

/// Where the video was taken, as phone cameras write it (moov/udta/©xyz, ISO 6709), which
/// is what Android and photo apps read; ffmpeg's MP4 muxer writes only a 3GPP `loci` box.
/// With moov ahead of the media (faststart) every chunk offset moves by the bytes added.
fn add_place(path: &Path, lat: f64, lon: f64) -> Result<()> {
    let mut b = std::fs::read(path)?;
    let top = boxes(&b, 0, b.len());
    let &(mo, mh, mn, _) = top.iter().find(|x| &x.3 == b"moov").ok_or_else(|| anyhow!("no moov box"))?;
    if mh != 8 {
        bail!("moov box too large");
    }
    let iso = format!("{lat:+08.4}{lon:+09.4}/");
    let mut xyz = Vec::new();
    xyz.extend(((12 + iso.len()) as u32).to_be_bytes());
    xyz.extend(b"\xa9xyz");
    xyz.extend((iso.len() as u16).to_be_bytes());
    xyz.extend(0x15C7u16.to_be_bytes()); // language "und"
    xyz.extend(iso.as_bytes());
    let kids = boxes(&b, mo + 8, mo + mn);
    let udta = kids.iter().find(|x| &x.3 == b"udta").copied();
    let (at, add, grow) = match udta {
        Some((uo, 8, un, _)) => (uo + un, xyz.clone(), Some(uo)),
        _ => {
            let mut u = ((8 + xyz.len()) as u32).to_be_bytes().to_vec();
            u.extend(b"udta");
            u.extend(&xyz);
            (mo + mn, u, None)
        }
    };
    let delta = add.len();
    // Chunk offsets that point past the insertion (the media, when moov comes first).
    let mut stack: Vec<(usize, usize)> = vec![(mo + 8, mo + mn)];
    while let Some((f, t)) = stack.pop() {
        for (o, h, n, ty) in boxes(&b, f, t) {
            match &ty {
                b"trak" | b"mdia" | b"minf" | b"stbl" => stack.push((o + h, o + n)),
                b"stco" | b"co64" => {
                    let wide = &ty == b"co64";
                    let count = u32::from_be_bytes(b[o + h + 4..o + h + 8].try_into().unwrap()) as usize;
                    let w = if wide { 8 } else { 4 };
                    for i in 0..count {
                        let e = o + h + 8 + i * w;
                        if e + w > o + n {
                            break;
                        }
                        if wide {
                            let v = u64::from_be_bytes(b[e..e + 8].try_into().unwrap());
                            if v as usize >= at {
                                b[e..e + 8].copy_from_slice(&(v + delta as u64).to_be_bytes());
                            }
                        } else {
                            let v = u32::from_be_bytes(b[e..e + 4].try_into().unwrap());
                            if v as usize >= at {
                                let nv = u32::try_from(v as usize + delta).map_err(|_| anyhow!("video too large to tag"))?;
                                b[e..e + 4].copy_from_slice(&nv.to_be_bytes());
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let bump = |b: &mut Vec<u8>, o: usize| {
        let n = u32::from_be_bytes(b[o..o + 4].try_into().unwrap()) as usize + delta;
        b[o..o + 4].copy_from_slice(&(n as u32).to_be_bytes());
    };
    bump(&mut b, mo);
    if let Some(uo) = grow {
        bump(&mut b, uo);
    }
    b.splice(at..at, add);
    let tmp = path.with_extension("place.tmp");
    std::fs::write(&tmp, &b)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Put a still of the finished video at `at` seconds in as its cover picture.
fn cover(ffmpeg: &Path, video: &Path, at: f64, work: &Path) -> Result<()> {
    let jpg = work.join("cover.jpg");
    let mut c = crate::config::command(ffmpeg);
    c.args(["-hide_banner", "-loglevel", "error", "-y", "-ss"]).arg(format!("{at:.3}")).arg("-i").arg(video);
    c.args(["-frames:v", "1", "-q:v", "3"]).arg(&jpg);
    crate::media::command_output(c, 60, 1 << 16)?;
    if !jpg.exists() {
        bail!("Couldn't take the cover picture");
    }
    let with = work.join("with-cover.mp4");
    let mut c = crate::config::command(ffmpeg);
    c.args(["-hide_banner", "-loglevel", "error", "-y", "-i"]).arg(video).arg("-i").arg(&jpg);
    c.args(["-map", "0", "-map", "1", "-c", "copy", "-disposition:v:1", "attached_pic", "-map_metadata", "0", "-movflags", "+faststart"]).arg(&with);
    crate::media::command_output(c, 600, 1 << 16)?;
    if std::fs::metadata(&with).map(|m| m.len()).unwrap_or(0) < 1000 {
        bail!("Couldn't add the cover picture");
    }
    std::fs::rename(&with, video).or_else(|_| std::fs::copy(&with, video).map(|_| ()))?;
    Ok(())
}

/* ---------- editor helpers ---------- */

/// A strip of `n` frames from a video, `h` pixels tall, as one JPEG for the timeline.
pub fn strip(assets: &Path, p: &Path, n: usize, h: u32) -> Result<Vec<u8>> {
    let ffmpeg = crate::config::tool(assets, "ffmpeg").context("The video tools aren't installed")?;
    let ffprobe = crate::config::tool(assets, "ffprobe").context("The video tools aren't installed")?;
    let s = probe(&ffprobe, p)?;
    let n = n.clamp(1, 24);
    let h = h.clamp(24, 240) / 2 * 2;
    let mut c = crate::config::command(&ffmpeg);
    c.args(["-hide_banner", "-loglevel", "error"]);
    for i in 0..n {
        let t = s.duration * (i as f64 + 0.5) / n as f64;
        c.args(["-ss", &format!("{t:.3}"), "-i"]).arg(p);
    }
    let mut g: Vec<String> = (0..n).map(|i| format!("[{i}:v]trim=end_frame=1,scale=-2:{h},setsar=1[f{i}]")).collect();
    let pads: String = (0..n).map(|i| format!("[f{i}]")).collect();
    g.push(if n > 1 { format!("{pads}hstack=inputs={n}[o]") } else { format!("{pads}null[o]") });
    c.args(["-filter_complex", &g.join(";"), "-map", "[o]", "-frames:v", "1", "-q:v", "5", "-f", "mjpeg", "pipe:1"]);
    let out = crate::media::command_output(c, 60, 16 << 20)?;
    if out.len() < 100 {
        bail!("Couldn't read frames from this video");
    }
    Ok(out)
}

/// A small H.264 copy the editor's player can show, for videos the web view can't play
/// (MKV, AVI, HEVC on some systems). Made once and kept in the cache folder.
pub fn proxy_path(data: &Path, hash: &str) -> PathBuf {
    data.join("cache").join("proxies").join(format!("{}.mp4", hash.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>()))
}
pub fn proxy(assets: &Path, data: &Path, hash: &str, p: &Path) -> Result<PathBuf> {
    let out = proxy_path(data, hash);
    let dir = out.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&dir)?;
    if out.exists() {
        return Ok(out);
    }
    let ffmpeg = crate::config::tool(assets, "ffmpeg").context("The video tools aren't installed")?;
    let (enc, _) = encoder(&ffmpeg);
    let tmp = dir.join(format!(".{}.part.mp4", std::process::id()));
    let mut c = crate::config::command(&ffmpeg);
    c.args(["-hide_banner", "-loglevel", "error", "-y", "-i"]).arg(p);
    c.args(["-map", "0:v:0", "-map", "0:a:0?", "-vf", "scale=-2:'min(720,ih)',format=yuv420p"]);
    c.args(encoder_args(enc, (1280, 720), 30.));
    c.arg(&tmp);
    let r = crate::media::command_output(c, 1800, 1 << 16);
    if r.is_err() || std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0) < 1000 {
        let _ = std::fs::remove_file(&tmp);
        bail!("Couldn't make a playable copy of this video");
    }
    std::fs::rename(&tmp, &out)?;
    Ok(out)
}

pub fn parse(v: &Value) -> Result<Recipe> {
    let r: Recipe = serde_json::from_value(v.clone()).map_err(|e| anyhow!("Bad edit: {e}"))?;
    if r.v > RECIPE_VERSION {
        bail!("This edit was made by a newer Tags");
    }
    for c in &r.clips {
        if c.end.partial_cmp(&c.start) != Some(std::cmp::Ordering::Greater) || c.start < 0. || !c.speed.is_finite() || !c.volume.is_finite() {
            bail!("A clip's trim is out of range");
        }
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mp4_box(t: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((8 + body.len()) as u32).to_be_bytes().to_vec();
        v.extend(t);
        v.extend(body);
        v
    }

    /// ftyp, moov (with or without udta) and mdat holding "DATA", in either order; the stco
    /// entry points at "DATA".
    fn tiny_mp4(moov_first: bool, udta: bool) -> Vec<u8> {
        let ftyp = mp4_box(b"ftyp", b"isom\0\0\0\0");
        let moov = |off: u32| {
            let mut stco = vec![0, 0, 0, 0, 0, 0, 0, 1];
            stco.extend(off.to_be_bytes());
            let trak = mp4_box(b"trak", &mp4_box(b"mdia", &mp4_box(b"minf", &mp4_box(b"stbl", &mp4_box(b"stco", &stco)))));
            let mut body = mp4_box(b"mvhd", &[0; 8]);
            if udta {
                body.extend(mp4_box(b"udta", &mp4_box(b"\xa9too", b"x")));
            }
            body.extend(trak);
            mp4_box(b"moov", &body)
        };
        let mdat = mp4_box(b"mdat", b"DATA");
        let n = moov(0).len();
        if moov_first {
            [ftyp.clone(), moov((ftyp.len() + n + 8) as u32), mdat].concat()
        } else {
            [ftyp.clone(), mdat, moov((ftyp.len() + 8) as u32)].concat()
        }
    }

    #[test]
    fn place_written_as_phones_do() {
        for moov_first in [true, false] {
            for udta in [true, false] {
                let d = tempfile::tempdir().unwrap();
                let f = d.path().join("v.mp4");
                std::fs::write(&f, tiny_mp4(moov_first, udta)).unwrap();
                add_place(&f, 12.9716, 77.5946).unwrap();
                let b = std::fs::read(&f).unwrap();
                // Every size still adds up, and the chunk offset still finds the media.
                let top = boxes(&b, 0, b.len());
                assert_eq!(top.iter().map(|x| x.2).sum::<usize>(), b.len(), "{moov_first} {udta}");
                let i = b.windows(4).position(|w| w == b"stco").unwrap();
                let off = u32::from_be_bytes(b[i + 12..i + 16].try_into().unwrap()) as usize;
                assert_eq!(&b[off..off + 4], b"DATA", "{moov_first} {udta}");
                let x = b.windows(4).position(|w| w == b"\xa9xyz").unwrap();
                assert_eq!(&b[x + 8..x + 26], b"+12.9716+077.5946/");
                let moov = top.iter().find(|t| &t.3 == b"moov").unwrap();
                let kids = boxes(&b, moov.0 + 8, moov.0 + moov.2);
                assert_eq!(kids.iter().filter(|k| &k.3 == b"udta").count(), 1);
                assert_eq!(kids.iter().map(|k| k.2).sum::<usize>(), moov.2 - 8);
            }
        }
    }

    /// The colour maths must give what ui/editor.js gives (the reference the Android tests
    /// also use), so a filter looks the same on a photo and a video, on both platforms.
    #[test]
    fn colour_plan_matches_the_photo_editor() {
        let refj: Value = serde_json::from_slice(&std::fs::read("android/app/src/test/resources/editor_reference.json").unwrap()).unwrap();
        let mut n = 0;
        for case in refj["cases"].as_array().unwrap() {
            let mut r = Recipe { filter: case["filter"].as_str().unwrap_or("none").into(), ..Default::default() };
            for (k, val) in case["adj"].as_object().unwrap() {
                r.adj.insert(k.clone(), val.as_f64().unwrap());
            }
            let (luts, m) = colour_plan(&effective(&r));
            for ch in 0..3 {
                let want: Vec<u8> = case["luts"][ch].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u8).collect();
                assert_eq!(luts[ch].to_vec(), want, "{} channel {ch}", case["name"]);
            }
            for (i, x) in case["matrix"].as_array().unwrap().iter().enumerate() {
                assert!((m[i] - x.as_f64().unwrap()).abs() < 1e-9, "{} matrix", case["name"]);
            }
            n += 1;
        }
        assert!(n >= 15);
    }

    #[test]
    fn sizes_lengths_and_tempo() {
        let mut r = Recipe::default();
        assert_eq!(frame_size(&r, (1920, 1080)), (1920, 1080));
        r.aspect = "9:16".into();
        assert_eq!(frame_size(&r, (1920, 1080)), (1080, 1920));
        r.aspect = "1:1".into();
        r.size = 720;
        assert_eq!(frame_size(&r, (3840, 2160)), (720, 720));
        r.aspect = "original".into();
        r.rotate = 1;
        assert_eq!(frame_size(&r, (1280, 720)), (720, 1280));
        assert_eq!(atempo(1.), "");
        assert_eq!(atempo(4.), "atempo=2,atempo=2");
        assert_eq!(atempo(0.25), "atempo=0.5,atempo=0.5");
        let c = |a: f64, b: f64, s: f64| Clip { hash: "x".into(), kind: "video".into(), start: a, end: b, speed: s, volume: 1. };
        let mut r = Recipe { clips: vec![c(0., 4., 1.), c(2., 6., 2.)], ..Default::default() };
        assert_eq!(r.length(), 6.);
        r.transition = "crossfade".into();
        r.fade = 0.5;
        assert_eq!(r.length(), 5.5);
        r.fade = 3.;
        // Capped at half the shortest clip (2 s).
        assert_eq!(r.fade(), 1.);
    }

    /// Makes two short clips and a picture with ffmpeg, edits them together with every
    /// feature, and checks the result: length, size, sound, cover, date and place.
    /// Renders the jobs scripts/video_checks.py writes (TAGS_VIDEO_JOBS: a JSON list of
    /// {"recipe", "files": {hash: path}, "out"}), each as the app would export it.
    #[test]
    #[ignore]
    fn render_recipes() {
        let Some(jobs) = std::env::var_os("TAGS_VIDEO_JOBS") else { return };
        let assets = std::env::var_os("TAGS_TEST_ASSETS").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"));
        let jobs: Value = serde_json::from_slice(&std::fs::read(jobs).unwrap()).unwrap();
        for j in jobs.as_array().unwrap() {
            let r = parse(&j["recipe"]).unwrap();
            let items = r.clips.iter().map(|c| Item { path: PathBuf::from(j["files"][&c.hash].as_str().unwrap()), taken: None, place: None }).collect();
            let out = PathBuf::from(j["out"].as_str().unwrap());
            let t0 = std::time::Instant::now();
            start(&assets, r, items, Some(out.clone())).unwrap();
            let result = loop {
                let p = progress();
                if p["running"] == false {
                    break p;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            };
            assert!(result["error"].is_null(), "{}: {result}", out.display());
            eprintln!("rendered {} in {:.1} s", out.display(), t0.elapsed().as_secs_f64());
        }
    }

    #[test]
    #[ignore]
    fn export_end_to_end() {
        // TAGS_TEST_ASSETS: a folder with bin/ffmpeg and bin/ffprobe to try another build.
        let assets = std::env::var_os("TAGS_TEST_ASSETS").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"));
        let ffmpeg = crate::config::tool(&assets, "ffmpeg").expect("ffmpeg in assets/bin");
        let ffprobe = crate::config::tool(&assets, "ffprobe").unwrap();
        let d = tempfile::tempdir().unwrap();
        let make = |name: &str, src: &str, secs: u32| {
            let p = d.path().join(name);
            let mut c = crate::config::command(&ffmpeg);
            c.args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", src, "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"]);
            c.args(["-t", &secs.to_string(), "-pix_fmt", "yuv420p", "-c:v", "mpeg4", "-c:a", "aac"]).arg(&p);
            assert!(c.status().unwrap().success());
            p
        };
        let a = make("a.mp4", "testsrc2=size=640x360:rate=30", 4);
        let b = make("b.mov", "smptebars=size=640x360:rate=25", 3);
        let pic = d.path().join("c.jpg");
        image::RgbImage::from_fn(400, 600, |x, y| image::Rgb([(x / 2) as u8, (y / 3) as u8, 128])).save(&pic).unwrap();
        let recipe = json!({"v":1,"clips":[
            {"hash":"a","kind":"video","in":0.5,"out":3.5,"speed":1.5,"volume":0.8},
            {"hash":"b","kind":"video","in":0,"out":3,"speed":0.5,"volume":0},
            {"hash":"c","kind":"image","in":0,"out":2,"speed":1,"volume":1}],
            "aspect":"9:16","fit":"fit","filter":"vintage","adj":{"exposure":10,"sharpness":30},
            "transition":"crossfade","fade":0.5,"cover":1.0,"size":480});
        let r = parse(&recipe).unwrap();
        let items = vec![
            Item { path: a, taken: Some(1_700_000_000), place: Some((12.9716, 77.5946)) },
            Item { path: b, taken: None, place: None },
            Item { path: pic, taken: None, place: None },
        ];
        let want = r.length();
        assert!((want - (2. + 6. + 2. - 1.)).abs() < 1e-9);
        let out = d.path().join("out.mp4");
        start(&assets, r, items, Some(out.clone())).unwrap();
        let t0 = std::time::Instant::now();
        let result = loop {
            let p = progress();
            if p["running"] == false {
                break p;
            }
            assert!(t0.elapsed().as_secs() < 300);
            std::thread::sleep(std::time::Duration::from_millis(200));
        };
        assert!(result["error"].is_null(), "{result}");
        eprintln!("{result}");
        if let Some(keep) = std::env::var_os("TAGS_TEST_OUT") {
            std::fs::copy(&out, keep).unwrap();
        }
        let s = probe(&ffprobe, &out).unwrap();
        // 9:16 at the first clip's short side (360), not the 480 asked for.
        assert_eq!((s.width, s.height), (360, 640));
        assert!(s.audio);
        assert!((s.duration - want).abs() < 0.25, "{} vs {want}", s.duration);
        let mut c = crate::config::command(&ffprobe);
        c.args(["-v", "error", "-print_format", "json", "-show_streams", "-show_format"]).arg(&out);
        let v: Value = serde_json::from_slice(&c.output().unwrap().stdout).unwrap();
        let tags = &v["format"]["tags"];
        eprintln!("{tags}");
        assert!(tags["creation_time"].as_str().unwrap().starts_with("2023-11-14T22:13:20"));
        assert!(tags["location"].as_str().or(tags["com.apple.quicktime.location.ISO6709"].as_str()).unwrap().starts_with("+12.97"));
        // ...and as phone cameras write it, for Android and photo apps.
        let bytes = std::fs::read(&out).unwrap();
        let needle = b"\xa9xyz\x00\x12\x15\xc7+12.9716+077.5946/";
        assert!(bytes.windows(needle.len()).any(|w| w == needle), "©xyz");
        assert!(v["streams"].as_array().unwrap().iter().any(|s| s["disposition"]["attached_pic"] == 1), "cover");
    }
}
