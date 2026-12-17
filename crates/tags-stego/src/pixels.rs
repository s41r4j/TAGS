//! Pixel-level tests for lossless pictures (PNG, BMP, TIFF, lossless WebP and frames of
//! lossless video). Each works on 8-bit colour samples the caller decoded.
//!
//! - **Chi-square** (Westfeld & Pfitzmann 1999): sequential LSB replacement from the start.
//! - **RS analysis** (Fridrich, Goljan & Du 2001), **Sample Pair Analysis** (Dumitrescu, Wu &
//!   Wang 2003) and **Weighted Stego** (Fridrich & Goljan 2004; Ker & Böhme 2008): the share of
//!   samples carrying LSB-replacement payload, also when it is scattered at random.
//!
//! ±1 embedding (LSB matching) isn't detected: Ker's calibrated HCF centre of mass was tried
//! and didn't separate it from clean pictures on the test set (photos/README.md).

/// Decoded pixels: `channels` interleaved 8-bit samples per pixel, rows top to bottom.
#[derive(Clone, Copy)]
pub struct Pixels<'a> {
    pub width: usize,
    pub height: usize,
    pub channels: usize,
    pub data: &'a [u8],
}
impl Pixels<'_> {
    pub fn valid(&self) -> bool {
        self.width > 0 && self.height > 0 && (1..=4).contains(&self.channels) && self.data.len() >= self.width * self.height * self.channels
    }
    /// Colour channels to test: not alpha (2 or 4 channels).
    pub fn colours(&self) -> usize {
        match self.channels {
            2 => 1,
            4 => 3,
            n => n,
        }
    }
    #[inline]
    pub fn at(&self, x: usize, y: usize, c: usize) -> i32 {
        self.data[(y * self.width + x) * self.channels + c] as i32
    }
    /// Share of pixels fully transparent (their colour is often junk or zero).
    pub fn transparent(&self) -> f64 {
        if self.channels != 4 && self.channels != 2 {
            return 0.;
        }
        let a = self.channels - 1;
        let n = self.width * self.height;
        (0..n).filter(|i| self.data[i * self.channels + a] == 0).count() as f64 / n as f64
    }
}

/// Highest chi-square probability over growing prefixes of the picture in scan order (5% …
/// 100%) and the prefix where it was found.
pub fn chi_square(px: &Pixels) -> (f64, f64) {
    let cs = px.colours();
    let total = px.width * px.height;
    let mut best = (0., 0.);
    for frac in [0.02, 0.05, 0.1, 0.25, 0.5, 1.0] {
        let n = ((total as f64 * frac) as usize).max(1);
        let mut h = [0u64; 256];
        for i in 0..n.min(total) {
            for c in 0..cs {
                h[px.data[i * px.channels + c] as usize] += 1;
            }
        }
        if let Some(p) = crate::util::pair_chi(&h) {
            if p > best.0 {
                best = (p, frac);
            }
        }
    }
    best
}

/// RS analysis for one channel: estimated share of samples carrying payload.
fn rs_channel(px: &Pixels, c: usize) -> Option<f64> {
    #[inline]
    fn f(g: &[i32; 4]) -> i32 {
        (g[1] - g[0]).abs() + (g[2] - g[1]).abs() + (g[3] - g[2]).abs()
    }
    #[inline]
    fn f1(x: i32) -> i32 {
        x ^ 1
    }
    #[inline]
    fn fm1(x: i32) -> i32 {
        ((x + 1) ^ 1) - 1
    }
    const MASK: [bool; 4] = [false, true, true, false];
    // [R_M, S_M, R_-M, S_-M] for the picture and for it with every LSB flipped.
    let mut k = [[0u64; 4]; 2];
    let mut groups = 0u64;
    for y in 0..px.height {
        let mut x = 0;
        while x + 4 <= px.width {
            let g0 = [px.at(x, y, c), px.at(x + 1, y, c), px.at(x + 2, y, c), px.at(x + 3, y, c)];
            for (flip, kk) in k.iter_mut().enumerate() {
                let g = if flip == 1 { g0.map(f1) } else { g0 };
                let base = f(&g);
                let mut gm = g;
                let mut gn = g;
                for i in 0..4 {
                    if MASK[i] {
                        gm[i] = f1(g[i]);
                        gn[i] = fm1(g[i]);
                    }
                }
                let (a, b) = (f(&gm), f(&gn));
                kk[0] += (a > base) as u64;
                kk[1] += (a < base) as u64;
                kk[2] += (b > base) as u64;
                kk[3] += (b < base) as u64;
            }
            groups += 1;
            x += 4;
        }
    }
    if groups < 1000 {
        return None;
    }
    let n = groups as f64;
    let d0 = (k[0][0] as f64 - k[0][1] as f64) / n;
    let d1 = (k[1][0] as f64 - k[1][1] as f64) / n;
    let dn0 = (k[0][2] as f64 - k[0][3] as f64) / n;
    let dn1 = (k[1][2] as f64 - k[1][3] as f64) / n;
    let a = 2. * (d1 + d0);
    let b = dn0 - dn1 - d1 - 3. * d0;
    let cc = d0 - dn0;
    let z = if a.abs() < 1e-12 {
        if b.abs() < 1e-12 {
            return None;
        }
        -cc / b
    } else {
        let disc = b * b - 4. * a * cc;
        if disc < 0. {
            return None;
        }
        let s = disc.sqrt();
        let (z1, z2) = ((-b + s) / (2. * a), (-b - s) / (2. * a));
        if z1.abs() < z2.abs() {
            z1
        } else {
            z2
        }
    };
    Some((z / (z - 0.5)).clamp(0., 1.))
}

/// Sample Pair Analysis for one channel, over horizontal and vertical neighbours.
fn spa_channel(px: &Pixels, c: usize) -> Option<f64> {
    let (mut x, mut y, mut k, mut n) = (0f64, 0f64, 0f64, 0f64);
    let mut pair = |u: i32, v: i32| {
        n += 1.;
        if (v % 2 == 0 && u < v) || (v % 2 == 1 && u > v) {
            x += 1.;
        }
        if (v % 2 == 0 && u > v) || (v % 2 == 1 && u < v) {
            y += 1.;
        }
        if u >> 1 == v >> 1 {
            k += 1.;
        }
    };
    for yy in 0..px.height {
        for xx in 0..px.width {
            let u = px.at(xx, yy, c);
            if xx + 1 < px.width {
                pair(u, px.at(xx + 1, yy, c));
            }
            if yy + 1 < px.height {
                pair(u, px.at(xx, yy + 1, c));
            }
        }
    }
    if n < 4000. || k < 1. {
        return None;
    }
    // 2k β² + 2(2x − n) β + (y − x) = 0, β = half the payload.
    let (a, b, cc) = (2. * k, 2. * (2. * x - n), y - x);
    let disc = b * b - 4. * a * cc;
    if disc < 0. {
        return None;
    }
    let s = disc.sqrt();
    let beta = ((-b + s) / (2. * a)).min((-b - s) / (2. * a));
    Some((2. * beta).clamp(0., 1.))
}

/// Weighted Stego with Ker & Böhme's predictor and local-variance weights.
fn ws_channel(px: &Pixels, c: usize) -> Option<f64> {
    let (w, h) = (px.width, px.height);
    if w < 16 || h < 16 {
        return None;
    }
    let (mut num, mut den) = (0f64, 0f64);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let s = px.at(x, y, c);
            let (n_, s_, e_, w_) = (px.at(x, y - 1, c) as f64, px.at(x, y + 1, c) as f64, px.at(x + 1, y, c) as f64, px.at(x - 1, y, c) as f64);
            let corners = (px.at(x - 1, y - 1, c) + px.at(x + 1, y - 1, c) + px.at(x - 1, y + 1, c) + px.at(x + 1, y + 1, c)) as f64;
            let pred = 0.5 * (n_ + s_ + e_ + w_) - 0.25 * corners;
            let mean = (n_ + s_ + e_ + w_) / 4.;
            let var = ((n_ - mean).powi(2) + (s_ - mean).powi(2) + (e_ - mean).powi(2) + (w_ - mean).powi(2)) / 3.;
            // Saturated samples can only move one way, which biases the estimate.
            if s == 0 || s == 255 {
                continue;
            }
            let wt = 1. / (5. + var);
            let sign = if s & 1 == 1 { 1. } else { -1. };
            num += wt * sign * (s as f64 - pred);
            den += wt;
        }
    }
    (den > 0.).then(|| (2. * num / den).clamp(0., 1.))
}

/// Measures from every pixel test, before thresholds.
#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Measures {
    pub chi: f64,
    pub chi_prefix: f64,
    /// Weighted Stego on the rows of that prefix alone: sequential embedding fills it (≈ 1).
    pub chi_ws: Option<f64>,
    pub rs: Option<f64>,
    pub spa: Option<f64>,
    pub ws: Option<f64>,
    /// Flat (single-colour) share of the picture: these tests need texture.
    pub flat: f64,
    /// Share of pixels that aren't fully opaque. Partly transparent pixels are stored
    /// rounded against their alpha, which upsets the LSB tests (icons, stickers, UI art).
    pub transparent: f64,
}
/// Runs every test. Big pictures are tested on a centre crop of at most 4 MP (RS, SPA and WS
/// need no more for a stable estimate).
pub fn measure(px: &Pixels) -> Measures {
    let crop = |px: &Pixels, max: usize| -> (Vec<u8>, usize, usize) {
        let (w, h) = (px.width, px.height);
        let scale = ((max as f64) / (w * h) as f64).sqrt().min(1.);
        let (cw, ch) = (((w as f64 * scale) as usize).max(1), ((h as f64 * scale) as usize).max(1));
        let (x0, y0) = ((w - cw) / 2, (h - ch) / 2);
        let mut v = Vec::with_capacity(cw * ch * px.channels);
        for y in y0..y0 + ch {
            let s = (y * w + x0) * px.channels;
            v.extend_from_slice(&px.data[s..s + cw * px.channels]);
        }
        (v, cw, ch)
    };
    let mut m = Measures::default();
    (m.chi, m.chi_prefix) = chi_square(px);
    if m.chi > 0.5 {
        let rows = ((px.height as f64 * m.chi_prefix).ceil() as usize).clamp(16.min(px.height), px.height);
        let top = Pixels { width: px.width, height: rows, channels: px.channels, data: &px.data[..px.width * rows * px.channels] };
        let v: Vec<f64> = (0..px.colours()).filter_map(|c| ws_channel(&top, c)).collect();
        m.chi_ws = (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
    }
    let (buf, cw, ch) = crop(px, 4_000_000);
    let c4 = Pixels { width: cw, height: ch, channels: px.channels, data: &buf };
    let cs = px.colours();
    let avg = |f: &dyn Fn(usize) -> Option<f64>| -> Option<f64> {
        let v: Vec<f64> = (0..cs).filter_map(f).collect();
        (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
    };
    m.rs = avg(&|c| rs_channel(&c4, c));
    m.spa = avg(&|c| spa_channel(&c4, c));
    m.ws = avg(&|c| ws_channel(&c4, c));
    // Flatness: neighbours equal in every channel.
    let mut same = 0usize;
    let mut tot = 0usize;
    for y in (0..ch).step_by(2) {
        for x in 0..cw - 1 {
            tot += 1;
            if (0..cs).all(|c| c4.at(x, y, c) == c4.at(x + 1, y, c)) {
                same += 1;
            }
        }
    }
    m.flat = same as f64 / tot.max(1) as f64;
    if px.channels == 2 || px.channels == 4 {
        // A sample of up to 200,000 pixels is enough for a share.
        let (a, n) = (px.channels - 1, px.width * px.height);
        let step = (n / 200_000).max(1);
        let see_through = (0..n).step_by(step).filter(|i| px.data[i * px.channels + a] != 255).count();
        m.transparent = see_through as f64 / n.div_ceil(step).max(1) as f64;
    }
    m
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub struct Rng(pub u64);
    impl Rng {
        pub fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        pub fn unit(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }
    }
    /// A photo-like picture: smooth shapes, a tone curve and sensor noise.
    pub fn photo(w: usize, h: usize, seed: u64) -> Vec<u8> {
        let mut r = Rng(seed);
        let mut v = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                for c in 0..3 {
                    let t = ((x as f64 / w as f64) * (1. + c as f64 * 0.3) + (y as f64 / h as f64) * 0.7).sin() * 0.5 + 0.5;
                    let blob = (-(((x as f64 - w as f64 * 0.6).powi(2) + (y as f64 - h as f64 * 0.4).powi(2)) / (w as f64 * 30.))).exp();
                    let n = (r.unit() - 0.5) * 7.;
                    v[(y * w + x) * 3 + c] = (255. * (0.15 + 0.6 * t + 0.25 * blob).powf(1.4) + n).clamp(0., 255.) as u8;
                }
            }
        }
        v
    }
    /// LSB replacement at `rate` bits per sample, at random places.
    pub fn embed_lsb(v: &mut [u8], rate: f64, seed: u64) {
        let mut r = Rng(seed);
        for s in v.iter_mut() {
            if r.unit() < rate {
                *s = (*s & !1) | (r.next() & 1) as u8;
            }
        }
    }
    #[test]
    fn payload_estimates_track_the_truth() {
        let (w, h) = (512, 384);
        let clean = photo(w, h, 3);
        let px = Pixels { width: w, height: h, channels: 3, data: &clean };
        let m0 = measure(&px);
        for (name, v) in [("rs", m0.rs), ("spa", m0.spa), ("ws", m0.ws)] {
            assert!(v.unwrap() < 0.05, "clean {name} {v:?}");
        }
        for rate in [0.1, 0.4, 1.0] {
            let mut s = clean.clone();
            embed_lsb(&mut s, rate, 9);
            let m = measure(&Pixels { width: w, height: h, channels: 3, data: &s });
            for (name, v) in [("rs", m.rs), ("spa", m.spa), ("ws", m.ws)] {
                let v = v.unwrap();
                eprintln!("{name} at {rate}: {v:.3}");
                // Structural estimates lose accuracy near a full carrier; they still say "full".
                let tol = if rate > 0.9 { 0.15 } else { 0.05 };
                assert!((v - rate).abs() < tol, "{name} at {rate}: {v}");
            }
        }
    }
}
