//! Lossless audio (WAV, or a PCM/FLAC/ALAC track the caller decoded): the chi-square test and
//! Weighted Stego on the lowest bit of each sample, and trial extraction.
use crate::{util, Finding};

/// Interleaved integer samples.
pub struct Pcm<'a> {
    pub samples: &'a [i32],
    pub channels: usize,
    pub bits: u32,
}
pub struct OwnedPcm {
    pub samples: Vec<i32>,
    pub channels: usize,
    pub bits: u32,
}
impl OwnedPcm {
    pub fn as_pcm(&self) -> Pcm<'_> {
        Pcm { samples: &self.samples, channels: self.channels, bits: self.bits }
    }
}

/// The samples of an integer PCM WAV (8, 16, 24 or 32 bit).
pub fn wav(b: &[u8]) -> Option<OwnedPcm> {
    if !b.starts_with(b"RIFF") || b.get(8..12) != Some(b"WAVE") {
        return None;
    }
    let mut i = 12;
    let (mut fmt, mut bits, mut channels) = (0u16, 0u32, 0usize);
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let n = util::le32(b, i + 4) as usize;
        let body = &b[i + 8..(i + 8 + n).min(b.len())];
        if id == b"fmt " {
            fmt = util::le16(body, 0);
            channels = util::le16(body, 2) as usize;
            bits = util::le16(body, 14) as u32;
            if fmt == 0xFFFE {
                // WAVE_FORMAT_EXTENSIBLE: the real format is the sub-format GUID's first two bytes.
                fmt = util::le16(body, 24);
            }
        } else if id == b"data" {
            if fmt != 1 || channels == 0 {
                return None;
            }
            let w = (bits / 8) as usize;
            let samples: Vec<i32> = match bits {
                8 => body.iter().map(|x| *x as i32 - 128).collect(),
                16 => body.chunks_exact(2).map(|x| i16::from_le_bytes([x[0], x[1]]) as i32).collect(),
                24 => body.chunks_exact(3).map(|x| (i32::from_le_bytes([0, x[0], x[1], x[2]])) >> 8).collect(),
                32 => body.chunks_exact(4).map(|x| i32::from_le_bytes(x.try_into().unwrap())).collect(),
                _ => return None,
            };
            let _ = w;
            return Some(OwnedPcm { samples, channels, bits });
        }
        i += 8 + n + (n & 1);
    }
    None
}

#[derive(Debug, Default, serde::Serialize)]
pub struct Measures {
    pub chi: f64,
    pub chi_prefix: f64,
    /// Weighted Stego on that prefix alone.
    pub chi_ws: Option<f64>,
    pub ws: Option<f64>,
}

pub fn measure(p: &Pcm) -> Measures {
    let mut m = Measures::default();
    let s = p.samples;
    // Chi-square over growing prefixes on value pairs near zero, where audio has the counts.
    for frac in [0.02, 0.05, 0.1, 0.25, 0.5, 1.0] {
        let n = ((s.len() as f64 * frac) as usize).min(s.len());
        let mut h = vec![0u64; 4096];
        for &v in &s[..n] {
            let i = v + 2048;
            if (0..4096).contains(&i) {
                h[i as usize] += 1;
            }
        }
        if let Some(pv) = util::pair_chi(&h) {
            if pv > m.chi {
                (m.chi, m.chi_prefix) = (pv, frac);
            }
        }
    }
    m.ws = ws(s, p.channels, p.bits).filter(|_| s.len() > 20_000);
    if m.chi > 0.5 {
        let n = ((s.len() as f64 * m.chi_prefix) as usize).max(20_000).min(s.len());
        m.chi_ws = ws(&s[..n], p.channels, p.bits);
    }
    m
}

/// Weighted Stego in one dimension, per channel: predict each sample from its neighbours.
fn ws(s: &[i32], channels: usize, bits: u32) -> Option<f64> {
    let c = channels.max(1);
    let (mut num, mut den) = (0f64, 0f64);
    let max = (1i64 << (bits.clamp(2, 31) - 1)) as f64;
    for ch in 0..c {
        let v: Vec<f64> = s.iter().skip(ch).step_by(c).map(|x| *x as f64).collect();
        for i in 2..v.len().saturating_sub(2) {
            let x = v[i];
            if x.abs() >= max - 1. {
                continue;
            }
            // Cubic prediction from two neighbours on each side.
            let pred = (4. * (v[i - 1] + v[i + 1]) - (v[i - 2] + v[i + 2])) / 6.;
            // Unweighted: on steady tones, local-variance weights favour the peaks, where the
            // sample values (and so their parity) repeat, and bias the estimate.
            let w = 1.;
            let sign = if (x as i64) & 1 == 1 { 1. } else { -1. };
            num += w * sign * (x - pred);
            den += w;
        }
    }
    (den > 0.).then(|| (2. * num / den).clamp(0., 1.))
}

pub fn check(p: &Pcm, f: &mut Vec<Finding>, measures: &mut serde_json::Map<String, serde_json::Value>) {
    let m = measure(p);
    measures.insert("audio".into(), serde_json::to_value(&m).unwrap_or_default());
    if let Some(msg) = crate::trial::audio(p) {
        f.push(msg);
    }
    let ws = m.ws.unwrap_or(0.);
    let seq = m.chi > crate::thresholds::CHI && m.chi_ws.unwrap_or(0.) > crate::thresholds::CHI_WS;
    if ws > crate::thresholds::AUDIO || seq {
        f.push(
            Finding::new(
                "warning",
                "audio",
                format!("LSB hiding in the sound: about {:.0}% of the samples", if seq { m.chi_ws.unwrap_or(ws) * m.chi_prefix * 100. } else { ws * 100. }),
                format!(
                    "The lowest bit of the audio samples doesn't follow the sound (Weighted Stego estimate {:.1}%; chi-square {:.0}% over the first {:.0}%). Recorded and edited sound keeps that bit tied to its neighbours.",
                    ws * 100.,
                    m.chi * 100.,
                    m.chi_prefix * 100.
                ),
                (0.7 + ws).min(0.95),
            )
            .payload(ws, "share of samples"),
        );
    } else {
        f.push(Finding::new("info", "audio", "Sound: nothing unusual", format!("Estimated LSB payload {:.1}% of the samples.", ws * 100.), 0.));
    }
}
