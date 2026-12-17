//! Tags' hidden-content (steganography) detector, shared by the desktop app and the Android
//! app. It only reads: the caller hands it the file (as bytes or a [`util::Source`]) and,
//! for lossless pictures, the decoded pixels; it never writes anything.
//!
//! Each finding names the method that made it, the evidence, an estimated payload where the
//! method can give one, the false-alarm rate measured on the project's clean test set
//! (`photos/README.md` › Hidden content), and how to get the data out when it can be.
pub mod audio;
pub mod jpegdct;
pub mod jpegstat;
pub mod pixels;
mod structure;
mod trial;
pub mod util;
mod video;

pub use pixels::Pixels;
use serde::Serialize;
pub use util::{Bytes, FileSource, Source};

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    /// "info" (normal), "notice" (unusual), "warning" (hidden data likely).
    pub level: &'static str,
    /// Short id of the method: structure, metadata, polyglot, chi-square, rs-spa-ws,
    /// lsb-matching, palette, message, jsteg, f5, audio, frames.
    pub method: &'static str,
    pub title: String,
    pub detail: String,
    /// Bytes of the file the finding covers, for extraction.
    pub offset: Option<u64>,
    pub length: Option<u64>,
    pub ext: String,
    /// Estimated payload: a share (0–1) of `unit`, or bytes.
    pub payload: Option<f64>,
    pub unit: Option<&'static str>,
    /// For data read out of pixel or sample bits: how to read it again (see [`extract_bits`]).
    pub recipe: Option<String>,
    /// False-alarm rate of this test at its threshold, on the clean test set.
    pub false_alarms: Option<f64>,
    #[serde(skip)]
    pub weight: f64,
}
impl Finding {
    pub fn new(level: &'static str, method: &'static str, title: impl Into<String>, detail: impl Into<String>, weight: f64) -> Self {
        Self {
            level,
            method,
            title: title.into(),
            detail: detail.into(),
            offset: None,
            length: None,
            ext: "bin".into(),
            payload: None,
            unit: None,
            recipe: None,
            false_alarms: None,
            weight,
        }
    }
    pub fn data(mut self, off: u64, len: u64, ext: &str) -> Self {
        self.offset = Some(off);
        self.length = Some(len);
        self.ext = ext.into();
        self
    }
    pub fn payload(mut self, v: f64, unit: &'static str) -> Self {
        self.payload = Some(v);
        self.unit = Some(unit);
        self
    }
    pub fn fp(mut self, rate: f64) -> Self {
        self.false_alarms = Some(rate);
        self
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub kind: String,
    pub size: u64,
    /// What was examined, in words.
    pub scanned: String,
    /// 0–1: how likely it is that something is hidden.
    pub likelihood: f64,
    pub verdict: &'static str,
    /// What this check can't see, for this kind of file.
    pub limits: String,
    pub findings: Vec<Finding>,
    /// Raw numbers from the statistical tests, for the curious and for evaluation.
    pub measures: serde_json::Value,
    /// Set when the caller should decode pixels (or audio) and call again for the full check.
    pub wants: Option<&'static str>,
}
impl Report {
    pub fn hidden(&self) -> bool {
        self.likelihood >= 0.5
    }
}

/// Bumped when the checks change enough that earlier results should be redone (2: the pixel,
/// F5, JSteg and palette tests no longer judge small, transparent or synthetic pictures).
/// The Android app keeps its own copy (hidden/Stego.kt), checked by a test below.
pub const VERSION: i64 = 2;

/// What the caller can add after the file's own bytes.
#[derive(Default)]
pub struct Extra<'a> {
    /// Decoded pixels of a lossless picture.
    pub pixels: Option<Pixels<'a>>,
    /// Decoded frames of a lossless video.
    pub frames: Vec<Pixels<'a>>,
    /// Decoded audio samples (16-bit, interleaved) of a lossless track.
    pub pcm: Option<audio::Pcm<'a>>,
    /// Name of the video's codec (from ffprobe or MediaExtractor), to say what was checked.
    pub codec: Option<String>,
}

/// Files read whole for the picture checks; bigger ones are walked as containers only.
pub const MAX_WHOLE: u64 = 512 << 20;

/// Checks one file. `ext` is the file's extension (lower case, no dot), used only when the
/// contents don't say what the file is.
pub fn inspect(src: &dyn Source, ext: &str, extra: &Extra) -> Report {
    let len = src.len();
    let head = src.bytes(0, 64);
    let mut f: Vec<Finding> = vec![];
    let mut measures = serde_json::Map::new();
    let mut wants = None;
    let kind: String;
    let scanned: String;
    let limits: String;
    let is_isobmff = head.get(4..8) == Some(b"ftyp");
    let is_mkv = head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]);
    let is_avi = head.starts_with(b"RIFF") && head.get(8..12) == Some(b"AVI ");
    let video_kind = if is_isobmff {
        let brand = String::from_utf8_lossy(&head[8..12]).to_string();
        if ["heic", "heix", "heim", "heis", "hevc", "mif1", "msf1", "avif", "avis"].contains(&brand.as_str()) {
            None
        } else {
            Some("MP4/MOV video")
        }
    } else if is_mkv {
        Some("Matroska/WebM video")
    } else if is_avi {
        Some("AVI video")
    } else {
        None
    };
    if let Some(k) = video_kind {
        kind = k.into();
        if is_isobmff {
            video::isobmff(src, &mut f, &mut measures, true);
        } else if is_mkv {
            video::mkv(src, &mut f, &mut measures);
        } else {
            structure::riff(&src.bytes(0, len.min(MAX_WHOLE) as usize), &mut f, &mut measures);
        }
        let mut what = vec!["the container: every box or element, attachments, tracks and data no track refers to"];
        if let Some(pcm) = &extra.pcm {
            audio::check(pcm, &mut f, &mut measures);
            what.push("the lossless audio track's samples");
        }
        if !extra.frames.is_empty() {
            video::frames(&extra.frames, &mut f, &mut measures);
            what.push("keyframes of the lossless video");
        }
        scanned = what.join("; ");
        let lossless = !extra.frames.is_empty();
        limits = if lossless {
            "Finds data the container carries besides the video and sound, and LSB hiding in lossless frames and audio. Changes to compressed audio aren't checked.".into()
        } else {
            format!(
                "Finds data the container carries besides the video and sound. The picture{} is compressed (H.264, HEVC, VP9 or AV1), so hiding inside the frames themselves (motion vectors or coefficients) can't be told apart reliably, and isn't guessed at.",
                extra.codec.as_deref().map(|c| format!(" ({c})")).unwrap_or_default()
            )
        };
    } else if len > MAX_WHOLE {
        return Report {
            kind: "file".into(),
            size: len,
            scanned: "nothing".into(),
            likelihood: 0.,
            verdict: "Too large to check",
            limits: "Pictures and sounds are checked up to 512 MB; videos of any size.".into(),
            findings: vec![],
            measures: serde_json::Value::Null,
            wants: None,
        };
    } else {
        let b = src.bytes(0, len as usize);
        let r = structure::scan(&b, ext, &mut f, &mut measures);
        kind = r.kind.into();
        let mut what = vec!["the file's structure and metadata"];
        let mut lim: Vec<String> = vec![];
        if r.lossless {
            match &extra.pixels {
                Some(px) if px.valid() => {
                    pixel_checks(px, &mut f, &mut measures);
                    if let Some(m) = trial::scan(px) {
                        f.push(m);
                    }
                    what.push("the pixels (LSB tests and trial extraction)");
                    lim.push("Pixel tests find LSB replacement from about 5% of the colour values in pictures of 100,000 pixels or more without transparency; ±1 changes (LSB matching) and adaptive methods (WOW, S-UNIWARD, HILL) aren't detected.".into());
                }
                _ => {
                    wants = Some("pixels");
                    lim.push("The pixels weren't checked.".into());
                }
            }
        }
        if let Some(pal) = r.palette.as_ref() {
            structure::palette(pal, &mut f, &mut measures);
        }
        if r.kind == "JPEG" {
            match jpegdct::decode(&b) {
                Ok(j) => {
                    jpeg_checks(&j, &mut f, &mut measures);
                    what.push("the JPEG's DCT coefficients (JSteg and F5 tests, trial extraction)");
                    lim.push("Finds JSteg-style hiding; F5-style hiding is only hinted at; steghide, OutGuess and adaptive methods (J-UNIWARD, UERD) keep the coefficient statistics and aren't detected.".into());
                }
                Err(e) => lim.push(format!("The JPEG's coefficients couldn't be read ({e}).")),
            }
        }
        if r.kind == "WAV" {
            if let Some(pcm) = audio::wav(&b) {
                audio::check(&pcm.as_pcm(), &mut f, &mut measures);
                what.push("the audio samples (LSB tests and trial extraction)");
            }
        }
        if let Some(pcm) = extra.pcm.as_ref().filter(|_| r.kind != "WAV") {
            audio::check(pcm, &mut f, &mut measures);
        }
        scanned = what.join("; ");
        lim.insert(0, "Finds appended and embedded files, unusual chunks and metadata.".into());
        limits = lim.join(" ");
    }
    let likelihood = f.iter().map(|x| x.weight).fold(0.02f64, f64::max);
    let verdict = verdict(likelihood);
    f.sort_by(|a, b| b.weight.partial_cmp(&a.weight).unwrap_or(std::cmp::Ordering::Equal));
    Report { kind, size: len, scanned, likelihood, verdict, limits, findings: f, measures: serde_json::Value::Object(measures), wants }
}

pub fn verdict(likelihood: f64) -> &'static str {
    match likelihood {
        x if x >= 0.85 => "Hidden content found",
        x if x >= 0.5 => "Something unusual: worth a look",
        x if x >= 0.2 => "Probably nothing, a few oddities",
        _ => "Nothing hidden found",
    }
}

/// Thresholds, set on the clean test set so each test raises at most about 1% false alarms
/// there (see `examples/eval.rs` and photos/README.md › Hidden content). The rates are what
/// was measured at these thresholds.
pub mod thresholds {
    /// RS / SPA / WS: estimated payload (share of samples) above which all three agreeing is
    /// reported. Below it natural pictures scatter.
    pub const LSB_PAYLOAD: f64 = 0.025;
    pub const LSB_FP: f64 = 0.0;
    /// …and the largest of the three no more than this many times the smallest.
    pub const LSB_AGREE: f64 = 4.0;
    /// Share of partly transparent pixels above which the pixel tests don't judge.
    pub const TRANSPARENT: f64 = 0.01;
    /// Pixels the LSB tests need (the test set's smallest picture with hidden data has 180,000).
    pub const LSB_MIN_PIXELS: usize = 100_000;
    /// Chi-square probability for sequential embedding.
    pub const CHI: f64 = 0.95;
    pub const CHI_FP: f64 = 0.0;
    /// …confirmed by Weighted Stego on that part of the picture (sequential embedding fills it).
    pub const CHI_WS: f64 = 0.5;
    /// JSteg: chi-square on coefficient pairs (sequential), or the estimated share of
    /// usable coefficients from the ±1 asymmetry.
    pub const JSTEG_CHI: f64 = 0.5;
    pub const JSTEG_RATE: f64 = 0.2;
    /// At quality 97 and above the quantisation is so fine that coefficient pairs come out
    /// even by themselves, so the chi-square can't judge.
    pub const JSTEG_MAX_QUALITY: u32 = 97;
    /// Non-zero coefficients the ±1 rate estimate needs (the test set's smallest has 75,000).
    pub const JSTEG_MIN_COEFFS: u64 = 50_000;
    pub const JSTEG_FP: f64 = 0.0;
    /// F5: estimated share of non-zero coefficients changed (calibration), on pictures not
    /// compressed twice.
    pub const F5_BETA: f64 = 0.14;
    pub const F5_FP: f64 = 0.0;
    pub const F5_MAX: f64 = 0.55;
    /// Non-zero AC coefficients the F5 calibration needs (the clean set's smallest has 59,000).
    pub const F5_MIN_COEFFS: u64 = 20_000;
    /// Histogram roughness above which a JPEG counts as compressed twice.
    pub const DOUBLE: f64 = 1.0;
    /// Audio LSB: Weighted Stego estimate.
    pub const AUDIO: f64 = 0.05;
}

fn pixel_checks(px: &Pixels, f: &mut Vec<Finding>, measures: &mut serde_json::Map<String, serde_json::Value>) {
    use thresholds as t;
    let m = pixels::measure(px);
    measures.insert("pixels".into(), serde_json::to_value(&m).unwrap_or_default());
    let flat = m.flat > 0.5;
    // Partly transparent pictures can't be judged by these tests (see Measures::transparent).
    let clear = m.transparent > t::TRANSPARENT;
    // Nor can small ones: the estimates scatter, and the test set has none to measure them on.
    let small = px.width * px.height < t::LSB_MIN_PIXELS;
    if m.chi > t::CHI && m.chi_ws.unwrap_or(0.) > t::CHI_WS && !flat && !clear && !small {
        f.push(
            Finding::new(
                "warning",
                "chi-square",
                format!("Lowest bits evened out from the start ({:.0}% likely)", m.chi * 100.),
                format!(
                    "The chi-square test (Westfeld & Pfitzmann) finds the pairs of colour values evened out in the first {:.0}% of the picture, and Weighted Stego estimates {:.0}% of the lowest bits there carry data: what writing data into the lowest bit, pixel by pixel from the top, does.",
                    m.chi_prefix * 100.,
                    m.chi_ws.unwrap_or(0.) * 100.
                ),
                0.7 + 0.25 * m.chi,
            )
            .payload(m.chi_prefix, "share of the picture")
            .fp(t::CHI_FP),
        );
    }
    let est: Vec<f64> = [m.rs, m.spa, m.ws].into_iter().flatten().collect();
    if est.len() == 3 {
        let lo = est.iter().cloned().fold(f64::MAX, f64::min);
        let hi = est.iter().cloned().fold(f64::MIN, f64::max);
        let mean = est.iter().sum::<f64>() / 3.;
        // Real LSB replacement moves all three together (within 3.8× of each other on the
        // test set); dithered and rendered graphics move them apart.
        let agree = hi <= lo * t::LSB_AGREE;
        if lo > t::LSB_PAYLOAD && agree && !flat && !clear && !small {
            f.push(
                Finding::new(
                    "warning",
                    "rs-spa-ws",
                    format!("LSB hiding in about {:.0}% of the colour values", mean * 100.),
                    format!(
                        "Three independent estimates of LSB replacement agree: RS analysis {:.1}%, Sample Pair Analysis {:.1}%, Weighted Stego {:.1}% of the colour values carry data. Natural pictures measure near 0%.",
                        m.rs.unwrap() * 100.,
                        m.spa.unwrap() * 100.,
                        m.ws.unwrap() * 100.
                    ),
                    (0.6 + mean * 2.).min(0.97),
                )
                .payload(mean, "share of colour values")
                .fp(t::LSB_FP),
            );
        } else {
            f.push(Finding::new(
                "info",
                "rs-spa-ws",
                "LSB tests: nothing found",
                format!(
                    "Estimated LSB payload: RS {:.1}%, SPA {:.1}%, WS {:.1}%{}.",
                    m.rs.unwrap() * 100.,
                    m.spa.unwrap() * 100.,
                    m.ws.unwrap() * 100.,
                    if clear {
                        " (the picture is partly transparent, which these tests can't judge)"
                    } else if small {
                        " (the picture is too small for these tests to judge)"
                    } else if flat {
                        " (the picture is mostly flat colour, which these tests can't judge)"
                    } else if lo > t::LSB_PAYLOAD && !agree {
                        " (the three disagree, as on dithered or rendered graphics, not as hidden data makes them)"
                    } else {
                        ""
                    }
                ),
                0.,
            ));
        }
    }
}

fn jpeg_checks(j: &jpegdct::Jpeg, f: &mut Vec<Finding>, measures: &mut serde_json::Map<String, serde_json::Value>) {
    use thresholds as t;
    let m = jpegstat::measure(j);
    measures.insert("jpeg".into(), serde_json::to_value(&m).unwrap_or_default());
    f.push(Finding::new(
        "info",
        "jpeg",
        "JPEG coefficients",
        format!(
            "{} JPEG, {} non-zero AC coefficients; {}.",
            if m.progressive { "Progressive" } else { "Baseline" },
            m.nonzero_ac,
            if m.standard_table { format!("saved with the standard tables at quality {} (re-saved by software, not straight from a camera)", m.quality) } else { format!("its own quantisation tables (about quality {}), as cameras and phones write", m.quality) }
        ),
        0.,
    ));
    // A rate stuck at its limit means the ±1 model doesn't fit the picture (flat textures),
    // not that every coefficient carries data: real JSteg also evens out the pairs then.
    let seq = m.jsteg_chi > t::JSTEG_CHI && m.quality < t::JSTEG_MAX_QUALITY;
    let jsteg = m.jsteg_rate.filter(|r| (*r < 0.99 && m.nonzero_ac >= t::JSTEG_MIN_COEFFS) || seq).unwrap_or(0.);
    if seq || jsteg > t::JSTEG_RATE {
        let share = if seq { jsteg.max(m.jsteg_prefix) } else { jsteg };
        f.push(
            Finding::new(
                "warning",
                "jsteg",
                format!("JSteg-style hiding in about {:.0}% of the coefficients", share * 100.),
                if seq {
                    format!(
                        "The lowest bits of the DCT coefficients are evened out from the start of the picture (chi-square {:.0}% over the first {:.0}%): what JSteg and JPHide do when they write data into those bits in order.",
                        m.jsteg_chi * 100.,
                        m.jsteg_prefix * 100.
                    )
                } else {
                    "−1 and −2 are about as common as each other while +1 isn't, which only happens when the lowest bit of the coefficients is overwritten (JSteg and JPHide skip 0 and +1).".to_string()
                },
                (0.8 + share).min(0.97),
            )
            .payload(share, "share of usable coefficients")
            .fp(t::JSTEG_FP),
        );
    }
    if let Some(msg) = trial::jpeg(j) {
        f.push(msg);
    }
    // F5 can't change more than about half the coefficients; a bigger shift means the
    // calibration itself failed, which compressing twice causes.
    let twice = m.roughness.is_some_and(|r| r > t::DOUBLE) || m.f5_beta.is_some_and(|b| b > t::F5_MAX);
    if twice {
        f.push(Finding::new(
            "info",
            "jpeg",
            "Compressed more than once",
            "The coefficient counts zig-zag instead of falling smoothly, as when a JPEG is opened and saved again. That's common (edits, messaging apps), and it makes the F5 test unreliable, so it was skipped.",
            0.,
        ));
    }
    // Small pictures (thumbnails, face crops) give the calibration too few coefficients, and
    // are too small for the double-compression check that rules out re-saved files: 160 px
    // thumbnails read 0.25 to 0.5 with nothing hidden. Only pictures with enough are judged.
    let enough = m.nonzero_ac >= t::F5_MIN_COEFFS && m.roughness.is_some();
    if let Some(b) = m.f5_beta.filter(|_| !twice && enough) {
        if b > t::F5_BETA {
            // A hint, not a finding: it finds little F5 at real payloads, and smooth textures
            // and gradients read high with nothing hidden.
            f.push(
                Finding::new(
                    "notice",
                    "f5",
                    format!("Possibly F5-style hiding (about {:.0}% of the coefficients)", b * 100.),
                    "Calibration (Fridrich): the picture, cropped by 4 pixels and compressed again, shows how many coefficients it should have of each size. This one has too many zeros and too few ±1s, as F5 and nsF5 leave when they hide data by shrinking coefficients. Smooth textures and gradients do this too, so it is only a hint.",
                    0.4,
                )
                .payload(b, "share of non-zero coefficients")
                .fp(t::F5_FP),
            );
        }
    }
}

/// Reads the bits a [`Finding::recipe`] names out of the pixels (or audio samples) again,
/// for saving.
/// `file` is the file's bytes (needed for JPEG and WAV recipes).
pub fn extract_bits(recipe: &str, px: Option<&Pixels>, pcm: Option<&audio::Pcm>, file: &[u8]) -> Option<Vec<u8>> {
    trial::extract(recipe, px, pcm, file)
}

/// What a finding points at, read out: `(name tag, bytes, extension)`. A finding with a recipe
/// is read again from the pixels, coefficients or samples (`px` for pixel recipes; the whole
/// file for the others); one with a span is copied, and encoded text (base64, hex) is decoded.
pub fn extract(src: &dyn Source, finding: &serde_json::Value, px: Option<&Pixels>) -> Result<(String, Vec<u8>, String), String> {
    let ext: String = finding["ext"].as_str().unwrap_or("bin").chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect();
    let (tag, bytes) = if let Some(recipe) = finding["recipe"].as_str() {
        if recipe.starts_with("px:") && px.is_none() {
            return Err("The picture's pixels are needed".into());
        }
        let file = if src.len() <= MAX_WHOLE && !recipe.starts_with("px:") { src.bytes(0, src.len() as usize) } else { vec![] };
        let out = extract_bits(recipe, px, None, &file).ok_or("Couldn't read the hidden data again")?;
        ("message".to_string(), out)
    } else {
        let (offset, length) = (finding["offset"].as_u64().ok_or("Missing offset")?, finding["length"].as_u64().ok_or("Missing length")?);
        if offset >= src.len() || length == 0 || offset + length > src.len() || length > 1 << 31 {
            return Err("That part of the file is out of range".into());
        }
        let b = src.bytes(offset, length as usize);
        // Encoded text found in metadata is saved decoded.
        let b = match ext.as_str() {
            "b64" => util::base64(&b).unwrap_or(b),
            "hex" => util::unhex(&b),
            _ => b,
        };
        (format!("@{offset}"), b)
    };
    let ext = match ext.as_str() {
        "b64" | "hex" => util::sniff(&bytes).map(|x| x.0).unwrap_or("bin").to_string(),
        e => e.to_string(),
    };
    // A ZIP that was part of a polyglot counts its offsets from the whole file's start.
    let bytes = if ext == "zip" { util::rebase_zip(&bytes).unwrap_or(bytes) } else { bytes };
    Ok((tag, bytes, ext))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixels::tests::{embed_lsb, photo};
    fn png_of(w: usize, h: usize, rgb: &[u8]) -> Vec<u8> {
        let mut v = vec![];
        image::codecs::png::PngEncoder::new(&mut v).write_image(rgb, w as u32, h as u32, image::ExtendedColorType::Rgb8).unwrap();
        v
    }
    use image::ImageEncoder;
    fn run(b: &[u8], ext: &str, px: Option<Pixels>) -> Report {
        inspect(&Bytes(b), ext, &Extra { pixels: px, ..Default::default() })
    }
    #[test]
    fn clean_picture_and_appended_zip() {
        let (w, h) = (256, 192);
        let rgb = photo(w, h, 1);
        let png = png_of(w, h, &rgb);
        let px = Pixels { width: w, height: h, channels: 3, data: &rgb };
        let r = run(&png, "png", Some(px));
        assert_eq!(r.verdict, "Nothing hidden found", "{:#?}", r.findings);
        assert!(run(&png, "png", None).wants.is_some());
        let mut b = png.clone();
        let at = b.len();
        b.extend_from_slice(b"PK\x03\x04\x14\x00\x00\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x08\x00\x00\x00secret.txt");
        let r = run(&b, "png", Some(px));
        assert_eq!(r.verdict, "Hidden content found");
        assert_eq!(r.findings[0].offset, Some(at as u64));
        assert_eq!(r.findings[0].ext, "zip");
    }
    #[test]
    fn video_boxes_appended_data_and_unreferenced_bytes() {
        let bx = |t: &[u8], body: &[u8]| [&((body.len() + 8) as u32).to_be_bytes()[..], t, body].concat();
        let full = |t: &[u8], body: &[u8]| bx(t, &[&[0u8; 4][..], body].concat());
        // One track: one chunk of 100 bytes at the start of mdat's body.
        let mk = |extra: usize| {
            let ftyp = bx(b"ftyp", b"isom\0\0\0\x01isom");
            let stco_at = |o: u32| full(b"stco", &[&1u32.to_be_bytes()[..], &o.to_be_bytes()].concat());
            let build = |o: u32| {
                let stbl = bx(b"stbl", &[full(b"stsd", &[&1u32.to_be_bytes()[..], &bx(b"avc1", &[0; 8])].concat()), full(b"stsc", &[&1u32.to_be_bytes()[..], &1u32.to_be_bytes(), &1u32.to_be_bytes(), &1u32.to_be_bytes()].concat()), full(b"stsz", &[&100u32.to_be_bytes()[..], &1u32.to_be_bytes()].concat()), stco_at(o)].concat());
                let mdia = bx(b"mdia", &[full(b"hdlr", &[&[0u8; 4][..], b"vide", &[0; 12]].concat()), bx(b"minf", &stbl)].concat());
                bx(b"moov", &bx(b"trak", &mdia))
            };
            let moov_len = build(0).len();
            let mdat_body = 8 + ftyp.len() + moov_len;
            let moov = build((mdat_body + extra) as u32);
            let mut payload = vec![0x5Au8; extra];
            for (i, x) in payload.iter_mut().enumerate() {
                *x = (i as u32).wrapping_mul(2654435761).rotate_right(13) as u8;
            }
            [ftyp, moov, bx(b"mdat", &[payload, vec![7; 100]].concat())].concat()
        };
        let clean = mk(0);
        let r = run(&clean, "mp4", None);
        assert_eq!(r.verdict, "Nothing hidden found", "{:#?}", r.findings);
        let gap = mk(5000);
        let r = run(&gap, "mp4", None);
        assert_eq!(r.verdict, "Hidden content found", "{:#?}", r.findings);
        assert!(r.findings[0].title.contains("no track refers to"));
        assert_eq!(r.findings[0].length, Some(5000));
        let mut v = clean.clone();
        let at = v.len() as u64;
        v.extend_from_slice(b"%PDF-1.7 hidden document");
        let r = run(&v, "mp4", None);
        assert_eq!(r.findings[0].offset, Some(at));
        assert_eq!(r.findings[0].ext, "pdf");
    }
    #[test]
    fn android_knows_the_version() {
        // Line endings as checked out (CRLF on Windows) don't matter.
        let kt = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../android/app/src/main/java/app/tags/hidden/Stego.kt")).unwrap().replace("\r\n", "\n");
        assert!(kt.contains(&format!("const val VERSION = {VERSION}\n")), "update VERSION in hidden/Stego.kt");
    }

    /// What the pixel tests don't judge: the same hidden bits in a small picture or a partly
    /// transparent one aren't flagged (rendered icons and UI art read high with nothing hidden).
    #[test]
    fn small_or_transparent_pictures_are_not_judged() {
        let (w, h) = (200, 150);
        let mut s = photo(w, h, 4);
        embed_lsb(&mut s, 0.3, 5);
        let r = run(&png_of(w, h, &s), "png", Some(Pixels { width: w, height: h, channels: 3, data: &s }));
        assert!(!r.hidden(), "{:#?}", r.findings);
        let (w, h) = (400, 300);
        let mut s = photo(w, h, 4);
        embed_lsb(&mut s, 0.3, 5);
        let rgba: Vec<u8> = s.chunks(3).enumerate().flat_map(|(i, p)| [p[0], p[1], p[2], if i % 10 == 0 { 128 } else { 255 }]).collect();
        let r = run(&png_of(w, h, &s), "png", Some(Pixels { width: w, height: h, channels: 4, data: &rgba }));
        assert!(!r.hidden(), "{:#?}", r.findings);
        assert!(r.findings.iter().any(|f| f.detail.contains("partly transparent")));
    }

    #[test]
    fn lsb_payload_found_and_message_extracted() {
        let (w, h) = (400, 300);
        let clean = photo(w, h, 4);
        let mut s = clean.clone();
        embed_lsb(&mut s, 0.3, 5);
        let png = png_of(w, h, &s);
        let r = run(&png, "png", Some(Pixels { width: w, height: h, channels: 3, data: &s }));
        assert!(r.hidden(), "{:#?}", r.findings);
        let f = r.findings.iter().find(|f| f.method == "rs-spa-ws").unwrap();
        assert!((f.payload.unwrap() - 0.3).abs() < 0.06);
        // A message in Stegano's format.
        let text = b"The meeting moved to Thursday, same place, bring the documents and the second key.";
        let data = [format!("{}:", text.len()).as_bytes(), text].concat();
        let mut m = clean.clone();
        for (i, bit) in data.iter().flat_map(|b| (0..8).rev().map(move |k| (b >> k) & 1)).enumerate() {
            m[i] = (m[i] & !1) | bit;
        }
        let px = Pixels { width: w, height: h, channels: 3, data: &m };
        let r = run(&png_of(w, h, &m), "png", Some(px));
        let f = r.findings.iter().find(|f| f.method == "message").expect("message found");
        let out = extract_bits(f.recipe.as_ref().unwrap(), Some(&px), None, &[]).unwrap();
        assert_eq!(&out[out.len() - text.len()..], text);
    }
    #[test]
    fn wav_lsb() {
        let n = 44100 * 2;
        let mut r = pixels::tests::Rng(3);
        // Music-like: a few tones and a quiet noise floor (a recording's few LSBs of noise).
        let s: Vec<i16> = (0..n).map(|i| { let t = i as f64; ((t * 0.0627).sin() * 6000. + (t * 0.0141).sin() * 3000. + (t * 0.233).sin() * 800. + (r.unit() - 0.5) * 6.).round() as i16 }).collect();
        let wav = |s: &[i16]| {
            let data: Vec<u8> = s.iter().flat_map(|v| v.to_le_bytes()).collect();
            [&b"RIFF"[..], &(36 + data.len() as u32).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &1u16.to_le_bytes(), &44100u32.to_le_bytes(), &88200u32.to_le_bytes(), &2u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &(data.len() as u32).to_le_bytes(), &data].concat()
        };
        let clean = run(&wav(&s), "wav", None);
        assert!(!clean.hidden(), "{:#?} {}", clean.findings, clean.measures);
        let mut s2 = s.clone();
        for v in s2.iter_mut() {
            if r.unit() < 0.5 {
                *v = (*v & !1) | (r.next() & 1) as i16;
            }
        }
        let st = run(&wav(&s2), "wav", None);
        assert!(st.hidden(), "{:#?} {}", st.findings, st.measures);
    }
}
