//! Small helpers shared by the detectors: reading, signatures, text and entropy measures.

/// Random access to the file being checked. A picture is read whole into memory; a video is
/// read in pieces, so a 10 GB file needs only what the walkers ask for.
pub trait Source {
    fn len(&self) -> u64;
    /// Reads up to `buf.len()` bytes at `off`; returns how many were read.
    fn read_at(&self, off: u64, buf: &mut [u8]) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Up to `n` bytes at `off` (fewer at the end of the file).
    fn bytes(&self, off: u64, n: usize) -> Vec<u8> {
        let n = n.min(self.len().saturating_sub(off) as usize);
        let mut b = vec![0; n];
        let got = self.read_at(off, &mut b);
        b.truncate(got);
        b
    }
}
/// Bytes already in memory.
pub struct Bytes<'a>(pub &'a [u8]);
impl Source for Bytes<'_> {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> usize {
        let Some(s) = self.0.get(off as usize..) else { return 0 };
        let n = s.len().min(buf.len());
        buf[..n].copy_from_slice(&s[..n]);
        n
    }
}
/// A file on disk.
pub struct FileSource {
    f: std::sync::Mutex<std::fs::File>,
    len: u64,
}
impl FileSource {
    pub fn open(p: &std::path::Path) -> std::io::Result<Self> {
        Self::new(std::fs::File::open(p)?)
    }
    /// An open file (on Android, one handed over by the content resolver).
    pub fn new(f: std::fs::File) -> std::io::Result<Self> {
        let len = f.metadata()?.len();
        Ok(Self { f: std::sync::Mutex::new(f), len })
    }
}
impl Source for FileSource {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> usize {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = self.f.lock().unwrap_or_else(|e| e.into_inner());
        if f.seek(SeekFrom::Start(off)).is_err() {
            return 0;
        }
        let mut got = 0;
        while got < buf.len() {
            match f.read(&mut buf[got..]) {
                Ok(0) | Err(_) => break,
                Ok(n) => got += n,
            }
        }
        got
    }
}

pub fn be16(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2).map(|x| u16::from_be_bytes([x[0], x[1]])).unwrap_or(0)
}
pub fn le16(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2).map(|x| u16::from_le_bytes([x[0], x[1]])).unwrap_or(0)
}
pub fn be32(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4).map(|x| u32::from_be_bytes(x.try_into().unwrap())).unwrap_or(0)
}
pub fn le32(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).unwrap_or(0)
}
pub fn be64(b: &[u8], i: usize) -> u64 {
    b.get(i..i + 8).map(|x| u64::from_be_bytes(x.try_into().unwrap())).unwrap_or(0)
}

pub fn crc32(b: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &x in b {
        c ^= x as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// Signatures of files that have no business inside a picture.
pub fn sniff(b: &[u8]) -> Option<(&'static str, &'static str)> {
    let s: &[(&[u8], &str, &str)] = &[
        (b"PK\x03\x04", "zip", "ZIP archive (or an Office, EPUB or APK file)"),
        (b"Rar!\x1a\x07", "rar", "RAR archive"),
        (b"7z\xbc\xaf\x27\x1c", "7z", "7-Zip archive"),
        (b"%PDF-", "pdf", "PDF document"),
        (b"\x89PNG\r\n\x1a\n", "png", "PNG picture"),
        (b"\xff\xd8\xff", "jpg", "JPEG picture"),
        (b"GIF8", "gif", "GIF picture"),
        (b"\x1f\x8b\x08", "gz", "gzip-compressed data"),
        (b"BZh", "bz2", "bzip2-compressed data"),
        (b"\xfd7zXZ\0", "xz", "xz-compressed data"),
        (b"\x28\xb5\x2f\xfd", "zst", "Zstandard-compressed data"),
        (b"\x7fELF", "elf", "Linux program"),
        (b"\xcf\xfa\xed\xfe", "macho", "Mac program"),
        (b"MZ", "exe", "Windows program"),
        (b"-----BEGIN PGP", "asc", "PGP block"),
        (b"\x85\x01\x0c\x03", "gpg", "PGP encrypted data"),
        (b"Salted__", "enc", "OpenSSL-encrypted data"),
        (b"OggS", "ogg", "Ogg audio or video"),
        (b"ID3", "mp3", "MP3 audio"),
        (b"fLaC", "flac", "FLAC audio"),
        (b"RIFF", "riff", "RIFF file (WAV, AVI or WebP)"),
        (b"SQLite format 3\0", "sqlite", "SQLite database"),
        (b"\x1a\x45\xdf\xa3", "mkv", "Matroska or WebM video"),
        (b"<?xml", "xml", "XML document"),
        (b"<!DOCTYPE html", "html", "web page"),
        (b"<html", "html", "web page"),
    ];
    for (sig, ext, what) in s {
        if b.starts_with(sig) {
            if *ext == "exe" && !pe(b) {
                continue;
            }
            return Some((ext, what));
        }
    }
    if b.get(4..8) == Some(b"ftyp") {
        return Some(("mp4", "MP4 or MOV video"));
    }
    None
}
pub fn pe(b: &[u8]) -> bool {
    let o = le32(b, 0x3c) as usize;
    o > 0 && b.get(o..o + 4) == Some(b"PE\0\0")
}
/// Strong signatures anywhere in `b[from..to]` (archives, documents, programs) with a sanity
/// check, so random compressed bytes rarely match. Returns (offset, ext, description).
pub fn embedded(b: &[u8], from: usize, to: usize) -> Vec<(usize, &'static str, &'static str)> {
    let mut out = vec![];
    let mut i = from;
    while i + 8 <= to.min(b.len()) && out.len() < 20 {
        let w = &b[i..];
        let hit = match w[0] {
            b'P' if w.starts_with(b"PK\x03\x04") => {
                // Local file header: version needed ≤ 6.3, a plausible name length.
                let ver = le16(w, 4);
                let name = le16(w, 26);
                (ver <= 63 && (1..512).contains(&name)).then_some(("zip", "ZIP archive (or an Office, EPUB or APK file)"))
            }
            b'R' if w.starts_with(b"Rar!\x1a\x07") => Some(("rar", "RAR archive")),
            b'7' if w.starts_with(b"7z\xbc\xaf\x27\x1c") => Some(("7z", "7-Zip archive")),
            b'%' if w.starts_with(b"%PDF-1.") || w.starts_with(b"%PDF-2.") => Some(("pdf", "PDF document")),
            0x7f if w.starts_with(b"\x7fELF") && matches!(w[4], 1 | 2) && matches!(w[5], 1 | 2) => Some(("elf", "Linux program")),
            0xcf if w.starts_with(b"\xcf\xfa\xed\xfe") => Some(("macho", "Mac program")),
            b'M' if w.starts_with(b"MZ") && pe(w) => Some(("exe", "Windows program")),
            b'-' if w.starts_with(b"-----BEGIN PGP") => Some(("asc", "PGP block")),
            b'S' if w.starts_with(b"SQLite format 3\0") => Some(("sqlite", "SQLite database")),
            b'S' if w.starts_with(b"Salted__") => Some(("enc", "OpenSSL-encrypted data")),
            _ => None,
        };
        if let Some((e, d)) = hit {
            out.push((i, e, d));
            i += 64;
        } else {
            i += 1;
        }
    }
    out
}

pub fn preview(b: &[u8]) -> String {
    let s: String = String::from_utf8_lossy(&b[..b.len().min(160)]).chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if b.len() > 160 {
        format!("{}…", s.trim())
    } else {
        s.trim().to_string()
    }
}
/// Share of bytes that are printable ASCII (or tab / newline).
pub fn printable(b: &[u8]) -> f64 {
    if b.is_empty() {
        return 0.;
    }
    b.iter().filter(|c| c.is_ascii_graphic() || matches!(**c, b' ' | b'\n' | b'\r' | b'\t')).count() as f64 / b.len() as f64
}
/// Shannon entropy in bits per byte (0–8).
pub fn entropy(b: &[u8]) -> f64 {
    if b.is_empty() {
        return 0.;
    }
    let mut h = [0u64; 256];
    for &x in b {
        h[x as usize] += 1;
    }
    let n = b.len() as f64;
    h.iter().filter(|c| **c > 0).map(|&c| {
        let p = c as f64 / n;
        -p * p.log2()
    }).sum()
}
/// Entropy corrected for short samples: a 300-byte run of random bytes measures about 7.3,
/// not 8. Returns how close `b` is to random, 0–1.
pub fn randomness(b: &[u8]) -> f64 {
    if b.len() < 32 {
        return 0.;
    }
    // Expected entropy of n uniform random bytes ≈ 8 − 255 / (2 n ln 2) (Miller–Madow).
    let n = b.len() as f64;
    let expect = (8. - 255. / (2. * n * std::f64::consts::LN_2)).max(1.);
    (entropy(b) / expect).min(1.)
}

pub fn size(n: u64) -> String {
    if n >= 1 << 30 {
        format!("{:.1} GB", n as f64 / (1u64 << 30) as f64)
    } else if n >= 1 << 20 {
        format!("{:.1} MB", n as f64 / (1 << 20) as f64)
    } else if n >= 1024 {
        format!("{:.1} KB", n as f64 / 1024.)
    } else {
        format!("{n} bytes")
    }
}

/// Decodes standard or URL-safe base64, ignoring whitespace. None if it isn't base64.
pub fn base64(s: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for &c in s {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}
/// The longest run of base64 characters (at least `min` long) in `b`: (start, end).
pub fn base64_runs(b: &[u8], min: usize) -> Vec<(usize, usize)> {
    let is = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=' | b'-' | b'_' | b'\n' | b'\r');
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if is(b[i]) {
            let s = i;
            while i < b.len() && is(b[i]) {
                i += 1;
            }
            // Real base64 mixes cases and digits; plain words or hex don't.
            let run = &b[s..i];
            let (up, low, dig) = run.iter().fold((0, 0, 0), |(u, l, d), c| (u + c.is_ascii_uppercase() as usize, l + c.is_ascii_lowercase() as usize, d + c.is_ascii_digit() as usize));
            if run.len() >= min && up * 8 > run.len() && low * 8 > run.len() && dig * 30 > run.len() {
                out.push((s, i));
            }
        } else {
            i += 1;
        }
    }
    out
}
/// A ZIP cut out of a larger file whose offsets still count from that file's start (a
/// picture that is also a ZIP): the same archive with its offsets made its own, so it opens
/// anywhere. None when it already stands alone, or isn't a ZIP this can read.
pub fn rebase_zip(b: &[u8]) -> Option<Vec<u8>> {
    let from = b.len().saturating_sub(22 + 65535);
    let eocd = (from..=b.len().checked_sub(22)?).rev().find(|&i| b[i..i + 4] == *b"PK\x05\x06")?;
    let cd_size = le32(b, eocd + 12) as usize;
    let cd_off = le32(b, eocd + 16) as usize;
    let cd_start = eocd.checked_sub(cd_size)?;
    if cd_off <= cd_start || cd_off == 0xFFFF_FFFF {
        return None;
    }
    let delta = cd_off - cd_start;
    let mut out = b.to_vec();
    out[eocd + 16..eocd + 20].copy_from_slice(&(cd_start as u32).to_le_bytes());
    let mut i = cd_start;
    while i + 46 <= eocd && out[i..i + 4] == *b"PK\x01\x02" {
        let local = le32(&out, i + 42) as usize;
        let rebased = local.checked_sub(delta)?;
        if rebased + 4 > out.len() || out[rebased..rebased + 4] != *b"PK\x03\x04" {
            return None;
        }
        out[i + 42..i + 46].copy_from_slice(&(rebased as u32).to_le_bytes());
        i += 46 + le16(&out, i + 28) as usize + le16(&out, i + 30) as usize + le16(&out, i + 32) as usize;
    }
    Some(out)
}

/// The longest run of hex digits (pairs), at least `min` characters long.
pub fn hex_runs(b: &[u8], min: usize) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_hexdigit() {
            let s = i;
            while i < b.len() && b[i].is_ascii_hexdigit() {
                i += 1;
            }
            let run = &b[s..i];
            let letters = run.iter().filter(|c| c.is_ascii_alphabetic()).count();
            if run.len() >= min && letters * 6 > run.len() && letters * 6 < run.len() * 5 {
                out.push((s, i));
            }
        } else {
            i += 1;
        }
    }
    out
}
pub fn unhex(s: &[u8]) -> Vec<u8> {
    s.chunks_exact(2).filter_map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok()).collect()
}

/// Upper regularised incomplete gamma Q(a, x): the p-value of a chi-square statistic.
pub fn gamma_q(a: f64, x: f64) -> f64 {
    fn ln_gamma(x: f64) -> f64 {
        let g = [76.18009172947146, -86.50532032941677, 24.01409824083091, -1.231739572450155, 0.1208650973866179e-2, -0.5395239384953e-5];
        let mut y = x;
        let t = x + 5.5;
        let t = t - (x + 0.5) * t.ln();
        let mut s = 1.000000000190015;
        for c in g {
            y += 1.;
            s += c / y;
        }
        -t + (2.5066282746310005 * s / x).ln()
    }
    if x <= 0. {
        return 1.;
    }
    if x < a + 1. {
        let (mut ap, mut sum) = (a, 1. / a);
        let mut del = sum;
        for _ in 0..1000 {
            ap += 1.;
            del *= x / ap;
            sum += del;
            if del.abs() < sum.abs() * 1e-12 {
                break;
            }
        }
        (1. - sum * (-x + a * x.ln() - ln_gamma(a)).exp()).clamp(0., 1.)
    } else {
        let mut b = x + 1. - a;
        let mut c = 1. / 1e-300;
        let mut d = 1. / b;
        let mut h = d;
        for i in 1..1000 {
            let an = -(i as f64) * (i as f64 - a);
            b += 2.;
            d = an * d + b;
            if d.abs() < 1e-300 {
                d = 1e-300;
            }
            c = b + an / c;
            if c.abs() < 1e-300 {
                c = 1e-300;
            }
            d = 1. / d;
            let del = d * c;
            h *= del;
            if (del - 1.).abs() < 1e-12 {
                break;
            }
        }
        ((-x + a * x.ln() - ln_gamma(a)).exp() * h).clamp(0., 1.)
    }
}

/// Chi-square test of pairs of values (Westfeld & Pfitzmann): LSB replacement evens out the
/// counts of each pair (2k, 2k+1). Returns the probability that the pairs were evened out by
/// embedding: near 1 for a fully used carrier, near 0 for a natural one.
pub fn pair_chi(h: &[u64]) -> Option<f64> {
    let (mut chi, mut df) = (0f64, 0i32);
    for k in 0..h.len() / 2 {
        let e = (h[2 * k] + h[2 * k + 1]) as f64 / 2.;
        if e < 5. {
            continue;
        }
        chi += (h[2 * k] as f64 - e).powi(2) / e;
        df += 1;
    }
    (df >= 8).then(|| gamma_q((df - 1) as f64 / 2., chi / 2.))
}

/// Where a file that starts at `b[0]` ends, for formats that say so (ZIP, PNG, JPEG, GIF,
/// PDF): hidden files are usually followed by more hidden bits that aren't part of them.
pub fn file_end(b: &[u8]) -> Option<usize> {
    if b.starts_with(b"PK\x03\x04") {
        // End of central directory, then its comment.
        let mut i = 4;
        while i + 22 <= b.len() {
            if &b[i..i + 4] == b"PK\x05\x06" {
                let end = i + 22 + le16(b, i + 20) as usize;
                return (end <= b.len()).then_some(end);
            }
            i += 1;
        }
        return None;
    }
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut i = 8;
        while i + 12 <= b.len() {
            let n = be32(b, i) as usize;
            let end = i.checked_add(12)?.checked_add(n)?;
            if &b[i + 4..i + 8] == b"IEND" {
                return (end <= b.len()).then_some(end);
            }
            i = end;
        }
        return None;
    }
    if b.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2;
        while i + 4 <= b.len() {
            if b[i] != 0xFF {
                return None;
            }
            let m = b[i + 1];
            if m == 0xD9 {
                return Some(i + 2);
            }
            if (0xD0..=0xD7).contains(&m) || m == 0x01 || m == 0xFF {
                i += if m == 0xFF { 1 } else { 2 };
                continue;
            }
            let seg = i + 2 + be16(b, i + 2) as usize;
            if m != 0xDA {
                i = seg;
                continue;
            }
            // Entropy-coded data: up to the next marker that isn't a stuffed byte or restart.
            let mut j = seg;
            while j + 1 < b.len() && !(b[j] == 0xFF && b[j + 1] != 0 && !(0xD0..=0xD7).contains(&b[j + 1])) {
                j += 1;
            }
            i = j;
        }
        return None;
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        let mut i = 13;
        let flags = *b.get(10)?;
        if flags & 0x80 != 0 {
            i += 3 << ((flags & 7) + 1);
        }
        let blocks = |mut i: usize| -> Option<usize> {
            loop {
                let n = *b.get(i)? as usize;
                i += 1 + n;
                if n == 0 {
                    return Some(i);
                }
            }
        };
        loop {
            match *b.get(i)? {
                0x3B => return Some(i + 1),
                0x21 => i = blocks(i + 2)?,
                0x2C => {
                    let f = *b.get(i + 9)?;
                    i += 10;
                    if f & 0x80 != 0 {
                        i += 3 << ((f & 7) + 1);
                    }
                    i = blocks(i + 1)?;
                }
                _ => return None,
            }
        }
    }
    if b.starts_with(b"%PDF-") {
        let at = b.windows(5).position(|w| w == b"%%EOF")? + 5;
        let nl = b[at..].iter().take(2).take_while(|c| **c == b'\r' || **c == b'\n').count();
        return Some(at + nl);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ends_of_embedded_files() {
        let junk = [0x5Au8; 300];
        let with = |a: &[u8]| [a, &junk[..]].concat();
        // ZIP: a local header, then the end record with a 3-byte comment.
        let mut zip = b"PK\x03\x04".to_vec();
        zip.extend([0u8; 40]);
        zip.extend(b"PK\x05\x06");
        zip.extend([0u8; 16]);
        zip.extend([3, 0]);
        zip.extend(b"abc");
        assert_eq!(file_end(&with(&zip)), Some(zip.len()));
        // PNG: IHDR then IEND.
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.extend([0, 0, 0, 13]);
        png.extend(b"IHDR");
        png.extend([0u8; 17]);
        png.extend([0, 0, 0, 0]);
        png.extend(b"IEND");
        png.extend([0xAE, 0x42, 0x60, 0x82]);
        assert_eq!(file_end(&with(&png)), Some(png.len()));
        // JPEG: an APP0, then scan data with a stuffed byte and a restart, then EOI.
        let jpg = [0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 1, 2, 0xFF, 0xDA, 0, 2, 9, 0xFF, 0, 7, 0xFF, 0xD0, 8, 0xFF, 0xD9];
        assert_eq!(file_end(&with(&jpg)), Some(jpg.len()));
        // GIF: no colour table, one image, trailer.
        let gif = [b"GIF89a".as_slice(), &[1, 0, 1, 0, 0, 0, 0], &[0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0], &[2, 2, 0x4C, 0x01, 0], &[0x3B]].concat();
        assert_eq!(file_end(&with(&gif)), Some(gif.len()));
        let pdf = b"%PDF-1.4\n1 0 obj\n%%EOF\n".to_vec();
        assert_eq!(file_end(&with(&pdf)), Some(pdf.len()));
        assert_eq!(file_end(&junk), None);
    }

    #[test]
    fn helpers() {
        assert_eq!(base64(b"aGVsbG8gd29ybGQ=").unwrap(), b"hello world");
        assert_eq!(unhex(b"504b0304"), b"PK\x03\x04");
    }

    /// A stored one-file ZIP written after `prefix` bytes, its offsets counting from the start.
    fn zip_after(prefix: usize) -> Vec<u8> {
        let mut b = vec![0xAA; prefix];
        let local = b.len() as u32;
        b.extend(b"PK\x03\x04");
        b.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        b.extend([0; 4]); // crc (not checked here)
        b.extend(2u32.to_le_bytes());
        b.extend(2u32.to_le_bytes());
        b.extend(5u16.to_le_bytes());
        b.extend(0u16.to_le_bytes());
        b.extend(b"a.txthi");
        let cd = b.len() as u32;
        b.extend(b"PK\x01\x02");
        b.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        b.extend([0; 4]);
        b.extend(2u32.to_le_bytes());
        b.extend(2u32.to_le_bytes());
        b.extend(5u16.to_le_bytes());
        b.extend([0; 12]);
        b.extend(local.to_le_bytes());
        b.extend(b"a.txt");
        let cd_size = b.len() as u32 - cd;
        b.extend(b"PK\x05\x06");
        b.extend([0, 0, 0, 0, 1, 0, 1, 0]);
        b.extend(cd_size.to_le_bytes());
        b.extend(cd.to_le_bytes());
        b.extend([0, 0]);
        b
    }

    #[test]
    fn zips_cut_from_polyglots_stand_alone() {
        assert_eq!(rebase_zip(&zip_after(0)), None, "already its own");
        let whole = zip_after(1000);
        let cut = rebase_zip(&whole[1000..]).unwrap();
        assert_eq!(cut, zip_after(0));
        assert!(randomness(&(0..4096u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect::<Vec<_>>()) > 0.97);
        assert!(randomness(&b"the quick brown fox jumps over the lazy dog ".repeat(40)) < 0.6);
        assert!((gamma_q(1., 1.) - (-1f64).exp()).abs() < 1e-9);
        let runs = base64_runs(b"xx QWxsIHlvdXIgYmFzZSBhcmUgYmVsb25nIHRvIHVzLiBBbGwgeW91ciBiYXNlIGFyZSBiZWxvbmcgdG8gdXMu yy", 40);
        assert_eq!(runs.len(), 1);
    }
}
