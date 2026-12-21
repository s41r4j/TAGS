//! The library's image vectors, held in memory for the searches that compare every item:
//! search by meaning, *Looks similar*, learned tags and best shots.
//!
//! Each analysed item has one SigLIP 2 vector (768 numbers, stored as int8), and each analysed
//! video also one per frame the AI looked at. Comparing a query with 100,000 of them is a few
//! tens of milliseconds of integer arithmetic; reading them from SQLite every time took 200 ms.
//! Append freshly analysed vectors in place when there are no concurrent readers.
//! Replacements, removals and reappearing files require a fresh snapshot.
use crate::{fingerprint, worker::State};
use anyhow::Result;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::sync::Arc;
#[cfg(test)]
use std::time::Instant;

pub const DIM: usize = 768;

pub struct Index {
    gen: u64,
    pub hashes: Vec<String>,
    pub video: Vec<bool>,
    /// Perceptual hash of the picture (images) or of each sampled frame (videos).
    phash: Vec<Vec<u64>>,
    vecs: Vec<i8>,
    inv: Vec<f32>,
    /// Per-frame vectors of videos: the item they belong to, the moment, the vector.
    f_item: Vec<u32>,
    f_time: Vec<f32>,
    f_vecs: Vec<i8>,
    f_inv: Vec<f32>,
}


fn hex64(s: &str) -> Option<u64> {
    (s.len() == 16).then(|| u64::from_str_radix(s, 16).ok()).flatten()
}

fn inv_norm(v: &[i8]) -> f32 {
    let n: i32 = v.iter().map(|&x| x as i32 * x as i32).sum();
    if n == 0 {
        0.
    } else {
        1. / (n as f32).sqrt()
    }
}

impl Index {
    fn build(c: &Connection, gen: u64, since: Option<u64>) -> Result<Self> {
        let mut ix = Index {
            gen,
            hashes: vec![],
            video: vec![],
            phash: vec![],
            vecs: vec![],
            inv: vec![],
            f_item: vec![],
            f_time: vec![],
            f_vecs: vec![],
            f_inv: vec![],
        };
        let filter = since.map(|seq| format!(" AND hash IN (SELECT hash FROM vector_changes WHERE seq>{seq})")).unwrap_or_default();
        let mut s = c.prepare(&format!(
            "SELECT hash, kind, COALESCE(phash,''), COALESCE(frame_hashes,'[]'), embedding FROM assets
             WHERE copies>0 AND ai_state='done' AND length(embedding)=768{filter}",
        ))?;
        let mut rows = s.query([])?;
        let mut at = std::collections::HashMap::new();
        while let Some(r) = rows.next()? {
            let hash: String = r.get(0)?;
            let video = r.get::<_, String>(1)? == "video";
            let ph: String = r.get(2)?;
            let frames: Vec<String> = serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default();
            let e: Vec<u8> = r.get(4)?;
            let v: Vec<i8> = e.iter().map(|&b| b as i8).collect();
            let hashes = if video && !frames.is_empty() {
                frames.iter().filter_map(|f| hex64(f)).collect()
            } else {
                hex64(&ph).into_iter().collect()
            };
            at.insert(hash.clone(), ix.hashes.len() as u32);
            ix.inv.push(inv_norm(&v));
            ix.vecs.extend(v);
            ix.hashes.push(hash);
            ix.video.push(video);
            ix.phash.push(hashes);
        }
        drop(rows);
        let mut s = c.prepare(&format!("SELECT hash, t, embedding FROM frame_vecs WHERE length(embedding)=768{filter}"))?;
        let mut rows = s.query([])?;
        while let Some(r) = rows.next()? {
            let Some(&i) = at.get(&r.get::<_, String>(0)?) else { continue };
            let e: Vec<u8> = r.get(2)?;
            let v: Vec<i8> = e.iter().map(|&b| b as i8).collect();
            ix.f_item.push(i);
            ix.f_time.push(r.get::<_, f64>(1)? as f32);
            ix.f_inv.push(inv_norm(&v));
            ix.f_vecs.extend(v);
        }
        Ok(ix)
    }

    pub fn len(&self) -> usize {
        self.hashes.len()
    }

    pub fn position(&self, hash: &str) -> Option<usize> {
        self.hashes.iter().position(|h| h == hash)
    }

    pub fn vector(&self, i: usize) -> &[i8] {
        &self.vecs[i * DIM..(i + 1) * DIM]
    }

    /// Unit-length float copy of item `i`'s vector.
    pub fn unit(&self, i: usize) -> Vec<f32> {
        self.vector(i).iter().map(|&x| x as f32 * self.inv[i]).collect()
    }

    /// Cosine of a unit query with every item, and for videos the best frame (cosine, time).
    /// A video's score is the better of its average and its best frame, so a clip matches the
    /// moment that shows what was asked for.
    pub fn scores(&self, q: &[f32]) -> (Vec<f32>, Vec<Option<(f32, f32)>>) {
        let (qi, qs) = quantize(q);
        let mut out = self.item_scores(q);
        let mut best: Vec<Option<(f32, f32)>> = vec![None; self.len()];
        for (k, &i) in self.f_item.iter().enumerate() {
            let s = dot(&qi, &self.f_vecs[k * DIM..(k + 1) * DIM]) as f32 * qs * self.f_inv[k];
            let b = &mut best[i as usize];
            if b.is_none_or(|(x, _)| s > x) {
                *b = Some((s, self.f_time[k]));
            }
        }
        for (i, b) in best.iter().enumerate() {
            if let Some((s, _)) = b {
                out[i] = out[i].max(*s);
            }
        }
        (out, best)
    }

    /// Items that look like item `i`: near-identical pictures (perceptual hash within 12 bits,
    /// for videos averaged over their frames) or close in meaning (cosine 0.75 or more).
    pub fn similar(&self, i: usize, limit: usize) -> Vec<Value> {
        let q = self.unit(i);
        let scores = self.item_scores(&q);
        let mine = &self.phash[i];
        let mut out: Vec<(f32, Value)> = vec![];
        for j in 0..self.len() {
            if j == i || self.video[j] != self.video[i] {
                continue;
            }
            let d = hamming(mine, &self.phash[j], self.video[i]);
            let sim = scores[j];
            if d.is_some_and(|x| x <= 12) || sim >= 0.75 {
                let rank = d.map(|x| 1. - x as f32 / 64.).unwrap_or(0.).max(sim);
                out.push((rank, json!({"hash": self.hashes[j], "hamming": d, "semantic": sim, "score": rank})));
            }
        }
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        out.into_iter().take(limit).map(|x| x.1).collect()
    }

    /// Cosine with the items' own vectors only (no frames).
    pub fn item_scores(&self, q: &[f32]) -> Vec<f32> {
        let (qi, qs) = quantize(q);
        (0..self.len()).map(|i| dot(&qi, self.vector(i)) as f32 * qs * self.inv[i]).collect()
    }
}

/// Perceptual-hash distance between two items: for pictures the one hash, for videos the
/// average over this video's frames of the closest frame of the other.
fn hamming(a: &[u64], b: &[u64], video: bool) -> Option<u32> {
    if a.is_empty() || b.is_empty() {
        return None;
    }
    if !video {
        return Some((a[0] ^ b[0]).count_ones());
    }
    let d: Vec<u32> = a.iter().map(|x| b.iter().map(|y| (x ^ y).count_ones()).min().unwrap_or(64)).collect();
    Some(d.iter().sum::<u32>() / d.len() as u32)
}

/// A unit float vector as int8 and the scale that turns int8 dot products back into cosines.
fn quantize(q: &[f32]) -> (Vec<i8>, f32) {
    let m = q.iter().fold(0f32, |a, b| a.max(b.abs())).max(1e-9);
    (q.iter().map(|x| (x / m * 127.).round() as i8).collect(), m / 127.)
}

#[inline]
fn dot(a: &[i8], b: &[i8]) -> i32 {
    // Chunks of 16 keep the sums in i32 lanes the compiler vectorises.
    let mut s = 0i32;
    for (x, y) in a.chunks_exact(16).zip(b.chunks_exact(16)) {
        let mut t = 0i32;
        for k in 0..16 {
            t += x[k] as i32 * y[k] as i32;
        }
        s += t;
    }
    s
}

/// Read both item and frame vectors from a single SQLite snapshot.
pub fn get(st: &State, c: &Connection) -> Result<Arc<Index>> {
    let mut slot = st.vectors.lock().unwrap();
    let snapshot = c.is_autocommit().then(|| c.unchecked_transaction()).transpose()?;
    let gen: u64 = c
        .prepare_cached("SELECT coalesce(max(seq),0) FROM vector_changes")?
        .query_row([], |r| r.get(0))?;
    if let Some(index) = slot.as_mut() {
        if index.gen == gen {
            return Ok(index.clone());
        }
        if let Some(ix) = Arc::get_mut(index) {
            let rebuild: bool = c
                .prepare_cached("SELECT EXISTS(SELECT 1 FROM vector_changes WHERE seq>?1 AND rebuild)")?
                .query_row([ix.gen], |r| r.get(0))?;
            if !rebuild && gen > ix.gen {
                let delta = Index::build(c, gen, Some(ix.gen))?;
                let offset = ix.len() as u32;
                ix.hashes.extend(delta.hashes);
                ix.video.extend(delta.video);
                ix.phash.extend(delta.phash);
                ix.vecs.extend(delta.vecs);
                ix.inv.extend(delta.inv);
                ix.f_item.extend(delta.f_item.into_iter().map(|i| i + offset));
                ix.f_vecs.extend(delta.f_vecs);
                ix.f_time.extend(delta.f_time);
                ix.f_inv.extend(delta.f_inv);
                ix.gen = gen;
                return Ok(index.clone());
            }
        }
    }
    let ix = Arc::new(Index::build(c, gen, None)?);
    drop(snapshot);
    *slot = Some(ix.clone());
    Ok(ix)
}

/// Store a video's per-frame vectors (replacing earlier ones).
pub fn save_frames(c: &Connection, h: &str, frames: &[(f64, Vec<f32>)]) -> Result<()> {
    c.execute("DELETE FROM frame_vecs WHERE hash=?1", [h])?;
    for (t, v) in frames {
        c.execute(
            "INSERT OR REPLACE INTO frame_vecs(hash, t, embedding) VALUES (?1, ?2, ?3)",
            rusqlite::params![h, t, fingerprint::compact(v)],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn int8_scores_match_float_cosines() {
        let a: Vec<f32> = (0..DIM).map(|i| ((i * 37 % 101) as f32 - 50.) / 50.).collect();
        let b: Vec<f32> = (0..DIM).map(|i| ((i * 53 % 89) as f32 - 44.) / 44.).collect();
        let n = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
        let (an, bn) = (n(&a), n(&b));
        let a: Vec<f32> = a.iter().map(|x| x / an).collect();
        let b: Vec<f32> = b.iter().map(|x| x / bn).collect();
        let exact: f32 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
        let stored: Vec<i8> = fingerprint::compact(&b).iter().map(|&x| x as i8).collect();
        let (qi, qs) = quantize(&a);
        let approx = dot(&qi, &stored) as f32 * qs * inv_norm(&stored);
        assert!((exact - approx).abs() < 0.01, "{exact} vs {approx}");
    }
    #[test]
    fn video_distance_uses_closest_frames() {
        assert_eq!(hamming(&[0b1111], &[0b0000, 0b1110], true), Some(1));
        assert_eq!(hamming(&[0b1111], &[0b0000], false), Some(4));
        assert_eq!(hamming(&[], &[1], false), None);
    }

    /// `cargo test --release bench_100k -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_100k() {
        let n = 100_000;
        let mut x = 12345u32;
        let mut rnd = || { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x };
        let vecs: Vec<i8> = (0..n * 768).map(|_| (rnd() % 255) as i8).collect();
        let inv = (0..n).map(|i| inv_norm(&vecs[i * 768..i * 768 + 768])).collect();
        let ix = Index {
            gen: 0,
            hashes: (0..n).map(|i| format!("{i:064x}")).collect(),
            video: vec![false; n],
            phash: (0..n).map(|_| vec![rnd() as u64 | ((rnd() as u64) << 32)]).collect(),
            vecs,
            inv,
            f_item: vec![],
            f_time: vec![],
            f_vecs: vec![],
            f_inv: vec![],
        };
        let t = Instant::now();
        for i in 0..20 {
            std::hint::black_box(ix.similar(i * 997, 100));
        }
        println!("Looks similar on 100,000 items: {:.1} ms", t.elapsed().as_secs_f64() * 1000. / 20.);
    }
}
