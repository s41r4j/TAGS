//! Video containers, walked without reading the media: MP4/MOV/3GP and HEIC/AVIF (ISO base
//! media boxes, down to the sample tables and items), Matroska/WebM (EBML elements), and the
//! frames of lossless video when the caller decoded some.
use crate::{pixels::Pixels, structure, util::*, Finding};
use serde_json::{json, Map, Value};

const TOP: &[&[u8; 4]] = &[b"ftyp", b"moov", b"mdat", b"free", b"skip", b"wide", b"meta", b"pdin", b"moof", b"mfra", b"sidx", b"styp", b"emsg", b"prft", b"udta", b"pnot", b"uuid", b"ssix", b"idat", b"iinf", b"iloc", b"jumb", b"PICT"];
/// uuid boxes that cameras and editors write: XMP, Sony, GoPro, Adobe, PROF (Sony), C2PA…
const KNOWN_UUID: &[&str] = &["be7acfcb97a942e89c71999491e3afac", "50524f4621d24fcebb88695cfac9c740", "d8fec3d61b0e483c92975828877ec481", "a5d40b30e81411ddba2f0800200c9a66", "d8a0f0b2a2e44a1d8b6b0ef8ee0e9ec3", "6c78a4da2a5b4c1fa0b77e2b8a4b0d8f"];

struct Box {
    at: u64,
    size: u64,
    hdr: u64,
    typ: [u8; 4],
}
fn boxes(src: &dyn Source, from: u64, to: u64, max: usize) -> (Vec<Box>, u64) {
    let mut out = vec![];
    let mut at = from;
    while at + 8 <= to && out.len() < max {
        let h = src.bytes(at, 16);
        if h.len() < 8 {
            break;
        }
        let mut size = be32(&h, 0) as u64;
        let typ: [u8; 4] = h[4..8].try_into().unwrap();
        if !typ.iter().all(|c| c.is_ascii_graphic() || *c == b' ' || *c == 0xA9) {
            break;
        }
        let mut hdr = 8;
        if size == 1 && h.len() >= 16 {
            size = be64(&h, 8);
            hdr = 16;
        } else if size == 0 {
            size = to - at;
        }
        if size < hdr || at + size > to {
            break;
        }
        out.push(Box { at, size, hdr, typ });
        at += size;
    }
    (out, at)
}
fn children(b: &[u8], from: usize, to: usize) -> Vec<(usize, usize, [u8; 4])> {
    // (start of body, end, type) of the boxes inside b[from..to].
    let mut out = vec![];
    let mut i = from;
    while i + 8 <= to.min(b.len()) {
        let mut size = be32(b, i) as usize;
        let typ: [u8; 4] = b[i + 4..i + 8].try_into().unwrap();
        let mut hdr = 8;
        if size == 1 {
            size = be64(b, i + 8) as usize;
            hdr = 16;
        } else if size == 0 {
            size = to - i;
        }
        if size < hdr || i + size > to {
            break;
        }
        out.push((i + hdr, i + size, typ));
        i += size;
    }
    out
}
fn name(t: &[u8; 4]) -> String {
    t.iter().map(|c| if *c == 0xA9 { '©' } else { *c as char }).collect()
}

#[derive(Default)]
struct Track {
    handler: String,
    codec: String,
    /// (offset, size) of each chunk of samples.
    chunks: Vec<(u64, u64)>,
}

fn trak(b: &[u8], s: usize, e: usize, t: &mut Track) {
    let (mut stco, mut stsz, mut stsc): (Vec<u64>, Vec<u64>, Vec<(u32, u32)>) = (vec![], vec![], vec![]);
    let mut stack = vec![(s, e)];
    while let Some((s, e)) = stack.pop() {
        for (cs, ce, typ) in children(b, s, e) {
            match &typ {
                b"mdia" | b"minf" | b"stbl" | b"edts" => stack.push((cs, ce)),
                b"hdlr" => t.handler = String::from_utf8_lossy(b.get(cs + 8..cs + 12).unwrap_or(&[])).to_string(),
                b"stsd" => t.codec = String::from_utf8_lossy(b.get(cs + 12..cs + 16).unwrap_or(&[])).to_string(),
                b"stco" => stco = (0..be32(b, cs + 4) as usize).map(|k| be32(b, cs + 8 + 4 * k) as u64).take_while(|_| true).collect(),
                b"co64" => stco = (0..be32(b, cs + 4) as usize).map(|k| be64(b, cs + 8 + 8 * k)).collect(),
                b"stsz" => {
                    let (fixed, n) = (be32(b, cs + 4) as u64, be32(b, cs + 8) as usize);
                    stsz = if fixed > 0 { vec![fixed; n.min(50_000_000)] } else { (0..n.min(50_000_000)).map(|k| be32(b, cs + 12 + 4 * k) as u64).collect() };
                }
                b"stz2" => {
                    let (fs, n) = (b.get(cs + 7).copied().unwrap_or(16), be32(b, cs + 8) as usize);
                    stsz = (0..n.min(50_000_000))
                        .map(|k| match fs {
                            4 => ((b.get(cs + 12 + k / 2).copied().unwrap_or(0) >> if k % 2 == 0 { 4 } else { 0 }) & 15) as u64,
                            8 => b.get(cs + 12 + k).copied().unwrap_or(0) as u64,
                            _ => be16(b, cs + 12 + 2 * k) as u64,
                        })
                        .collect();
                }
                b"stsc" => stsc = (0..be32(b, cs + 4) as usize).map(|k| (be32(b, cs + 8 + 12 * k), be32(b, cs + 12 + 12 * k))).collect(),
                _ => {}
            }
        }
    }
    // Chunk sizes from samples-per-chunk and sample sizes.
    let mut sample = 0usize;
    for (ci, off) in stco.iter().enumerate() {
        let chunk = ci as u32 + 1;
        let per = stsc.iter().rev().find(|(first, _)| *first <= chunk).map(|x| x.1).unwrap_or(1) as usize;
        let size: u64 = stsz.get(sample..(sample + per).min(stsz.len())).map(|v| v.iter().sum()).unwrap_or(0);
        sample += per;
        t.chunks.push((*off, size));
    }
}

/// MP4/MOV/3GP (`video`) or HEIC/AVIF.
pub fn isobmff(src: &dyn Source, f: &mut Vec<Finding>, m: &mut Map<String, Value>, video: bool) {
    let len = src.len();
    let (top, end) = boxes(src, 0, len, 100_000);
    let mut list = vec![];
    let mut mdats = vec![];
    let mut fragmented = false;
    for bx in &top {
        list.push(name(&bx.typ));
        match &bx.typ {
            b"mdat" => mdats.push((bx.at + bx.hdr, bx.at + bx.size)),
            b"moof" => fragmented = true,
            b"uuid" => {
                let id: String = src.bytes(bx.at + 8, 16).iter().map(|x| format!("{x:02x}")).collect();
                if !KNOWN_UUID.contains(&id.as_str()) && bx.size > 4096 {
                    f.push(Finding::new("notice", "structure", format!("Unknown uuid box ({})", size(bx.size)), "A private box some program added; players skip it.", if bx.size > 65536 { 0.55 } else { 0.3 }).data(bx.at + 24, bx.size - 24, "bin"));
                }
            }
            t if !TOP.contains(&t) => {
                let body = src.bytes(bx.at + bx.hdr, (bx.size - bx.hdr).min(65536) as usize);
                let random = body.len() > 1024 && randomness(&body) > 0.97;
                f.push(
                    Finding::new(if random { "warning" } else { "notice" }, "structure", format!("Unknown box “{}” ({})", preview(&bx.typ), size(bx.size)), "Players skip boxes they don't know, so data can ride along unseen.", if random { 0.85 } else if bx.size > 65536 { 0.6 } else { 0.3 })
                        .data(bx.at + bx.hdr, bx.size - bx.hdr, sniff(&body).map(|x| x.0).unwrap_or("bin")),
                );
            }
            b"free" | b"skip" if bx.size > 4096 => {
                let body = src.bytes(bx.at + 8, (bx.size - 8).min(1 << 20) as usize);
                if body.iter().any(|x| *x != 0) {
                    let random = randomness(&body[..body.len().min(65536)]) > 0.97;
                    f.push(
                        Finding::new(if random { "warning" } else { "notice" }, "structure", format!("Filler box with content ({})", size(bx.size)), "“free” boxes are normally empty space.", if random { 0.85 } else { 0.4 })
                            .data(bx.at + 8, bx.size - 8, sniff(&body).map(|x| x.0).unwrap_or("bin")),
                    );
                }
            }
            _ => {}
        }
    }
    m.insert("boxes".into(), json!(list.iter().take(64).collect::<Vec<_>>()));
    f.push(Finding::new("info", "structure", "Structure", list.iter().take(24).cloned().collect::<Vec<_>>().join(" · "), 0.));
    // Data after the last box.
    if end < len {
        let tail = src.bytes(end, (len - end).min(64 << 20) as usize);
        let mut sub = vec![];
        structure::trailing(&tail, 0, &mut sub, false, false);
        for mut x in sub {
            x.offset = Some(end);
            x.length = Some(len - end);
            f.push(x);
        }
    }
    // The movie box: tracks and user data.
    let mut referenced: Vec<(u64, u64)> = vec![];
    if let Some(moov) = top.iter().find(|b| &b.typ == b"moov") {
        if moov.size <= 256 << 20 {
            let b = src.bytes(moov.at, moov.size as usize);
            let mut tracks = vec![];
            let mut stack = vec![(moov.hdr as usize, b.len())];
            while let Some((s, e)) = stack.pop() {
                for (cs, ce, typ) in children(&b, s, e) {
                    match &typ {
                        b"trak" => {
                            let mut t = Track::default();
                            trak(&b, cs, ce, &mut t);
                            tracks.push(t);
                        }
                        b"udta" => udta(&b, cs, ce, moov.at, f),
                        b"meta" | b"ilst" => {}
                        b"free" | b"skip" if ce - cs > 4096 => {
                            let body = &b[cs..ce];
                            if randomness(&body[..body.len().min(65536)]) > 0.97 {
                                f.push(Finding::new("warning", "structure", format!("Random-looking filler inside the movie header ({})", size((ce - cs) as u64)), "Filler is normally zeros.", 0.85).data(moov.at + cs as u64, (ce - cs) as u64, "bin"));
                            }
                        }
                        _ => {}
                    }
                }
            }
            let mut kinds = vec![];
            for t in &tracks {
                referenced.extend(t.chunks.iter().cloned());
                let known_handler = matches!(t.handler.as_str(), "vide" | "soun" | "hint" | "tmcd" | "meta" | "text" | "sbtl" | "subt" | "clcp" | "camm" | "mdta" | "gpmd" | "pict" | "auxv");
                let (desc, odd) = match t.handler.as_str() {
                    "vide" => ("video", false),
                    "soun" => ("sound", false),
                    "tmcd" => ("timecode", false),
                    "meta" | "mdta" => ("timed metadata", !matches!(t.codec.as_str(), "mebx" | "mett" | "metx" | "urim" | "gpmd" | "camm" | "rtmd" | "")),
                    "text" | "sbtl" | "subt" | "clcp" => ("subtitles", false),
                    "hint" => ("streaming hints", false),
                    "auxv" => ("auxiliary video", false),
                    _ => ("an unknown kind of data", true),
                };
                kinds.push(format!("{desc} ({})", t.codec.trim_matches('\0')));
                if odd || !known_handler {
                    let bytes: u64 = t.chunks.iter().map(|c| c.1).sum();
                    let first = t.chunks.first().map(|c| c.0).unwrap_or(0);
                    f.push(
                        Finding::new("warning", "structure", format!("A track of {desc} (“{}”, {})", t.handler, size(bytes)), format!("Codec “{}”. Players ignore tracks they don't understand, so this data travels with the video unseen.", t.codec.trim_matches('\0')), if bytes > 1024 { 0.85 } else { 0.5 })
                            .data(first, t.chunks.iter().map(|c| c.0 + c.1).max().unwrap_or(first) - first, "bin"),
                    );
                }
            }
            if !kinds.is_empty() {
                f.push(Finding::new("info", "structure", format!("{} track{}", tracks.len(), if tracks.len() == 1 { "" } else { "s" }), kinds.join(", "), 0.));
            }
            m.insert("tracks".into(), json!(kinds));
        }
    }
    if video {
        if fragmented {
            f.push(Finding::new("info", "structure", "Fragmented video", "Stored in fragments (as streamed or screen-recorded video often is); unused bytes inside the media data aren't checked for it.", 0.));
        } else if !referenced.is_empty() {
            gaps(src, &mdats, &mut referenced, f, m, "no track refers to");
        }
    } else if let Some(meta) = top.iter().find(|b| &b.typ == b"meta") {
        if meta.size <= 64 << 20 {
            let b = src.bytes(meta.at, meta.size as usize);
            let mut ranges = heif_items(&b, f);
            if !ranges.is_empty() {
                gaps(src, &mdats, &mut ranges, f, m, "no item refers to");
            }
        }
    }
}

fn udta(b: &[u8], s: usize, e: usize, base: u64, f: &mut Vec<Finding>) {
    for (cs, ce, typ) in children(b, s, e) {
        let n = ce - cs;
        if n < 4096 {
            continue;
        }
        let body = &b[cs..ce];
        let known = typ[0] == 0xA9 || matches!(&typ, b"meta" | b"Xtra" | b"MTDT" | b"SDLN" | b"smrd" | b"auth" | b"titl" | b"loci" | b"cprt" | b"name" | b"AMBA" | b"FIRM" | b"LENS" | b"CAME" | b"SETT" | b"MUID" | b"HMMT" | b"BCID" | b"GUMI" | b"GPMF" | b"manu" | b"modl" | b"PANA" | b"NCDT" | b"TAGS" | b"hmmt" | b"date" | b"ptv ");
        if randomness(&body[..body.len().min(65536)]) > 0.97 || (!known && n > 65536) {
            f.push(
                Finding::new("notice", "structure", format!("Large user-data item “{}” ({})", name(&typ), size(n as u64)), "Cameras keep settings here; random-looking or very large items aren't typical.", if known { 0.4 } else { 0.6 })
                    .data(base + cs as u64, n as u64, sniff(body).map(|x| x.0).unwrap_or("bin")),
            );
        }
    }
}

/// HEIF items: those nothing refers to, and MIME items that aren't XMP. Returns the byte
/// ranges the items use.
fn heif_items(b: &[u8], f: &mut Vec<Finding>) -> Vec<(u64, u64)> {
    let body = 12; // meta is a full box: 8 header + 4 version/flags
    let mut primary = 0u32;
    let mut items: Vec<(u32, String, String)> = vec![];
    let mut refs: Vec<(String, u32, Vec<u32>)> = vec![];
    let mut ranges = vec![];
    for (cs, ce, typ) in children(b, body, b.len()) {
        match &typ {
            b"pitm" => primary = if b[cs] == 0 { be16(b, cs + 4) as u32 } else { be32(b, cs + 4) },
            b"iinf" => {
                let v = b[cs];
                let first = cs + 4 + if v == 0 { 2 } else { 4 };
                for (is, _ie, t) in children(b, first, ce) {
                    if &t != b"infe" {
                        continue;
                    }
                    let ver = b[is];
                    let (id, at) = if ver >= 3 { (be32(b, is + 4), is + 10) } else { (be16(b, is + 4) as u32, is + 8) };
                    let typ = if ver >= 2 { String::from_utf8_lossy(&b[at..at + 4]).to_string() } else { String::new() };
                    let rest = &b[(at + 4).min(b.len())..];
                    let nm_end = rest.iter().position(|c| *c == 0).unwrap_or(0);
                    let ct = if typ == "mime" { rest.get(nm_end + 1..).map(|r| String::from_utf8_lossy(&r[..r.iter().position(|c| *c == 0).unwrap_or(r.len())]).to_string()).unwrap_or_default() } else { String::new() };
                    items.push((id, typ, ct));
                }
            }
            b"iref" => {
                let v = b[cs];
                for (rs, re, t) in children(b, cs + 4, ce) {
                    let w = if v == 0 { 2 } else { 4 };
                    let rd = |i: usize| if w == 2 { be16(b, i) as u32 } else { be32(b, i) };
                    let from = rd(rs);
                    let n = be16(b, rs + w) as usize;
                    let to = (0..n).map(|k| rd(rs + w + 2 + w * k)).filter(|_| rs + w + 2 + w * n <= re).collect();
                    refs.push((name(&t), from, to));
                }
            }
            b"iloc" => {
                let v = b[cs];
                let (os, ls) = ((b[cs + 4] >> 4) as usize, (b[cs + 4] & 15) as usize);
                let (bs, is_) = ((b[cs + 5] >> 4) as usize, if v == 1 || v == 2 { (b[cs + 5] & 15) as usize } else { 0 });
                let mut p = cs + 6;
                let n = if v < 2 {
                    p += 2;
                    be16(b, p - 2) as usize
                } else {
                    p += 4;
                    be32(b, p - 4) as usize
                };
                let rd = |p: usize, w: usize| -> u64 {
                    match w {
                        4 => be32(b, p) as u64,
                        8 => be64(b, p),
                        2 => be16(b, p) as u64,
                        _ => 0,
                    }
                };
                for _ in 0..n.min(100_000) {
                    if p + 8 > ce {
                        break;
                    }
                    p += if v < 2 { 2 } else { 4 };
                    let method = if v == 1 || v == 2 {
                        p += 2;
                        be16(b, p - 2) & 15
                    } else {
                        0
                    };
                    p += 2; // data reference index
                    let base = rd(p, bs);
                    p += bs;
                    let ext = be16(b, p) as usize;
                    p += 2;
                    for _ in 0..ext.min(10_000) {
                        p += is_;
                        let o = rd(p, os);
                        p += os;
                        let l = rd(p, ls);
                        p += ls;
                        if method == 0 {
                            ranges.push((base + o, l));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let mut lines = vec![];
    for (id, typ, ct) in &items {
        let used = *id == primary || refs.iter().any(|(_, from, to)| from == id || to.contains(id));
        lines.push(typ.clone());
        if typ == "mime" && !ct.contains("rdf+xml") && !ct.contains("xmp") {
            f.push(Finding::new("notice", "structure", format!("A “{ct}” item inside the picture"), "HEIF pictures can carry any file as an item; this one isn't the usual XMP metadata.", 0.6));
        } else if !used && !matches!(typ.as_str(), "Exif" | "mime" | "hvt1" | "unci") {
            f.push(Finding::new("notice", "structure", format!("An item (“{typ}”) nothing refers to"), "The picture carries an item that isn't the main image, a tile, thumbnail, depth or gain map of it.", 0.5));
        }
    }
    if !items.is_empty() {
        f.push(Finding::new("info", "structure", format!("{} items", items.len()), lines.join(" · "), 0.));
    }
    ranges
}

/// Bytes inside the media data that nothing refers to.
fn gaps(src: &dyn Source, mdats: &[(u64, u64)], used: &mut [(u64, u64)], f: &mut Vec<Finding>, m: &mut Map<String, Value>, what: &str) {
    used.sort();
    let mut total = 0u64;
    let mut biggest = (0u64, 0u64);
    for &(s, e) in mdats {
        let mut at = s;
        for &(o, l) in used.iter() {
            if o + l <= at || o >= e {
                continue;
            }
            if o > at {
                let g = o - at;
                total += g;
                if g > biggest.1 {
                    biggest = (at, g);
                }
            }
            at = at.max(o + l);
        }
        if at < e {
            total += e - at;
            if e - at > biggest.1 {
                biggest = (at, e - at);
            }
        }
    }
    m.insert("unreferenced_bytes".into(), json!(total));
    if biggest.1 >= 16 {
        let body = src.bytes(biggest.0, biggest.1.min(65536) as usize);
        if body.iter().all(|x| *x == 0) {
            return;
        }
        let (ext, what_is) = sniff(&body).map(|(e, d)| (e, format!(" It starts like a {d}."))).unwrap_or(("bin", String::new()));
        // A file signature counts at any size; otherwise only sizeable random-looking data.
        if ext == "bin" && biggest.1 < 512 {
            return;
        }
        let strong = ext != "bin" || (biggest.1 >= 4096 && randomness(&body) > 0.95);
        f.push(
            Finding::new(if strong { "warning" } else { "notice" }, "structure", format!("{} inside the media data that {what}", size(total)), format!("The biggest piece is {} at byte {}.{what_is} Players never read it.", size(biggest.1), biggest.0), if strong { 0.9 } else { 0.5 })
                .data(biggest.0, biggest.1, ext)
                .fp(0.),
        );
    }
}

/// Matroska / WebM: attachments, odd tracks, filler with content, and data after the end.
pub fn mkv(src: &dyn Source, f: &mut Vec<Finding>, m: &mut Map<String, Value>) {
    let len = src.len();
    // Element header at `at`: (id, size or None if unknown, header length).
    let el = |at: u64| -> Option<(u32, Option<u64>, u64)> {
        let h = src.bytes(at, 12);
        let b0 = *h.first()?;
        let il = b0.leading_zeros() as usize + 1;
        if il > 4 {
            return None;
        }
        let id = h.get(..il)?.iter().fold(0u32, |a, x| a << 8 | *x as u32);
        let s0 = *h.get(il)?;
        let sl = s0.leading_zeros() as usize + 1;
        if sl > 8 {
            return None;
        }
        let mut v = (s0 as u64) & ((1u64 << (8 - sl)) - 1);
        for k in 1..sl {
            v = v << 8 | *h.get(il + k)? as u64;
        }
        let unknown = v == (1u64 << (7 * sl)) - 1;
        Some((id, (!unknown).then_some(v), (il + sl) as u64))
    };
    let Some((0x1A45DFA3, Some(hs), hl)) = el(0) else { return };
    let mut at = hl + hs;
    let mut list = vec![];
    while at < len {
        let Some((id, sz, hl)) = el(at) else { break };
        if id != 0x18538067 {
            break;
        }
        let body = at + hl;
        let seg_end = sz.map(|s| body + s).unwrap_or(len).min(len);
        let mut p = body;
        let mut tracks = vec![];
        while p < seg_end {
            let Some((cid, csz, chl)) = el(p) else { break };
            let cb = p + chl;
            let Some(csz) = csz else {
                list.push(format!("{cid:X}(open-ended)"));
                break;
            };
            let ce = (cb + csz).min(seg_end);
            let nm = match cid {
                0x114D9B74 => "SeekHead",
                0x1549A966 => "Info",
                0x1654AE6B => "Tracks",
                0x1F43B675 => "Cluster",
                0x1C53BB6B => "Cues",
                0x1941A469 => "Attachments",
                0x1043A770 => "Chapters",
                0x1254C367 => "Tags",
                0xEC => "Void",
                0xBF => "CRC-32",
                _ => "",
            };
            if list.last().map(|x: &String| x.as_str()) != Some(nm) || nm.is_empty() {
                list.push(if nm.is_empty() { format!("{cid:X}") } else { nm.to_string() });
            }
            match cid {
                0x1941A469 => attachments(src, cb, ce, &el, f),
                0x1654AE6B => {
                    let b = src.bytes(cb, (ce - cb).min(4 << 20) as usize);
                    tracks = mkv_tracks(&b);
                }
                0xEC if csz > 4096 => {
                    let d = src.bytes(cb, csz.min(65536) as usize);
                    if d.iter().filter(|x| **x != 0).count() * 10 > d.len() {
                        f.push(Finding::new("notice", "structure", format!("Filler element with content ({})", size(csz)), "Void elements are normally zeros.", 0.55).data(cb, csz, sniff(&d).map(|x| x.0).unwrap_or("bin")));
                    }
                }
                0x1254C367 if csz > 65536 => {
                    f.push(Finding::new("notice", "structure", format!("Large tags block ({})", size(csz)), "Tags are normally short text.", 0.45).data(cb, csz, "bin"));
                }
                0x114D9B74 | 0x1549A966 | 0x1F43B675 | 0x1C53BB6B | 0x1043A770 | 0x1254C367 | 0xEC | 0xBF => {}
                _ => {
                    let d = src.bytes(cb, csz.min(65536) as usize);
                    f.push(
                        Finding::new("notice", "structure", format!("Unknown element {cid:X} ({})", size(csz)), "Players skip elements they don't know.", if csz > 65536 { 0.6 } else { 0.3 })
                            .data(cb, csz, sniff(&d).map(|x| x.0).unwrap_or("bin")),
                    );
                }
            }
            p = ce;
        }
        let mut kinds = vec![];
        for (typ, codec, nm) in &tracks {
            let desc = match typ {
                1 => "video",
                2 => "sound",
                0x11 => "subtitles",
                0x10 => "logo",
                0x12 => "buttons",
                0x20 => "control",
                0x21 => "metadata",
                3 => "complex",
                _ => "unknown",
            };
            kinds.push(format!("{desc} ({codec})"));
            if matches!(typ, 3 | 0x10 | 0x12 | 0x20 | 0x21) || desc == "unknown" {
                f.push(Finding::new("notice", "structure", format!("A {desc} track (“{codec}”{})", if nm.is_empty() { String::new() } else { format!(", “{nm}”") }), "An unusual kind of track: players may ignore it.", 0.55));
            }
        }
        if !kinds.is_empty() {
            f.push(Finding::new("info", "structure", format!("{} track{}", tracks.len(), if tracks.len() == 1 { "" } else { "s" }), kinds.join(", "), 0.));
        }
        at = seg_end;
    }
    m.insert("elements".into(), json!(list.iter().take(64).collect::<Vec<_>>()));
    f.push(Finding::new("info", "structure", "Structure", list.iter().take(24).cloned().collect::<Vec<_>>().join(" · "), 0.));
    if at < len {
        let tail = src.bytes(at, (len - at).min(64 << 20) as usize);
        let mut sub = vec![];
        structure::trailing(&tail, 0, &mut sub, false, false);
        for mut x in sub {
            x.offset = Some(at);
            x.length = Some(len - at);
            f.push(x);
        }
    }
}

fn attachments(src: &dyn Source, s: u64, e: u64, el: &dyn Fn(u64) -> Option<(u32, Option<u64>, u64)>, f: &mut Vec<Finding>) {
    let mut p = s;
    while p < e {
        let Some((id, Some(sz), hl)) = el(p) else { break };
        if id == 0x61A7 {
            let (mut fname, mut mime, mut data) = (String::new(), String::new(), None);
            let mut q = p + hl;
            let end = p + hl + sz;
            while q < end {
                let Some((cid, Some(csz), chl)) = el(q) else { break };
                let cb = q + chl;
                match cid {
                    0x466E => fname = String::from_utf8_lossy(&src.bytes(cb, csz.min(1024) as usize)).to_string(),
                    0x4660 => mime = String::from_utf8_lossy(&src.bytes(cb, csz.min(256) as usize)).to_string(),
                    0x465C => data = Some((cb, csz)),
                    _ => {}
                }
                q = cb + csz;
            }
            if let Some((off, n)) = data {
                let head = src.bytes(off, 64);
                let font = mime.contains("font") || mime.contains("opentype") || mime.contains("truetype") || [".ttf", ".otf", ".ttc", ".woff"].iter().any(|x| fname.to_lowercase().ends_with(x));
                let cover = mime.starts_with("image/") && ["cover", "small_cover", "cover_land", "small_cover_land"].iter().any(|x| fname.to_lowercase().starts_with(x));
                let ext = sniff(&head).map(|x| x.0.to_string()).unwrap_or_else(|| fname.rsplit('.').next().filter(|x| x.len() <= 5 && *x != fname).unwrap_or("bin").to_string());
                if font || cover {
                    f.push(Finding::new("info", "structure", format!("Attached {}: {fname}", if font { "font" } else { "cover picture" }), format!("{} ({mime}); subtitles and players use these.", size(n)), 0.05).data(off, n, &ext));
                } else {
                    f.push(Finding::new("warning", "structure", format!("An attached file: “{fname}” ({})", size(n)), format!("Type “{mime}”. Matroska can carry any file alongside the video; players don't show it."), 0.9).data(off, n, &ext).fp(0.));
                }
            }
        }
        p += hl + sz;
    }
}

fn mkv_tracks(b: &[u8]) -> Vec<(u64, String, String)> {
    // Small EBML reader over an in-memory Tracks element.
    fn el(b: &[u8], at: usize) -> Option<(u32, usize, usize)> {
        let b0 = *b.get(at)?;
        let il = b0.leading_zeros() as usize + 1;
        if il > 4 {
            return None;
        }
        let id = b.get(at..at + il)?.iter().fold(0u32, |a, x| a << 8 | *x as u32);
        let s0 = *b.get(at + il)?;
        let sl = s0.leading_zeros() as usize + 1;
        if sl > 8 {
            return None;
        }
        let mut v = (s0 as u64) & ((1u64 << (8 - sl)) - 1);
        for k in 1..sl {
            v = v << 8 | *b.get(at + il + k)? as u64;
        }
        Some((id, v as usize, il + sl))
    }
    let mut out = vec![];
    let mut p = 0;
    while let Some((id, sz, hl)) = el(b, p) {
        if id == 0xAE {
            let (mut typ, mut codec, mut nm) = (0u64, String::new(), String::new());
            let mut q = p + hl;
            let end = (p + hl + sz).min(b.len());
            while q < end {
                let Some((cid, csz, chl)) = el(b, q) else { break };
                let d = b.get(q + chl..(q + chl + csz).min(b.len())).unwrap_or(&[]);
                match cid {
                    0x83 => typ = d.iter().fold(0u64, |a, x| a << 8 | *x as u64),
                    0x86 => codec = String::from_utf8_lossy(d).to_string(),
                    0x536E => nm = String::from_utf8_lossy(d).to_string(),
                    _ => {}
                }
                q += chl + csz;
            }
            out.push((typ, codec, nm));
        }
        p += hl + sz;
        if p >= b.len() {
            break;
        }
    }
    out
}

/// Pixel tests on decoded keyframes of a lossless video.
pub fn frames(frames: &[Pixels], f: &mut Vec<Finding>, m: &mut Map<String, Value>) {
    let mut flagged = 0;
    let mut est = vec![];
    for px in frames.iter().filter(|p| p.valid()) {
        let mm = crate::pixels::measure(px);
        let v: Vec<f64> = [mm.rs, mm.spa, mm.ws].into_iter().flatten().collect();
        if v.len() == 3 {
            let lo = v.iter().cloned().fold(f64::MAX, f64::min);
            est.push(v.iter().sum::<f64>() / 3.);
            if lo > crate::thresholds::LSB_PAYLOAD && mm.flat < 0.5 {
                flagged += 1;
            }
        }
        if let Some(msg) = crate::trial::scan(px) {
            let mut msg = msg;
            msg.title = format!("{} in a frame", msg.title);
            msg.recipe = None;
            f.push(msg);
            break;
        }
    }
    m.insert("frames".into(), json!({"checked": frames.len(), "flagged": flagged, "estimates": est}));
    if flagged * 2 > frames.len() && flagged > 0 {
        let mean = est.iter().sum::<f64>() / est.len().max(1) as f64;
        f.push(Finding::new("warning", "frames", format!("LSB hiding in {flagged} of {} frames checked", frames.len()), format!("RS, SPA and WS agree that about {:.0}% of the colour values carry data in the lossless frames.", mean * 100.), 0.85).payload(mean, "share of colour values"));
    } else if !frames.is_empty() {
        f.push(Finding::new("info", "frames", format!("{} lossless frames: nothing found", frames.len()), "LSB tests on decoded keyframes.", 0.));
    }
}
