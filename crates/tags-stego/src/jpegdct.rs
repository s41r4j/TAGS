//! A JPEG decoder that stops at the quantised DCT coefficients: what JPEG steganography
//! (JSteg, F5, OutGuess, steghide, J-UNIWARD…) changes. Baseline and progressive Huffman
//! JPEGs; arithmetic-coded, lossless and hierarchical ones are refused.

/// Zigzag position → natural (row-major) position in the 8×8 block.
pub const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

pub struct Component {
    pub id: u8,
    pub h: usize,
    pub v: usize,
    pub tq: usize,
    /// Blocks per row and column, padded to whole MCUs.
    pub bw: usize,
    pub bh: usize,
    /// Blocks that hold picture (not padding).
    pub used_w: usize,
    pub used_h: usize,
    /// Coefficients in natural order, 64 per block, blocks in raster order.
    pub coef: Vec<i16>,
}
pub struct Jpeg {
    pub width: usize,
    pub height: usize,
    pub progressive: bool,
    /// Quantisation tables in natural order.
    pub qt: [[u16; 64]; 4],
    pub comps: Vec<Component>,
    /// Blocks in the order the file stores them (MCU order for baseline), as (component,
    /// block index): the order sequential embedders like JSteg use.
    pub order: Vec<(u8, u32)>,
}

#[derive(Default, Clone)]
struct Huff {
    // Canonical Huffman decoding: for each length, the largest code and the index of its first value.
    maxcode: [i32; 18],
    valptr: [i32; 17],
    mincode: [i32; 17],
    vals: Vec<u8>,
    // 9-bit lookup: (length, value) for short codes.
    fast: Vec<(u8, u8)>,
}
impl Huff {
    fn new(counts: &[u8; 16], vals: &[u8]) -> Self {
        let mut h = Huff { vals: vals.to_vec(), fast: vec![(0, 0); 512], ..Default::default() };
        let mut code = 0i32;
        let mut k = 0i32;
        for l in 1..=16 {
            let n = counts[l - 1] as i32;
            if n > 0 {
                h.valptr[l] = k;
                h.mincode[l] = code;
                code += n;
                k += n;
                h.maxcode[l] = code - 1;
            } else {
                h.maxcode[l] = -1;
            }
            code <<= 1;
        }
        h.maxcode[17] = i32::MAX;
        // Fast table.
        let mut code = 0u32;
        let mut k = 0usize;
        for l in 1..=9usize {
            for _ in 0..counts[l - 1] {
                let shift = 9 - l;
                for fill in 0..(1u32 << shift) {
                    h.fast[((code << shift) | fill) as usize] = (l as u8, vals.get(k).copied().unwrap_or(0));
                }
                code += 1;
                k += 1;
            }
            code <<= 1;
        }
        h
    }
}

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    acc: u64,
    n: u32,
    marker: bool,
}
impl<'a> Bits<'a> {
    fn new(d: &'a [u8], pos: usize) -> Self {
        Bits { d, pos, acc: 0, n: 0, marker: false }
    }
    #[inline]
    fn fill(&mut self) {
        while self.n <= 56 {
            let mut b = 0u8;
            if !self.marker && self.pos < self.d.len() {
                b = self.d[self.pos];
                if b == 0xFF {
                    let nx = self.d.get(self.pos + 1).copied().unwrap_or(0);
                    if nx == 0 {
                        self.pos += 2;
                    } else {
                        // A marker: feed zeros from here on.
                        self.marker = true;
                        b = 0;
                    }
                } else {
                    self.pos += 1;
                }
            }
            self.acc |= (b as u64) << (56 - self.n);
            self.n += 8;
        }
    }
    #[inline]
    fn peek(&mut self, k: u32) -> u32 {
        if self.n < k {
            self.fill();
        }
        (self.acc >> (64 - k)) as u32
    }
    #[inline]
    fn skip(&mut self, k: u32) {
        self.acc <<= k;
        self.n -= k;
    }
    #[inline]
    fn get(&mut self, k: u32) -> u32 {
        if k == 0 {
            return 0;
        }
        let v = self.peek(k);
        self.skip(k);
        v
    }
    #[inline]
    fn bit(&mut self) -> bool {
        self.get(1) == 1
    }
    fn decode(&mut self, h: &Huff) -> Result<u8, &'static str> {
        let p = self.peek(16);
        let (l, v) = h.fast[(p >> 7) as usize];
        if l > 0 {
            self.skip(l as u32);
            return Ok(v);
        }
        for l in 10..=16usize {
            let code = (p >> (16 - l)) as i32;
            if code <= h.maxcode[l] {
                self.skip(l as u32);
                let i = h.valptr[l] + code - h.mincode[l];
                return h.vals.get(i as usize).copied().ok_or("bad Huffman code");
            }
        }
        Err("bad Huffman code")
    }
    #[inline]
    fn receive_extend(&mut self, s: u32) -> i32 {
        if s == 0 {
            return 0;
        }
        let v = self.get(s) as i32;
        if v < (1 << (s - 1)) {
            v - (1 << s) + 1
        } else {
            v
        }
    }
    /// At a restart marker: drop leftover bits and step over RSTn.
    fn restart(&mut self) {
        // Bytes already pulled into the accumulator beyond the current bit are discarded
        // by rewinding to the marker, which `fill` stopped at.
        self.acc = 0;
        self.n = 0;
        if self.marker {
            self.marker = false;
        }
        while self.pos + 1 < self.d.len() {
            if self.d[self.pos] == 0xFF && (0xD0..=0xD7).contains(&self.d[self.pos + 1]) {
                self.pos += 2;
                return;
            }
            if self.d[self.pos] == 0xFF && self.d[self.pos + 1] != 0 && self.d[self.pos + 1] != 0xFF {
                return;
            }
            self.pos += 1;
        }
    }
    /// The byte position after the scan's data (the next marker).
    fn end(&self) -> usize {
        let mut p = self.pos;
        while p + 1 < self.d.len() {
            if self.d[p] == 0xFF && self.d[p + 1] != 0 && !(0xD0..=0xD7).contains(&self.d[p + 1]) {
                return p;
            }
            p += 1;
        }
        self.d.len()
    }
}

/// Decodes the coefficients of a JPEG. Errors name what isn't supported.
pub fn decode(b: &[u8]) -> Result<Jpeg, &'static str> {
    if !b.starts_with(&[0xFF, 0xD8]) {
        return Err("not a JPEG");
    }
    let mut qt = [[1u16; 64]; 4];
    let mut dc: [Option<Huff>; 4] = Default::default();
    let mut ac: [Option<Huff>; 4] = Default::default();
    let mut jp: Option<Jpeg> = None;
    let (mut hmax, mut vmax) = (1, 1);
    let mut ri = 0usize;
    let mut eobrun: u32;
    let mut i = 2;
    let mut first_scan = true;
    while i + 4 <= b.len() {
        if b[i] != 0xFF {
            i += 1;
            continue;
        }
        let m = b[i + 1];
        if m == 0xFF {
            i += 1;
            continue;
        }
        if m == 0xD9 {
            break;
        }
        if (0xD0..=0xD7).contains(&m) || m == 0x01 || m == 0 {
            i += 2;
            continue;
        }
        let len = crate::util::be16(b, i + 2) as usize;
        let seg = b.get(i + 4..i + 2 + len).ok_or("truncated")?;
        match m {
            0xDB => {
                let mut p = 0;
                while p < seg.len() {
                    let (pq, tq) = (seg[p] >> 4, (seg[p] & 3) as usize);
                    p += 1;
                    for k in 0..64 {
                        let v = if pq == 0 { *seg.get(p + k).ok_or("bad DQT")? as u16 } else { crate::util::be16(seg, p + 2 * k) };
                        qt[tq][ZIGZAG[k]] = v.max(1);
                    }
                    p += if pq == 0 { 64 } else { 128 };
                }
            }
            0xC4 => {
                let mut p = 0;
                while p + 17 <= seg.len() {
                    let (tc, th) = (seg[p] >> 4, (seg[p] & 3) as usize);
                    let counts: [u8; 16] = seg[p + 1..p + 17].try_into().unwrap();
                    let n: usize = counts.iter().map(|c| *c as usize).sum();
                    let vals = seg.get(p + 17..p + 17 + n).ok_or("bad DHT")?;
                    let h = Huff::new(&counts, vals);
                    if tc == 0 {
                        dc[th] = Some(h);
                    } else {
                        ac[th] = Some(h);
                    }
                    p += 17 + n;
                }
            }
            0xDD => ri = crate::util::be16(seg, 0) as usize,
            0xC0..=0xC2 => {
                let height = crate::util::be16(seg, 1) as usize;
                let width = crate::util::be16(seg, 3) as usize;
                let nc = *seg.get(5).ok_or("bad SOF")? as usize;
                if width == 0 || height == 0 || nc == 0 || nc > 4 {
                    return Err("unsupported frame");
                }
                if width * height > 120_000_000 {
                    return Err("too large");
                }
                let mut comps = vec![];
                for k in 0..nc {
                    let o = 6 + 3 * k;
                    let s = seg.get(o..o + 3).ok_or("bad SOF")?;
                    let (h, v) = ((s[1] >> 4) as usize, (s[1] & 15) as usize);
                    if !(1..=4).contains(&h) || !(1..=4).contains(&v) {
                        return Err("bad sampling");
                    }
                    comps.push(Component { id: s[0], h, v, tq: (s[2] & 3) as usize, bw: 0, bh: 0, used_w: 0, used_h: 0, coef: vec![] });
                }
                hmax = comps.iter().map(|c| c.h).max().unwrap();
                vmax = comps.iter().map(|c| c.v).max().unwrap();
                let (mcux, mcuy) = (width.div_ceil(8 * hmax), height.div_ceil(8 * vmax));
                for c in &mut comps {
                    c.bw = mcux * c.h;
                    c.bh = mcuy * c.v;
                    c.used_w = (width * c.h).div_ceil(hmax).div_ceil(8);
                    c.used_h = (height * c.v).div_ceil(vmax).div_ceil(8);
                    c.coef = vec![0; c.bw * c.bh * 64];
                }
                jp = Some(Jpeg { width, height, progressive: m == 0xC2, qt, comps, order: vec![] });
            }
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => return Err("arithmetic-coded, lossless or hierarchical JPEG"),
            0xDA => {
                let j = jp.as_mut().ok_or("scan before frame")?;
                j.qt = qt;
                let ns = seg[0] as usize;
                let mut sc = vec![];
                for k in 0..ns {
                    let id = seg[1 + 2 * k];
                    let t = seg[2 + 2 * k];
                    let ci = j.comps.iter().position(|c| c.id == id).ok_or("bad scan component")?;
                    sc.push((ci, (t >> 4) as usize & 3, (t & 15) as usize & 3));
                }
                let o = 1 + 2 * ns;
                let (ss, se, ah, al) = (seg[o] as usize, seg[o + 1] as usize, (seg[o + 2] >> 4) as u32, (seg[o + 2] & 15) as u32);
                if se > 63 || ss > se {
                    return Err("bad spectral selection");
                }
                let mut bits = Bits::new(b, i + 2 + len);
                let mut pred = [0i32; 4];
                eobrun = 0;
                let record = first_scan || !j.progressive;
                first_scan = false;
                let interleaved = sc.len() > 1;
                // MCU geometry for this scan.
                let (mcux, mcuy) = if interleaved {
                    (j.width.div_ceil(8 * hmax), j.height.div_ceil(8 * vmax))
                } else {
                    let c = &j.comps[sc[0].0];
                    (c.used_w, c.used_h)
                };
                let total = mcux * mcuy;
                for mcu in 0..total {
                    if ri > 0 && mcu > 0 && mcu % ri == 0 {
                        bits.restart();
                        pred = [0; 4];
                        eobrun = 0;
                    }
                    let (mx, my) = (mcu % mcux, mcu / mcux);
                    for &(ci, td, ta) in &sc {
                        let (ch, cv) = if interleaved { (j.comps[ci].h, j.comps[ci].v) } else { (1, 1) };
                        for v in 0..cv {
                            for h in 0..ch {
                                let (bx, by) = (mx * ch + h, my * cv + v);
                                let c = &mut j.comps[ci];
                                let bi = by * c.bw + bx;
                                let blk = &mut c.coef[bi * 64..bi * 64 + 64];
                                if record {
                                    j.order.push((ci as u8, bi as u32));
                                }
                                if !j.progressive {
                                    let d = dc[td].as_ref().ok_or("missing DC table")?;
                                    let a = ac[ta].as_ref().ok_or("missing AC table")?;
                                    let t = bits.decode(d)? as u32;
                                    pred[ci] += bits.receive_extend(t);
                                    blk[0] = pred[ci] as i16;
                                    let mut k = 1;
                                    while k < 64 {
                                        let rs = bits.decode(a)?;
                                        let (r, s) = ((rs >> 4) as usize, (rs & 15) as u32);
                                        if s == 0 {
                                            if r == 15 {
                                                k += 16;
                                                continue;
                                            }
                                            break;
                                        }
                                        k += r;
                                        if k > 63 {
                                            return Err("bad AC run");
                                        }
                                        blk[ZIGZAG[k]] = bits.receive_extend(s) as i16;
                                        k += 1;
                                    }
                                } else if ss == 0 {
                                    // DC scans (interleaved allowed).
                                    if ah == 0 {
                                        let d = dc[td].as_ref().ok_or("missing DC table")?;
                                        let t = bits.decode(d)? as u32;
                                        pred[ci] += bits.receive_extend(t);
                                        blk[0] = (pred[ci] << al) as i16;
                                    } else if bits.bit() {
                                        blk[0] |= 1 << al;
                                    }
                                } else if ah == 0 {
                                    // AC first pass.
                                    if eobrun > 0 {
                                        eobrun -= 1;
                                        continue;
                                    }
                                    let a = ac[ta].as_ref().ok_or("missing AC table")?;
                                    let mut k = ss;
                                    while k <= se {
                                        let rs = bits.decode(a)?;
                                        let (r, s) = ((rs >> 4) as u32, (rs & 15) as u32);
                                        if s == 0 {
                                            if r < 15 {
                                                eobrun = (1 << r) - 1;
                                                if r > 0 {
                                                    eobrun += bits.get(r);
                                                }
                                                break;
                                            }
                                            k += 16;
                                            continue;
                                        }
                                        k += r as usize;
                                        if k > 63 {
                                            return Err("bad AC run");
                                        }
                                        blk[ZIGZAG[k]] = (bits.receive_extend(s) * (1 << al)) as i16;
                                        k += 1;
                                    }
                                } else {
                                    // AC refinement (libjpeg's decode_mcu_AC_refine).
                                    let a = ac[ta].as_ref().ok_or("missing AC table")?;
                                    let p1 = 1i16 << al;
                                    let m1 = -1i16 << al;
                                    let mut k = ss;
                                    if eobrun == 0 {
                                        while k <= se {
                                            let rs = bits.decode(a)?;
                                            let mut r = (rs >> 4) as i32;
                                            let s0 = (rs & 15) as u32;
                                            let mut s = 0i16;
                                            if s0 != 0 {
                                                s = if bits.bit() { p1 } else { m1 };
                                            } else if r != 15 {
                                                eobrun = 1 << r;
                                                if r > 0 {
                                                    eobrun += bits.get(r as u32);
                                                }
                                                break;
                                            }
                                            loop {
                                                let z = &mut blk[ZIGZAG[k]];
                                                if *z != 0 {
                                                    if bits.bit() && (*z & p1) == 0 {
                                                        *z += if *z >= 0 { p1 } else { m1 };
                                                    }
                                                } else {
                                                    r -= 1;
                                                    if r < 0 {
                                                        break;
                                                    }
                                                }
                                                k += 1;
                                                if k > se {
                                                    break;
                                                }
                                            }
                                            if s != 0 {
                                                if k > 63 {
                                                    return Err("bad refinement");
                                                }
                                                blk[ZIGZAG[k]] = s;
                                            }
                                            k += 1;
                                        }
                                    }
                                    if eobrun > 0 {
                                        while k <= se {
                                            let z = &mut blk[ZIGZAG[k]];
                                            if *z != 0 && bits.bit() && (*z & p1) == 0 {
                                                *z += if *z >= 0 { p1 } else { m1 };
                                            }
                                            k += 1;
                                        }
                                        eobrun -= 1;
                                    }
                                }
                            }
                        }
                    }
                }
                i = bits.end();
                continue;
            }
            _ => {}
        }
        i += 2 + len;
    }
    let j = jp.ok_or("no frame")?;
    if j.comps.iter().all(|c| c.coef.iter().all(|v| *v == 0)) {
        return Err("no picture data");
    }
    Ok(j)
}

impl Jpeg {
    /// AC coefficients of every used block of every component, in the file's block order.
    pub fn ac_in_order(&self) -> Vec<i16> {
        let mut v = Vec::with_capacity(self.order.len() * 63);
        for &(ci, bi) in &self.order {
            let c = &self.comps[ci as usize];
            let (bx, by) = (bi as usize % c.bw, bi as usize / c.bw);
            if bx >= c.used_w || by >= c.used_h {
                continue;
            }
            let b = &c.coef[bi as usize * 64..bi as usize * 64 + 64];
            for k in 1..64 {
                v.push(b[ZIGZAG[k]]);
            }
        }
        v
    }
    /// IJG quality whose scaled standard table matches the luminance table exactly, if any;
    /// otherwise the nearest one and false.
    pub fn quality(&self) -> (u32, bool) {
        const STD: [u16; 64] = [
            16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104,
            113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
        ];
        let q = &self.qt[self.comps[0].tq];
        let mut best = (0u32, f64::MAX);
        for quality in 1..=100u32 {
            let s = if quality < 50 { 5000 / quality } else { 200 - 2 * quality };
            let err: f64 = (0..64)
                .map(|k| {
                    let t = ((STD[k] as u32 * s + 50) / 100).clamp(1, 255) as f64;
                    (t - q[k] as f64).abs()
                })
                .sum();
            if err < best.1 {
                best = (quality, err);
            }
        }
        (best.0, best.1 == 0.)
    }
}

#[cfg(test)]
mod tests {
    /// Prints a checksum of each component's coefficients, to compare with libjpeg (through
    /// Python's jpeglib): TAGS_JPEGS=list.txt cargo test -p tags-stego --release dct_dump -- --ignored --nocapture
    #[test]
    #[ignore]
    fn dct_dump() {
        let list = std::fs::read_to_string(std::env::var("TAGS_JPEGS").unwrap()).unwrap();
        for p in list.lines() {
            let b = std::fs::read(p).unwrap();
            match super::decode(&b) {
                Ok(j) => {
                    let mut out = vec![];
                    for c in &j.comps {
                        let mut h: u64 = 0;
                        let mut i: u64 = 0;
                        for by in 0..c.used_h {
                            for bx in 0..c.used_w {
                                let bi = by * c.bw + bx;
                                for k in 0..64 {
                                    i += 1;
                                    h = h.wrapping_add(i.wrapping_mul(c.coef[bi * 64 + k] as i64 as u64));
                                }
                            }
                        }
                        out.push(format!("{}x{}:{}", c.used_h, c.used_w, h));
                    }
                    println!("{p}\t{}", out.join(" "));
                }
                Err(e) => println!("{p}\tERR {e}"),
            }
        }
    }
}
