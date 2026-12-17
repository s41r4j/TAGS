//! Tests on JPEG DCT coefficients.
//!
//! - **JSteg / JPHide** replace the lowest bit of coefficients other than 0 and 1, which
//!   evens out each pair of values: the chi-square test on coefficient pairs (Westfeld &
//!   Pfitzmann) over growing prefixes in file order, and an estimate of the share replaced
//!   from the broken symmetry between the counts of +1 and −1 (JSteg never touches +1 but
//!   swaps −1 and −2).
//! - **F5 and nsF5** shrink coefficients towards zero. *Calibration* (Fridrich, Goljan &
//!   Hogea 2002) estimates the cover's histogram: decompress, crop 4 pixels, recompress with
//!   the same table; the shift between the two histograms of the lowest frequencies gives β,
//!   the share of non-zero coefficients changed.
use crate::jpegdct::{Jpeg, ZIGZAG};

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Measures {
    pub quality: u32,
    pub standard_table: bool,
    pub progressive: bool,
    pub nonzero_ac: u64,
    /// Highest chi-square probability on coefficient pairs, and the prefix it was found in.
    pub jsteg_chi: f64,
    pub jsteg_prefix: f64,
    /// Estimated share of usable coefficients (not 0 or 1) whose lowest bit carries data.
    pub jsteg_rate: Option<f64>,
    /// F5 calibration: estimated share of non-zero AC coefficients changed.
    pub f5_beta: Option<f64>,
    /// How far the calibrated histogram is from the picture's, for the lowest frequencies
    /// (a general sign of coefficient changes, including OutGuess and steghide).
    pub calib_dist: Option<f64>,
    /// How much the low-frequency histograms zig-zag instead of falling smoothly: compressing
    /// a JPEG again leaves periodic gaps or peaks (double quantisation), which also break
    /// calibration.
    pub roughness: Option<f64>,
}

fn roughness(j: &Jpeg) -> Option<f64> {
    let c = &j.comps[0];
    let (mut r, mut t) = (0f64, 0f64);
    for &k in &[1usize, 8, 9, 2, 16] {
        let mut h = [0f64; 41];
        for by in 0..c.used_h {
            for bx in 0..c.used_w {
                let v = c.coef[(by * c.bw + bx) * 64 + k] as i32;
                if (-20..=20).contains(&v) {
                    h[(v + 20) as usize] += 1.;
                }
            }
        }
        for sign in [-1i32, 1] {
            for m in 2..=12i32 {
                let at = |v: i32| h[(sign * v + 20) as usize];
                // Empty bins between full ones are the clearest sign, so they count too;
                // only the sparse tail is left out.
                if at(m - 1) + at(m + 1) < 40. {
                    continue;
                }
                r += (at(m) - (at(m - 1) + at(m + 1)) / 2.).abs();
                t += (at(m - 1) + at(m + 1)) / 2.;
            }
        }
    }
    (t > 500.).then(|| r / t)
}

fn jsteg_hist(ac: &[i16]) -> [u64; 256] {
    // Pair id = v >> 1 (−2/−1 → −1, 2/3 → 1, …); index 2·(id+64) + (v & 1). Pair 0 (0, 1)
    // is never used by JSteg and is left out.
    let mut h = [0u64; 256];
    for &v in ac {
        let id = (v >> 1) as i32;
        if id == 0 || !(-64..64).contains(&id) {
            continue;
        }
        h[(2 * (id + 64) + (v & 1) as i32) as usize] += 1;
    }
    h
}

fn cos_table() -> [[f32; 8]; 8] {
    let mut t = [[0f32; 8]; 8];
    for (u, row) in t.iter_mut().enumerate() {
        for (x, v) in row.iter_mut().enumerate() {
            let c = if u == 0 { (0.5f32).sqrt() } else { 1. };
            *v = 0.5 * c * (((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI) / 16.).cos();
        }
    }
    t
}

/// Luminance pixels of the used blocks (before cropping), at most `max_blocks` blocks from
/// the centre, as (pixels, width, height).
fn luminance(j: &Jpeg, max_blocks: usize) -> (Vec<f32>, usize, usize) {
    let c = &j.comps[0];
    let q = &j.qt[c.tq];
    let (mut bw, mut bh) = (c.used_w, c.used_h);
    let scale = ((max_blocks as f64) / (bw * bh) as f64).sqrt().min(1.);
    let (x0, y0);
    {
        let (nw, nh) = (((bw as f64 * scale) as usize).max(2), ((bh as f64 * scale) as usize).max(2));
        x0 = (bw - nw.min(bw)) / 2;
        y0 = (bh - nh.min(bh)) / 2;
        bw = nw.min(bw);
        bh = nh.min(bh);
    }
    let t = cos_table();
    let (w, h) = (bw * 8, bh * 8);
    let mut img = vec![0f32; w * h];
    let mut tmp = [0f32; 64];
    for by in 0..bh {
        for bx in 0..bw {
            let bi = (by + y0) * c.bw + bx + x0;
            let blk = &c.coef[bi * 64..bi * 64 + 64];
            // Rows: for each vertical frequency v, inverse along horizontal.
            for v in 0..8 {
                for x in 0..8 {
                    let mut s = 0.;
                    for (u, tu) in t.iter().enumerate() {
                        let k = v * 8 + u;
                        if blk[k] != 0 {
                            s += tu[x] * (blk[k] as f32 * q[k] as f32);
                        }
                    }
                    tmp[v * 8 + x] = s;
                }
            }
            for y in 0..8 {
                for x in 0..8 {
                    let mut s = 0.;
                    for v in 0..8 {
                        s += t[v][y] * tmp[v * 8 + x];
                    }
                    img[(by * 8 + y) * w + bx * 8 + x] = (s + 128.).round().clamp(0., 255.);
                }
            }
        }
    }
    (img, w, h)
}

/// How many coefficients are 0, ±1 and ±2 at each of the three lowest AC frequencies.
type Hists = [[f64; 3]; 3];
/// Histograms of |coefficient| (0, 1, 2) at the three lowest AC frequencies, for the picture
/// and for its calibrated version.
fn calibrate(j: &Jpeg) -> Option<(Hists, Hists, f64)> {
    const MODES: [usize; 3] = [1, 8, 9];
    let c = &j.comps[0];
    if c.used_w < 6 || c.used_h < 6 {
        return None;
    }
    let (img, w, h) = luminance(j, 60_000);
    let q = &j.qt[c.tq];
    // The picture's own histogram over the same blocks.
    let (bw, bh) = (w / 8, h / 8);
    let mut hs = [[0f64; 3]; 3];
    {
        let scale = ((60_000f64) / (c.used_w * c.used_h) as f64).sqrt().min(1.);
        let nw = ((c.used_w as f64 * scale) as usize).max(2).min(c.used_w);
        let nh = ((c.used_h as f64 * scale) as usize).max(2).min(c.used_h);
        let (x0, y0) = ((c.used_w - nw) / 2, (c.used_h - nh) / 2);
        for by in 0..bh {
            for bx in 0..bw {
                let bi = (by + y0) * c.bw + bx + x0;
                for (m, &k) in MODES.iter().enumerate() {
                    let a = c.coef[bi * 64 + k].unsigned_abs() as usize;
                    if a < 3 {
                        hs[m][a] += 1.;
                    }
                }
            }
        }
    }
    // Crop 4 px, blur lightly (removes the old block edges' spurious frequencies), recompress.
    let (cw, ch) = (w - 8, h - 8);
    let e = 0.05f32;
    let at = |x: usize, y: usize| img[(y + 4) * w + x + 4];
    let mut crop = vec![0f32; cw * ch];
    for y in 0..ch {
        for x in 0..cw {
            let n = if y > 0 { at(x, y - 1) } else { at(x, y) };
            let s = if y + 1 < ch { at(x, y + 1) } else { at(x, y) };
            let wv = if x > 0 { at(x - 1, y) } else { at(x, y) };
            let ev = if x + 1 < cw { at(x + 1, y) } else { at(x, y) };
            crop[y * cw + x] = (1. - 4. * e) * at(x, y) + e * (n + s + wv + ev);
        }
    }
    let t = cos_table();
    let mut hc = [[0f64; 3]; 3];
    let mut tmp = [0f32; 64];
    for by in 0..ch / 8 {
        for bx in 0..cw / 8 {
            for y in 0..8 {
                for u in 0..8 {
                    let mut s = 0.;
                    for x in 0..8 {
                        s += t[u][x] * (crop[(by * 8 + y) * cw + bx * 8 + x] - 128.);
                    }
                    tmp[y * 8 + u] = s;
                }
            }
            for (m, &k) in MODES.iter().enumerate() {
                let (v, u) = (k / 8, k % 8);
                let mut s = 0.;
                for y in 0..8 {
                    s += t[v][y] * tmp[y * 8 + u];
                }
                let a = (s / q[k] as f32).round().abs() as usize;
                if a < 3 {
                    hc[m][a] += 1.;
                }
            }
        }
    }
    // Normalise the calibrated counts to the picture's block count.
    let (n0, n1) = ((bw * bh) as f64, ((cw / 8) * (ch / 8)) as f64);
    for row in hc.iter_mut() {
        for v in row.iter_mut() {
            *v *= n0 / n1;
        }
    }
    let dist: f64 = (0..3).map(|m| (0..3).map(|a| (hs[m][a] - hc[m][a]).abs()).sum::<f64>()).sum::<f64>() / (3. * n0);
    Some((hs, hc, dist))
}

pub fn measure(j: &Jpeg) -> Measures {
    let mut m = Measures { progressive: j.progressive, ..Default::default() };
    (m.quality, m.standard_table) = j.quality();
    let ac = j.ac_in_order();
    m.nonzero_ac = ac.iter().filter(|v| **v != 0).count() as u64;
    for frac in [0.02, 0.05, 0.1, 0.25, 0.5, 1.0] {
        let n = ((ac.len() as f64 * frac) as usize).max(1).min(ac.len());
        if let Some(p) = crate::util::pair_chi(&jsteg_hist(&ac[..n])) {
            if p > m.jsteg_chi {
                (m.jsteg_chi, m.jsteg_prefix) = (p, frac);
            }
        }
    }
    let count = |v: i16| ac.iter().filter(|x| **x == v).count() as f64;
    let (p1, m1, m2) = (count(1), count(-1), count(-2));
    // Cover: count(−1) ≈ count(+1). JSteg moves −1 ↔ −2 at rate q/2.
    let den = 2. * p1 - m1 - m2;
    if p1 > 500. && den > 0. {
        let half = (p1 - m1) / den;
        m.jsteg_rate = Some((2. * half).clamp(0., 1.));
    }
    m.roughness = roughness(j);
    if let Some((hs, hc, dist)) = calibrate(j) {
        let mut betas = vec![];
        for m_ in 0..3 {
            let (h0, h1) = (hs[m_][0], hs[m_][1]);
            let (c0, c1, c2) = (hc[m_][0], hc[m_][1], hc[m_][2]);
            let den = c1 * c1 + (c2 - c1).powi(2);
            if c1 > 50. && den > 0. {
                betas.push((c1 * (h0 - c0) + (h1 - c1) * (c2 - c1)) / den);
            }
        }
        if !betas.is_empty() {
            m.f5_beta = Some((betas.iter().sum::<f64>() / betas.len() as f64).clamp(-1., 1.));
        }
        m.calib_dist = Some(dist);
    }
    m
}

/// Lowest bits of usable coefficients in file order (JSteg's order), as bytes, most
/// significant bit first: for trial extraction.
pub fn jsteg_bits(j: &Jpeg, max_bytes: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(max_bytes);
    let (mut acc, mut n) = (0u8, 0);
    for &(ci, bi) in &j.order {
        let c = &j.comps[ci as usize];
        let b = &c.coef[bi as usize * 64..bi as usize * 64 + 64];
        for &k in ZIGZAG.iter().skip(1) {
            let v = b[k];
            if v == 0 || v == 1 {
                continue;
            }
            acc = acc << 1 | (v & 1) as u8;
            n += 1;
            if n == 8 {
                out.push(acc);
                if out.len() >= max_bytes {
                    return out;
                }
                (acc, n) = (0, 0);
            }
        }
    }
    out
}
