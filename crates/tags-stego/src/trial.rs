//! Trial extraction: read the lowest bits the ways hiding tools write them (channel orders,
//! one or two bits, either bit order) and look for something that can't be chance: a file
//! signature, readable text, or a length header that fits. What it finds can be read out
//! again from its recipe and saved. Like `zsteg`, but also for JPEG (JSteg order) and WAV.
use crate::{audio::Pcm, jpegdct::Jpeg, pixels::Pixels, util, Finding};

/// A readable message or file at the start of a bit stream: (what, length in bytes, ext).
fn recognise(s: &[u8], capacity: usize) -> Option<(String, usize, String)> {
    if s.len() < 32 {
        return None;
    }
    let texty = |t: &[u8]| -> bool {
        let t = &t[..t.len().min(256)];
        if t.len() < 24 || util::printable(t) < 0.95 {
            return false;
        }
        let mut seen = [false; 256];
        t.iter().for_each(|c| seen[*c as usize] = true);
        let distinct = seen.iter().filter(|x| **x).count();
        let letters = t.iter().filter(|c| c.is_ascii_alphabetic()).count();
        distinct >= 12 && letters * 2 >= t.len()
    };
    // File signatures (at least 4 bytes, so chance can't match).
    if let Some((ext, what)) = util::sniff(s) {
        let strong = !matches!(ext, "mp3" | "bz2" | "gz" | "jpg" | "exe" | "xml" | "html") || (ext == "exe" && util::pe(s)) || (ext == "jpg" && s.get(3).is_some_and(|b| (0xE0..=0xEF).contains(b) || *b == 0xDB));
        if strong {
            return Some((what.to_string(), capacity, ext.to_string()));
        }
    }
    // Stegano: "<length>:<message>".
    if let Some(colon) = s[..12.min(s.len())].iter().position(|c| *c == b':') {
        if colon > 0 && s[..colon].iter().all(u8::is_ascii_digit) {
            if let Ok(n) = std::str::from_utf8(&s[..colon]).unwrap_or("x").parse::<usize>() {
                let body = &s[colon + 1..];
                if n >= 4 && n + colon < capacity && texty(&body[..n.min(body.len())]) {
                    return Some(("text with a length prefix (as Stegano writes it)".into(), n + colon + 1, "txt".into()));
                }
            }
        }
    }
    // 32-bit length header, either byte order.
    for n in [util::be32(s, 0) as usize, util::le32(s, 0) as usize] {
        if n >= 8 && n + 4 <= capacity {
            let body = &s[4..];
            if texty(&body[..n.min(body.len())]) {
                return Some(("text with a 32-bit length header".into(), n + 4, "txt".into()));
            }
            if let Some((ext, what)) = util::sniff(body) {
                if !matches!(ext, "mp3" | "bz2" | "gz" | "exe" | "jpg" | "xml" | "html") {
                    return Some((format!("{what} with a 32-bit length header"), n + 4, ext.into()));
                }
            }
        }
    }
    // Plain text from the very first bit.
    if texty(s) {
        let mut end = s.len();
        let mut i = 0;
        while i + 16 <= s.len() {
            if util::printable(&s[i..i + 16]) < 0.75 {
                end = i;
                break;
            }
            i += 8;
        }
        // The window test stops up to a window early: take the text up to its last character.
        while end < s.len() && (s[end].is_ascii_graphic() || matches!(s[end], b' ' | b'\n' | b'\r' | b'\t')) {
            end += 1;
        }
        if end >= 24 {
            let end = if end == s.len() { capacity.min(s.len()) } else { end };
            return Some(("readable text".into(), end, "txt".into()));
        }
    }
    None
}

/// Packs bits into bytes.
struct Packer {
    out: Vec<u8>,
    acc: u8,
    n: u8,
    msb: bool,
    max: usize,
}
impl Packer {
    fn new(msb: bool, max: usize) -> Self {
        Packer { out: Vec::with_capacity(max.min(1 << 20)), acc: 0, n: 0, msb, max }
    }
    #[inline]
    fn push(&mut self, bit: u8) -> bool {
        if self.msb {
            self.acc = self.acc << 1 | bit;
        } else {
            self.acc |= bit << self.n;
        }
        self.n += 1;
        if self.n == 8 {
            self.out.push(self.acc);
            self.acc = 0;
            self.n = 0;
        }
        self.out.len() < self.max
    }
}

fn channel_order(order: &str, channels: usize) -> Option<Vec<usize>> {
    let v: Vec<usize> = order
        .chars()
        .map(|c| match c {
            'r' => Some(0),
            'g' => Some(1),
            'b' => Some(2),
            'a' => Some(3),
            _ => None,
        })
        .collect::<Option<_>>()?;
    if channels < 3 {
        // Grey: only "r" (the grey value) and "a".
        return Some(v.iter().map(|c| if *c == 3 { channels - 1 } else { 0 }).collect());
    }
    v.iter().all(|c| *c < channels).then_some(v)
}

fn pixel_stream(px: &Pixels, order: &[usize], bits: u8, msb: bool, max: usize) -> Vec<u8> {
    let mut p = Packer::new(msb, max);
    'all: for i in 0..px.width * px.height {
        let base = i * px.channels;
        for &c in order {
            let v = px.data[base + c];
            for b in (0..bits).rev() {
                if !p.push((v >> b) & 1) {
                    break 'all;
                }
            }
        }
    }
    p.out
}

const PIXEL_TRIES: &[(&str, u8)] = &[("rgb", 1), ("bgr", 1), ("r", 1), ("g", 1), ("b", 1), ("rgba", 1), ("abgr", 1), ("a", 1), ("rgb", 2), ("bgr", 2)];

pub fn scan(px: &Pixels) -> Option<Finding> {
    for &(order, bits) in PIXEL_TRIES {
        let Some(ord) = channel_order(order, px.channels) else { continue };
        if px.channels < 3 && order.len() > 1 && order != "a" {
            continue;
        }
        let capacity = px.width * px.height * ord.len() * bits as usize / 8;
        for msb in [true, false] {
            let s = pixel_stream(px, &ord, bits, msb, 2048);
            if let Some((what, len, ext)) = recognise(&s, capacity) {
                let mut len = len.min(capacity).min(64 << 20);
                if len == capacity.min(64 << 20) {
                    len = util::file_end(&pixel_stream(px, &ord, bits, msb, len)).unwrap_or(len);
                }
                let recipe = format!("px:{order}:{bits}:{}:{len}", if msb { "msb" } else { "lsb" });
                let head = pixel_stream(px, &ord, bits, msb, len.min(200));
                return Some(found(what, len, ext, recipe, &head, &format!("the lowest {} of the {} values, {} first", if bits == 1 { "bit".to_string() } else { format!("{bits} bits") }, order.to_uppercase(), if msb { "high bit" } else { "low bit" })));
            }
        }
    }
    None
}

pub fn jpeg(j: &Jpeg) -> Option<Finding> {
    let all = crate::jpegstat::jsteg_bits(j, 1 << 20);
    for msb in [true, false] {
        let s: Vec<u8> = if msb { all[..all.len().min(2048)].to_vec() } else { all[..all.len().min(2048)].iter().map(|b| b.reverse_bits()).collect() };
        if let Some((what, len, ext)) = recognise(&s, all.len()) {
            let mut len = len.min(all.len());
            if len == all.len() {
                let full: Vec<u8> = if msb { all.clone() } else { all.iter().map(|b| b.reverse_bits()).collect() };
                len = util::file_end(&full).unwrap_or(len);
            }
            return Some(found(what, len, ext, format!("jsteg:{}:{len}", if msb { "msb" } else { "lsb" }), &s, "the lowest bits of the DCT coefficients, in JSteg's order"));
        }
    }
    None
}

pub fn audio(pcm: &Pcm) -> Option<Finding> {
    let capacity = pcm.samples.len() / 8;
    for msb in [true, false] {
        let mut p = Packer::new(msb, 2048);
        for v in pcm.samples {
            if !p.push((*v & 1) as u8) {
                break;
            }
        }
        if let Some((what, len, ext)) = recognise(&p.out, capacity) {
            let mut len = len.min(capacity);
            if len == capacity {
                let mut full = Packer::new(msb, capacity.min(64 << 20));
                for v in pcm.samples {
                    if !full.push((*v & 1) as u8) {
                        break;
                    }
                }
                len = util::file_end(&full.out).unwrap_or(len);
            }
            return Some(found(what, len, ext, format!("pcm:1:{}:{len}", if msb { "msb" } else { "lsb" }), &p.out, "the lowest bit of each audio sample"));
        }
    }
    None
}

fn found(what: String, len: usize, ext: String, recipe: String, head: &[u8], place: &str) -> Finding {
    let shown = if ext == "txt" { format!(" It begins: “{}”", util::preview(&head[..head.len().min(120)])) } else { String::new() };
    let mut f = Finding::new("warning", "message", format!("A hidden {what} ({})", util::size(len as u64)), format!("Read from {place}.{shown}"), 0.97).payload(len as f64, "bytes");
    f.ext = ext;
    f.recipe = Some(recipe);
    f.false_alarms = Some(0.);
    f
}

pub fn extract(recipe: &str, px: Option<&Pixels>, pcm: Option<&Pcm>, file: &[u8]) -> Option<Vec<u8>> {
    let parts: Vec<&str> = recipe.split(':').collect();
    let len: usize = parts.last()?.parse().ok()?;
    match *parts.first()? {
        "px" => {
            let px = px?;
            let ord = channel_order(parts[1], px.channels)?;
            let bits: u8 = parts[2].parse().ok()?;
            Some(pixel_stream(px, &ord, bits.clamp(1, 2), parts[3] == "msb", len))
        }
        "jsteg" => {
            let j = crate::jpegdct::decode(file).ok()?;
            let all = crate::jpegstat::jsteg_bits(&j, len);
            Some(if parts[1] == "msb" { all } else { all.iter().map(|b| b.reverse_bits()).collect() })
        }
        "pcm" => {
            let owned;
            let tmp;
            let pcm = match pcm {
                Some(p) => p,
                None => {
                    owned = crate::audio::wav(file)?;
                    tmp = owned.as_pcm();
                    &tmp
                }
            };
            let mut p = Packer::new(parts[2] == "msb", len);
            for v in pcm.samples {
                if !p.push((*v & 1) as u8) {
                    break;
                }
            }
            Some(p.out)
        }
        _ => None,
    }
}
