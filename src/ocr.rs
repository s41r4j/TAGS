//! Text in pictures: reads the words in photos, screenshots and scans so search finds them.
//! The text is stored per item (table `ocr`) and indexed for search; it never becomes tags.
//!
//! Models: PP-OCRv6 small detection and recognition (PaddlePaddle, Apache-2.0), ONNX.
//! Detection marks where text is; each found line is cut out, turned upright and read.
//! Measured on this code (`probe_ocr`, scored against each set's ground truth; CHANGELOG 0.0.2): words
//! of three or more letters found 98.0% on 60 screenshot-like pages, 94.9% on 100 receipts
//! (CORD) and 52.5% on Total-Text's 300 photos, which are mostly curved, stylised shop signs.
// Without the `ai` feature only the stored-text side (table, search) is compiled in.
#![cfg_attr(not(feature = "ai"), allow(dead_code, unused_imports))]
use anyhow::{anyhow, Context, Result};
use image::{imageops::FilterType, DynamicImage, GenericImageView, RgbImage};
use rusqlite::{params, Connection};
use std::path::Path;

/// Bump when the reading changes, to read every picture again.
pub const VERSION: i64 = 1;
/// Longer side of the picture given to the detector. 1280 and 1600 found no more words on the
/// test sets and took 1.4-1.7× longer.
const LIMIT: u32 = 960;
/// Probability that marks a text pixel, and the mean a found box needs.
const THRESH: f32 = 0.3;
const BOX: f32 = 0.5;
/// Lines read with less confidence are dropped: precision 0.88 → 0.91 on receipts for no loss
/// of recall.
const MIN_CONF: f32 = 0.8;
const HEIGHT: u32 = 48;
/// Most lines kept from one picture (a dense screenshot has a few hundred).
const MAX_LINES: usize = 600;

/// Text read with the larger models (models::READPLUS) is stored as this version plus PLUS.
const PLUS: i64 = 1000;
/// Whether the larger models are installed.
pub fn plus(assets: &Path) -> bool {
    crate::models::installed(assets, &crate::models::READPLUS)
}
/// What each picture's text should have been read by: pictures read by the small models
/// before the larger ones were installed are read again only where they had text.
fn wanted(plus: bool) -> String {
    if plus {
        format!("(o.v IS NULL OR o.v<{VERSION} OR (o.v<{} AND o.text!=''))", VERSION + PLUS)
    } else {
        format!("(o.v IS NULL OR o.v<{VERSION})")
    }
}
pub fn available(assets: &Path) -> bool {
    ["ocr_det.onnx", "ocr_rec.onnx", "ocr_dict.json"]
        .iter()
        .all(|f| assets.join("models").join(f).is_file())
}

/// A rotated rectangle as its four corners: top-left, top-right, bottom-right, bottom-left
/// of the text, in picture pixels.
#[derive(Clone, Copy, Debug)]
pub struct Quad([[f32; 2]; 4]);

/// Minimum-area rectangle around a set of points (rotating calipers over the convex hull).
/// Returns centre, unit direction of one side, and the side lengths along it and across.
fn min_area_rect(pts: &mut [[f32; 2]]) -> Option<([f32; 2], [f32; 2], f32, f32)> {
    let hull = convex_hull(pts);
    if hull.len() < 3 {
        return None;
    }
    // (area, centre, long axis, length, width)
    type Rect = (f32, [f32; 2], [f32; 2], f32, f32);
    let mut best: Option<Rect> = None;
    for i in 0..hull.len() {
        let a = hull[i];
        let b = hull[(i + 1) % hull.len()];
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-6 {
            continue;
        }
        let u = [dx / len, dy / len];
        let v = [-u[1], u[0]];
        let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in &hull {
            let pu = p[0] * u[0] + p[1] * u[1];
            let pv = p[0] * v[0] + p[1] * v[1];
            u0 = u0.min(pu);
            u1 = u1.max(pu);
            v0 = v0.min(pv);
            v1 = v1.max(pv);
        }
        let area = (u1 - u0) * (v1 - v0);
        if best.as_ref().is_none_or(|b| area < b.0) {
            let (cu, cv) = ((u0 + u1) / 2., (v0 + v1) / 2.);
            let c = [cu * u[0] + cv * v[0], cu * u[1] + cv * v[1]];
            best = Some((area, c, u, u1 - u0, v1 - v0));
        }
    }
    best.map(|(_, c, u, w, h)| (c, u, w, h))
}

/// Andrew's monotone chain; sorts `pts` in place.
fn convex_hull(pts: &mut [[f32; 2]]) -> Vec<[f32; 2]> {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let cross = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut h: Vec<[f32; 2]> = Vec::with_capacity(pts.len() * 2);
    for &p in pts.iter() {
        while h.len() >= 2 && cross(h[h.len() - 2], h[h.len() - 1], p) <= 0. {
            h.pop();
        }
        h.push(p);
    }
    let lower = h.len() + 1;
    for &p in pts.iter().rev().skip(1) {
        while h.len() >= lower && cross(h[h.len() - 2], h[h.len() - 1], p) <= 0. {
            h.pop();
        }
        h.push(p);
    }
    h.pop();
    h
}

/// Text boxes from the detector's probability map (`w`×`h`), in map pixels.
/// Top to bottom, then left to right. Boxes whose tops are within half a line of the first
/// box of a line join that line. Lines are found in one pass first, because comparing two
/// boxes at a time ("same line if close") isn't a consistent order, and Rust's sort may
/// panic when given one.
fn reading_order(quads: &mut Vec<Quad>) {
    let top = |q: &Quad| q.0[0][1].min(q.0[1][1]);
    let height = |q: &Quad| (q.0[3][1] - q.0[0][1]).abs();
    quads.sort_by(|a, b| top(a).total_cmp(&top(b)));
    let mut keyed = Vec::with_capacity(quads.len());
    let (mut line, mut line_top, mut line_h) = (0usize, f32::NEG_INFINITY, 0f32);
    for q in quads.drain(..) {
        if top(&q) - line_top >= line_h.min(height(&q)) / 2. {
            line += 1;
            line_top = top(&q);
            line_h = height(&q);
        }
        keyed.push((line, q.0[0][0], q));
    }
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    quads.extend(keyed.into_iter().map(|k| k.2));
}

pub fn boxes(prob: &[f32], w: usize, h: usize) -> Vec<Quad> {
    let mut label = vec![0u32; w * h];
    let mut out = vec![];
    let mut next = 0u32;
    let mut stack = vec![];
    for start in 0..w * h {
        if label[start] != 0 || prob[start] <= THRESH {
            continue;
        }
        next += 1;
        label[start] = next;
        stack.push(start);
        // Edge pixels of each row are enough for the hull.
        let mut rows: std::collections::HashMap<usize, (usize, usize)> = Default::default();
        let mut n = 0usize;
        while let Some(i) = stack.pop() {
            n += 1;
            let (x, y) = (i % w, i / w);
            let e = rows.entry(y).or_insert((x, x));
            e.0 = e.0.min(x);
            e.1 = e.1.max(x);
            let mut visit = |j: usize| {
                if label[j] == 0 && prob[j] > THRESH {
                    label[j] = next;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        if n < 4 {
            continue;
        }
        let mut pts: Vec<[f32; 2]> = rows
            .iter()
            .flat_map(|(&y, &(a, b))| [[a as f32, y as f32], [b as f32, y as f32]])
            .collect();
        let Some((c, u, rw, rh)) = min_area_rect(&mut pts) else {
            continue;
        };
        if rw.min(rh) < 2. {
            continue;
        }
        // Pixel centres → pixel edges.
        let (rw, rh) = (rw + 1., rh + 1.);
        let v = [-u[1], u[0]];
        // Mean probability inside the rectangle.
        let corners = corners(c, u, v, rw, rh);
        let (x0, x1) = minmax(corners.iter().map(|p| p[0]));
        let (y0, y1) = minmax(corners.iter().map(|p| p[1]));
        let (mut sum, mut cnt) = (0f32, 0u32);
        for y in (y0.floor().max(0.) as usize)..=(y1.ceil() as usize).min(h - 1) {
            for x in (x0.floor().max(0.) as usize)..=(x1.ceil() as usize).min(w - 1) {
                let (dx, dy) = (x as f32 - c[0], y as f32 - c[1]);
                if (dx * u[0] + dy * u[1]).abs() <= rw / 2. && (dx * v[0] + dy * v[1]).abs() <= rh / 2. {
                    sum += prob[y * w + x];
                    cnt += 1;
                }
            }
        }
        if cnt == 0 || sum / (cnt as f32) < BOX {
            continue;
        }
        // The detector marks a shrunken core of each line; grow it back (DB "unclip", ratio 1.5).
        let d = rw * rh * 1.5 / (2. * (rw + rh));
        let (rw, rh) = (rw + 2. * d, rh + 2. * d);
        if rw.min(rh) < 5. {
            continue;
        }
        out.push(upright(c, u, rw, rh));
    }
    out
}

fn minmax(it: impl Iterator<Item = f32>) -> (f32, f32) {
    it.fold((f32::MAX, f32::MIN), |(a, b), x| (a.min(x), b.max(x)))
}

fn corners(c: [f32; 2], u: [f32; 2], v: [f32; 2], w: f32, h: f32) -> [[f32; 2]; 4] {
    let p = |su: f32, sv: f32| [c[0] + su * u[0] * w / 2. + sv * v[0] * h / 2., c[1] + su * u[1] * w / 2. + sv * v[1] * h / 2.];
    [p(-1., -1.), p(1., -1.), p(1., 1.), p(-1., 1.)]
}

/// Corners ordered for reading: the side closer to horizontal runs left to right.
fn upright(c: [f32; 2], u: [f32; 2], w: f32, h: f32) -> Quad {
    let v = [-u[1], u[0]];
    // `ax` runs along the reading direction (rightwards), `bx` down the page.
    let (mut ax, aw, mut bx, bh) = if u[0].abs() >= u[1].abs() { (u, w, v, h) } else { (v, h, u, w) };
    if ax[0] < 0. {
        ax = [-ax[0], -ax[1]];
    }
    if bx[1] < 0. {
        bx = [-bx[0], -bx[1]];
    }
    let p = |sa: f32, sb: f32| [c[0] + sa * ax[0] * aw / 2. + sb * bx[0] * bh / 2., c[1] + sa * ax[1] * aw / 2. + sb * bx[1] * bh / 2.];
    Quad([p(-1., -1.), p(1., -1.), p(1., 1.), p(-1., 1.)])
}

/// Cut a quad out of the picture, `HEIGHT` pixels tall, upright. Tall boxes (vertical text)
/// are turned a quarter anticlockwise.
fn cut(im: &RgbImage, q: &Quad) -> Option<RgbImage> {
    let [tl, tr, _, bl] = q.0;
    let dist = |a: [f32; 2], b: [f32; 2]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    let (w, h) = (dist(tl, tr), dist(tl, bl));
    if w < 2. || h < 2. {
        return None;
    }
    let vertical = h >= 1.5 * w;
    // Output size: the text line scaled to HEIGHT tall (after turning).
    let (line_w, line_h) = if vertical { (h, w) } else { (w, h) };
    let ow = ((HEIGHT as f32 * line_w / line_h).ceil() as u32).clamp(16, 3200);
    let oh = HEIGHT;
    let mut out = RgbImage::new(ow, oh);
    let (iw, ih) = (im.width() as f32, im.height() as f32);
    for oy in 0..oh {
        for ox in 0..ow {
            // (s, t) in 0..1 across the line; turning maps the output's x to the box's height.
            let (s, t) = ((ox as f32 + 0.5) / ow as f32, (oy as f32 + 0.5) / oh as f32);
            let (a, b) = if vertical { (1. - t, s) } else { (s, t) };
            let x = tl[0] + a * (tr[0] - tl[0]) + b * (bl[0] - tl[0]) - 0.5;
            let y = tl[1] + a * (tr[1] - tl[1]) + b * (bl[1] - tl[1]) - 0.5;
            let x = x.clamp(0., iw - 1.);
            let y = y.clamp(0., ih - 1.);
            let (x0, y0) = (x.floor() as u32, y.floor() as u32);
            let (x1, y1) = ((x0 + 1).min(im.width() - 1), (y0 + 1).min(im.height() - 1));
            let (fx, fy) = (x - x0 as f32, y - y0 as f32);
            let px = |xx, yy| im.get_pixel(xx, yy).0;
            let (p00, p10, p01, p11) = (px(x0, y0), px(x1, y0), px(x0, y1), px(x1, y1));
            let mut o = [0u8; 3];
            for k in 0..3 {
                let top = p00[k] as f32 * (1. - fx) + p10[k] as f32 * fx;
                let bot = p01[k] as f32 * (1. - fx) + p11[k] as f32 * fx;
                o[k] = (top * (1. - fy) + bot * fy).round() as u8;
            }
            out.put_pixel(ox, oy, image::Rgb(o));
        }
    }
    Some(out)
}

/// Greedy CTC: best class per step, repeats merged, blanks (class 0) dropped. Returns the text
/// and the mean probability of the characters kept.
pub fn ctc(probs: &[f32], steps: usize, classes: usize, chars: &[String]) -> (String, f32) {
    let mut s = String::new();
    let (mut sum, mut n) = (0f32, 0u32);
    let mut prev = 0usize;
    for t in 0..steps {
        let row = &probs[t * classes..(t + 1) * classes];
        let (best, p) = row.iter().enumerate().fold((0usize, f32::MIN), |b, (i, &x)| if x > b.1 { (i, x) } else { b });
        if best != 0 && best != prev {
            match best {
                i if i <= chars.len() => s.push_str(&chars[i - 1]),
                _ => s.push(' '),
            }
            sum += p;
            n += 1;
        }
        prev = best;
    }
    (s, if n == 0 { 0. } else { sum / n as f32 })
}

fn spaced(mut text: String) -> String {
    if text.contains(['/', '@']) {
        return text;
    }
    let mut i = 1;
    while i + 2 < text.len() {
        let b = text.as_bytes();
        if b[i] == b'%' && b[i - 1].is_ascii_digit() && b[i + 1..=i + 2].iter().all(u8::is_ascii_alphabetic) {
            let end = b[i + 1..].iter().take_while(|c| c.is_ascii_alphabetic()).count() + i + 1;
            if !b.get(end).is_some_and(|c| c.is_ascii_digit() || *c == b'_') {
                text.insert(i + 1, ' ');
            }
        }
        i += 1;
    }
    text
}

#[cfg(feature = "ai")]
mod native {
    use super::*;
    use ort::{session::Session, value::Tensor};
    pub struct Reader {
        det: Session,
        rec: Session,
        chars: Vec<String>,
        /// Reading with the larger models.
        pub plus: bool,
    }
    impl Reader {
        pub fn new(assets: &Path) -> Result<Self> {
            crate::ai::init_runtime(&crate::ai::runtime_lib(assets))?;
            let m = assets.join("models");
            let dict: serde_json::Value = serde_json::from_slice(&std::fs::read(m.join("ocr_dict.json"))?)?;
            let chars: Vec<String> = serde_json::from_value(dict["chars"].clone()).context("ocr_dict.json has no characters")?;
            let plus = super::plus(assets);
            let (det, rec) = if plus {
                let f = crate::models::READPLUS.files;
                (crate::models::path(assets, f[0].name), crate::models::path(assets, f[1].name))
            } else {
                (m.join("ocr_det.onnx"), m.join("ocr_rec.onnx"))
            };
            Ok(Self { det: crate::ai::session(&det)?, rec: crate::ai::session(&rec)?, chars, plus })
        }
        /// Text lines found in the picture, top to bottom.
        pub fn read(&mut self, im: &DynamicImage) -> Result<Vec<String>> {
            let (w, h) = im.dimensions();
            if w < 8 || h < 8 {
                return Ok(vec![]);
            }
            let s = (LIMIT as f32 / w.max(h) as f32).min(1.);
            let r32 = |x: u32| ((((x as f32 * s) / 32.).round() as u32) * 32).max(32);
            let (nw, nh) = (r32(w), r32(h));
            let small = im.resize_exact(nw, nh, FilterType::Triangle).to_rgb8();
            let n = (nw * nh) as usize;
            let mut x = vec![0f32; 3 * n];
            // BGR order with ImageNet mean and deviation, as PaddleOCR feeds it.
            let (mean, std) = ([0.485, 0.456, 0.406], [0.229, 0.224, 0.225]);
            for (i, p) in small.pixels().enumerate() {
                for c in 0..3 {
                    x[c * n + i] = (p[2 - c] as f32 / 255. - mean[c]) / std[c];
                }
            }
            let o = self.det.run(ort::inputs![Tensor::from_array(([1usize, 3, nh as usize, nw as usize], x))?])?;
            let (_, prob) = o[0].try_extract_tensor::<f32>()?;
            if prob.len() != n {
                return Err(anyhow!("Unexpected text detector output"));
            }
            let mut quads = boxes(prob, nw as usize, nh as usize);
            drop(o);
            let (sx, sy) = (w as f32 / nw as f32, h as f32 / nh as f32);
            for q in quads.iter_mut() {
                for p in q.0.iter_mut() {
                    *p = [p[0] * sx, p[1] * sy];
                }
            }
            reading_order(&mut quads);
            quads.truncate(MAX_LINES);
            if quads.is_empty() {
                return Ok(vec![]);
            }
            let converted;
            let full = match im.as_rgb8() {
                Some(rgb) => rgb,
                None => {
                    converted = im.to_rgb8();
                    &converted
                }
            };
            let crops: Vec<RgbImage> = quads.iter().filter_map(|q| cut(full, q)).collect();
            // Batches of similar width waste the least padding.
            let mut order: Vec<usize> = (0..crops.len()).collect();
            order.sort_by_key(|&i| crops[i].width());
            let mut text = vec![None; crops.len()];
            for chunk in order.chunks(8) {
                let wmax = chunk.iter().map(|&i| crops[i].width()).max().unwrap_or(16) as usize;
                let hh = HEIGHT as usize;
                let plane = hh * wmax;
                let mut x = vec![0f32; chunk.len() * 3 * plane];
                for (k, &i) in chunk.iter().enumerate() {
                    for (px, py, p) in crops[i].enumerate_pixels() {
                        for c in 0..3 {
                            x[k * 3 * plane + c * plane + py as usize * wmax + px as usize] = (p[2 - c] as f32 / 255. - 0.5) / 0.5;
                        }
                    }
                }
                let o = self.rec.run(ort::inputs![Tensor::from_array(([chunk.len(), 3, hh, wmax], x))?])?;
                let (shape, probs) = o[0].try_extract_tensor::<f32>()?;
                let (steps, classes) = (shape[1] as usize, shape[2] as usize);
                for (k, &i) in chunk.iter().enumerate() {
                    let (t, conf) = ctc(&probs[k * steps * classes..(k + 1) * steps * classes], steps, classes, &self.chars);
                    let t = t.trim().to_string();
                    if conf >= MIN_CONF && !t.is_empty() {
                        text[i] = Some(spaced(t));
                    }
                }
            }
            Ok(text.into_iter().flatten().collect())
        }
    }
}
#[cfg(feature = "ai")]
pub use native::Reader;
#[cfg(not(feature = "ai"))]
pub struct Reader {
    pub plus: bool,
}
#[cfg(not(feature = "ai"))]
impl Reader {
    pub fn new(_: &Path) -> Result<Self> {
        Err(anyhow!("Built without AI feature"))
    }
    pub fn read(&mut self, _: &DynamicImage) -> Result<Vec<String>> {
        Ok(vec![])
    }
}

#[derive(Default)]
pub struct Queue {
    hashes: std::collections::VecDeque<String>,
    plus: bool,
}

fn eligible(plus: bool) -> String {
    format!(
        "{} AND NOT EXISTS(SELECT 1 FROM stage_retry r WHERE r.hash=a.hash AND r.stage='ocr' AND r.due>unixepoch())",
        wanted(plus)
    )
}

pub fn read_decoded(c: &Connection, reader: &mut Reader, h: &str, image: &DynamicImage) -> Result<()> {
    let sql = format!(
        "SELECT EXISTS(SELECT 1 FROM assets a LEFT JOIN ocr o ON o.hash=a.hash
        WHERE a.hash=?1 AND a.copies>0 AND a.ai_state IN ('done','error') AND {})",
        eligible(reader.plus)
    );
    if !c.prepare_cached(&sql)?.query_row([h], |r| r.get::<_, bool>(0))? {
        return Ok(());
    }
    match reader.read(image) {
        Ok(lines) => save(
            c,
            h,
            &lines.join("\n"),
            if reader.plus { VERSION + PLUS } else { VERSION },
        ),
        Err(e) => crate::db::defer(c, h, "ocr", &e),
    }
}

pub fn next(c: &Connection, reader: &mut Reader, assets: &Path, queue: &mut Queue) -> Result<Option<String>> {
    if queue.hashes.is_empty() || queue.plus != reader.plus {
        let sql = format!(
            "SELECT a.hash FROM assets a LEFT JOIN ocr o ON o.hash=a.hash
            WHERE a.kind='image' AND a.copies>0 AND a.ai_state IN ('done','error') AND {}
            ORDER BY o.v IS NOT NULL, a.created DESC, a.rowid DESC LIMIT 64",
            eligible(reader.plus)
        );
        queue.hashes = c
            .prepare_cached(&sql)?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        queue.plus = reader.plus;
    }
    let Some(h) = queue.hashes.pop_front() else {
        return Ok(None);
    };
    match crate::db::best_path(c, &h).and_then(|p| crate::media::read_image(Path::new(&p), assets)) {
        Ok(im) => read_decoded(c, reader, &h, &im)?,
        Err(e) => crate::db::defer(c, &h, "ocr", &e)?,
    }
    Ok(Some(h))
}

/// Whether any picture still needs its text read.
pub fn pending(c: &Connection, assets: &Path) -> Result<bool> {
    Ok(c.query_row(
        &format!(
            "SELECT EXISTS(SELECT 1 FROM assets a LEFT JOIN ocr o ON o.hash=a.hash
             WHERE a.kind='image' AND a.copies>0 AND a.ai_state IN ('done','error') AND {})",
            eligible(plus(assets))
        ),
        [],
        |r| r.get(0),
    )?)
}

/// Pictures still to read (the same ones `pending` looks for).
pub fn left(c: &Connection, assets: &Path) -> Result<i64> {
    Ok(c.query_row(
        &format!(
            "SELECT count(*) FROM assets a LEFT JOIN ocr o ON o.hash=a.hash
             WHERE a.kind='image' AND a.copies>0 AND a.ai_state IN ('done','error') AND {}",
            eligible(plus(assets))
        ),
        [],
        |r| r.get(0),
    )?)
}

fn save(c: &Connection, h: &str, text: &str, v: i64) -> Result<()> {
    let tx = c.unchecked_transaction()?;
    tx.execute("DELETE FROM stage_retry WHERE hash=?1 AND stage='ocr'", [h])?;
    tx.execute(
        "INSERT INTO ocr(hash,text,v) VALUES(?1,?2,?3) ON CONFLICT(hash) DO UPDATE SET text=excluded.text, v=excluded.v",
        params![h, text, v],
    )?;
    crate::db::refresh(&tx, h)?;
    tx.commit()?;
    Ok(())
}

/// Pictures whose text has been read, and how many there are to read.
pub fn counts(c: &Connection) -> Result<(i64, i64)> {
    Ok(c.query_row(
        "SELECT (SELECT count(*) FROM ocr o JOIN assets a ON a.hash=o.hash WHERE a.kind='image' AND a.copies>0 AND o.v>=?1),
                (SELECT count(*) FROM assets WHERE kind='image' AND copies>0)",
        [VERSION],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn percentages_do_not_join_words() {
        assert_eq!(spaced("SAVE 50%OFF".into()), "SAVE 50% OFF");
        assert_eq!(spaced("https://x/3%AB".into()), "https://x/3%AB");
        assert_eq!(spaced("30%".into()), "30%");
    }

    #[test]
    fn reading_order_is_lines_then_left_to_right() {
        let q = |x: f32, y: f32| Quad([[x, y], [x + 10., y], [x + 10., y + 10.], [x, y + 10.]]);
        // A chain of boxes each 4 px lower than the last: neighbours look like one line, the
        // ends don't. This used to make the sort inconsistent.
        let mut v: Vec<Quad> = (0..40).map(|i| q(((i * 37) % 50) as f32, i as f32 * 4.)).collect();
        v.push(q(1., 0.5));
        reading_order(&mut v);
        assert_eq!(v.len(), 41);
        let mut w = vec![q(30., 0.), q(0., 2.), q(15., 40.), q(2., 41.)];
        reading_order(&mut w);
        let xs: Vec<f32> = w.iter().map(|q| q.0[0][0]).collect();
        assert_eq!(xs, [0., 30., 2., 15.]);
    }
    #[test]
    fn finds_a_tilted_box_and_reads_upright() {
        // A 40×10 bar tilted ~10°, probabilities 0.9.
        let (w, h) = (80usize, 60usize);
        let mut p = vec![0f32; w * h];
        let a = 10f32.to_radians();
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (x as f32 - 40., y as f32 - 30.);
                let (u, v) = (dx * a.cos() + dy * a.sin(), -dx * a.sin() + dy * a.cos());
                if u.abs() <= 20. && v.abs() <= 5. {
                    p[y * w + x] = 0.9;
                }
            }
        }
        let b = boxes(&p, w, h);
        assert_eq!(b.len(), 1);
        let [tl, tr, br, bl] = b[0].0;
        // Reading direction points right and slightly down; the box grew by the unclip margin.
        assert!(tr[0] > tl[0] && tr[1] > tl[1] && br[1] > tr[1] && bl[0] < br[0]);
        let width = ((tr[0] - tl[0]).powi(2) + (tr[1] - tl[1]).powi(2)).sqrt();
        assert!((48.0..60.0).contains(&width), "{width}");
    }
    #[test]
    fn ctc_merges_repeats_and_drops_blanks() {
        let chars: Vec<String> = ["a", "b"].iter().map(|s| s.to_string()).collect();
        // classes: blank, a, b, space
        let rows = [[0.1, 0.9, 0., 0.], [0.1, 0.9, 0., 0.], [0.9, 0.1, 0., 0.], [0.1, 0.9, 0., 0.], [0., 0., 0.2, 0.8], [0., 0., 0.8, 0.2]];
        let flat: Vec<f32> = rows.iter().flatten().copied().collect();
        let (t, conf) = ctc(&flat, 6, 4, &chars);
        assert_eq!(t, "aa b");
        assert!(conf > 0.8);
    }
    /// Reads the files listed in TAGS_PROBE (one per line) and prints the text:
    /// `TAGS_PROBE=$(ls ~/Pictures/*.png) cargo test --release probe_ocr -- --ignored --nocapture`.
    #[cfg(feature = "ai")]
    #[test]
    #[ignore]
    fn probe_ocr() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        crate::ai::THREADS.store(4, std::sync::atomic::Ordering::Relaxed);
        let mut r = Reader::new(&root).unwrap();
        for p in std::env::var("TAGS_PROBE").unwrap_or_default().lines().filter(|l| !l.is_empty()) {
            let im = crate::media::read_image(Path::new(p), &root).unwrap();
            let t0 = std::time::Instant::now();
            let lines = r.read(&im).unwrap();
            println!("== {p} ({} ms, {} lines)\n{}", t0.elapsed().as_millis(), lines.len(), lines.join("\n"));
        }
    }
}

/// Read TAGS_PROBE's files with the small models, then the larger ones in TAGS_PROBE_PLUS
/// (a data folder with them in models/). `cargo test --release probe_plus -- --ignored --nocapture`
#[cfg(all(test, feature = "ai"))]
mod probe {
    #[test]
    #[ignore]
    fn probe_plus() {
        let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
        crate::ai::THREADS.store(4, std::sync::atomic::Ordering::Relaxed);
        let files: Vec<String> = std::env::var("TAGS_PROBE").unwrap().lines().map(String::from).collect();
        let mut out = vec![];
        for data in ["/nonexistent".to_string(), std::env::var("TAGS_PROBE_PLUS").unwrap()] {
            std::env::set_var("TAGS_DATA", &data);
            let mut r = super::Reader::new(&assets).unwrap();
            let t = std::time::Instant::now();
            let texts: Vec<String> = files.iter().map(|p| {
                let im = crate::media::read_image(std::path::Path::new(p), &assets).unwrap();
                r.read(&im).unwrap().join(" | ")
            }).collect();
            println!("plus={} {:.0} ms a picture", r.plus, t.elapsed().as_secs_f64() * 1000. / files.len() as f64);
            out.push(texts);
        }
        for (i, p) in files.iter().enumerate() {
            println!("{}\n  small: {}\n  plus:  {}", p.rsplit('/').next().unwrap(), out[0][i], out[1][i]);
        }
    }
}
