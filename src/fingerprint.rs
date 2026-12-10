use anyhow::Result;
use image::{imageops::FilterType, DynamicImage};
use std::{fs::File, io::Read, path::Path};
pub fn exact(p: &Path) -> Result<String> {
    let mut f = File::open(p)?;
    let mut h = blake3::Hasher::new();
    let mut b = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            break;
        }
        h.update(&b[..n]);
    }
    Ok(h.finalize().to_hex().to_string())
}
// 64-bit DCT perceptual hash. Ignore the DC coefficient when estimating the median.
pub fn phash(im: &DynamicImage) -> String {
    let gray = im.resize_exact(32, 32, FilterType::Triangle).to_luma8();
    let mut c = [[0f64; 32]; 8];
    for u in 0..8 {
        for x in 0..32 {
            c[u][x] = (((2 * x + 1) as f64 * u as f64 * std::f64::consts::PI) / 64.).cos();
        }
    }
    let mut a = [0f64; 64];
    for v in 0..8 {
        for u in 0..8 {
            let mut s = 0.;
            for y in 0..32 {
                for x in 0..32 {
                    s += gray.get_pixel(x as u32, y as u32)[0] as f64 * c[u][x] * c[v][y];
                }
            }
            a[v * 8 + u] = s;
        }
    }
    let mut m = a[1..].to_vec();
    m.sort_by(|a, b| a.total_cmp(b));
    let med = m[31];
    let mut h = 0u64;
    for (i, v) in a.iter().enumerate().skip(1) {
        if *v > med {
            h |= 1 << i;
        }
    }
    format!("{h:016x}")
}
pub fn distance(a: &str, b: &str) -> Option<u32> {
    Some((u64::from_str_radix(a, 16).ok()? ^ u64::from_str_radix(b, 16).ok()?).count_ones())
}
pub fn palette(im: &DynamicImage) -> (String, String) {
    let rgb = im.resize_exact(64, 64, FilterType::Triangle).to_rgb8();
    let mut hist = [0u32; 512];
    let mut avg = [0u64; 3];
    for p in rgb.pixels() {
        let [r, g, b] = p.0;
        hist[((r as usize >> 5) << 6) | ((g as usize >> 5) << 3) | (b as usize >> 5)] += 1;
        for (i, x) in [r, g, b].iter().enumerate() {
            avg[i] += *x as u64;
        }
    }
    let mut bins: Vec<_> = (0..512).collect();
    bins.sort_by_key(|i| std::cmp::Reverse(hist[*i]));
    let colors = bins
        .iter()
        .take(5)
        .filter(|i| hist[**i] > 0)
        .map(|i| {
            format!(
                "#{:02x}{:02x}{:02x}",
                ((i >> 6) & 7) * 32 + 16,
                ((i >> 3) & 7) * 32 + 16,
                (i & 7) * 32 + 16
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let [r, g, b] = avg.map(|x| x / 4096);
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    let name = if hi < 55 {
        "black"
    } else if lo > 205 {
        "white"
    } else if hi - lo < 25 {
        "gray"
    } else if r > g + 20 && r > b + 20 {
        if g > b + 25 {
            "orange"
        } else {
            "red"
        }
    } else if g > r + 15 && g > b + 15 {
        "green"
    } else if b > r + 15 && b > g + 10 {
        "blue"
    } else if r > b + 20 && g > b + 20 {
        "yellow"
    } else if r > g + 15 && b > g + 15 {
        "purple"
    } else {
        "mixed"
    };
    (colors, name.into())
}
/// Named colours and the share of the picture each covers, largest first. A colour is listed
/// when it covers a noticeable part of the frame: 3% for vivid hues (a red umbrella in a street
/// scene), more for browns and neutrals, which fill most photos. Skin tones fall under "beige" or
/// "brown" rather than "orange", so portraits are not all tagged orange.
pub fn color_names(im: &DynamicImage) -> Vec<(&'static str, f32)> {
    const NAMES: [&str; 13] = [
        "red", "orange", "yellow", "green", "teal", "blue", "purple", "pink", "brown", "beige",
        "black", "white", "gray",
    ];
    let rgb = im.resize_exact(96, 96, FilterType::Triangle).to_rgb8();
    let mut count = [0u32; 13];
    for p in rgb.pixels() {
        let [r, g, b] = p.0.map(|x| x as f32 / 255.);
        let hi = r.max(g).max(b);
        let lo = r.min(g).min(b);
        let (v, s) = (hi, if hi > 0. { (hi - lo) / hi } else { 0. });
        let h = if hi == lo {
            0.
        } else if hi == r {
            60. * ((g - b) / (hi - lo)).rem_euclid(6.)
        } else if hi == g {
            60. * ((b - r) / (hi - lo) + 2.)
        } else {
            60. * ((r - g) / (hi - lo) + 4.)
        };
        let i = if v < 0.2 || (v < 0.3 && s < 0.5) {
            10 // black
        } else if s < 0.14 || (s < 0.22 && v < 0.5) {
            if v > 0.86 {
                11
            } else {
                12
            }
        } else if (12. ..45.).contains(&h) && (s < 0.55 || v < 0.6) {
            if v < 0.62 {
                8 // brown
            } else {
                9 // beige
            }
        } else if (45. ..65.).contains(&h) && v < 0.5 {
            8
        } else if !(12. ..345.).contains(&h) {
            if s < 0.5 && v > 0.75 {
                7
            } else {
                0
            }
        } else if h < 40. {
            1
        } else if h < 68. {
            2
        } else if h < 165. {
            3
        } else if h < 195. {
            4
        } else if h < 255. {
            5
        } else if h < 290. {
            6
        } else {
            7
        };
        count[i] += 1;
    }
    let total = (96 * 96) as f32;
    let mut out: Vec<(&'static str, f32)> = NAMES
        .iter()
        .zip(count)
        .map(|(n, c)| (*n, c as f32 / total))
        .filter(|(n, share)| {
            *share
                >= match *n {
                    "brown" | "beige" => 0.08,
                    "black" | "white" | "gray" => 0.12,
                    _ => 0.03,
                }
        })
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    let vivid: f32 = count[..8].iter().sum::<u32>() as f32 / total;
    if vivid < 0.02 {
        out.push(("black and white", 1. - vivid));
    } else if out.iter().filter(|(n, s)| NAMES[..8].contains(n) && *s >= 0.05).count() >= 3 {
        out.push(("colorful", vivid));
    }
    out
}
#[allow(dead_code)]
pub fn quantize(v: &[f32]) -> Vec<u8> {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    v.iter()
        .map(|x| ((x / norm * 127.).round().clamp(-127., 127.) as i8) as u8)
        .collect()
}
pub fn cosine(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return -1.;
    }
    let (mut ab, mut aa, mut bb) = (0f32, 0f32, 0f32);
    for (&a, &b) in a.iter().zip(b) {
        let a = a as i8 as f32;
        let b = b as i8 as f32;
        ab += a * b;
        aa += a * a;
        bb += b * b;
    }
    ab / (aa * bb).sqrt().max(1e-9)
}
// Quantization for similarity embeddings: preserve small components using vector max scaling.
pub fn compact(v: &[f32]) -> Vec<u8> {
    let scale = v.iter().fold(0f32, |a, b| a.max(b.abs())).max(1e-9);
    v.iter()
        .map(|x| ((x / scale * 127.).round().clamp(-127., 127.) as i8) as u8)
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distances() {
        assert_eq!(distance("0000000000000000", "000000000000000f"), Some(4));
        assert!(cosine(&compact(&[1., 2., 3.]), &compact(&[2., 4., 6.])) > 0.99);
    }
    #[test]
    fn small_vivid_areas_are_named() {
        // A gray street with a red umbrella covering ~6% of the frame.
        let mut im = image::RgbImage::from_pixel(100, 100, image::Rgb([120, 120, 120]));
        for y in 10..35 {
            for x in 40..65 {
                im.put_pixel(x, y, image::Rgb([210, 20, 30]));
            }
        }
        let names = color_names(&DynamicImage::ImageRgb8(im));
        assert_eq!(names[0].0, "gray");
        assert!(names.iter().any(|(n, s)| *n == "red" && *s > 0.04));
        // Skin tones are beige or brown, not orange.
        let skin = DynamicImage::ImageRgb8(image::RgbImage::from_pixel(8, 8, image::Rgb([224, 172, 140])));
        assert_eq!(color_names(&skin)[0].0, "beige");
    }
    #[test]
    fn stable_hash() {
        let im = DynamicImage::new_rgb8(64, 64);
        assert_eq!(
            phash(&im),
            phash(&im.resize_exact(128, 128, FilterType::Triangle))
        );
    }
}
