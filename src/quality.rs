//! How good a photo looks, from 0 to 1: sharp or blurred, well or badly exposed, a pleasing
//! picture or a dull one. Used for the *Best first* sort and to suggest which of a burst or a
//! set of near-duplicates to keep.
//!
//! The score is a small linear model over what analysis already has: the SigLIP 2 vector
//! (what the picture shows and how it looks) plus measures of sharpness and exposure taken
//! from the pixels, since the model only sees a 224-pixel copy where blur hardly shows. It
//! was fitted to the human ratings of the KonIQ-10k database (Hosu et al., 2020, CC BY 4.0).
use image::{imageops::FilterType, DynamicImage};

/// 768 weights for the SigLIP 2 vector (unit length), 6 for the pixel measures, then the bias:
/// a predicted KonIQ rating on its 1–5 scale. Fitted by ridge regression on 800 rated photos;
/// Spearman 0.83 with the ratings under 5-fold cross-validation (vector alone 0.80, pixel
/// measures alone 0.65).
static WEIGHTS: &[u8; 775 * 4] = include_bytes!("quality.bin");
fn weight(i: usize) -> f32 {
    f32::from_le_bytes(WEIGHTS[i * 4..i * 4 + 4].try_into().unwrap())
}
/// The score, 0 (poor) to 1 (excellent), from a stored int8 vector (fingerprint::compact).
pub fn score(vector: &[u8], px: &Pixels) -> Option<f32> {
    if vector.len() != 768 {
        return None;
    }
    let v: Vec<f32> = vector.iter().map(|&b| b as i8 as f32).collect();
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm == 0. {
        return None;
    }
    let mut mos = weight(774);
    for (i, x) in v.iter().enumerate() {
        mos += weight(i) * x / norm;
    }
    for (i, x) in px.features().iter().enumerate() {
        mos += weight(768 + i) * x;
    }
    // KonIQ's ratings average 3.2 on their 1–5 scale. A smooth curve rather than a clamp, so
    // a library of good photos still sorts best to worst instead of tying at the top.
    Some(1. / (1. + (-(mos - 3.2) / 0.35).exp()))
}
/// Score older photos from their thumbnails, a batch at a time. Returns how many were scored.
pub fn backfill(c: &rusqlite::Connection, data: &std::path::Path, limit: usize) -> anyhow::Result<usize> {
    let rows: Vec<(String, Vec<u8>)> = c
        .prepare("SELECT hash, embedding FROM assets WHERE quality IS NULL AND ai_state='done' AND copies>0 AND length(embedding)=768 LIMIT ?1")?
        .query_map([limit as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut n = 0;
    for (h, v) in rows {
        let px = crate::media::thumb_path(data, &h)
            .and_then(|p| image::open(p).ok())
            .map(|im| measure(&im));
        // No thumbnail: score from the vector with typical pixel measures, -1 when impossible.
        let q = score(&v, &px.unwrap_or(TYPICAL)).unwrap_or(-1.);
        c.execute("UPDATE assets SET quality=?1 WHERE hash=?2", rusqlite::params![q, h])?;
        n += 1;
    }
    Ok(n)
}
/// Middle-of-the-road pixel measures, for a photo whose pixels can't be read.
const TYPICAL: Pixels = Pixels { sharp_all: 5.5, sharp_top: 4.5, mean: 0.45, contrast: 0.22, dark: 0.01, bright: 0.01 };

/// Pixel measures, each on a scale the model expects.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pixels {
    /// log(1 + variance of the Laplacian), whole picture.
    pub sharp_all: f32,
    /// log(1 + mean |Laplacian| over the sharpest 5% of pixels): a sharp subject on a
    /// blurred background still counts as sharp.
    pub sharp_top: f32,
    /// Mean brightness, 0–1.
    pub mean: f32,
    /// Brightness spread (standard deviation), 0–1.
    pub contrast: f32,
    /// Share of pixels that are nearly black, and nearly white.
    pub dark: f32,
    pub bright: f32,
}
impl Pixels {
    pub fn features(&self) -> [f32; 6] {
        [self.sharp_all, self.sharp_top, self.mean, self.contrast, self.dark, self.bright]
    }
}

/// Measure a picture on a grey copy 512 pixels on the long side, so the numbers don't depend on
/// the camera's resolution.
pub fn measure(im: &DynamicImage) -> Pixels {
    let (w, h) = (im.width(), im.height());
    if w < 8 || h < 8 {
        return Pixels::default();
    }
    let g = if w.max(h) > 512 { im.resize(512, 512, FilterType::Triangle) } else { im.clone() }.to_luma8();
    let (w, h) = (g.width() as usize, g.height() as usize);
    let px = g.as_raw();
    let n = (w * h) as f32;
    let (mut sum, mut sq, mut dark, mut bright) = (0f32, 0f32, 0u32, 0u32);
    for &p in px {
        let v = p as f32 / 255.;
        sum += v;
        sq += v * v;
        dark += (p < 8) as u32;
        bright += (p > 247) as u32;
    }
    let mean = sum / n;
    let contrast = (sq / n - mean * mean).max(0.).sqrt();
    let mut lap = Vec::with_capacity((w - 2) * (h - 2));
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let at = |dx: isize, dy: isize| px[((y as isize + dy) as usize) * w + (x as isize + dx) as usize] as f32;
            lap.push(at(-1, 0) + at(1, 0) + at(0, -1) + at(0, 1) - 4. * at(0, 0));
        }
    }
    let m = lap.iter().sum::<f32>() / lap.len() as f32;
    let var = lap.iter().map(|v| (v - m) * (v - m)).sum::<f32>() / lap.len() as f32;
    let mut abs: Vec<f32> = lap.iter().map(|v| v.abs()).collect();
    let k = (abs.len() / 20).max(1);
    let cut = abs.len() - k;
    abs.select_nth_unstable_by(cut, f32::total_cmp);
    let top = abs[cut..].iter().sum::<f32>() / k as f32;
    Pixels {
        sharp_all: (1. + var).ln(),
        sharp_top: (1. + top).ln(),
        mean,
        contrast,
        dark: dark as f32 / n,
        bright: bright as f32 / n,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Score a copy of an analysed library (TAGS_PROBE_DATA) from its thumbnails.
    #[test]
    #[ignore]
    fn probe_backfill() {
        let data = std::path::PathBuf::from(std::env::var("TAGS_PROBE_DATA").unwrap());
        let c = crate::db::open(&data).unwrap();
        crate::db::init(&c).unwrap();
        let t = std::time::Instant::now();
        let mut n = 0;
        loop {
            let k = backfill(&c, &data, 200).unwrap();
            if k == 0 { break }
            n += k;
        }
        println!("scored {n} in {:.1} s", t.elapsed().as_secs_f64());
    }
    use image::{GrayImage, Luma};
    #[test]
    fn blur_lowers_sharpness() {
        let im = DynamicImage::ImageLuma8(GrayImage::from_fn(600, 400, |x, y| Luma([if (x / 7 + y / 11) % 2 == 0 { 30 } else { 220 }])));
        let sharp = measure(&im);
        let soft = measure(&im.blur(4.));
        assert!(sharp.sharp_all > soft.sharp_all + 1.);
        assert!(sharp.sharp_top > soft.sharp_top + 1.);
        assert!((sharp.mean - soft.mean).abs() < 0.03);
        let black = measure(&DynamicImage::ImageLuma8(GrayImage::new(100, 100)));
        assert!(black.dark > 0.99 && black.contrast < 0.01);
    }
}
