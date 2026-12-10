// The tag-selection helpers are only reachable from the native engine (feature "ai").
#![cfg_attr(not(feature = "ai"), allow(dead_code))]
use crate::{
    config::{self, Config},
    db, fingerprint, media,
};
use anyhow::{anyhow, Context, Result};
use image::DynamicImage;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    process::Command,
};
const LABELS: &[&str] = &[
    "person",
    "group of people",
    "portrait",
    "selfie",
    "child",
    "baby",
    "couple",
    "family gathering",
    "friends",
    "wedding",
    "wedding ceremony",
    "bride",
    "birthday party",
    "birthday cake",
    "Christmas celebration",
    "Diwali celebration",
    "Halloween",
    "festival",
    "graduation",
    "concert",
    "party",
    "dancing",
    "sports event",
    "football",
    "basketball",
    "beach",
    "ocean",
    "sea waves",
    "lake",
    "river",
    "waterfall",
    "mountains",
    "snowy mountains",
    "hills",
    "forest",
    "desert",
    "canyon",
    "countryside",
    "field of flowers",
    "garden",
    "park",
    "tree",
    "sky",
    "clouds",
    "sunset",
    "sunrise",
    "night sky",
    "milky way",
    "stars",
    "rain",
    "snow",
    "fog",
    "city skyline",
    "city street",
    "skyscrapers",
    "bridge",
    "architecture",
    "historic building",
    "castle",
    "temple",
    "church",
    "mosque",
    "monument",
    "tower",
    "landmark",
    "harbor",
    "boat",
    "island",
    "food",
    "meal",
    "breakfast",
    "pizza",
    "burger",
    "pasta",
    "salad",
    "sushi",
    "dessert",
    "cake",
    "fruit",
    "vegetables",
    "coffee",
    "drinks",
    "cocktail",
    "wine",
    "restaurant",
    "cafe",
    "kitchen",
    "bar",
    "flowers",
    "plant",
    "dog",
    "puppy",
    "cat",
    "kitten",
    "pet",
    "bird",
    "horse",
    "hamster",
    "wildlife",
    "insect",
    "car",
    "vintage car",
    "van",
    "motorcycle",
    "bicycle",
    "airplane",
    "airplane window",
    "train",
    "road",
    "road trip",
    "computer",
    "laptop",
    "phone",
    "screenshot",
    "document",
    "receipt",
    "book",
    "text",
    "map",
    "diagram",
    "artwork",
    "painting",
    "curtains",
    "furniture",
    "bedroom",
    "living room",
    "indoor room",
    "office",
    "meeting",
    "school",
    "shopping",
    "fashion",
    "sunglasses",
    "music",
    "microphone",
    "fireworks",
    "confetti",
    "balloons",
    "candles",
    "travel",
    "hiking",
    "camping",
    "outdoor landscape",
    "nature",
    "nightlife",
    "neon lights",
    "swimming pool",
    "stage",
    "ice cream",
    "noodles",
    "steak",
    "french fries",
    "donut",
    "bread",
    "soup",
    "tent",
    "crowd",
    "statue",
    "market",
    "chart",
    "handwriting",
    "whiteboard",
    "source code",
    "chat messages",
    "social media post",
    "QR code",
];
/// SigLIP 2 base/16-224 learned calibration (exp(logit_scale), logit_bias), read from
/// google/siglip2-base-patch16-224 model.safetensors. sigmoid(SCALE*cos + BIAS) is the
/// model's own image–text match probability.
const SIGLIP_SCALE: f32 = 112.6838;
const SIGLIP_BIAS: f32 = -16.771725;
/// Broader tags implied by a specific one, so searching "pet" or "food" also finds them.
const IMPLIED: &[(&str, &str)] = &[
    ("cat", "pet"),
    ("kitten", "pet"),
    ("dog", "pet"),
    ("puppy", "pet"),
    ("hamster", "pet"),
    ("pizza", "food"),
    ("burger", "food"),
    ("pasta", "food"),
    ("salad", "food"),
    ("sushi", "food"),
    ("dessert", "food"),
    ("cake", "food"),
    ("birthday cake", "food"),
    ("bride", "wedding"),
    ("wedding ceremony", "wedding"),
    ("snowy mountains", "mountains"),
    ("milky way", "night sky"),
    ("skyscrapers", "city"),
    ("city skyline", "city"),
    ("city street", "city"),
    ("ice cream", "dessert"),
    ("donut", "dessert"),
    ("ice cream", "food"),
    ("donut", "food"),
    ("steak", "food"),
    ("noodles", "food"),
    ("soup", "food"),
    ("french fries", "food"),
    ("bread", "food"),
    ("tent", "camping"),
    ("chat messages", "screenshot"),
    ("social media post", "screenshot"),
];
pub fn probability(cos: f32) -> f32 {
    1. / (1. + (-(SIGLIP_SCALE * cos + SIGLIP_BIAS)).exp())
}
/// Pick tags from cosine scores sorted high to low. SigLIP is conservative on short prompts,
/// so a fixed probability cut drops correct tags (a clear cat photo scores ~1%). Keep every
/// confident match, plus the best match and close runners-up when the best is meaningful.
/// Tuned by grid search on 522 labelled images (SUN397 scenes, Food-101, Oxford pets,
/// WebSight screenshots, CORD receipts): best tag correct 90.4%, a correct tag shown 95.4%,
/// about 2 tags per image, no image left untagged. Stored confidence is the probability.
pub fn select_labels(sorted: &[(String, f32)]) -> Vec<(String, f32)> {
    let Some(top) = sorted.first().map(|x| x.1) else {
        return vec![];
    };
    let mut out: Vec<(String, f32)> = vec![];
    for (rank, (label, cos)) in sorted.iter().take(8).enumerate() {
        let p = probability(*cos);
        if p >= 0.10 || (top >= 0.08 && rank < 4 && *cos >= top - 0.012) {
            out.push((label.clone(), p));
        }
        if out.len() >= 5 {
            break;
        }
    }
    let mut implied = vec![];
    for (label, p) in &out {
        for (child, parent) in IMPLIED {
            if label == child && !out.iter().chain(implied.iter()).any(|(l, _)| l == parent) {
                implied.push((parent.to_string(), *p));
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
}
#[cfg(feature = "ai")]
mod native {
    use super::*;
    use image::{imageops::FilterType, GenericImageView, RgbImage};
    use ort::{session::Session, value::Tensor};
    use tokenizers::Tokenizer;
    pub struct Engine {
        root: PathBuf,
        labels: Option<Vec<Vec<f32>>>,
        vision: Option<Session>,
        detector: Option<Session>,
        recognizer: Option<Session>,
    }
    fn session(p: &Path) -> Result<Session> {
        if !p.is_file() {
            return Err(anyhow!("Missing model {}", p.display()));
        }
        Ok(Session::builder()?
            .with_intra_threads(1)?
            .with_inter_threads(1)?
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
            ort::init_from(lib.to_string_lossy().into_owned()).commit()?;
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
        #[allow(dead_code)]
        pub fn query(&self, q: &str) -> Result<Vec<u8>> {
            Ok(fingerprint::compact(&self.text(&[q])?.remove(0)))
        }
        pub fn image(&mut self, im: &DynamicImage) -> Result<ResultFrame> {
            if self.labels.is_none() {
                let p = self.root.join("labels.json");
                let values = if p.is_file() {
                    let data: std::collections::HashMap<String, Vec<f32>> =
                        serde_json::from_slice(&std::fs::read(&p)?)?;
                    LABELS
                        .iter()
                        .map(|label| {
                            data.get(*label)
                                .filter(|v| v.len() == 768)
                                .cloned()
                                .map(normalize)
                                .context("Missing label vector")
                        })
                        .collect::<Result<Vec<_>>>()?
                } else {
                    self.text(LABELS)?
                };
                self.labels = Some(values);
            }
            if self.vision.is_none() {
                self.vision = Some(session(&self.root.join("vision_model.onnx"))?);
            }
            let s = self.vision.as_mut().unwrap();
            let input = nchw(im, 224, 224, false, true);
            let o = s.run(ort::inputs![Tensor::from_array((
                [1usize, 3, 224, 224],
                input
            ))?])?;
            let (_, v) = o[0].try_extract_tensor::<f32>()?;
            let v = normalize(v.to_vec());
            let mut scores: Vec<_> = LABELS
                .iter()
                .zip(self.labels.as_ref().unwrap())
                .filter(|(_, t)| t.len() == v.len())
                .map(|(l, t)| {
                    (
                        l.to_string(),
                        v.iter().zip(t).map(|(a, b)| a * b).sum::<f32>(),
                    )
                })
                .collect();
            scores.sort_by(|a, b| b.1.total_cmp(&a.1));
            let scores = select_labels(&scores);
            drop(o);
            let (faces, face_count) = self.faces(im)?;
            Ok(ResultFrame {
                embedding: Some(v),
                labels: scores,
                faces,
                face_count,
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
        fn faces(&mut self, im: &DynamicImage) -> Result<(Vec<(String, Vec<f32>, f32)>, usize)> {
            let (w, h) = im.dimensions();
            if w == 0 || h == 0 {
                return Ok((vec![], 0));
            }
            let mut boxes = self.detect_region(im, [0, 0, w, h])?;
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
                    let mut p = [0; 3];
                    for j in 0..3 {
                        let r = |x, y| rgb.get_pixel(x, y)[j] as f32;
                        p[j] = ((1. - fy) * ((1. - fx) * r(x0, y0) + fx * r(x0 + 1, y0))
                            + fy * ((1. - fx) * r(x0, y0 + 1) + fx * r(x0 + 1, y0 + 1)))
                        .round() as u8;
                    }
                    out.put_pixel(x, y, image::Rgb(p));
                }
            }
        }
        out
    }
}
#[cfg(feature = "ai")]
pub use native::Engine;
#[cfg(not(feature = "ai"))]
pub struct Engine;
#[cfg(not(feature = "ai"))]
impl Engine {
    pub fn new(_: &Path) -> Result<Self> {
        Err(anyhow!("Built without AI feature"))
    }
    pub fn release(&mut self) {}
    #[allow(dead_code)]
    pub fn query(&self, _: &str) -> Result<Vec<u8>> {
        Err(anyhow!("AI disabled"))
    }
    fn image(&mut self, _: &DynamicImage) -> Result<ResultFrame> {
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
        let mut cmd = Command::new(exe);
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
pub fn next(c: &Connection, engine: &mut Engine, assets: &Path, cfg: &Config) -> Result<bool> {
    let row:Option<(String,String,String)>=c.query_row("SELECT hash,kind,frame_times FROM assets WHERE ai_state='pending' AND EXISTS(SELECT 1 FROM locations WHERE hash=assets.hash AND present=1) ORDER BY created LIMIT 1",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional()?;
    let Some((h, kind, times)) = row else {
        return Ok(false);
    };
    let result = (|| -> Result<()> {
        let path = PathBuf::from(db::best_path(c, &h)?);
        let initial = media::mtime(&path)?;
        if db::known(c, &path.to_string_lossy(), initial.0, initial.1)?.as_deref()
            != Some(h.as_str())
        {
            return Err(anyhow!("File changed; rescan required"));
        }
        let mut times: Vec<f64> = serde_json::from_str(&times).unwrap_or_default();
        if kind == "image" {
            times = vec![0.]
        } else if times.is_empty() {
            return Err(anyhow!("No decoded video frames"));
        }
        let mut results = vec![];
        let mut text = String::new();
        let mut caption_error = String::new();
        for (i, t) in times.into_iter().enumerate() {
            let im = if kind == "image" {
                media::read_image(&path, assets)?
            } else {
                media::frame(&path, assets, t)?
            };
            let r = engine.image(&im)?;
            if i == 0 && cfg.caption_mode != "off" {
                match caption(&im, assets, cfg) {
                    Ok(s) => text = s,
                    Err(e) => caption_error = e.to_string(),
                }
            }
            results.push((t, r));
        }
        if media::mtime(&path)? != initial {
            return Err(anyhow!("File changed while analyzing"));
        }
        let tx = c.unchecked_transaction()?;
        tx.execute("DELETE FROM faces WHERE hash=?1", [&h])?;
        tx.execute("DELETE FROM tags WHERE hash=?1 AND source='ai'", [&h])?;
        let mut vectors = vec![];
        let mut any_faces = false;
        for (t, r) in results {
            for (l, s) in r.labels {
                db::tag(&tx, &h, &l, "ai", s)?;
            }
            if let Some(v) = r.embedding {
                vectors.push(v)
            }
            any_faces |= r.face_count > 0;
            let mut in_frame: Vec<i64> = vec![];
            for (bbox, v, s) in r.faces {
                let id = db::face_cluster(
                    &tx,
                    &h,
                    &bbox,
                    t,
                    &fingerprint::compact(&v),
                    s,
                    cfg.face_threshold,
                    &in_frame,
                )?;
                in_frame.push(id);
            }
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
        tx.execute(
            "UPDATE assets SET embedding=?1,caption=?2,ai_state='done',ai_error=?3 WHERE hash=?4",
            params![fingerprint::compact(&avg), text, caption_error, h],
        )?;
        db::refresh(&tx, &h)?;
        tx.commit()?;
        Ok(())
    })();
    if let Err(e) = result {
        c.execute(
            "UPDATE assets SET ai_state='error',ai_error=?1 WHERE hash=?2",
            params![e.to_string(), h],
        )?;
    }
    Ok(true)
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
    fn scores(v: &[(&str, f32)]) -> Vec<(String, f32)> {
        v.iter().map(|(l, s)| (l.to_string(), *s)).collect()
    }
    #[test]
    fn keeps_clear_top_match_and_implies_parent() {
        let t = select_labels(&scores(&[
            ("cat", 0.111),
            ("kitten", 0.088),
            ("sky", 0.080),
        ]));
        let names: Vec<_> = t.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(names, ["cat", "pet"]);
    }
    #[test]
    fn rejects_weak_matches() {
        assert!(select_labels(&scores(&[("beach", 0.07), ("ocean", 0.065)])).is_empty());
    }
    #[test]
    fn calibrated_probability_is_monotonic() {
        assert!(probability(0.15) > 0.5 && probability(0.10) < 0.01);
    }
}
