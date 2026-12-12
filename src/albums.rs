//! Smart albums and memories.
//!
//! A smart album is a saved search: the words, tag, person, dates and other filters as the app
//! sent them, kept as JSON and run again each time it's opened, so new photos that match
//! appear in it by themselves. Memories are the photos taken around today's date in earlier
//! years ("On this day").
use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

pub fn list(c: &Connection) -> Result<Value> {
    let rows: Vec<Value> = c
        .prepare("SELECT id, name, filter FROM albums ORDER BY name COLLATE NOCASE")?
        .query_map([], |r| {
            let f: String = r.get(2)?;
            Ok(json!({"id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "filter": serde_json::from_str::<Value>(&f).unwrap_or(Value::Null)}))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(json!(rows))
}

/// Save a new album, or rename or change one (`id`). Returns its id.
pub fn save(c: &Connection, id: Option<i64>, name: &str, filter: Option<&Value>) -> Result<i64> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(anyhow!("Give the album a name (up to 80 characters)"));
    }
    if let Some(f) = filter {
        if !f.is_object() {
            return Err(anyhow!("Invalid album filter"));
        }
    }
    let clash: Option<i64> = c
        .query_row("SELECT id FROM albums WHERE name=?1 COLLATE NOCASE AND id!=?2", params![name, id.unwrap_or(-1)], |r| r.get(0))
        .optional()?;
    if clash.is_some() {
        return Err(anyhow!("There's already an album called \u{201c}{name}\u{201d}"));
    }
    match id {
        Some(id) => {
            let n = c.execute("UPDATE albums SET name=?1 WHERE id=?2", params![name, id])?;
            if n == 0 {
                return Err(anyhow!("That album no longer exists"));
            }
            if let Some(f) = filter {
                c.execute("UPDATE albums SET filter=?1 WHERE id=?2", params![f.to_string(), id])?;
            }
            Ok(id)
        }
        None => {
            let f = filter.ok_or_else(|| anyhow!("Nothing to save: search or filter first"))?;
            c.execute("INSERT INTO albums(name, filter) VALUES (?1, ?2)", params![name, f.to_string()])?;
            Ok(c.last_insert_rowid())
        }
    }
}

pub fn remove(c: &Connection, id: i64) -> Result<Option<Value>> {
    let gone = c
        .query_row("SELECT name, filter FROM albums WHERE id=?1", [id], |r| Ok(json!({"name": r.get::<_, String>(0)?, "filter": r.get::<_, String>(1)?})))
        .optional()?;
    c.execute("DELETE FROM albums WHERE id=?1", [id])?;
    Ok(gone)
}

/// Photos and videos taken within three days of today's date in each earlier year, newest year
/// first. `today` is "YYYY-MM-DD" in the user's own calendar (capture times are stored as the
/// wall-clock time where they were taken, so they are compared as such).
pub fn memories(c: &Connection, today: &str) -> Result<Value> {
    let ymd: Vec<i32> = today.split('-').filter_map(|x| x.parse().ok()).collect();
    let [year, month, day] = ymd[..] else { return Err(anyhow!("Invalid date")) };
    let mut out = vec![];
    // Years present in the library, before this one.
    let years: Vec<i32> = c
        .prepare("SELECT DISTINCT CAST(strftime('%Y', capture_ts, 'unixepoch') AS INTEGER) y FROM assets WHERE copies>0 AND capture_ts>0 ORDER BY y DESC")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for y in years.into_iter().filter(|&y| y < year && y > 1970) {
        let centre: Option<i64> = c.query_row("SELECT CAST(strftime('%s', printf('%04d-%02d-%02d', ?1, ?2, min(?3, CAST(strftime('%d', printf('%04d-%02d-01', ?1, ?2), '+1 month', '-1 day') AS INTEGER)))) AS INTEGER)", params![y, month, day], |r| r.get(0))?;
        let Some(centre) = centre else { continue };
        let (from, to) = (centre - 3 * 86_400, centre + 4 * 86_400);
        let hashes: Vec<(String, Option<f64>)> = c
            .prepare_cached("SELECT hash, quality FROM assets WHERE copies>0 AND capture_ts>=?1 AND capture_ts<?2 ORDER BY capture_ts")?
            .query_map(params![from, to], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        if hashes.len() < 3 {
            continue;
        }
        // Covers: the best-looking few, kept in the order they were taken.
        let mut best: Vec<usize> = (0..hashes.len()).collect();
        best.sort_by(|&a, &b| hashes[b].1.unwrap_or(0.5).total_cmp(&hashes[a].1.unwrap_or(0.5)));
        best.truncate(4);
        best.sort_unstable();
        let date = |t: i64| -> rusqlite::Result<String> { c.query_row("SELECT date(?1, 'unixepoch')", [t], |r| r.get(0)) };
        out.push(json!({
            "year": y,
            "years_ago": year - y,
            "count": hashes.len(),
            "from": date(from)?,
            "to": date(to - 86_400)?,
            "covers": best.iter().map(|&i| hashes[i].0.clone()).collect::<Vec<_>>(),
        }));
        if out.len() >= 6 {
            break;
        }
    }
    Ok(json!(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn albums_and_memories() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE assets(hash TEXT, capture_ts INTEGER, copies INTEGER, quality REAL);
            CREATE TABLE albums(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, filter TEXT NOT NULL, created INTEGER DEFAULT (unixepoch()));").unwrap();
        let id = save(&c, None, "Beach", Some(&json!({"q": "beach"}))).unwrap();
        assert!(save(&c, None, "beach", Some(&json!({}))).is_err());
        save(&c, Some(id), "Beaches", None).unwrap();
        assert_eq!(list(&c).unwrap()[0]["name"], "Beaches");
        assert_eq!(list(&c).unwrap()[0]["filter"]["q"], "beach");
        // 12 March 2023 and 2021; one stray photo in 2022 doesn't make a memory.
        let ts = |d: &str| -> i64 { c.query_row("SELECT strftime('%s', ?1)", [d], |r| r.get::<_, String>(0)).unwrap().parse().unwrap() };
        for (i, d) in ["2023-03-10 09:00", "2023-03-12 10:00", "2023-03-15 23:00", "2021-03-12 08:00", "2021-03-12 09:00", "2021-03-13 09:00", "2022-03-12 09:00", "2023-03-20 09:00"].iter().enumerate() {
            c.execute("INSERT INTO assets VALUES (?1, ?2, 1, ?3)", params![format!("h{i}"), ts(d), i as f64 / 10.]).unwrap();
        }
        let m = memories(&c, "2026-03-12").unwrap();
        assert_eq!(m.as_array().unwrap().len(), 2);
        assert_eq!(m[0]["year"], 2023);
        assert_eq!(m[0]["count"], 3);
        assert_eq!(m[0]["years_ago"], 3);
        assert_eq!(m[0]["from"], "2023-03-09");
        assert_eq!(m[0]["to"], "2023-03-15");
        assert_eq!(m[1]["count"], 3);
        // 31 March in a year whose month is shorter doesn't fail.
        memories(&c, "2026-02-31").unwrap();
        remove(&c, id).unwrap();
        assert_eq!(list(&c).unwrap().as_array().unwrap().len(), 0);
    }
}
