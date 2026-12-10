//! Changes the user makes by hand, and taking them back.
//!
//! Every edit stores a before-image in `undo_log` (⌘Z / Undo pops the latest). Tag removals are
//! remembered in `rejected_tags`, so analysing a picture again never brings a removed tag back.
//! Person merges are recorded in `merges` (see `db::merge_people`), so any merge can be undone
//! later with `unmerge`, even after other edits.
use crate::db;
use anyhow::{anyhow, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn push(c: &Connection, label: &str, data: Value) -> Result<()> {
    c.execute("INSERT INTO undo_log(label, data) VALUES (?1, ?2)", params![label, data.to_string()])?;
    // Keep the history short.
    c.execute("DELETE FROM undo_log WHERE id <= (SELECT max(id) - 200 FROM undo_log)", [])?;
    Ok(())
}
/// Label of the edit ⌘Z would take back, if any.
pub fn peek(c: &Connection) -> Result<Option<String>> {
    Ok(c.query_row("SELECT label FROM undo_log ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).optional()?)
}

fn snapshot(c: &Connection, hashes: &[String], names: &[String]) -> Result<Value> {
    let mut tags = vec![];
    let mut rejected = vec![];
    for h in hashes {
        for n in names {
            let mut s = c.prepare_cached("SELECT source, confidence FROM tags WHERE hash=?1 AND name=?2")?;
            for r in s.query_map(params![h, n], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))? {
                let (source, conf) = r?;
                tags.push(json!([h, n, source, conf]));
            }
            let gone: bool = c.query_row(
                "SELECT EXISTS(SELECT 1 FROM rejected_tags WHERE hash=?1 AND name=?2)",
                params![h, n],
                |r| r.get(0),
            )?;
            if gone {
                rejected.push(json!([h, n]));
            }
        }
    }
    Ok(json!({"kind":"tags","hashes":hashes,"names":names,"tags":tags,"rejected":rejected}))
}

/// Add and remove tags on one or many pictures. Removing takes the tag off whatever put it there
/// (the AI, colours, file details) and remembers the choice; adding makes it the user's own tag.
pub fn edit_tags(c: &Connection, hashes: &[String], add: &[String], remove: &[String]) -> Result<usize> {
    let clean = |v: &[String]| -> Vec<String> {
        v.iter()
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty() && x.len() <= 200)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    let (add, remove) = (clean(add), clean(remove));
    if hashes.is_empty() || (add.is_empty() && remove.is_empty()) {
        return Ok(0);
    }
    let tx = c.unchecked_transaction()?;
    let names: Vec<String> = add.iter().chain(remove.iter()).cloned().collect();
    let before = snapshot(&tx, hashes, &names)?;
    for h in hashes {
        for n in &remove {
            tx.execute("DELETE FROM tags WHERE hash=?1 AND name=?2", params![h, n])?;
            tx.execute("INSERT OR IGNORE INTO rejected_tags(hash, name) VALUES (?1, ?2)", params![h, n])?;
        }
        for n in &add {
            tx.execute("DELETE FROM rejected_tags WHERE hash=?1 AND name=?2", params![h, n])?;
            db::tag(&tx, h, n, "user", 1.)?;
        }
        db::refresh(&tx, h)?;
    }
    let what = match (add.len(), remove.len()) {
        (0, _) => format!("Remove {}", quoted(&remove)),
        (_, 0) => format!("Add {}", quoted(&add)),
        _ => "Edit tags".into(),
    };
    push(&tx, &what, before)?;
    tx.commit()?;
    Ok(hashes.len())
}
fn quoted(v: &[String]) -> String {
    match v {
        [one] => format!("\u{201c}{one}\u{201d}"),
        _ => format!("{} tags", v.len()),
    }
}
/// Drop tags the user removed from this picture. Called after analysis writes its tags.
pub fn apply_rejections(c: &Connection, h: &str) -> Result<()> {
    c.execute(
        "DELETE FROM tags WHERE hash=?1 AND source!='user' AND name IN (SELECT name FROM rejected_tags WHERE hash=?1)",
        [h],
    )?;
    Ok(())
}

/// Record a merge for ⌘Z (the merge rows themselves are written by `db::merge_people`).
pub fn merged(c: &Connection, label: &str, records: &[i64]) -> Result<()> {
    if records.is_empty() {
        return Ok(());
    }
    push(c, label, json!({"kind":"merge","records":records}))
}
/// Record "not the same person" for ⌘Z.
pub fn not_same(c: &Connection, a: i64, b: i64) -> Result<()> {
    db::not_same(c, a, b)?;
    push(c, "Not the same person", json!({"kind":"not_same","a":a.min(b),"b":a.max(b)}))
}
/// Record a face moved to another person (`created`: a person made for it) for ⌘Z.
pub fn face_moved(c: &Connection, face: i64, from: i64, created: Option<i64>) -> Result<()> {
    push(c, "Change person", json!({"kind":"face","face":face,"from":from,"created":created}))
}

/// "Not a face": a detection the user doesn't want (a poster, a statue, a pattern). The face
/// leaves its person and is remembered, so analysing the picture again doesn't bring it back.
pub fn remove_face(c: &Connection, face: i64) -> Result<String> {
    let tx = c.unchecked_transaction()?;
    let (h, person, bbox, frame, emb, score): (String, Option<i64>, String, f64, Vec<u8>, f64) = tx
        .query_row("SELECT hash, person_id, bbox, frame, embedding, score FROM faces WHERE id=?1", [face], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })
        .optional()?
        .context("That face was already removed")?;
    let data = json!({"id":face,"person":person,"embedding":emb,"score":score});
    tx.execute(
        "INSERT INTO rejected_faces(hash, bbox, frame, data) VALUES (?1, ?2, ?3, ?4)",
        params![h, bbox, frame, data.to_string()],
    )?;
    let rejected = tx.last_insert_rowid();
    tx.execute("DELETE FROM faces WHERE id=?1", [face])?;
    if !tx.query_row("SELECT EXISTS(SELECT 1 FROM faces WHERE hash=?1)", [&h], |r| r.get::<_, bool>(0))? {
        tx.execute("DELETE FROM tags WHERE hash=?1 AND name='people' AND source='ai'", [&h])?;
    }
    db::refresh(&tx, &h)?;
    push(&tx, "Remove face", json!({"kind":"face_removed","rejected":rejected}))?;
    tx.commit()?;
    Ok(h)
}
/// Whether analysis should skip a face found at `bbox` (a removed detection, same place).
pub fn face_rejected(c: &Connection, h: &str, bbox: &str, frame: f64) -> Result<bool> {
    let parse = |b: &str| serde_json::from_str::<[f32; 4]>(b).ok();
    let Some(a) = parse(bbox) else { return Ok(false) };
    let mut s = c.prepare_cached("SELECT bbox FROM rejected_faces WHERE hash=?1 AND abs(frame-?2)<0.01")?;
    for b in s.query_map(params![h, frame], |r| r.get::<_, String>(0))? {
        if let Some(b) = parse(&b?) {
            let x = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
            let y = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
            let i = x.max(0.) * y.max(0.);
            if i / (a[2] * a[3] + b[2] * b[3] - i).max(1e-9) > 0.5 {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// People folded into `id` that can be taken out again, newest first.
pub fn merges_into(c: &Connection, id: i64) -> Result<Vec<Value>> {
    let mut s = c.prepare_cached(
        "SELECT id, from_id, from_name, faces, created FROM merges WHERE into_id=?1 ORDER BY id DESC",
    )?;
    let rows: Vec<(i64, i64, String, String, i64)> = s
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = vec![];
    for (mid, from, name, faces, created) in rows {
        let faces: Vec<i64> = serde_json::from_str(&faces).unwrap_or_default();
        // A face still in this person stands for the group in the list.
        let mut cover: Option<(i64, String)> = None;
        let mut here = 0;
        for f in &faces {
            if let Some(h) = c
                .query_row("SELECT hash FROM faces WHERE id=?1 AND person_id=?2", params![f, id], |r| r.get::<_, String>(0))
                .optional()?
            {
                here += 1;
                cover.get_or_insert((*f, h));
            }
        }
        if let Some((face, hash)) = cover {
            out.push(json!({"merge":mid,"from":from,"name":name,"faces":here,"face":face,"hash":hash,"created":created}));
        }
    }
    Ok(out)
}

/// Take a merged person out again: their faces go back to a person with their old name, and
/// the pair is marked "not the same" so automatic grouping doesn't join them again.
pub fn unmerge(c: &Connection, merge: i64) -> Result<i64> {
    take_out(c, merge, true)
}
/// `different`: also mark the pair "not the same" (an explicit Unmerge; ⌘Z on a merge only
/// restores how things were).
fn take_out(c: &Connection, merge: i64, different: bool) -> Result<i64> {
    let tx = c.unchecked_transaction()?;
    let (into, into_name, from, name, exemplar, faces): (i64, String, i64, String, Option<Vec<u8>>, String) = tx
        .query_row(
            "SELECT into_id, into_name, from_id, from_name, from_exemplar, faces FROM merges WHERE id=?1",
            [merge],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?
        .context("That merge was already undone")?;
    let faces: Vec<i64> = serde_json::from_str(&faces)?;
    // `into` may itself have been merged further since; follow it to where the faces are now.
    let mut owners = vec![into];
    let mut at = into;
    while let Some(next) = tx
        .query_row("SELECT into_id FROM merges WHERE from_id=?1 ORDER BY id DESC LIMIT 1", [at], |r| r.get::<_, i64>(0))
        .optional()?
    {
        if owners.contains(&next) {
            break;
        }
        owners.push(next);
        at = next;
    }
    let taken: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM people WHERE id=?1)", [from], |r| r.get(0))?;
    let person = if taken {
        tx.execute("INSERT INTO people(name, exemplar) VALUES (?1, ?2)", params![name, exemplar])?;
        tx.last_insert_rowid()
    } else {
        tx.execute("INSERT INTO people(id, name, exemplar) VALUES (?1, ?2, ?3)", params![from, name, exemplar])?;
        from
    };
    let mut hashes = BTreeSet::new();
    let mut moved = 0;
    for f in &faces {
        let Some((owner, h)): Option<(i64, String)> = tx
            .query_row("SELECT person_id, hash FROM faces WHERE id=?1", [f], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
        else {
            continue;
        };
        if owners.contains(&owner) {
            moved += tx.execute("UPDATE faces SET person_id=?1 WHERE id=?2", params![person, f])?;
            hashes.insert(h);
        }
    }
    if moved == 0 {
        return Err(anyhow!("Those photos have since been moved to someone else"));
    }
    // The surviving person got this name only through the merge: give it back.
    if into_name.is_empty() && !name.is_empty() {
        tx.execute("UPDATE people SET name='' WHERE id=?1 AND name=?2", params![into, name])?;
    }
    if different {
        db::not_same(&tx, *owners.last().unwrap_or(&into), person)?;
    }
    tx.execute("DELETE FROM merges WHERE id=?1", [merge])?;
    for h in &hashes {
        db::refresh(&tx, h)?;
    }
    tx.commit()?;
    Ok(person)
}

/// Take back the latest edit. Returns its label.
pub fn undo(c: &Connection) -> Result<Option<String>> {
    let Some((id, label, data)): Option<(i64, String, String)> = c
        .query_row("SELECT id, label, data FROM undo_log ORDER BY id DESC LIMIT 1", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?
    else {
        return Ok(None);
    };
    let v: Value = serde_json::from_str(&data)?;
    match v["kind"].as_str() {
        Some("tags") => {
            let tx = c.unchecked_transaction()?;
            let list = |k: &str| -> Vec<String> {
                v[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
            };
            let (hashes, names) = (list("hashes"), list("names"));
            for h in &hashes {
                for n in &names {
                    tx.execute("DELETE FROM tags WHERE hash=?1 AND name=?2", params![h, n])?;
                    tx.execute("DELETE FROM rejected_tags WHERE hash=?1 AND name=?2", params![h, n])?;
                }
            }
            for t in v["tags"].as_array().into_iter().flatten() {
                tx.execute(
                    "INSERT OR REPLACE INTO tags(hash,name,source,confidence) VALUES (?1,?2,?3,?4)",
                    params![t[0].as_str(), t[1].as_str(), t[2].as_str(), t[3].as_f64()],
                )?;
            }
            for t in v["rejected"].as_array().into_iter().flatten() {
                tx.execute("INSERT OR IGNORE INTO rejected_tags(hash,name) VALUES (?1,?2)", params![t[0].as_str(), t[1].as_str()])?;
            }
            for h in &hashes {
                db::refresh(&tx, h)?;
            }
            tx.execute("DELETE FROM undo_log WHERE id=?1", [id])?;
            tx.commit()?;
        }
        Some("merge") => {
            // Newest first, so chained merges unwind in order.
            let mut records: Vec<i64> = v["records"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect();
            records.sort_unstable_by(|a, b| b.cmp(a));
            for m in records {
                take_out(c, m, false)?;
            }
            c.execute("DELETE FROM undo_log WHERE id=?1", [id])?;
        }
        Some("face_removed") => {
            let tx = c.unchecked_transaction()?;
            let rid = v["rejected"].as_i64().context("rejected")?;
            if let Some((h, bbox, frame, data)) = tx
                .query_row("SELECT hash, bbox, frame, data FROM rejected_faces WHERE id=?1", [rid], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, f64>(2)?, r.get::<_, String>(3)?))
                })
                .optional()?
            {
                let d: Value = serde_json::from_str(&data)?;
                let emb: Vec<u8> = serde_json::from_value(d["embedding"].clone()).unwrap_or_default();
                // Back to its person if they still exist, else a person of its own.
                let mut person = d["person"].as_i64();
                if let Some(p) = person {
                    if !tx.query_row("SELECT EXISTS(SELECT 1 FROM people WHERE id=?1)", [p], |r| r.get::<_, bool>(0))? {
                        person = None;
                    }
                }
                let person = match person {
                    Some(p) => p,
                    None => {
                        tx.execute("INSERT INTO people(name) VALUES ('')", [])?;
                        tx.last_insert_rowid()
                    }
                };
                tx.execute(
                    "INSERT OR REPLACE INTO faces(id, hash, person_id, bbox, frame, embedding, score) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                    params![d["id"].as_i64(), h, person, bbox, frame, emb, d["score"].as_f64()],
                )?;
                db::tag(&tx, &h, "people", "ai", 1.)?;
                tx.execute("DELETE FROM rejected_faces WHERE id=?1", [rid])?;
                db::refresh(&tx, &h)?;
            }
            tx.execute("DELETE FROM undo_log WHERE id=?1", [id])?;
            tx.commit()?;
        }
        Some("not_same") => {
            c.execute("DELETE FROM not_same WHERE a=?1 AND b=?2", params![v["a"].as_i64(), v["b"].as_i64()])?;
            c.execute("DELETE FROM undo_log WHERE id=?1", [id])?;
        }
        Some("face") => {
            let tx = c.unchecked_transaction()?;
            let face = v["face"].as_i64().context("face")?;
            let h: Option<String> = tx.query_row("SELECT hash FROM faces WHERE id=?1", [face], |r| r.get(0)).optional()?;
            tx.execute("UPDATE faces SET person_id=?1 WHERE id=?2", params![v["from"].as_i64(), face])?;
            if let Some(p) = v["created"].as_i64() {
                tx.execute("DELETE FROM people WHERE id=?1 AND NOT EXISTS(SELECT 1 FROM faces WHERE person_id=?1)", [p])?;
            }
            if let Some(h) = h {
                db::refresh(&tx, &h)?;
            }
            tx.execute("DELETE FROM undo_log WHERE id=?1", [id])?;
            tx.commit()?;
        }
        _ => {
            c.execute("DELETE FROM undo_log WHERE id=?1", [id])?;
        }
    }
    Ok(Some(label))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fingerprint, media::Meta};
    fn setup() -> (tempfile::TempDir, Connection, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        let c = db::open(dir.path()).unwrap();
        db::init(&c).unwrap();
        let mut hs = vec![];
        for n in 1..=3u8 {
            let h = format!("{:064x}", n);
            db::insert_asset(&c, &h, &Meta { kind: "image".into(), size: 1, width: 10, height: 10, ..Default::default() }).unwrap();
            db::link(&c, &format!("/p/{n}.jpg"), &h, 1, 1, "/p", 1).unwrap();
            hs.push(h);
        }
        (dir, c, hs)
    }
    #[test]
    fn removed_tags_stay_removed_and_undo_restores() {
        let (_d, c, hs) = setup();
        db::tag(&c, &hs[0], "saree", "ai", 0.8).unwrap();
        db::tag(&c, &hs[1], "saree", "ai", 0.7).unwrap();
        edit_tags(&c, &hs[..2], &["kurta".into()], &["saree".into()]).unwrap();
        let has = |h: &str, n: &str| -> bool {
            c.query_row("SELECT EXISTS(SELECT 1 FROM tags WHERE hash=?1 AND name=?2)", params![h, n], |r| r.get(0)).unwrap()
        };
        assert!(!has(&hs[0], "saree") && has(&hs[0], "kurta"));
        // Analysis runs again and suggests saree: it stays off.
        db::tag(&c, &hs[0], "saree", "ai", 0.9).unwrap();
        apply_rejections(&c, &hs[0]).unwrap();
        assert!(!has(&hs[0], "saree"));
        assert_eq!(undo(&c).unwrap().as_deref(), Some("Edit tags"));
        assert!(has(&hs[1], "saree") && !has(&hs[1], "kurta"));
    }
    #[test]
    fn removed_faces_stay_removed_and_undo_restores() {
        let (_d, c, hs) = setup();
        let v = |x: &[f32]| fingerprint::compact(x);
        let p = db::face_cluster(&c, &hs[0], "[0.1,0.1,0.2,0.3]", 0., &v(&[1., 0.]), 0.9, 0.4, &[]).unwrap();
        let face: i64 = c.query_row("SELECT id FROM faces WHERE person_id=?1", [p], |r| r.get(0)).unwrap();
        remove_face(&c, face).unwrap();
        assert!(db::lists(&c, "people").unwrap().is_empty());
        assert!(face_rejected(&c, &hs[0], "[0.11,0.1,0.2,0.3]", 0.).unwrap());
        assert!(!face_rejected(&c, &hs[0], "[0.6,0.1,0.2,0.3]", 0.).unwrap());
        assert_eq!(undo(&c).unwrap().as_deref(), Some("Remove face"));
        assert_eq!(db::lists(&c, "people").unwrap().len(), 1);
        assert!(!face_rejected(&c, &hs[0], "[0.1,0.1,0.2,0.3]", 0.).unwrap());
    }
    #[test]
    fn merges_can_be_taken_back() {
        let (_d, c, hs) = setup();
        let v = |x: &[f32]| fingerprint::compact(x);
        let a = db::face_cluster(&c, &hs[0], "[]", 0., &v(&[1., 0.]), 0.9, 0.99, &[]).unwrap();
        let b = db::face_cluster(&c, &hs[1], "[]", 0., &v(&[0., 1.]), 0.9, 0.99, &[]).unwrap();
        db::rename_person(&c, b, "Asha").unwrap();
        let m = db::merge_people(&c, a, &[b]).unwrap();
        merged(&c, "Merge", &m.records).unwrap();
        assert_eq!(db::lists(&c, "people").unwrap().len(), 1);
        assert_eq!(merges_into(&c, a).unwrap().len(), 1);
        assert_eq!(undo(&c).unwrap().as_deref(), Some("Merge"));
        let people = db::lists(&c, "people").unwrap();
        assert_eq!(people.len(), 2);
        assert!(people.iter().any(|p| p["name"] == "Asha"));
        assert!(people.iter().any(|p| p["id"] == a && p["name"] == ""));
        // Unmerge (not undo) marks them as different people.
        let m = db::merge_people(&c, a, &[b]).unwrap();
        let back = unmerge(&c, m.records[0]).unwrap();
        assert!(db::merge_suggestions(&c, 0.4).unwrap().iter().all(|s| s["b"]["id"] != back && s["a"]["id"] != back));
    }
}
