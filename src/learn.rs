//! Tags Tags learns from you. Give five or more photos your own tag ("my car", "grandma's
//! house", "the red bike") and Tags finds the others that look the same, tagged as *learned*.
//! Confirm one and it becomes your tag; remove one and it's a counter-example: either way the
//! next round learns from it.
//!
//! Each tag is a small linear model over the SigLIP 2 vector every analysed photo already has
//! (768 weights, a few KB), trained in milliseconds: your photos with the tag against the ones
//! you took it off and a sample of the rest of the library. It runs again when you change a
//! tag's photos and when new photos have been analysed.
use crate::{vindex::Index, vocab};
use anyhow::Result;
use rusqlite::{params, Connection};
use std::collections::{HashMap, HashSet};

/// Photos a tag needs before Tags learns it.
pub const MIN_EXAMPLES: usize = 5;
/// Most learned photos per tag, so one vague tag can't take over the library.
const MAX_FOUND: usize = 2000;

/// Tags the built-in AI already gives (it knows those better than a handful of examples can).
fn built_in(name: &str) -> bool {
    let n = name.to_lowercase();
    vocab::LABELS.iter().chain(vocab::PEOPLE_DETAILS).any(|l| l.to_lowercase() == n)
}

pub struct Model {
    w: Vec<f32>,
    b: f32,
    /// Learned photos must score above this.
    threshold: f32,
}
impl Model {
    pub fn score(&self, x: &[f32]) -> f32 {
        1. / (1. + (-(dot(&self.w, x) + self.b)).exp())
    }
}
fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Logistic regression with class weights and L2, by gradient descent on unit vectors.
/// `neg_strong` are photos the user took the tag off (they count three times); `neg` is a
/// sample of the library, which may hold untagged positives, so it counts less in total than
/// the examples do.
pub fn train(pos: &[Vec<f32>], neg_strong: &[Vec<f32>], neg: &[Vec<f32>]) -> Option<Model> {
    if pos.len() < MIN_EXAMPLES || neg.len() + neg_strong.len() < 20 {
        return None;
    }
    let d = pos[0].len();
    let wp = 1. / pos.len() as f32;
    let ws = 3. / (pos.len().max(neg_strong.len())) as f32;
    let wn = 1. / neg.len().max(1) as f32;
    let data: Vec<(&[f32], f32, f32)> = pos
        .iter()
        .map(|x| (x.as_slice(), 1., wp))
        .chain(neg_strong.iter().map(|x| (x.as_slice(), 0., ws)))
        .chain(neg.iter().map(|x| (x.as_slice(), 0., wn)))
        .collect();
    let total: f32 = data.iter().map(|x| x.2).sum();
    let (mut w, mut b) = (vec![0f32; d], 0f32);
    // Unit vectors have small cosines (~0.1), so the weights need a large step.
    let (lr, l2) = (40., 1e-3);
    for _ in 0..300 {
        let mut gw = vec![0f32; d];
        let mut gb = 0.;
        for (x, y, k) in &data {
            let p = 1. / (1. + (-(dot(&w, x) + b)).exp());
            let e = (p - y) * k / total;
            for (g, v) in gw.iter_mut().zip(x.iter()) {
                *g += e * v;
            }
            gb += e;
        }
        for (wi, g) in w.iter_mut().zip(&gw) {
            *wi -= lr * (g + l2 * *wi);
        }
        b -= lr * gb;
    }
    let m = Model { w, b, threshold: 0. };
    // Threshold: above all but 1 in 50 of the library sample, and never above the weakest
    // examples' typical score, or nothing would be found. Measured on 47 concepts in a
    // 1,076-photo library: 2 in 100 found about twice as many as 1 in 200 for a little less
    // precision, and the user confirms or removes them anyway.
    let mut ns: Vec<f32> = neg.iter().chain(neg_strong).map(|x| m.score(x)).collect();
    ns.sort_by(f32::total_cmp);
    let q = ns[((ns.len() as f32 * 0.98) as usize).min(ns.len() - 1)];
    let mut ps: Vec<f32> = pos.iter().map(|x| m.score(x)).collect();
    ps.sort_by(f32::total_cmp);
    let low = ps[ps.len() / 4];
    Some(Model { threshold: q.min(low), ..m })
}

/// Tags that have enough of the user's own examples to learn from.
fn candidates(c: &Connection) -> Result<Vec<String>> {
    let names: Vec<String> = c
        .prepare("SELECT name FROM tags WHERE source='user' GROUP BY name HAVING count(*)>=?1")?
        .query_map([MIN_EXAMPLES as i64], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(names.into_iter().filter(|n| !built_in(n)).collect())
}

/// Learn every tag again from the current examples and tag what each model finds. Returns how
/// many learned tags changed.
pub fn run(c: &Connection, ix: &Index) -> Result<usize> {
    let names = candidates(c)?;
    let at: HashMap<&str, usize> = ix.hashes.iter().enumerate().map(|(i, h)| (h.as_str(), i)).collect();
    let mut changed = 0;
    let tx = c.unchecked_transaction()?;
    // Learned tags for names that no longer qualify go away.
    let stale: Vec<String> = tx
        .prepare("SELECT DISTINCT name FROM tags WHERE source='learned'")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for n in stale.iter().filter(|n| !names.contains(n)) {
        changed += forget(&tx, n)?;
    }
    for name in &names {
        let hashes = |sql: &str| -> Result<HashSet<String>> {
            Ok(tx.prepare(sql)?.query_map([name], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
        };
        let pos_h = hashes("SELECT hash FROM tags WHERE name=?1 AND source='user'")?;
        let rej_h = hashes("SELECT hash FROM rejected_tags WHERE name=?1")?;
        let vec_of = |h: &String| at.get(h.as_str()).map(|&i| ix.unit(i));
        let pos: Vec<Vec<f32>> = pos_h.iter().filter_map(vec_of).collect();
        let strong: Vec<Vec<f32>> = rej_h.iter().filter_map(vec_of).collect();
        // A spread-out, repeatable sample of the rest of the library.
        let step = (ix.len() / 3000).max(1);
        let neg: Vec<Vec<f32>> = (0..ix.len())
            .step_by(step)
            .filter(|&i| !pos_h.contains(&ix.hashes[i]) && !rej_h.contains(&ix.hashes[i]))
            .map(|i| ix.unit(i))
            .collect();
        let Some(m) = train(&pos, &strong, &neg) else {
            changed += forget(&tx, name)?;
            continue;
        };
        let mut found: Vec<(usize, f32)> = (0..ix.len())
            .filter(|&i| !pos_h.contains(&ix.hashes[i]) && !rej_h.contains(&ix.hashes[i]))
            .map(|i| (i, m.score(&ix.unit(i))))
            .filter(|(_, p)| *p >= m.threshold)
            .collect();
        found.sort_by(|a, b| b.1.total_cmp(&a.1));
        found.truncate(MAX_FOUND);
        let before: HashSet<String> = hashes("SELECT hash FROM tags WHERE name=?1 AND source='learned'")?;
        let now: HashSet<String> = found.iter().map(|(i, _)| ix.hashes[*i].clone()).collect();
        tx.execute("DELETE FROM tags WHERE name=?1 AND source='learned'", [name])?;
        for (i, p) in &found {
            tx.execute(
                "INSERT OR REPLACE INTO tags(hash, name, source, confidence) VALUES (?1, ?2, 'learned', ?3)",
                params![ix.hashes[*i], name, p],
            )?;
        }
        for h in before.symmetric_difference(&now) {
            crate::db::refresh(&tx, h)?;
            changed += 1;
        }
    }
    tx.commit()?;
    Ok(changed)
}

fn forget(c: &Connection, name: &str) -> Result<usize> {
    let hs: Vec<String> = c
        .prepare("SELECT hash FROM tags WHERE name=?1 AND source='learned'")?
        .query_map([name], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    c.execute("DELETE FROM tags WHERE name=?1 AND source='learned'", [name])?;
    for h in &hs {
        crate::db::refresh(c, h)?;
    }
    Ok(hs.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// On a copy of an analysed library (TAGS_PROBE_DATA): tag K photos of each AI tag in
    /// TAGS_PROBE as the user's own under another name, learn, and compare what's found with
    /// the AI's tag. `cargo test --release probe_learn -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn probe_learn() {
        let data = std::path::PathBuf::from(std::env::var("TAGS_PROBE_DATA").unwrap());
        let k: usize = std::env::var("TAGS_PROBE_K").ok().and_then(|x| x.parse().ok()).unwrap_or(6);
        let c = crate::db::open(&data).unwrap();
        crate::db::init(&c).unwrap();
        let st = crate::worker::State::new(data.clone(), data.clone(), crate::config::Config::default());
        let ix = crate::vindex::get(&st, &c).unwrap();
        for concept in std::env::var("TAGS_PROBE").unwrap().lines() {
            let truth: Vec<String> = c.prepare("SELECT hash FROM tags WHERE name=?1 AND source='ai' ORDER BY hash").unwrap()
                .query_map([concept], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect();
            let name = format!("zz {concept}");
            c.execute("DELETE FROM tags WHERE name=?1", [&name]).unwrap();
            for h in truth.iter().step_by((truth.len() / k).max(1)).take(k) {
                crate::db::tag(&c, h, &name, "user", 1.).unwrap();
            }
            run(&c, &ix).unwrap();
            let found: HashSet<String> = c.prepare("SELECT hash FROM tags WHERE name=?1 AND source='learned'").unwrap()
                .query_map([&name], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect();
            let truth: HashSet<String> = truth.into_iter().collect();
            let hit = found.iter().filter(|h| truth.contains(*h)).count();
            println!("{concept:16} AI-tagged {:>3}  found {:>3}  of which AI agrees {:>3} (precision {:.2}, recall {:.2})",
                truth.len(), found.len(), hit, hit as f32 / found.len().max(1) as f32, hit as f32 / (truth.len() - k).max(1) as f32);
            c.execute("DELETE FROM tags WHERE name=?1", [&name]).unwrap();
        }
    }
    fn unit(seed: u32, center: &[f32], spread: f32) -> Vec<f32> {
        let mut x = seed.wrapping_mul(2654435761);
        let v: Vec<f32> = center
            .iter()
            .map(|c| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                c + spread * ((x % 2000) as f32 / 1000. - 1.)
            })
            .collect();
        let n = v.iter().map(|a| a * a).sum::<f32>().sqrt();
        v.into_iter().map(|a| a / n).collect()
    }
    #[test]
    fn learns_a_concept_from_a_few_examples() {
        let d = 64;
        let base: Vec<f32> = (0..d).map(|i| ((i * 7 % 13) as f32 - 6.) / 6.).collect();
        let concept: Vec<f32> = base.iter().enumerate().map(|(i, b)| b + if i % 5 == 0 { 1.5 } else { 0. }).collect();
        let pos: Vec<_> = (0..6).map(|s| unit(s, &concept, 0.6)).collect();
        let neg: Vec<_> = (100..400).map(|s| unit(s, &base, 0.6)).collect();
        let m = train(&pos, &[], &neg).unwrap();
        let hits = (1000..1100).filter(|&s| m.score(&unit(s, &concept, 0.6)) >= m.threshold).count();
        let false_hits = (2000..2300).filter(|&s| m.score(&unit(s, &base, 0.6)) >= m.threshold).count();
        assert!(hits >= 60, "found {hits} of 100");
        assert!(false_hits <= 6, "{false_hits} of 300 wrongly");
        assert!(train(&pos[..4], &[], &neg).is_none());
    }
    #[test]
    fn built_in_labels_are_left_to_the_ai() {
        assert!(built_in("Beach"));
        assert!(!built_in("my car"));
    }
}
