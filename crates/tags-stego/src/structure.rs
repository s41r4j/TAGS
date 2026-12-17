//! The structure of pictures and sounds: what the file holds besides the picture. JPEG
//! segments, PNG chunks, GIF blocks, RIFF chunks (WebP, WAV, AVI), BMP, TIFF/DNG and HEIC/AVIF
//! items; data after the end; files embedded anywhere; files that are two formats at once;
//! and metadata (EXIF, XMP, comments, text chunks) carrying encoded or random-looking data.
use crate::{util::*, Finding};
use serde_json::{json, Map, Value};

pub struct Scan {
    pub kind: &'static str,
    /// The pixels are stored exactly, so pixel tests apply.
    pub lossless: bool,
    pub palette: Option<Palette>,
}
pub struct Palette {
    pub colours: Vec<[u8; 3]>,
    /// Colour indices of the first frame, row by row (when they could be decoded).
    pub indices: Option<Vec<u8>>,
}

pub fn scan(b: &[u8], ext: &str, f: &mut Vec<Finding>, m: &mut Map<String, Value>) -> Scan {
    let mut s = Scan { kind: "file", lossless: false, palette: None };
    if b.starts_with(&[0xFF, 0xD8]) {
        s.kind = "JPEG";
        jpeg(b, f);
    } else if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        s.kind = "PNG";
        s.palette = png(b, f);
        // Palette pictures are tested through the palette, not the expanded colours.
        s.lossless = s.palette.is_none();
    } else if b.starts_with(b"GIF8") {
        s.kind = "GIF";
        s.palette = gif(b, f);
    } else if b.starts_with(b"RIFF") && b.len() >= 12 {
        s.kind = match &b[8..12] {
            b"WEBP" => "WebP",
            b"WAVE" => "WAV",
            b"AVI " => "AVI",
            _ => "RIFF",
        };
        s.lossless = s.kind == "WebP" && b.windows(4).take(64).any(|w| w == b"VP8L");
        riff(b, f, m);
    } else if b.starts_with(b"BM") && b.len() >= 54 {
        s.kind = "BMP";
        s.lossless = true;
        bmp(b, f);
    } else if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        s.kind = "TIFF";
        s.lossless = tiff(b, f);
    } else if b.get(4..8) == Some(b"ftyp") {
        s.kind = "HEIC/AVIF";
        crate::video::isobmff(&Bytes(b), f, m, false);
    } else if matches!(ext, "png" | "bmp" | "tif" | "tiff") {
        s.lossless = true;
    }
    // Programs, archives and documents inside the file but outside anything already reported.
    let reported: Vec<(u64, u64)> = f.iter().filter_map(|x| Some((x.offset?, x.length?))).collect();
    if !matches!(s.kind, "WAV" | "AVI") {
        for (off, e, d) in embedded(b, 1, b.len()) {
            if reported.iter().any(|(st, l)| (off as u64) >= *st && (off as u64) < st + l) {
                continue;
            }
            f.push(Finding::new("warning", "structure", format!("{d} inside the file"), format!("Found at byte {off}, in the middle of the file's own data."), 0.85).data(off as u64, (b.len() - off) as u64, e).fp(0.));
        }
    }
    polyglot(b, s.kind, f);
    s
}

/// Classify bytes after the end of the picture.
pub fn trailing(b: &[u8], end: usize, f: &mut Vec<Finding>, mpf: bool, motion: bool) {
    if end >= b.len() {
        return;
    }
    let t = &b[end..];
    let n = t.len();
    if t.iter().all(|x| *x == 0 || *x == 0xFF) {
        f.push(Finding::new("info", "structure", format!("{} of padding after the end", size(n as u64)), "Only zero or 0xFF bytes: written by some cameras and editors.", 0.02));
        return;
    }
    let pos = |needle: &[u8]| t.windows(needle.len()).position(|w| w == needle);
    if motion {
        if let Some(p) = pos(b"ftyp").filter(|p| *p >= 4) {
            f.push(
                Finding::new("info", "structure", "Motion photo video", "A short video saved by the phone's camera after the picture (Google/Samsung motion photo). This is normal.", 0.02)
                    .data((end + p - 4) as u64, (n - (p - 4)) as u64, "mp4"),
            );
            return;
        }
    }
    if mpf && t.starts_with(&[0xFF, 0xD8]) {
        f.push(
            Finding::new("info", "structure", "Extra pictures stored by the camera", "Depth map, HDR gain map or preview images, listed in the picture's MPF index. This is normal for phone photos.", 0.03)
                .data(end as u64, n as u64, "jpg"),
        );
        return;
    }
    if let Some(v) = phone_vendor(&t[..t.len().min(16)]).filter(|_| printable(t) > 0.85) {
        f.push(Finding::new("info", "structure", format!("{v} camera settings after the picture"), format!("“{}”", preview(t)), 0.03).data(end as u64, n as u64, "txt"));
        return;
    }
    if t.windows(4).rev().take(64).any(|w| w == b"SEFT") {
        f.push(Finding::new("info", "structure", "Samsung camera data after the picture", "Samsung phones keep edit history and capture details here.", 0.05).data(end as u64, n as u64, "bin"));
        return;
    }
    let what = sniff(t).map(|(e, d)| (e, format!("It starts like a {d}.")));
    let (ext, detail) = what.unwrap_or((
        "bin",
        if printable(t) > 0.85 {
            format!("It reads as text: “{}”", preview(t))
        } else if randomness(&t[..t.len().min(65536)]) > 0.97 && n >= 256 {
            "Random-looking bytes, as encrypted or compressed data looks.".into()
        } else {
            "Unrecognised data; it could be appended by a tool, or something hidden on purpose.".into()
        },
    ));
    let weight = if ext != "bin" { 0.92 } else if n > 1024 { 0.8 } else { 0.5 };
    f.push(Finding::new("warning", "structure", format!("{} after the end of the file's own data", size(n as u64)), detail, weight).data(end as u64, n as u64, ext).fp(0.));
}
/// A phone maker's name at the start of a block of camera data.
fn phone_vendor(b: &[u8]) -> Option<&'static str> {
    let s = String::from_utf8_lossy(b).to_lowercase();
    [("vivo", "vivo"), ("mtk", "MediaTek"), ("mediatek", "MediaTek"), ("oppo", "OPPO"), ("xiaomi", "Xiaomi"), ("huawei", "Huawei"), ("oneplus", "OnePlus"), ("realme", "realme"), ("honor", "Honor"), ("qualcomm", "Qualcomm"), ("qcom", "Qualcomm")]
        .iter()
        .find(|(k, _)| s.contains(k))
        .map(|x| x.1)
}

/// Text or binary carried in metadata: report encoded files (base64 or hex of a known file
/// type) and large random-looking blobs. `known` says the field normally holds binary data.
fn payload_in(data: &[u8], off: usize, place: &str, known_binary: bool, f: &mut Vec<Finding>) {
    // Base64 or hex runs that decode to a file.
    for (s, e) in base64_runs(data, 120) {
        if let Some(dec) = base64(&data[s..e]) {
            if let Some((_, what)) = sniff(&dec) {
                f.push(
                    Finding::new("warning", "metadata", format!("A {what} encoded in {place}"), format!("{} of base64 text that decodes to a {what}.", size((e - s) as u64)), 0.92)
                        .data((off + s) as u64, (e - s) as u64, "b64")
                        .fp(0.),
                );
                return;
            }
            if dec.len() >= 1024 && randomness(&dec) > 0.97 && !known_binary {
                f.push(
                    Finding::new("notice", "metadata", format!("Encoded random-looking data in {place}"), format!("{} of base64 that decodes to random-looking bytes, as encrypted data looks.", size(dec.len() as u64)), 0.6)
                        .data((off + s) as u64, (e - s) as u64, "b64"),
                );
                return;
            }
        }
    }
    for (s, e) in hex_runs(data, 256) {
        let dec = unhex(&data[s..e]);
        let what = sniff(&dec).map(|x| x.1);
        if what.is_some() || randomness(&dec) > 0.95 {
            f.push(
                Finding::new(
                    if what.is_some() { "warning" } else { "notice" },
                    "metadata",
                    format!("{} written as hex in {place}", what.map(|w| format!("A {w}")).unwrap_or("Random-looking data".into())),
                    format!("{} of hexadecimal text.", size((e - s) as u64)),
                    if what.is_some() { 0.9 } else { 0.6 },
                )
                .data((off + s) as u64, (e - s) as u64, "hex"),
            );
            return;
        }
    }
    if !known_binary && data.len() >= 2048 && randomness(&data[..data.len().min(65536)]) > 0.97 {
        f.push(
            Finding::new("notice", "metadata", format!("Random-looking data in {place} ({})", size(data.len() as u64)), "Encrypted or compressed bytes where metadata is normally short text.", 0.65)
                .data(off as u64, data.len() as u64, sniff(data).map(|x| x.0).unwrap_or("bin")),
        );
    }
}

/// EXIF (a TIFF structure): look at the fields that can hold free-form data.
fn exif(t: &[u8], base: usize, f: &mut Vec<Finding>) {
    let le = t.starts_with(b"II");
    let r16 = |i: usize| if le { le16(t, i) } else { be16(t, i) };
    let r32 = |i: usize| if le { le32(t, i) } else { be32(t, i) };
    let mut make = String::new();
    let mut fields: Vec<(u16, usize, usize)> = vec![];
    let mut todo = vec![r32(4) as usize];
    let mut seen = 0;
    while let Some(ifd) = todo.pop() {
        seen += 1;
        if ifd == 0 || ifd + 2 > t.len() || seen > 8 {
            continue;
        }
        let n = r16(ifd) as usize;
        for k in 0..n.min(512) {
            let e = ifd + 2 + 12 * k;
            if e + 12 > t.len() {
                break;
            }
            let (tag, typ, cnt) = (r16(e), r16(e + 2), r32(e + 4) as usize);
            let unit = match typ {
                1 | 2 | 6 | 7 => 1,
                3 | 8 => 2,
                4 | 9 | 11 => 4,
                5 | 10 | 12 => 8,
                _ => 1,
            };
            let len = cnt.saturating_mul(unit);
            let at = if len <= 4 { e + 8 } else { r32(e + 8) as usize };
            if tag == 0x8769 || tag == 0x8825 || tag == 0xA005 {
                todo.push(r32(e + 8) as usize);
            } else if tag == 0x010F {
                make = String::from_utf8_lossy(t.get(at..at + len).unwrap_or(&[])).trim_matches('\0').to_string();
            } else if matches!(tag, 0x9286 | 0x927C | 0x010E | 0x9C9C | 0x9C9F | 0xA420 | 0x8298) {
                fields.push((tag, at, len));
            }
        }
        todo.push(r32(ifd + 2 + 12 * n) as usize);
    }
    for (tag, at, len) in fields {
        let Some(d) = t.get(at..at + len) else { continue };
        let name = match tag {
            0x9286 => "the EXIF user comment",
            0x927C => "the camera maker's note",
            0x010E => "the EXIF description",
            0x9C9C => "the Windows comment",
            0x9C9F => "the Windows subject",
            0xA420 => "the EXIF image id",
            _ => "the EXIF copyright",
        };
        // Maker notes are binary by design; only flag them when there's no camera maker or
        // they're far larger than any camera writes.
        let maker = tag == 0x927C;
        if maker && !make.is_empty() && len < 256 * 1024 {
            continue;
        }
        let body = if tag == 0x9286 && d.len() > 8 { &d[8..] } else { d };
        if !maker && body.len() > 4096 && printable(body) < 0.9 && randomness(&body[..body.len().min(65536)]) > 0.9 {
            f.push(
                Finding::new("warning", "metadata", format!("{} of hidden data in {name}", size(body.len() as u64)), "Random-looking bytes in a field meant for a short text. Cameras don't write this.", 0.88)
                    .data((base + at + (d.len() - body.len())) as u64, body.len() as u64, sniff(body).map(|x| x.0).unwrap_or("bin"))
                    .fp(0.),
            );
            continue;
        }
        if let Some((ext, what)) = sniff(body) {
            if !maker {
                f.push(Finding::new("warning", "metadata", format!("A {what} in {name}"), format!("{} starting with a {what}'s signature.", size(body.len() as u64)), 0.9).data((base + at) as u64, len as u64, ext).fp(0.));
                continue;
            }
        }
        payload_in(body, base + at, name, maker, f);
    }
}

fn jpeg(b: &[u8], f: &mut Vec<Finding>) {
    let (mut i, mut end, mut mpf, mut motion) = (2usize, None, false, false);
    let mut seen_app = std::collections::BTreeMap::<String, usize>::new();
    let mut unknown: Vec<Finding> = vec![];
    let mut vendor = None;
    while i + 2 <= b.len() {
        if b[i] != 0xFF {
            break;
        }
        let m = b[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        if m == 0xD9 {
            end = Some(i + 2);
            break;
        }
        if (0xD0..=0xD7).contains(&m) || m == 0x01 {
            i += 2;
            continue;
        }
        if i + 4 > b.len() {
            break;
        }
        let len = be16(b, i + 2) as usize;
        let seg = &b[(i + 4).min(b.len())..(i + 2 + len).min(b.len())];
        match m {
            0xE0..=0xEF => {
                let id = seg.iter().take(32).take_while(|c| **c != 0).map(|c| *c as char).collect::<String>();
                let known = match (m, id.as_str()) {
                    (0xE0, "JFIF") | (0xE0, "JFXX") => Some("JFIF header"),
                    (0xE1, "Exif") => {
                        if let Some(t) = seg.get(6..) {
                            exif(t, i + 10, f);
                        }
                        Some("EXIF")
                    }
                    (0xE1, x) if x.starts_with("http://ns.adobe.com/xap/1.0/") || x.starts_with("http://ns.adobe.com/xmp/extension/") => {
                        let s = String::from_utf8_lossy(seg);
                        motion |= s.contains("MotionPhoto") || s.contains("MicroVideo");
                        xmp(seg, i + 4, f);
                        Some("XMP")
                    }
                    (0xE2, "ICC_PROFILE") => {
                        if seg.len() > 64 * 1024 && randomness(&seg[14..]) > 0.97 {
                            f.push(Finding::new("notice", "metadata", format!("An unusually large, random-looking colour profile ({})", size(seg.len() as u64)), "Colour profiles are a few kilobytes of tables.", 0.55).data((i + 4) as u64, seg.len() as u64, "icc"));
                        }
                        Some("colour profile")
                    }
                    (0xE2, "MPF") => {
                        mpf = true;
                        Some("multi-picture index")
                    }
                    (0xEB, _) if seg.windows(4).any(|w| w == b"c2pa" || w == b"jumb") => Some("Content Credentials (C2PA)"),
                    (0xED, x) if x.starts_with("Photoshop 3.0") => Some("Photoshop/IPTC"),
                    (0xEE, x) if x.starts_with("Adobe") => Some("Adobe colour info"),
                    (0xEC, "Ducky") => Some("Photoshop save-for-web"),
                    (0xE2, x) if x.starts_with("urn:iso:std:iso:ts:21496") => Some("HDR gain map"),
                    _ => None,
                };
                if vendor.is_none() {
                    vendor = phone_vendor(&seg[..seg.len().min(64)]);
                }
                match known {
                    Some(k) => *seen_app.entry(k.to_string()).or_default() += seg.len(),
                    None => {
                        let random = seg.len() > 4096 && randomness(seg) > 0.97;
                        unknown.push(
                            Finding::new(
                                if random { "warning" } else { "notice" },
                                "structure",
                                format!("Unusual APP{} segment ({})", m - 0xE0, size(seg.len() as u64)),
                                if random {
                                    "Random-looking bytes in a segment no program recognises, as encrypted data looks.".to_string()
                                } else if id.is_empty() {
                                    "No identifier.".to_string()
                                } else {
                                    format!("Identifier “{}”.", preview(id.as_bytes()))
                                },
                                if random { 0.8 } else { 0.3 },
                            )
                            .data((i + 4) as u64, seg.len() as u64, sniff(seg).map(|x| x.0).unwrap_or("bin")),
                        )
                    }
                }
            }
            0xFE => {
                let txt = printable(seg) > 0.85;
                let n0 = f.len();
                payload_in(seg, i + 4, "a comment", false, f);
                if f.len() == n0 {
                    f.push(
                        Finding::new(
                            if txt && seg.len() < 512 { "info" } else { "notice" },
                            "metadata",
                            format!("Comment ({})", size(seg.len() as u64)),
                            if txt { format!("“{}”", preview(seg)) } else { "Binary data stored as a comment.".into() },
                            if txt && seg.len() < 512 { 0.05 } else { 0.45 },
                        )
                        .data((i + 4) as u64, seg.len() as u64, if txt { "txt" } else { "bin" }),
                    );
                }
            }
            _ => {}
        }
        i += 2 + len;
        if m == 0xDA {
            while i + 1 < b.len() {
                if b[i] == 0xFF && b[i + 1] != 0 && !(0xD0..=0xD7).contains(&b[i + 1]) && b[i + 1] != 0xFF {
                    break;
                }
                i += 1;
            }
        }
    }
    // Phones (vivo, OPPO, Xiaomi, MediaTek-based models…) store camera tuning data in spare
    // APP segments. Report that once as normal instead of each segment as unusual.
    if let Some(v) = vendor {
        let total: u64 = unknown.iter().filter(|x| x.level != "warning").map(|x| x.length.unwrap_or(0)).sum();
        if total > 0 {
            *seen_app.entry(format!("{v} camera tuning data")).or_default() += total as usize;
        }
        f.extend(unknown.into_iter().filter(|x| x.level == "warning"));
    } else {
        f.extend(unknown);
    }
    if !seen_app.is_empty() {
        let list = seen_app.iter().map(|(k, n)| format!("{k} ({})", size(*n as u64))).collect::<Vec<_>>().join(", ");
        f.push(Finding::new("info", "structure", "Metadata", list, 0.));
    }
    match end {
        Some(e) => trailing(b, e, f, mpf, motion),
        None => f.push(Finding::new("notice", "structure", "The picture has no proper end marker", "Truncated or damaged file.", 0.1)),
    }
}

/// XMP: report base64 or hex blobs that aren't the depth maps, gain maps and thumbnails
/// cameras store there.
fn xmp(seg: &[u8], off: usize, f: &mut Vec<Finding>) {
    let s = String::from_utf8_lossy(seg);
    let normal = ["GDepth:Data", "GImage:Data", "xmpGImg:image", "GainMap", "hdrgm:", "Camera:", "crs:", "photoshop:History"];
    for (a, e) in base64_runs(seg, 200) {
        // The element or attribute name just before the run.
        let before = &s[a.saturating_sub(80)..a];
        if normal.iter().any(|k| before.contains(k)) {
            continue;
        }
        payload_in(&seg[a..e], off + a, "the XMP metadata", false, f);
        return;
    }
}

fn png(b: &[u8], f: &mut Vec<Finding>) -> Option<Palette> {
    const KNOWN: &[&[u8; 4]] = &[
        b"IHDR", b"PLTE", b"IDAT", b"IEND", b"tRNS", b"cHRM", b"gAMA", b"iCCP", b"sBIT", b"sRGB", b"cICP", b"mDCV", b"cLLI", b"bKGD", b"hIST", b"pHYs", b"sPLT", b"eXIf", b"tIME", b"acTL", b"fcTL", b"fdAT",
        b"iDOT", b"caBX", b"vpAg", b"oFFs", b"sCAL", b"pCAL", b"gIFg", b"orNT",
    ];
    let mut i = 8;
    let mut end = None;
    let mut bad_crc = 0;
    let mut plte: Option<Vec<[u8; 3]>> = None;
    let mut idat = vec![];
    let (w, h, depth, ctype, interlace) = (be32(b, 16) as usize, be32(b, 20) as usize, b.get(24).copied().unwrap_or(0), b.get(25).copied().unwrap_or(0), b.get(28).copied().unwrap_or(0));
    while i + 12 <= b.len() {
        let len = be32(b, i) as usize;
        let typ: [u8; 4] = b[i + 4..i + 8].try_into().unwrap();
        let Some(data) = b.get(i + 8..i + 8 + len) else { break };
        if b.get(i + 8 + len..i + 12 + len).is_some() && be32(b, i + 8 + len) != crc32(&b[i + 4..i + 8 + len]) {
            bad_crc += 1;
        }
        let name = String::from_utf8_lossy(&typ).to_string();
        match &typ {
            b"IEND" => {
                end = Some(i + 12 + len);
                break;
            }
            b"PLTE" => plte = Some(data.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()),
            b"IDAT" => {
                if idat.len() < 64 << 20 {
                    idat.extend_from_slice(data)
                }
            }
            b"eXIf" => exif(data, i + 8, f),
            b"tEXt" | b"iTXt" | b"zTXt" => {
                let key = data.iter().take_while(|c| **c != 0).map(|c| *c as char).collect::<String>();
                let rest = data.get(key.len() + 1..).unwrap_or(&[]);
                let (body, compressed): (Vec<u8>, bool) = if &typ == b"iTXt" {
                    // compression flag, method, language\0, translated keyword\0, text
                    let mut r = rest.get(2..).unwrap_or(&[]);
                    for _ in 0..2 {
                        let z = r.iter().position(|c| *c == 0).map(|p| p + 1).unwrap_or(r.len());
                        r = &r[z..];
                    }
                    if rest.first() == Some(&1) {
                        (miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(r, 16 << 20).unwrap_or_default(), true)
                    } else {
                        (r.to_vec(), false)
                    }
                } else if &typ == b"zTXt" {
                    (miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(rest.get(1..).unwrap_or(&[]), 16 << 20).unwrap_or_default(), true)
                } else {
                    (rest.to_vec(), false)
                };
                let big = body.len() > 4096;
                let normal = [
                    "XML:com.adobe.xmp",
                    "Software",
                    "Creation Time",
                    "Comment",
                    "Title",
                    "Author",
                    "Description",
                    "Copyright",
                    "Raw profile type exif",
                    "Raw profile type APP1",
                    "Raw profile type iptc",
                    "Raw profile type xmp",
                    "Raw profile type icc",
                    "date:create",
                    "date:modify",
                    "date:timestamp",
                    "parameters",
                    "prompt",
                    "workflow",
                    "Source",
                    "Disclaimer",
                    "Warning",
                    "Creation time",
                ]
                .contains(&key.as_str());
                let n0 = f.len();
                // ImageMagick's "Raw profile" chunks are hex by design.
                if !key.starts_with("Raw profile") {
                    // Uncompressed, the text is the end of the chunk's data (after the keyword
                    // and, in iTXt, the flags and language), so its offsets in the file are exact.
                    let at = if compressed { i + 8 } else { i + 8 + len.saturating_sub(body.len()) };
                    payload_in(&body, at, &format!("the text “{}”", preview(key.as_bytes())), false, f);
                    if compressed {
                        // The data is inside compressed text: point at the whole chunk.
                        for x in &mut f[n0..] {
                            x.offset = Some((i + 8) as u64);
                            x.length = Some(len as u64);
                            x.ext = "bin".into();
                        }
                    }
                }
                if f.len() == n0 {
                    f.push(
                        Finding::new(
                            if big || !normal { "notice" } else { "info" },
                            "metadata",
                            format!("Text “{}” ({})", preview(key.as_bytes()), size(body.len() as u64)),
                            if body.is_empty() { "Compressed text.".into() } else { format!("“{}”", preview(&body)) },
                            if big && !normal { 0.5 } else if !normal { 0.2 } else { 0.03 },
                        )
                        .data((i + 8) as u64, len as u64, "txt"),
                    );
                }
            }
            t if KNOWN.contains(&t) => {}
            _ => {
                let private = typ[1].is_ascii_lowercase();
                let random = len > 1024 && randomness(&data[..data.len().min(65536)]) > 0.97;
                f.push(
                    Finding::new(
                        if random || len > 65536 { "warning" } else { "notice" },
                        "structure",
                        format!("Unknown chunk “{}” ({})", preview(name.as_bytes()), size(len as u64)),
                        if random {
                            "A chunk no program uses, full of random-looking bytes. Viewers skip it, so data travels inside unseen."
                        } else if private {
                            "A private chunk some program added. Viewers skip it, so data can travel inside unseen."
                        } else {
                            "Not a standard PNG chunk."
                        },
                        if random { 0.88 } else if len > 4096 { 0.6 } else { 0.3 },
                    )
                    .data((i + 8) as u64, len as u64, sniff(data).map(|x| x.0).unwrap_or("bin")),
                );
            }
        }
        i += 12 + len;
    }
    if bad_crc > 0 {
        f.push(Finding::new("notice", "structure", format!("{bad_crc} chunk(s) with a wrong checksum"), "Edited by hand or damaged.", 0.25));
    }
    match end {
        Some(e) => trailing(b, e, f, false, false),
        None => f.push(Finding::new("notice", "structure", "The picture has no proper end chunk", "Truncated or damaged file.", 0.1)),
    }
    let colours = plte.filter(|_| ctype == 3)?;
    // Indices of a non-interlaced 8-bit palette picture: inflate and undo the filters.
    let indices = (depth == 8 && interlace == 0 && w > 0 && h > 0 && w * h <= 64 << 20)
        .then(|| miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&idat, (w + 1) * h + 1).ok())
        .flatten()
        .and_then(|raw| {
            let mut out = vec![0u8; w * h];
            let mut prev = vec![0u8; w];
            for y in 0..h {
                let row = raw.get(y * (w + 1)..(y + 1) * (w + 1))?;
                let (ft, src) = (row[0], &row[1..]);
                let cur = &mut out[y * w..(y + 1) * w];
                for x in 0..w {
                    let a = if x > 0 { cur[x - 1] } else { 0 } as i16;
                    let bb = prev[x] as i16;
                    let c = if x > 0 { prev[x - 1] } else { 0 } as i16;
                    let p = match ft {
                        0 => 0,
                        1 => a,
                        2 => bb,
                        3 => (a + bb) / 2,
                        4 => {
                            let pp = a + bb - c;
                            let (pa, pb, pc) = ((pp - a).abs(), (pp - bb).abs(), (pp - c).abs());
                            if pa <= pb && pa <= pc {
                                a
                            } else if pb <= pc {
                                bb
                            } else {
                                c
                            }
                        }
                        _ => return None,
                    };
                    cur[x] = (src[x] as i16 + p) as u8;
                }
                prev.copy_from_slice(cur);
            }
            Some(out)
        });
    Some(Palette { colours, indices })
}

fn gif(b: &[u8], f: &mut Vec<Finding>) -> Option<Palette> {
    let sub = |mut i: usize| -> Option<usize> {
        loop {
            let n = *b.get(i)? as usize;
            i += 1 + n;
            if n == 0 {
                return Some(i);
            }
        }
    };
    let mut i = 13;
    let flags = *b.get(10).unwrap_or(&0);
    let mut global = None;
    if flags & 0x80 != 0 {
        let n = 1 << ((flags & 7) + 1);
        global = b.get(13..13 + 3 * n).map(|p| p.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>());
        i += 3 * n;
    }
    let mut end = None;
    let mut first: Option<(Vec<[u8; 3]>, Vec<u8>)> = None;
    while i < b.len() {
        match b[i] {
            0x3B => {
                end = Some(i + 1);
                break;
            }
            0x21 => {
                let label = *b.get(i + 1).unwrap_or(&0);
                let start = i + 2;
                let Some(next) = sub(start) else { break };
                if label == 0xFE {
                    let mut txt = vec![];
                    let mut k = start;
                    while let Some(&n) = b.get(k) {
                        if n == 0 {
                            break;
                        }
                        txt.extend_from_slice(b.get(k + 1..k + 1 + n as usize).unwrap_or(&[]));
                        k += 1 + n as usize;
                    }
                    let n0 = f.len();
                    payload_in(&txt, start, "a comment", false, f);
                    for x in &mut f[n0..] {
                        x.offset = Some(start as u64);
                        x.length = Some((next - start) as u64);
                    }
                    if f.len() == n0 {
                        f.push(Finding::new("info", "metadata", format!("Comment ({})", size(txt.len() as u64)), format!("“{}”", preview(&txt)), if txt.len() > 2048 { 0.4 } else { 0.05 }).data(start as u64, (next - start) as u64, "txt"));
                    }
                } else if label == 0xFF {
                    let id = b.get(start + 1..start + 12).map(|x| String::from_utf8_lossy(x).to_string()).unwrap_or_default();
                    if !["NETSCAPE2.0", "ANIMEXTS1.0", "XMP DataXMP", "ICCRGBG1012", "MGK8BIM0000", "MGKIPTC0000"].contains(&id.as_str()) {
                        f.push(Finding::new("notice", "structure", format!("Unknown application block “{}”", preview(id.as_bytes())), format!("{} of data.", size((next - start) as u64)), 0.35).data(start as u64, (next - start) as u64, "bin"));
                    }
                }
                i = next;
            }
            0x2C => {
                let (w, h) = (le16(b, i + 5) as usize, le16(b, i + 7) as usize);
                let pf = *b.get(i + 9).unwrap_or(&0);
                let mut j = i + 10;
                let mut local = None;
                if pf & 0x80 != 0 {
                    let n = 1 << ((pf & 7) + 1);
                    local = b.get(j..j + 3 * n).map(|p| p.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>());
                    j += 3 * n;
                }
                let Some(next) = sub(j + 1) else { break };
                if first.is_none() && pf & 0x40 == 0 {
                    // The first frame's indices, for the palette tests.
                    let mut data = vec![];
                    let mut k = j + 1;
                    while let Some(&n) = b.get(k) {
                        if n == 0 {
                            break;
                        }
                        data.extend_from_slice(b.get(k + 1..k + 1 + n as usize).unwrap_or(&[]));
                        k += 1 + n as usize;
                    }
                    if let (Some(pal), Some(ix)) = (local.clone().or(global.clone()), lzw(&data, *b.get(j).unwrap_or(&8), w * h)) {
                        first = Some((pal, ix));
                    }
                }
                i = next;
            }
            _ => break,
        }
    }
    match end {
        Some(e) => trailing(b, e, f, false, false),
        None => f.push(Finding::new("notice", "structure", "The GIF has no proper end", "Truncated, damaged or non-standard.", 0.15)),
    }
    match first {
        Some((colours, ix)) => Some(Palette { colours, indices: Some(ix) }),
        None => global.map(|colours| Palette { colours, indices: None }),
    }
}

/// GIF's LZW decoder.
fn lzw(data: &[u8], min: u8, max: usize) -> Option<Vec<u8>> {
    if !(2..=11).contains(&min) {
        return None;
    }
    let clear = 1usize << min;
    let eoi = clear + 1;
    let mut prefix = vec![0u16; 4096];
    let mut suffix = vec![0u8; 4096];
    let mut first = vec![0u8; 4096];
    for k in 0..clear {
        suffix[k] = k as u8;
        first[k] = k as u8;
    }
    let mut out = Vec::with_capacity(max);
    let (mut size, mut next, mut prev): (u32, usize, Option<usize>) = (min as u32 + 1, eoi + 1, None);
    let (mut acc, mut nb, mut pos) = (0u32, 0u32, 0usize);
    let mut stack = Vec::with_capacity(4096);
    loop {
        while nb < size {
            if pos >= data.len() {
                return (!out.is_empty()).then_some(out);
            }
            acc |= (data[pos] as u32) << nb;
            pos += 1;
            nb += 8;
        }
        let code = (acc & ((1 << size) - 1)) as usize;
        acc >>= size;
        nb -= size;
        if code == clear {
            size = min as u32 + 1;
            next = eoi + 1;
            prev = None;
            continue;
        }
        if code == eoi {
            break;
        }
        let Some(p) = prev else {
            if code >= clear {
                return None;
            }
            out.push(code as u8);
            prev = Some(code);
            continue;
        };
        let cur = if code < next { code } else if code == next { p } else { return None };
        stack.clear();
        let mut c = cur;
        while c >= clear {
            stack.push(suffix[c]);
            c = prefix[c] as usize;
        }
        stack.push(c as u8);
        let head = c as u8;
        out.extend(stack.iter().rev());
        if code == next {
            out.push(head);
        }
        if next < 4096 {
            prefix[next] = p as u16;
            suffix[next] = head;
            first[next] = first[p];
            next += 1;
            if next == 1 << size && size < 12 {
                size += 1;
            }
        }
        prev = Some(code);
        if out.len() >= max {
            break;
        }
    }
    out.truncate(max);
    Some(out)
}

/// Palette pictures (GIF, PNG-8). EzStego-style tools sort the palette by brightness and
/// write data into the lowest bit of each pixel's position in that order, which evens out
/// the counts of neighbouring palette entries; others add near-duplicate colours to swap
/// between.
pub fn palette(p: &Palette, f: &mut Vec<Finding>, m: &mut Map<String, Value>) {
    let n = p.colours.len();
    let mut close = 0;
    for a in 0..n {
        for b in a + 1..n {
            let (x, y) = (p.colours[a], p.colours[b]);
            if x != y && (0..3).all(|c| (x[c] as i16 - y[c] as i16).abs() <= 1) {
                close += 1;
            }
        }
    }
    let mut chi = (0., 0.);
    if let Some(ix) = &p.indices {
        // Rank of each palette entry by luminance.
        let mut order: Vec<usize> = (0..n).collect();
        let lum = |c: [u8; 3]| 299 * c[0] as u32 + 587 * c[1] as u32 + 114 * c[2] as u32;
        order.sort_by_key(|&k| lum(p.colours[k]));
        let mut rank = vec![0usize; 256];
        for (r, &k) in order.iter().enumerate() {
            rank[k] = r;
        }
        for frac in [0.05, 0.1, 0.25, 0.5, 1.0] {
            let k = ((ix.len() as f64 * frac) as usize).max(1).min(ix.len());
            let mut h = vec![0u64; 256];
            for &v in &ix[..k] {
                h[rank[v as usize]] += 1;
            }
            if let Some(pv) = pair_chi(&h) {
                if pv > chi.0 {
                    chi = (pv, frac);
                }
            }
        }
    }
    m.insert("palette".into(), json!({"colours": n, "close_pairs": close, "ezstego_chi": chi.0, "ezstego_prefix": chi.1}));
    if chi.0 > crate::thresholds::CHI {
        f.push(
            Finding::new("warning", "palette", format!("Palette positions evened out ({:.0}% likely)", chi.0 * 100.), format!("Sorted by brightness, neighbouring palette entries are used equally often in the first {:.0}% of the picture: the mark of EzStego-style hiding.", chi.1 * 100.), 0.85)
                .payload(chi.1, "share of the picture"),
        );
    }
    if n >= 16 && close * 8 >= n {
        f.push(Finding::new(
            "notice",
            "palette",
            format!("{close} pairs of nearly identical palette colours"),
            "Colours that differ by one step give a tool two indistinguishable choices per pixel to write bits with. Palette makers don't usually waste entries this way, but PNG optimisers (pngquant and the like) often do, so on its own this is only a hint.",
            0.3,
        ));
    }
}

/// RIFF: WebP, WAV and AVI chunks.
pub fn riff(b: &[u8], f: &mut Vec<Finding>, m: &mut Map<String, Value>) {
    let n = le32(b, 4) as usize + 8;
    let form = b.get(8..12).unwrap_or(&[]);
    let known: &[&[u8; 4]] = match form {
        b"WEBP" => &[b"VP8 ", b"VP8L", b"VP8X", b"ALPH", b"ANIM", b"ANMF", b"ICCP", b"EXIF", b"XMP "],
        b"WAVE" => &[b"fmt ", b"data", b"fact", b"LIST", b"cue ", b"smpl", b"inst", b"bext", b"iXML", b"JUNK", b"PAD ", b"FLLR", b"id3 ", b"ID3 ", b"acid", b"plst", b"labl", b"note", b"ltxt", b"cart", b"umid", b"PEAK", b"ds64", b"_PMX", b"minf", b"elm1", b"regn", b"ovwf", b"DISP", b"afsp"],
        b"AVI " => &[b"LIST", b"idx1", b"JUNK", b"avih", b"strh", b"strf", b"strd", b"strn", b"vedt", b"indx", b"dmlh", b"ISFT", b"IDIT", b"vprp", b"PAD "],
        _ => &[],
    };
    let mut i = 12;
    let mut list = vec![];
    while i + 8 <= b.len().min(n) {
        let id: [u8; 4] = b[i..i + 4].try_into().unwrap();
        let len = le32(b, i + 4) as usize;
        let Some(data) = b.get(i + 8..i + 8 + len) else { break };
        list.push(String::from_utf8_lossy(&id).to_string());
        if (&id == b"JUNK" || &id == b"PAD " || &id == b"FLLR") && len > 4096 && data.iter().filter(|x| **x != 0).count() * 10 > len {
            f.push(Finding::new("notice", "structure", format!("Filler chunk with content ({})", size(len as u64)), "Filler chunks are normally zeros.", 0.55).data((i + 8) as u64, len as u64, sniff(data).map(|x| x.0).unwrap_or("bin")));
        } else if &id == b"EXIF" {
            exif(data.strip_prefix(b"Exif\0\0").unwrap_or(data), i + 8 + if data.starts_with(b"Exif") { 6 } else { 0 }, f);
        } else if !known.is_empty() && !known.contains(&&id) {
            let random = len > 1024 && randomness(&data[..data.len().min(65536)]) > 0.97;
            f.push(
                Finding::new(if random { "warning" } else { "notice" }, "structure", format!("Unknown chunk “{}” ({})", preview(&id), size(len as u64)), "Players skip chunks they don't know, so data can ride along unseen.", if random { 0.85 } else if len > 4096 { 0.5 } else { 0.25 })
                    .data((i + 8) as u64, len as u64, sniff(data).map(|x| x.0).unwrap_or("bin")),
            );
        }
        i += 8 + len + (len & 1);
    }
    m.insert("chunks".into(), json!(list));
    trailing(b, n + (n & 1), f, false, false);
}

fn bmp(b: &[u8], f: &mut Vec<Finding>) {
    let off = le32(b, 10) as usize;
    let hdr = le32(b, 14) as usize;
    let (w, h) = (le32(b, 18) as i32, le32(b, 22) as i32);
    let bpp = le16(b, 28) as usize;
    let comp = le32(b, 30);
    let colours = le32(b, 46) as usize;
    let pal = if bpp <= 8 { 4 * if colours > 0 { colours } else { 1 << bpp } } else if comp == 3 && hdr == 40 { 12 } else { 0 };
    let head_end = 14 + hdr + pal;
    if off > head_end + 16 && off <= b.len() {
        let gap = &b[head_end..off];
        if gap.iter().any(|x| *x != 0) {
            f.push(Finding::new("warning", "structure", format!("{} hidden between the header and the pixels", size(gap.len() as u64)), "BMP lets the pixels start anywhere; the bytes skipped over aren't part of the picture.", 0.85).data(head_end as u64, gap.len() as u64, sniff(gap).map(|x| x.0).unwrap_or("bin")).fp(0.));
        }
    }
    if comp == 0 || comp == 3 {
        let row = (w.unsigned_abs() as usize * bpp).div_ceil(32) * 4;
        let end = off + row * h.unsigned_abs() as usize;
        trailing(b, end, f, false, false);
    }
}

/// TIFF/DNG: data past everything the file's directories point at. Returns whether the
/// pixels are uncompressed or losslessly compressed.
fn tiff(b: &[u8], f: &mut Vec<Finding>) -> bool {
    let le = b.starts_with(b"II");
    let r16 = |i: usize| if le { le16(b, i) } else { be16(b, i) };
    let r32 = |i: usize| if le { le32(b, i) } else { be32(b, i) };
    let mut max_end = 8usize;
    let mut todo = vec![r32(4) as usize];
    let mut seen = std::collections::HashSet::new();
    let mut lossless = true;
    while let Some(ifd) = todo.pop() {
        if ifd == 0 || ifd + 2 > b.len() || !seen.insert(ifd) || seen.len() > 64 {
            continue;
        }
        let n = r16(ifd) as usize;
        max_end = max_end.max(ifd + 2 + 12 * n + 4);
        let (mut offs, mut counts) = (vec![], vec![]);
        for k in 0..n.min(1024) {
            let e = ifd + 2 + 12 * k;
            if e + 12 > b.len() {
                break;
            }
            let (tag, typ, cnt) = (r16(e), r16(e + 2), r32(e + 4) as usize);
            let unit = match typ {
                1 | 2 | 6 | 7 => 1,
                3 | 8 => 2,
                4 | 9 | 11 | 13 => 4,
                5 | 10 | 12 => 8,
                _ => 1,
            };
            let len = cnt.saturating_mul(unit);
            let at = if len <= 4 { e + 8 } else { r32(e + 8) as usize };
            if len > 4 {
                max_end = max_end.max(at.saturating_add(len).min(b.len()));
            }
            let vals = |i: usize| -> usize { if typ == 3 { r16(at + 2 * i) as usize } else { r32(at + 4 * i) as usize } };
            match tag {
                0x0103 if !matches!(vals(0), 1 | 5 | 8 | 32946 | 32773) => lossless = false,
                0x0111 | 0x0144 => offs = (0..cnt.min(1 << 20)).map(vals).collect(),
                0x0117 | 0x0145 => counts = (0..cnt.min(1 << 20)).map(vals).collect(),
                0x014A | 0x8769 | 0x8825 | 0xA005 => {
                    for k in 0..cnt.min(64) {
                        todo.push(r32(at + 4 * k) as usize);
                    }
                }
                0x9286 | 0x927C | 0x010E => {}
                _ => {}
            }
        }
        for (o, c) in offs.iter().zip(counts.iter()) {
            max_end = max_end.max(o.saturating_add(*c).min(b.len()));
        }
        todo.push(r32(ifd + 2 + 12 * n) as usize);
    }
    exif(b, 0, f);
    if max_end + 64 < b.len() {
        trailing(b, max_end, f, false, false);
    }
    lossless
}

/// Files that are two formats at once: a picture that is also a ZIP (its central directory
/// at the end) or a PDF (a header in the first kilobyte), or carries a web page.
fn polyglot(b: &[u8], kind: &str, f: &mut Vec<Finding>) {
    if b.len() < 22 {
        return;
    }
    let reported = |f: &Vec<Finding>, off: usize| f.iter().any(|x| x.offset.is_some_and(|o| (o as usize) <= off && off < (o + x.length.unwrap_or(0)) as usize) && x.level == "warning");
    // ZIP end-of-central-directory record in the last 64 KB.
    let from = b.len().saturating_sub(65557);
    if let Some(p) = b[from..].windows(4).rposition(|w| w == b"PK\x05\x06").map(|p| p + from) {
        let cd_size = le32(b, p + 12) as usize;
        let cd_off = le32(b, p + 16) as usize;
        if cd_off + cd_size <= p && b.get(cd_off..cd_off + 4) == Some(b"PK\x01\x02") && !reported(f, p) {
            let first = le32(b, cd_off + 42) as usize;
            f.push(
                Finding::new("warning", "polyglot", format!("This {kind} is also a ZIP archive"), "A ZIP directory at the end of the file points at files inside it, so any unzip program opens it as an archive.", 0.95)
                    .data(first as u64, (b.len() - first) as u64, "zip")
                    .fp(0.),
            );
        }
    }
    if let Some(p) = b[..b.len().min(1024)].windows(5).position(|w| w == b"%PDF-") {
        if p > 0 && b[b.len().saturating_sub(1024)..].windows(5).any(|w| w == b"%%EOF") && !reported(f, p) {
            f.push(Finding::new("warning", "polyglot", format!("This {kind} is also a PDF"), "A PDF header near the start and an end marker at the end: PDF readers open it as a document.", 0.93).data(p as u64, (b.len() - p) as u64, "pdf").fp(0.));
        }
    }
    let lower: Vec<u8> = b[..b.len().min(1 << 20)].iter().map(|c| c.to_ascii_lowercase()).collect();
    if let Some(p) = lower.windows(7).position(|w| w == b"<script") {
        if !reported(f, p) {
            f.push(Finding::new("notice", "polyglot", "Script code inside the picture", "A web page that loads this file as HTML would run it.", 0.6).data(p as u64, (b.len() - p).min(4096) as u64, "html"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lzw_round_trip_of_a_tiny_gif() {
        // A 3×1 GIF frame: indices 0, 1, 0 with a 2-bit minimum code size.
        // Codes (3 bits): clear(4) 0 1 0 eoi(5).
        let codes = [4u32, 0, 1, 0, 5];
        let (mut acc, mut nb, mut out) = (0u32, 0, vec![]);
        for c in codes {
            acc |= c << nb;
            nb += 3;
            while nb >= 8 {
                out.push(acc as u8);
                acc >>= 8;
                nb -= 8;
            }
        }
        if nb > 0 {
            out.push(acc as u8);
        }
        assert_eq!(lzw(&out, 2, 3).unwrap(), vec![0, 1, 0]);
    }
}
