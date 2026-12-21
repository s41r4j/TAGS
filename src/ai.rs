// The tag-selection helpers are only reachable from the native engine (feature "ai").
#![cfg_attr(not(feature = "ai"), allow(dead_code, unused_imports))]
use crate::{
    config::{self, Config},
    db, fingerprint, media,
};
use anyhow::{anyhow, Context, Result};
use image::DynamicImage;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use crate::vocab::{LABELS, PARENTS};
/// Labels that describe a screen or app rather than a scene. Everyday photos never score high on
/// them, so the reference correction would over-reward them on a portrait; they are only offered
/// when the picture looks more like a screen than like anything else.
const SCREEN: &[&str] = &[
    "screenshot", "phone screenshot", "desktop screenshot", "code editor", "terminal window",
    "source code", "web page", "app interface", "login screen", "error message", "chat messages",
    "social media post", "email", "spreadsheet",
];
/// Specific labels the model also gives for who is in a picture rather than what it shows (a
/// selfie of Indian friends scoring "dosa", "saree" and "Diwali"). Each needs its general
/// concept to be among the picture's strongest matches: (labels, concept labels, how far below
/// the best raw match the concept may be).
const GATES: &[(&[&str], &[&str], f32)] = &[
    (
        &[
            "breakfast", "pizza", "burger", "sandwich", "pasta", "noodles", "ramen", "rice", "biryani",
            "curry", "roti", "dosa", "samosa", "sushi", "salad", "soup", "steak", "chicken dish",
            "fish dish", "seafood", "eggs", "bread", "cheese", "french fries", "tacos", "dumplings",
            "dessert", "cake", "cupcake", "cookies", "chocolate", "pastry", "street food", "buffet",
            "snacks",
        ],
        &["food", "meal"],
        0.04,
    ),
    (
        &["Diwali", "Holi", "Eid", "Christmas", "Halloween", "New Year celebration", "engagement",
            "baby shower", "religious ceremony", "prayer"],
        &["festival", "party", "wedding", "ceremony"],
        0.03,
    ),
    (
        &["saree", "lehenga", "kurta", "hijab", "turban"],
        &["traditional clothing"],
        0.04,
    ),
    // A festival needs to be seen, not inferred from who is in the picture.
    (&["Diwali"], &["candles", "fireworks", "lanterns", "fairy lights", "decorations"], 0.03),
    (&["Christmas"], &["Christmas tree", "decorations", "fairy lights", "gift box"], 0.03),
    (&["engagement"], &["ring", "bouquet", "flowers", "decorations"], 0.03),
    (&["birthday party"], &["birthday cake", "cake", "balloons", "candles", "decorations"], 0.03),
];
/// Labels that need two or more people.
const MANY_PEOPLE: &[&str] = &[
    "couple", "group of people", "group photo", "crowd", "friends", "family", "people hugging",
    "laughing people", "people standing in a line", "people sitting", "people walking",
    "people dancing", "people eating together",
];
/// Labels about one face filling the picture.
const ONE_FACE: &[&str] = &["passport photo", "close-up of a face", "portrait"];
/// Labels that need a visible face.
const NEEDS_FACE: &[&str] = &["smiling person", "laughing people", "passport photo", "close-up of a face"];
/// What other sources measured about the picture, used to overrule the image model.
#[derive(Clone, Copy, Default)]
pub struct Evidence {
    /// Faces the face detector found (None: not checked, e.g. no face model).
    pub faces: Option<usize>,
    /// The pixels show three or more vivid colours (fingerprint::color_names).
    pub colorful: Option<bool>,
}
impl Evidence {
    fn vetoes(&self, label: &str) -> bool {
        if let Some(n) = self.faces {
            if n == 1 && MANY_PEOPLE.contains(&label) {
                return true;
            }
            if n >= 3 && ONE_FACE.contains(&label) {
                return true;
            }
            if n == 0 && NEEDS_FACE.contains(&label) {
                return true;
            }
        }
        // Holi is a festival of coloured powder: the pixels have to agree.
        label == "Holi" && self.colorful == Some(false)
    }
}
/// A label's score against one picture.
pub struct Score<'a> {
    pub label: &'a str,
    /// Cosine similarity between the picture and "a photo of <label>".
    pub cos: f32,
    /// The label's average cosine over 1,000 everyday reference photos (labels.json).
    pub mean: f32,
}
/// Pick tags for one picture. Generic labels ("person", "outdoors") score fairly high on almost
/// anything, so labels are ranked by cos − ½·mean: a specific match ("gift box", "bus stop")
/// beats a generic one. Kept: up to six labels within 0.02 of the best ranked label that are
/// also within 0.03 of the strongest raw match and at least 0.07, then their broader parents
/// ("ramen" adds "food"). Checked on the Flickr30k 1k test photos (about 3.6 tags each, 3 of
/// 1,000 given a screen label) and on screenshots. Confidence is 1 for the best label, falling
/// to 0.5 at the edge of the window.
pub fn select_labels(scores: &[Score], evidence: &Evidence) -> Vec<(String, f32)> {
    const WINDOW: f32 = 0.02;
    let Some(top) = scores.iter().map(|s| s.cos).reduce(f32::max) else {
        return vec![];
    };
    let is_screen = |s: &Score| SCREEN.contains(&s.label);
    let best_screen = scores.iter().filter(|s| is_screen(s)).map(|s| s.cos).fold(-1., f32::max);
    let best_other = scores.iter().filter(|s| !is_screen(s)).map(|s| s.cos).fold(-1., f32::max);
    let screen_ok = best_screen >= best_other - 0.004;
    let cos_of = |l: &str| scores.iter().find(|s| s.label == l).map(|s| s.cos);
    let gated = |s: &Score| {
        GATES.iter().any(|(labels, concept, gap)| {
            labels.contains(&s.label)
                && concept.iter().filter_map(|c| cos_of(c)).fold(-1., f32::max) < top - gap
        })
    };
    let mut ranked: Vec<(&str, f32, f32)> = scores
        .iter()
        .filter(|s| screen_ok || !is_screen(s))
        .filter(|s| !gated(s) && !evidence.vetoes(s.label))
        .map(|s| (s.label, s.cos - 0.5 * s.mean, s.cos))
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let Some(best) = ranked.first().map(|x| x.1) else {
        return vec![];
    };
    let floor = (top - 0.03).max(0.07);
    let mut out: Vec<(String, f32)> = ranked
        .iter()
        .take(6)
        .filter(|(_, rank, cos)| *rank >= best - WINDOW && *cos >= floor)
        .map(|(l, rank, _)| (l.to_string(), (1. - (best - rank) / (2. * WINDOW)).clamp(0.5, 1.)))
        .collect();
    let mut implied: Vec<(String, f32)> = vec![];
    for (label, conf) in &out {
        for (parent, children) in PARENTS {
            if children.contains(&label.as_str())
                && !out.iter().chain(implied.iter()).any(|(l, _)| l == parent)
            {
                implied.push((parent.to_string(), *conf));
            }
        }
    }
    out.extend(implied);
    out
}
#[derive(Default)]
pub struct ResultFrame {
    embedding: Option<Vec<f32>>,
    labels: Vec<(String, f32)>,
    faces: Vec<(String, Vec<f32>, f32)>,
    /// Every detected face, including ones too small to recognise reliably.
    face_count: usize,
    /// Named colours and their share of the picture (fingerprint::color_names).
    colors: Vec<(&'static str, f32)>,
}
/// Longest side of the working copy the models and colour measurement see. They shrink the
/// picture to 224 or 640 pixels anyway; shrinking a 12 MP photo once, quickly, instead of once
/// per model took analysis from 316 to about 200 ms a photo (faces are still re-checked in
/// full-resolution crops).
const WORK_SIDE: u32 = 1024;
pub fn working_copy(im: &DynamicImage) -> std::borrow::Cow<'_, DynamicImage> {
    if im.width().max(im.height()) > WORK_SIDE {
        std::borrow::Cow::Owned(im.thumbnail(WORK_SIDE, WORK_SIDE))
    } else {
        std::borrow::Cow::Borrowed(im)
    }
}
#[cfg(feature = "ai")]
mod native {
    use super::*;
    use image::{imageops::FilterType, GenericImageView, RgbImage};
    use ort::{session::Session, value::Tensor};
    use tokenizers::Tokenizer;
    pub struct Engine {
        root: PathBuf,
        /// One (text vector, reference mean) per entry of LABELS.
        labels: Option<Vec<(Vec<f32>, f32)>>,
        vision: Option<Session>,
        detector: Option<Session>,
        recognizer: Option<Session>,
    }
    /// Start ONNX Runtime once per process (the indexer and the editor's AI tools share it).
    pub fn init_runtime(lib: &Path) -> Result<()> {
        static DONE: std::sync::OnceLock<std::result::Result<(), String>> = std::sync::OnceLock::new();
        DONE.get_or_init(|| {
            let r = ort::init_from(lib.to_string_lossy().into_owned())
                .commit()
                .map(|_| ())
                .map_err(|e| e.to_string());
            #[cfg(all(unix, not(test)))]
            if r.is_ok() {
                skip_teardown_at_exit();
            }
            r
        })
        .clone()
        .map_err(|e| anyhow!(e))
    }
    /// ONNX Runtime's C++ globals abort ("mutex lock failed") when exit() tears them down,
    /// which made macOS report a crash on Quit. Registered after the runtime is loaded, this
    /// handler runs before those destructors and ends the process right away. Everything Tags
    /// keeps is in SQLite, whose journal makes an unfinished write roll back cleanly.
    #[cfg(all(unix, not(test)))]
    fn skip_teardown_at_exit() {
        extern "C" {
            fn atexit(f: extern "C" fn()) -> i32;
            fn _exit(code: i32) -> !;
        }
        extern "C" fn now() {
            unsafe { _exit(0) }
        }
        unsafe {
            atexit(now);
        }
    }
    pub fn runtime_lib(assets: &Path) -> std::path::PathBuf {
        assets.join("bin").join(if cfg!(windows) {
            "onnxruntime.dll"
        } else if cfg!(target_os = "macos") {
            "libonnxruntime.dylib"
        } else {
            "libonnxruntime.so"
        })
    }
    pub fn session(p: &Path) -> Result<Session> {
        if !p.is_file() {
            return Err(anyhow!("Missing model {}", p.display()));
        }
        Ok(Session::builder()?
            .with_intra_threads(super::THREADS.load(std::sync::atomic::Ordering::Relaxed).max(1))?
            .with_inter_threads(1)?
            // Waiting threads sleep instead of spinning: less heat for the same work.
            .with_intra_op_spinning(false)?
            .commit_from_file(p)?)
    }
    fn nchw(im: &DynamicImage, w: u32, h: u32, bgr: bool, norm: bool) -> Vec<f32> {
        let im = im.resize_exact(w, h, FilterType::Triangle).to_rgb8();
        let n = (w * h) as usize;
        let mut a = vec![0.; 3 * n];
        for (i, p) in im.pixels().enumerate() {
            for j in 0..3 {
                let x = p[if bgr { 2 - j } else { j }] as f32;
                a[j * n + i] = if norm { x / 127.5 - 1. } else { x };
            }
        }
        a
    }
    fn normalize(v: Vec<f32>) -> Vec<f32> {
        let n = v.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
        v.into_iter().map(|x| x / n).collect()
    }
    impl Engine {
        pub fn new(root: &Path) -> Result<Self> {
            let bin = root.join("bin");
            let name = if cfg!(windows) {
                "onnxruntime.dll"
            } else if cfg!(target_os = "macos") {
                "libonnxruntime.dylib"
            } else {
                "libonnxruntime.so"
            };
            let lib = bin.join(name);
            if !lib.is_file() {
                return Err(anyhow!("Bundled ONNX Runtime missing: {}", lib.display()));
            }
            init_runtime(&lib)?;
            Ok(Self {
                root: root.join("models"),
                labels: None,
                vision: None,
                detector: None,
                recognizer: None,
            })
        }
        pub fn release(&mut self) {
            self.vision = None;
            self.detector = None;
            self.recognizer = None;
        }
        fn text(&self, labels: &[&str]) -> Result<Vec<Vec<f32>>> {
            let tok = Tokenizer::from_file(self.root.join("tokenizer.json"))
                .map_err(|e| anyhow!("Tokenizer: {e}"))?;
            let mut s = session(&self.root.join("text_model.onnx"))?;
            let mut out = vec![];
            for chunk in labels.chunks(8) {
                let mut batch = vec![];
                for label in chunk {
                    let text = format!("a photo of {}", label.to_lowercase());
                    let e = tok
                        .encode(text, false)
                        .map_err(|e| anyhow!("Tokenize: {e}"))?;
                    let mut ids: Vec<i64> =
                        e.get_ids().iter().take(63).map(|x| *x as i64).collect();
                    ids.push(tok.token_to_id("<eos>").unwrap_or(1) as i64);
                    ids.resize(64, tok.token_to_id("<pad>").unwrap_or(0) as i64);
                    batch.extend(ids);
                }
                let out_tensor = s.run(ort::inputs![Tensor::from_array((
                    [chunk.len(), 64],
                    batch
                ))?])?;
                let (_, v) = out_tensor[0].try_extract_tensor::<f32>()?;
                if v.len() != chunk.len() * 768 {
                    return Err(anyhow!("Unexpected SigLIP text embedding shape"));
                }
                out.extend(v.chunks(768).map(|x| normalize(x.to_vec())));
            }
            Ok(out)
        }
        /// Label vectors from labels.json: format 2 holds {"labels": {name: {"v", "mean"}}};
        /// the older flat {name: vector} file has no reference means. Without the file, the
        /// text model (if present) encodes the labels directly.
        fn label_vectors(&self) -> Result<Vec<(Vec<f32>, f32)>> {
            let p = self.root.join("labels.json");
            if !p.is_file() {
                return Ok(self.text(LABELS)?.into_iter().map(|v| (v, 0.)).collect());
            }
            let data: Value = serde_json::from_slice(&std::fs::read(&p)?)?;
            let map = data.get("labels").unwrap_or(&data);
            LABELS
                .iter()
                .map(|label| {
                    let entry = map.get(*label).with_context(|| format!("labels.json has no \"{label}\"; rerun scripts/precompute_labels.py"))?;
                    let (vec, mean) = match entry {
                        Value::Array(_) => (entry, 0.),
                        _ => (
                            entry.get("v").context("Label entry without vector")?,
                            entry.get("mean").and_then(Value::as_f64).unwrap_or(0.) as f32,
                        ),
                    };
                    let v: Vec<f32> = serde_json::from_value(vec.clone())?;
                    if v.len() != 768 {
                        return Err(anyhow!("Label vector for \"{label}\" has the wrong size"));
                    }
                    Ok((normalize(v), mean))
                })
                .collect()
        }
        #[cfg(test)]
        pub fn image(&mut self, im: &DynamicImage) -> Result<ResultFrame> {
            self.analyze(im, &working_copy(im))
        }
        pub fn analyze(&mut self, im: &DynamicImage, work: &DynamicImage) -> Result<ResultFrame> {
            if self.labels.is_none() {
                self.labels = Some(self.label_vectors()?);
            }
            if self.vision.is_none() {
                self.vision = Some(session(&self.root.join("vision_model.onnx"))?);
            }
            let s = self.vision.as_mut().unwrap();
            let input = nchw(work, 224, 224, false, true);
            let o = s.run(ort::inputs![Tensor::from_array((
                [1usize, 3, 224, 224],
                input
            ))?])?;
            let (_, v) = o[0].try_extract_tensor::<f32>()?;
            let v = normalize(v.to_vec());
            let scores: Vec<Score> = LABELS
                .iter()
                .zip(self.labels.as_ref().unwrap())
                .filter(|(_, (t, _))| t.len() == v.len())
                .map(|(l, (t, mean))| Score {
                    label: l,
                    cos: v.iter().zip(t).map(|(a, b)| a * b).sum::<f32>(),
                    mean: *mean,
                })
                .collect();
            drop(o);
            // Second opinions: the face detector and the measured colours.
            let (faces, face_count) = self.faces_with(im, work)?;
            let colors = fingerprint::color_names(work);
            let vivid = colors
                .iter()
                .filter(|(n, c)| *c >= 0.05 && !matches!(*n, "black" | "white" | "gray" | "brown" | "beige"))
                .count();
            let evidence = Evidence { faces: Some(face_count), colorful: Some(vivid >= 3) };
            let scores = select_labels(&scores, &evidence);
            Ok(ResultFrame {
                embedding: Some(v),
                labels: scores,
                faces,
                face_count,
                colors,
            })
        }
        /// Run YuNet on a 640×640 canvas whose top-left `rw`×`rh` area holds the picture.
        /// Returns boxes and landmarks in canvas pixels.
        fn yunet(&mut self, canvas: RgbImage, rw: u32, rh: u32) -> Result<Vec<Face>> {
            if self.detector.is_none() {
                self.detector = Some(session(&self.root.join("yunet.onnx"))?);
            }
            let det = self.detector.as_mut().unwrap();
            let o = det.run(ort::inputs![Tensor::from_array((
                [1usize, 3, 640, 640],
                nchw(&DynamicImage::ImageRgb8(canvas), 640, 640, true, false)
            ))?])?;
            let mut boxes: Vec<Face> = vec![];
            for stride in [8usize, 16, 32] {
                let get = |prefix: &str| -> Result<Vec<f32>> {
                    let n = format!("{prefix}_{stride}");
                    let value = o
                        .get(n.as_str())
                        .context("Unexpected YuNet output contract")?;
                    Ok(value.try_extract_tensor::<f32>()?.1.to_vec())
                };
                let cls = get("cls")?;
                let obj = get("obj")?;
                let bb = get("bbox")?;
                let kps = get("kps")?;
                let grid = 640 / stride;
                for i in 0..cls
                    .len()
                    .min(obj.len())
                    .min(bb.len() / 4)
                    .min(kps.len() / 10)
                {
                    let score = (cls[i].clamp(0., 1.) * obj[i].clamp(0., 1.)).sqrt();
                    if score < 0.75 {
                        continue;
                    }
                    let col = (i % grid) as f32;
                    let row = (i / grid) as f32;
                    let s = stride as f32;
                    let cx = (col + bb[4 * i]) * s;
                    let cy = (row + bb[4 * i + 1]) * s;
                    let bw = bb[4 * i + 2].clamp(-10., 10.).exp() * s;
                    let bh = bb[4 * i + 3].clamp(-10., 10.).exp() * s;
                    if cx >= rw as f32 || cy >= rh as f32 || bw < 12. || bh < 12. {
                        continue;
                    }
                    let mut kp = [[0.; 2]; 5];
                    for (j, k) in kp.iter_mut().enumerate() {
                        *k = [
                            (col + kps[i * 10 + j * 2]) * s,
                            (row + kps[i * 10 + j * 2 + 1]) * s,
                        ];
                    }
                    boxes.push(([cx - bw / 2., cy - bh / 2., bw, bh], kp, score));
                }
            }
            Ok(boxes)
        }
        /// Fit `im` (or a region of it) into the 640 canvas, detect, and map results back to
        /// the coordinates of `im`.
        fn detect_region(&mut self, im: &DynamicImage, region: [u32; 4]) -> Result<Vec<Face>> {
            let [x0, y0, w, h] = region;
            let scale = (640. / w.max(h) as f32).min(1.);
            let (rw, rh) = (
                ((w as f32 * scale).round() as u32).max(1),
                ((h as f32 * scale).round() as u32).max(1),
            );
            let mut canvas = RgbImage::new(640, 640);
            let view = if region == [0, 0, im.width(), im.height()] {
                im.clone()
            } else {
                im.crop_imm(x0, y0, w, h)
            };
            let resized = view.resize_exact(rw, rh, FilterType::Triangle).to_rgb8();
            image::imageops::overlay(&mut canvas, &resized, 0, 0);
            let mut out = self.yunet(canvas, rw, rh)?;
            for (b, kp, _) in out.iter_mut() {
                *b = [
                    b[0] / scale + x0 as f32,
                    b[1] / scale + y0 as f32,
                    b[2] / scale,
                    b[3] / scale,
                ];
                for k in kp.iter_mut() {
                    *k = [k[0] / scale + x0 as f32, k[1] / scale + y0 as f32];
                }
            }
            Ok(out)
        }
        /// Recognisable faces (box, identity embedding, score) and the count of all faces.
        #[allow(clippy::type_complexity)]
        #[cfg(test)]
        pub(crate) fn faces(&mut self, im: &DynamicImage) -> Result<(Vec<(String, Vec<f32>, f32)>, usize)> {
            let work = working_copy(im);
            self.faces_with(im, &work)
        }
        /// `work` is `im` shrunk (working_copy): the whole-picture search runs on it, which
        /// is the same as on the original once both are fitted into YuNet's 640 px canvas.
        #[allow(clippy::type_complexity)]
        fn faces_with(&mut self, im: &DynamicImage, work: &DynamicImage) -> Result<(Vec<(String, Vec<f32>, f32)>, usize)> {
            let (w, h) = im.dimensions();
            if w == 0 || h == 0 || work.width() == 0 {
                return Ok((vec![], 0));
            }
            let mut boxes = self.detect_region(work, [0, 0, work.width(), work.height()])?;
            let k = w as f32 / work.width() as f32;
            if k != 1. {
                for (b, kp, _) in boxes.iter_mut() {
                    *b = b.map(|x| x * k);
                    for p in kp.iter_mut() {
                        *p = p.map(|x| x * k);
                    }
                }
            }
            boxes.sort_by(|a, b| b.2.total_cmp(&a.2));
            let mut kept: Vec<Face> = vec![];
            for b in boxes {
                if kept.iter().all(|x| iou(x.0, b.0) < 0.3) {
                    kept.push(b);
                    if kept.len() >= 30 {
                        break;
                    }
                }
            }
            let count = kept.len();
            // Faces under ~40 px yield unreliable identities that drift together (blurry crowd
            // faces merged into one "person"); they still count towards the people tag.
            kept.retain(|f| f.0[2].min(f.0[3]) >= 40.);
            if kept.is_empty() {
                return Ok((vec![], count));
            }
            // Landmarks found on a downscaled photo are coarse, which shifts identity
            // embeddings (median cosine 0.86 to a full-resolution reference). Re-detect each
            // face in a close crop at higher resolution: median 0.94 on Tags' test photos.
            if (640. / w.max(h) as f32) < 0.9 {
                for face in kept.iter_mut().take(16) {
                    let (b, _, _) = *face;
                    let (cx, cy) = (b[0] + b[2] / 2., b[1] + b[3] / 2.);
                    let side = b[2].max(b[3]) * 2.4;
                    let x0 = (cx - side / 2.).max(0.) as u32;
                    let y0 = (cy - side / 2.).max(0.) as u32;
                    let x1 = ((cx + side / 2.) as u32).min(w);
                    let y1 = ((cy + side / 2.) as u32).min(h);
                    if x1 <= x0 + 16 || y1 <= y0 + 16 {
                        continue;
                    }
                    let near = self
                        .detect_region(im, [x0, y0, x1 - x0, y1 - y0])?
                        .into_iter()
                        .filter(|d| iou(d.0, b) > 0.4)
                        .max_by(|a, b2| a.2.total_cmp(&b2.2));
                    if let Some(r) = near {
                        *face = (r.0, r.1, face.2.max(r.2));
                    }
                }
            }
            if self.recognizer.is_none() {
                self.recognizer = Some(session(&self.root.join("sface.onnx"))?);
            }
            let sf = self.recognizer.as_mut().unwrap();
            let mut out = vec![];
            for (b, kp, score) in kept {
                let aligned = align(im, kp);
                let tensor = nchw(&DynamicImage::ImageRgb8(aligned), 112, 112, false, false);
                let y = sf.run(ort::inputs![Tensor::from_array((
                    [1usize, 3, 112, 112],
                    tensor
                ))?])?;
                let (_, v) = y[0].try_extract_tensor::<f32>()?;
                let bb = [
                    (b[0] / w as f32).clamp(0., 1.),
                    (b[1] / h as f32).clamp(0., 1.),
                    (b[2] / w as f32).clamp(0., 1.),
                    (b[3] / h as f32).clamp(0., 1.),
                ];
                out.push((serde_json::to_string(&bb)?, v.to_vec(), score));
            }
            Ok((out, count))
        }
    }
    type Face = ([f32; 4], [[f32; 2]; 5], f32);
    fn iou(a: [f32; 4], b: [f32; 4]) -> f32 {
        let x = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
        let y = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
        let i = x.max(0.) * y.max(0.);
        i / (a[2] * a[3] + b[2] * b[3] - i).max(1e-6)
    }
    // Fit a similarity transform from the five source landmarks to the canonical SFace template.
    fn align(im: &DynamicImage, src: [[f32; 2]; 5]) -> RgbImage {
        let dst = [
            [38.2946f32, 51.6963],
            [73.5318, 51.5014],
            [56.0252, 71.7366],
            [41.5493, 92.3655],
            [70.7299, 92.2041],
        ];
        let mean = |p: [[f32; 2]; 5]| {
            [
                p.iter().map(|v| v[0]).sum::<f32>() / 5.,
                p.iter().map(|v| v[1]).sum::<f32>() / 5.,
            ]
        };
        let sm = mean(src);
        let dm = mean(dst);
        let (mut a, mut b, mut den) = (0., 0., 0.);
        for i in 0..5 {
            let x = src[i][0] - sm[0];
            let y = src[i][1] - sm[1];
            let u = dst[i][0] - dm[0];
            let v = dst[i][1] - dm[1];
            a += x * u + y * v;
            b += x * v - y * u;
            den += x * x + y * y;
        }
        a /= den.max(1e-6);
        b /= den.max(1e-6);
        let tx = dm[0] - a * sm[0] + b * sm[1];
        let ty = dm[1] - b * sm[0] - a * sm[1];
        let d = (a * a + b * b).max(1e-8);
        let rgb = im.to_rgb8();
        let mut out = RgbImage::new(112, 112);
        for y in 0..112 {
            for x in 0..112 {
                let u = x as f32 - tx;
                let v = y as f32 - ty;
                let sx = (a * u + b * v) / d;
                let sy = (-b * u + a * v) / d;
                if sx >= 0.
                    && sy >= 0.
                    && sx < (rgb.width() - 1) as f32
                    && sy < (rgb.height() - 1) as f32
                {
                    let x0 = sx.floor() as u32;
                    let y0 = sy.floor() as u32;
                    let fx = sx - x0 as f32;
                    let fy = sy - y0 as f32;
                    let p: [u8; 3] = std::array::from_fn(|j| {
                        let r = |x, y| rgb.get_pixel(x, y)[j] as f32;
                        ((1. - fy) * ((1. - fx) * r(x0, y0) + fx * r(x0 + 1, y0))
                            + fy * ((1. - fx) * r(x0, y0 + 1) + fx * r(x0 + 1, y0 + 1)))
                        .round() as u8
                    });
                    out.put_pixel(x, y, image::Rgb(p));
                }
            }
        }
        out
    }
}
#[cfg(feature = "ai")]
pub use native::{init_runtime, runtime_lib, session, Engine};
/// Whether the bundled ONNX Runtime library is present.
pub fn runtime_present(assets: &Path) -> bool {
    ["libonnxruntime.dylib", "libonnxruntime.so", "onnxruntime.dll"].iter().any(|n| assets.join("bin").join(n).is_file())
}
#[cfg(not(feature = "ai"))]
pub struct Engine;
#[cfg(not(feature = "ai"))]
impl Engine {
    pub fn new(_: &Path) -> Result<Self> {
        Err(anyhow!("Built without AI feature"))
    }
    pub fn release(&mut self) {}
    fn analyze(&mut self, _: &DynamicImage, _: &DynamicImage) -> Result<ResultFrame> {
        Err(anyhow!("AI disabled"))
    }
}
fn caption(im: &DynamicImage, assets: &Path, cfg: &Config) -> Result<String> {
    if cfg.caption_mode == "off" {
        return Ok(String::new());
    }
    let mut temp = tempfile::Builder::new().suffix(".jpg").tempfile()?;
    im.thumbnail(640, 640)
        .write_to(temp.as_file_mut(), image::ImageFormat::Jpeg)?;
    if cfg.caption_mode == "smolvlm" {
        let exe =
            config::tool(assets, "llama-mtmd-cli").context("Bundled llama-mtmd-cli missing")?;
        let m = assets.join("models");
        let mut cmd = config::command(exe);
        cmd.arg("-m").arg(m.join("smolvlm.gguf")).arg("--mmproj").arg(m.join("smolvlm-mmproj.gguf")).arg("--image").arg(temp.path()).args(["-p","Describe the visible objects, scene, and any likely event in one short factual sentence. Do not guess identities.","-n","80","-t","1","-c","2048","--no-display-prompt","--no-conversation"]);
        let s = String::from_utf8_lossy(&media::command_output(cmd, 180, 64 * 1024)?)
            .trim()
            .to_string();
        return Ok(s.chars().take(1000).collect());
    }
    if cfg.caption_mode == "external" || cfg.caption_mode == "florence" {
        let url = url::Url::parse(&cfg.external_url)?;
        let local = matches!(
            url.host_str(),
            Some("127.0.0.1" | "localhost" | "[::1]" | "::1")
        );
        if !local && (!cfg.allow_remote || url.scheme() != "https") {
            return Err(anyhow!("Remote vision requires explicit consent and HTTPS"));
        }
        if url.scheme() != "http" && url.scheme() != "https" {
            return Err(anyhow!("Invalid API scheme"));
        }
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD.encode(std::fs::read(temp.path())?);
        let body = json!({"model":cfg.external_model,"messages":[{"role":"user","content":[{"type":"text","text":"Describe visible objects and likely event briefly. Do not guess identities."},{"type":"image_url","image_url":{"url":format!("data:image/jpeg;base64,{b64}")}}]}],"max_tokens":120});
        let agent = ureq::AgentBuilder::new()
            .timeout(std::time::Duration::from_secs(90))
            .redirects(0)
            .build();
        let mut r = agent.post(url.as_str());
        if let Ok(key) = std::env::var("TAGS_API_KEY") {
            r = r.set("Authorization", &format!("Bearer {key}"));
        }
        let v: Value = r.send_json(body)?.into_json()?;
        return Ok(v["choices"][0]["message"]["content"]
            .as_str()
            .context("Vision response missing text")?
            .chars()
            .take(1000)
            .collect());
    }
    Err(anyhow!("Unsupported caption mode"))
}
/// The next picture, decoded on another thread while the current one is analysed: decoding a
/// 12 MP JPEG takes about 60 ms, a quarter of the time per photo.
type Prefetched = (PathBuf, (u64, i64), std::thread::JoinHandle<Result<DynamicImage>>);
static PREFETCH: std::sync::Mutex<Option<Prefetched>> = std::sync::Mutex::new(None);
fn prefetch_next(c: &Connection, assets: &Path, current: &str) {
    let next: Option<String> = c
        .query_row(
            "SELECT hash FROM assets WHERE ai_state='pending' AND copies>0 AND kind='image' AND hash!=?1 ORDER BY created DESC, rowid DESC LIMIT 1",
            [current],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    let Some(p) = next.and_then(|h| db::best_path(c, &h).ok()).map(PathBuf::from) else { return };
    let Ok(stamp) = media::mtime(&p) else { return };
    let (path, assets) = (p.clone(), assets.to_path_buf());
    let handle = std::thread::spawn(move || {
        config::background_priority();
        media::read_image(&path, &assets)
    });
    *PREFETCH.lock().unwrap() = Some((p, stamp, handle));
}
/// The picture at `path`, from the prefetch when it's this one and the file hasn't changed.
fn decode(path: &Path, stamp: (u64, i64), assets: &Path) -> Result<DynamicImage> {
    let pre = PREFETCH.lock().unwrap().take();
    if let Some((p, st, h)) = pre {
        if p == path && st == stamp {
            if let Ok(r) = h.join() {
                return r;
            }
        }
    }
    media::read_image(path, assets)
}
/// Threads for each model session; set from the config before the engine loads a model.
pub static THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
/// Analyse the next pending item, newest first. `on_start` receives its hash and path.
/// Returns the hash and whether analysis succeeded, or None when nothing is pending.
pub fn next(
    c: &Connection,
    engine: &mut Engine,
    assets: &Path,
    cfg: &Config,
    decoded: &mut Option<DynamicImage>,
    faces: &mut db::FaceIndex,
    on_start: &mut dyn FnMut(&str, &str),
) -> Result<Option<(String, std::result::Result<(), String>)>> {
    let row:Option<(String,String,String)>=c.query_row("SELECT hash,kind,frame_times FROM assets WHERE ai_state='pending' AND copies>0 ORDER BY created DESC, rowid DESC LIMIT 1",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    let Some((h, kind, times)) = row else {
        return Ok(None);
    };
    let result = (|| -> Result<()> {
        let path = PathBuf::from(db::best_path(c, &h)?);
        on_start(&h, &path.to_string_lossy());
        let initial = media::mtime(&path)?;
        if db::known(c, &path.to_string_lossy(), initial.0, initial.1)?.as_deref()
            != Some(h.as_str())
        {
            return Err(anyhow!("File changed; rescan required"));
        }
        let mut times: Vec<f64> = serde_json::from_str(&times).unwrap_or_default();
        if kind == "image" {
            media::check_jpeg(&path)?;
            times = vec![0.]
        } else if times.is_empty() {
            return Err(anyhow!("No decoded video frames"));
        }
        let mut results = vec![];
        let mut colors = vec![];
        let mut pixels = None;
        let mut text = String::new();
        let mut caption_error = String::new();
        let mut last_error = None;
        for t in times {
            let im = if kind == "image" {
                let im = decode(&path, initial, assets)?;
                prefetch_next(c, assets, &h);
                im
            } else {
                // A moment that won't decode (past the last frame of a very short clip, a
                // damaged stretch) is skipped; the video fails only if none decodes.
                match media::frame(&path, assets, t) {
                    Ok(im) => im,
                    Err(e) => {
                        last_error = Some(e);
                        continue;
                    }
                }
            };
            let work = working_copy(&im);
            let r = if im.width().min(im.height()) < 32 {
                // Very small icons give spurious object labels and meaningless vectors.
                ResultFrame { colors: fingerprint::color_names(&work), ..Default::default() }
            } else {
                engine.analyze(&im, &work)?
            };
            let first = results.is_empty();
            if first {
                colors = r.colors.clone();
                pixels = Some(crate::quality::measure(&work));
            }
            // "florence" was a developer-only local service; descriptions are now made on
            // this computer by their own stage (describe.rs).
            if first && cfg.caption_mode != "off" && cfg.caption_mode != "florence" {
                match caption(&im, assets, cfg) {
                    Ok(s) => text = s,
                    Err(e) => caption_error = e.to_string(),
                }
            }
            if kind == "image" {
                *decoded = Some(im);
            }
            results.push((t, r));
        }
        if results.is_empty() {
            return Err(last_error.unwrap_or_else(|| anyhow!("No decoded video frames")));
        }
        if media::mtime(&path)? != initial {
            return Err(anyhow!("File changed while analyzing"));
        }
        let tx = c.unchecked_transaction()?;
        let previous: Vec<i64> = tx
            .prepare("SELECT DISTINCT person_id FROM faces WHERE hash=?1 AND person_id IS NOT NULL")?
            .query_map([&h], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        tx.execute("DELETE FROM faces WHERE hash=?1", [&h])?;
        tx.execute("DELETE FROM tags WHERE hash=?1 AND source='ai'", [&h])?;
        if !colors.is_empty() {
            // Colour names measured from pixels; also drops the single average-colour tag that
            // older versions stored as metadata.
            tx.execute(
                "DELETE FROM tags WHERE hash=?1 AND (source='color' OR (source='metadata' AND name IN ('red','orange','yellow','green','blue','purple','black','white','gray','mixed')))",
                [&h],
            )?;
            for (name, share) in &colors {
                db::tag(&tx, &h, name, "color", *share)?;
            }
            let names: Vec<&str> = colors.iter().map(|x| x.0).collect();
            tx.execute("UPDATE assets SET color=?1 WHERE hash=?2", params![names.join(","), h])?;
        }
        let mut vectors = vec![];
        let mut frames = vec![];
        let mut any_faces = false;
        let mut labels = std::collections::BTreeMap::<String, f32>::new();
        for (t, r) in results {
            for (l, s) in r.labels {
                labels.entry(l).and_modify(|v| *v = v.max(s)).or_insert(s);
            }
            if let Some(v) = r.embedding {
                if kind == "video" {
                    frames.push((t, v.clone()));
                }
                vectors.push(v)
            }
            any_faces |= r.face_count > 0;
            for (bbox, v, s) in r.faces {
                // The user said this isn't a face they want (a poster, a statue…).
                if crate::edits::face_rejected(&tx, &h, &bbox, t)? {
                    continue;
                }
                faces.cluster(
                    &tx,
                    &h,
                    &bbox,
                    t,
                    &fingerprint::compact(&v),
                    s,
                    cfg.face_threshold,
                    &previous,
                )?;
            }
        }
        for (name, confidence) in labels {
            db::tag(&tx, &h, &name, "ai", confidence)?;
        }
        if any_faces {
            db::tag(&tx, &h, "people", "ai", 1.)?;
        } else {
            db::tag(&tx, &h, "no detected faces", "ai", 1.)?;
        }
        let mut avg = vectors
            .first()
            .map(|v| vec![0.; v.len()])
            .unwrap_or_default();
        for v in &vectors {
            for (a, x) in avg.iter_mut().zip(v) {
                *a += x;
            }
        }
        let packed = fingerprint::compact(&avg);
        let quality = pixels.filter(|_| !packed.is_empty()).and_then(|px| crate::quality::score(&packed, &px));
        tx.execute(
            "UPDATE assets SET embedding=?1,caption=?2,ai_state='done',ai_error=?3,quality=?4 WHERE hash=?5",
            params![packed, text, caption_error, quality, h],
        )?;
        // Each moment's own vector, so search by meaning can find (and open at) the moment.
        crate::vindex::save_frames(&tx, &h, &frames)?;
        crate::edits::apply_rejections(&tx, &h)?;
        crate::scene::derive(&tx, assets, &h)?; // Also refreshes the search row.
        tx.commit()?;
        Ok(())
    })();
    if let Err(e) = &result {
        *faces = db::FaceIndex::default();
        c.execute(
            "UPDATE assets SET ai_state='error',ai_error=?1 WHERE hash=?2",
            params![e.to_string(), h],
        )?;
    }
    Ok(Some((h, result.map_err(|e| e.to_string()))))
}
pub fn available(assets: &Path) -> bool {
    ["vision_model.onnx", "yunet.onnx", "sface.onnx"]
        .iter()
        .all(|x| assets.join("models").join(x).is_file())
        && (assets.join("models/labels.json").is_file()
            || ["text_model.onnx", "tokenizer.json"]
                .iter()
                .all(|x| assets.join("models").join(x).is_file()))
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Prints what the face pipeline finds in the files listed in TAGS_PROBE (one per line):
    /// `cargo test --release probe_faces -- --ignored --nocapture`.
    #[cfg(feature = "ai")]
    #[test]
    #[ignore]
    fn probe_faces() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        let mut e = Engine::new(&root).unwrap();
        for p in std::env::var("TAGS_PROBE").unwrap_or_default().lines().filter(|l| !l.is_empty()) {
            let im = crate::media::read_image(Path::new(p), &root).unwrap();
            let r = e.image(&im).unwrap();
            let tags: Vec<String> = r.labels.iter().map(|(l, c)| format!("{l} {c:.2}")).collect();
            println!("TAGS\t{p}\t{}\t{}", r.face_count, tags.join(", "));
            let (faces, n) = e.faces(&im).unwrap();
            for (bbox, v, score) in faces {
                println!("FACE\t{p}\t{bbox}\t{score}\t{}", serde_json::to_string(&v).unwrap());
            }
            println!("COUNT\t{p}\t{n}");
        }
    }
    /// Where the time goes per picture: `TAGS_PROBE` lists files.
    /// `cargo test --release probe_timing -- --ignored --nocapture`.
    #[cfg(feature = "ai")]
    #[test]
    #[ignore]
    fn probe_timing() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        THREADS.store(4, std::sync::atomic::Ordering::Relaxed);
        let mut e = Engine::new(&root).unwrap();
        let (mut td, mut tall, mut tf, mut tc) = (0., 0., 0., 0.);
        let files: Vec<String> = std::env::var("TAGS_PROBE").unwrap().lines().map(String::from).collect();
        let _ = e.image(&crate::media::read_image(Path::new(&files[0]), &root).unwrap());
        for p in &files {
            let t = std::time::Instant::now();
            let im = crate::media::read_image(Path::new(p), &root).unwrap();
            td += t.elapsed().as_secs_f64();
            let t = std::time::Instant::now();
            let _ = e.image(&im).unwrap();
            tall += t.elapsed().as_secs_f64();
            let t = std::time::Instant::now();
            let _ = e.faces(&im).unwrap();
            tf += t.elapsed().as_secs_f64();
            let t = std::time::Instant::now();
            let _ = fingerprint::color_names(&im);
            tc += t.elapsed().as_secs_f64();
        }
        let n = files.len() as f64 * 0.001;
        println!("per picture: decode {:.0} ms, analysis {:.0} ms (faces {:.0} ms, colours {:.0} ms)", td / n, tall / n, tf / n, tc / n);
    }
    /// Writes "file,feature…,vector…" rows for TAGS_PROBE's files to TAGS_PROBE_OUT, to fit
    /// the quality model (quality.rs).
    #[cfg(feature = "ai")]
    #[test]
    #[ignore]
    fn probe_quality_features() {
        use std::io::Write;
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        THREADS.store(4, std::sync::atomic::Ordering::Relaxed);
        let mut e = Engine::new(&root).unwrap();
        let mut out = std::fs::File::create(std::env::var("TAGS_PROBE_OUT").unwrap()).unwrap();
        for p in std::env::var("TAGS_PROBE").unwrap().lines() {
            let im = crate::media::read_image(Path::new(p), &root).unwrap();
            let r = e.image(&im).unwrap();
            let px = crate::quality::measure(&working_copy(&im));
            let v = fingerprint::compact(&r.embedding.unwrap());
            let row: Vec<String> = px.features().iter().map(|x| x.to_string()).chain(v.iter().map(|x| (*x as i8).to_string())).collect();
            writeln!(out, "{},{}", Path::new(p).file_name().unwrap().to_string_lossy(), row.join(",")).unwrap();
        }
    }
    fn score(label: &str, cos: f32, mean: f32) -> Score<'_> {
        Score { label, cos, mean }
    }
    #[test]
    fn prefers_specific_labels_and_adds_parents() {
        let t = select_labels(&[
            score("person", 0.120, 0.078),
            score("gift box", 0.112, 0.020),
            score("Christmas tree", 0.110, 0.025),
            score("sky", 0.060, 0.062),
        ], &Evidence::default());
        let names: Vec<_> = t.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(names[..2], ["gift box", "Christmas tree"]);
        assert!(!names.contains(&"sky"));
        assert!(t[0].1 == 1.);
    }
    #[test]
    fn screen_labels_need_a_screen() {
        let portrait = select_labels(&[
            score("smiling person", 0.124, 0.050),
            score("code editor", 0.101, 0.010),
        ], &Evidence::default());
        assert!(portrait.iter().all(|x| x.0 != "code editor"));
        let shot = select_labels(&[
            score("web page", 0.151, 0.012),
            score("smiling person", 0.090, 0.050),
        ], &Evidence::default());
        assert_eq!(shot[0].0, "web page");
        assert!(shot.iter().any(|x| x.0 == "screenshot"));
    }
    #[test]
    fn specific_dishes_need_a_food_picture() {
        let selfie = select_labels(&[
            score("selfie", 0.117, 0.064),
            score("dosa", 0.102, 0.040),
            score("food", 0.045, 0.050),
        ], &Evidence::default());
        assert!(selfie.iter().all(|x| x.0 != "dosa" && x.0 != "food"));
        let plate = select_labels(&[score("dosa", 0.15, 0.040), score("food", 0.14, 0.050)], &Evidence::default());
        assert_eq!(plate[0].0, "dosa");
    }
    #[test]
    fn other_sources_overrule_the_image_model() {
        let scores = [score("couple", 0.12, 0.02), score("people hugging", 0.118, 0.02), score("selfie", 0.115, 0.03)];
        let one = select_labels(&scores, &Evidence { faces: Some(1), colorful: None });
        assert!(one.iter().all(|(l, _)| l != "couple" && l != "people hugging"), "{one:?}");
        assert!(one.iter().any(|(l, _)| l == "selfie"));
        let two = select_labels(&scores, &Evidence { faces: Some(2), colorful: None });
        assert!(two.iter().any(|(l, _)| l == "couple"));
        let holi = [score("Holi", 0.12, 0.02), score("festival", 0.118, 0.02)];
        assert!(select_labels(&holi, &Evidence { faces: None, colorful: Some(false) }).iter().all(|(l, _)| l != "Holi"));
        assert!(select_labels(&holi, &Evidence { faces: None, colorful: Some(true) }).iter().any(|(l, _)| l == "Holi"));
    }
    #[test]
    fn rejects_weak_matches() {
        assert!(select_labels(&[score("beach", 0.05, 0.0), score("ocean", 0.045, 0.0)], &Evidence::default()).is_empty());
    }
}
