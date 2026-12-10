use crate::{
    fingerprint,
    media::{date_string, Meta},
};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{path::Path, time::Duration};
pub fn open(data: &Path) -> Result<Connection> {
    let c = Connection::open(data.join("library.sqlite3"))?;
    c.busy_timeout(Duration::from_secs(10))?;
    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA cache_size=-8192;")?;
    Ok(c)
}
pub fn init(c: &Connection) -> Result<()> {
    c.execute_batch(r#"
CREATE TABLE IF NOT EXISTS assets(hash TEXT PRIMARY KEY, kind TEXT NOT NULL, size INTEGER NOT NULL, width INTEGER,height INTEGER,duration REAL,codec TEXT,capture_ts INTEGER,date_source TEXT,device TEXT,lat REAL,lon REAL,colors TEXT,color TEXT,phash TEXT,frame_hashes TEXT,frame_times TEXT,fingerprint TEXT,warning TEXT,caption TEXT DEFAULT '',ai_state TEXT DEFAULT 'pending',ai_error TEXT DEFAULT '',embedding BLOB,event_id INTEGER,created INTEGER DEFAULT (unixepoch()));
CREATE TABLE IF NOT EXISTS locations(path TEXT PRIMARY KEY,hash TEXT NOT NULL REFERENCES assets(hash),size INTEGER,mtime_ns INTEGER,root TEXT,seen INTEGER,present INTEGER DEFAULT 1);
CREATE TABLE IF NOT EXISTS path_history(id INTEGER PRIMARY KEY,path TEXT,hash TEXT,observed INTEGER DEFAULT (unixepoch()),action TEXT);
CREATE TABLE IF NOT EXISTS tags(hash TEXT REFERENCES assets(hash),name TEXT,source TEXT,confidence REAL DEFAULT 1,PRIMARY KEY(hash,name,source));
CREATE TABLE IF NOT EXISTS people(id INTEGER PRIMARY KEY,name TEXT DEFAULT '',exemplar BLOB);
CREATE TABLE IF NOT EXISTS faces(id INTEGER PRIMARY KEY,hash TEXT REFERENCES assets(hash),person_id INTEGER REFERENCES people(id),bbox TEXT,frame REAL DEFAULT 0,embedding BLOB,score REAL);
CREATE TABLE IF NOT EXISTS events(id INTEGER PRIMARY KEY,start INTEGER,end INTEGER,device TEXT,name TEXT DEFAULT '',confidence REAL DEFAULT 0,lat REAL,lon REAL);
CREATE TABLE IF NOT EXISTS errors(path TEXT PRIMARY KEY,message TEXT,updated INTEGER DEFAULT (unixepoch()));
CREATE INDEX IF NOT EXISTS loc_hash ON locations(hash,present);CREATE INDEX IF NOT EXISTS loc_root ON locations(root,seen);CREATE INDEX IF NOT EXISTS a_date ON assets(capture_ts);CREATE INDEX IF NOT EXISTS a_size ON assets(size);CREATE INDEX IF NOT EXISTS a_kind ON assets(kind);CREATE INDEX IF NOT EXISTS a_event ON assets(event_id);CREATE INDEX IF NOT EXISTS a_ai ON assets(ai_state);CREATE INDEX IF NOT EXISTS tags_name ON tags(name);CREATE INDEX IF NOT EXISTS face_person ON faces(person_id);CREATE INDEX IF NOT EXISTS face_hash ON faces(hash);
CREATE VIRTUAL TABLE IF NOT EXISTS search_index USING fts5(hash UNINDEXED, content, tokenize='unicode61');
"#)?;
    migrate(c)
}
fn has_column(c: &Connection, table: &str, col: &str) -> Result<bool> {
    let mut s = c.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = s.query_map([], |r| r.get::<_, String>(1))?;
    for n in names {
        if n? == col {
            return Ok(true);
        }
    }
    Ok(false)
}
/// Speed-oriented schema additions. `assets.copies` counts present files and is kept exact by
/// triggers, so "still on disk" and "duplicate" become indexed column checks instead of a
/// lookup per row. Event summaries are stored when events are regrouped.
fn migrate(c: &Connection) -> Result<()> {
    let tx = c.unchecked_transaction()?;
    if !has_column(&tx, "assets", "copies")? {
        tx.execute_batch("ALTER TABLE assets ADD COLUMN copies INTEGER NOT NULL DEFAULT 0;
            UPDATE assets SET copies=(SELECT count(*) FROM locations l WHERE l.hash=assets.hash AND l.present=1);")?;
    }
    if !has_column(&tx, "events", "item_count")? {
        tx.execute_batch(
            "ALTER TABLE events ADD COLUMN item_count INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE events ADD COLUMN cover TEXT NOT NULL DEFAULT '';
            ALTER TABLE events ADD COLUMN top_tags TEXT NOT NULL DEFAULT '';",
        )?;
        refresh_event_summaries(&tx)?;
    }
    let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 2 {
        tx.execute_batch(&format!(
            "DROP TABLE IF EXISTS search_index;
             CREATE VIRTUAL TABLE search_index USING fts5(hash UNINDEXED, content, tokenize='unicode61 remove_diacritics 2', prefix='2 3');
             INSERT INTO search_index(rowid,hash,content) SELECT a.rowid, a.hash, {SEARCH_CONTENT} FROM assets a;
             PRAGMA user_version=2;"
        ))?;
    }
    tx.execute_batch(r#"
CREATE INDEX IF NOT EXISTS tags_src_name ON tags(source, name);
CREATE INDEX IF NOT EXISTS a_date_hash ON assets(capture_ts, hash);
CREATE INDEX IF NOT EXISTS a_size_hash ON assets(size, hash);
CREATE INDEX IF NOT EXISTS a_copies ON assets(copies);
CREATE INDEX IF NOT EXISTS tags_name_hash ON tags(name, hash);
CREATE INDEX IF NOT EXISTS loc_missing ON locations(present, hash);
CREATE TRIGGER IF NOT EXISTS loc_copies_ins AFTER INSERT ON locations BEGIN
  UPDATE assets SET copies=(SELECT count(*) FROM locations l WHERE l.hash=NEW.hash AND l.present=1) WHERE hash=NEW.hash;
END;
CREATE TRIGGER IF NOT EXISTS loc_copies_upd AFTER UPDATE OF hash, present ON locations BEGIN
  UPDATE assets SET copies=(SELECT count(*) FROM locations l WHERE l.hash=assets.hash AND l.present=1) WHERE hash IN (OLD.hash, NEW.hash);
END;
CREATE TRIGGER IF NOT EXISTS loc_copies_del AFTER DELETE ON locations BEGIN
  UPDATE assets SET copies=(SELECT count(*) FROM locations l WHERE l.hash=OLD.hash AND l.present=1) WHERE hash=OLD.hash;
END;
"#)?;
    tx.commit()?;
    Ok(())
}
/// Recompute each event's size, cover and top tags. Called after events are regrouped.
pub fn refresh_event_summaries(c: &Connection) -> Result<()> {
    c.execute_batch(r#"
UPDATE events SET
  item_count=(SELECT count(*) FROM assets a WHERE a.event_id=events.id AND a.copies>0),
  cover=COALESCE((SELECT hash FROM assets a WHERE a.event_id=events.id AND a.copies>0 ORDER BY a.kind='image' DESC, a.capture_ts LIMIT 1),''),
  top_tags=COALESCE((SELECT group_concat(name,'|') FROM (SELECT t.name FROM assets x JOIN tags t ON t.hash=x.hash
      WHERE x.event_id=events.id AND x.copies>0 AND t.source='ai' AND t.name NOT IN ('no detected faces','people','person')
      GROUP BY t.name ORDER BY count(*) DESC, max(t.confidence) DESC LIMIT 3)),'');
"#)?;
    Ok(())
}
/// Text indexed for search: kind, caption, camera, colour, codec, date, file paths, tags,
/// people's names and the event name. The FTS row id equals the asset row id.
const SEARCH_CONTENT: &str = "a.kind||' '||COALESCE(a.caption,'')||' '||COALESCE(a.device,'')||' '||COALESCE(a.color,'')||' '||COALESCE(a.codec,'')||' '||COALESCE(strftime('%Y-%m-%d',a.capture_ts,'unixepoch'),'')||' '||COALESCE((SELECT group_concat(path,' ') FROM locations WHERE hash=a.hash AND present=1),'')||' '||COALESCE((SELECT group_concat(name,' ') FROM tags WHERE hash=a.hash),'')||' '||COALESCE((SELECT group_concat(p.name,' ') FROM faces f JOIN people p ON p.id=f.person_id WHERE f.hash=a.hash),'')||' '||COALESCE((SELECT name FROM events WHERE id=a.event_id),'')";
pub fn refresh(c: &Connection, h: &str) -> Result<()> {
    // Delete by row id: the hash column is unindexed in FTS, and deleting by it scanned the
    // whole index on every update.
    c.execute(
        "DELETE FROM search_index WHERE rowid=(SELECT rowid FROM assets WHERE hash=?1)",
        [h],
    )?;
    c.prepare_cached(&format!(
        "INSERT INTO search_index(rowid,hash,content) SELECT a.rowid, a.hash, {SEARCH_CONTENT} FROM assets a WHERE a.hash=?1"
    ))?
    .execute([h])?;
    Ok(())
}
pub fn tag(c: &Connection, h: &str, name: &str, source: &str, confidence: f32) -> Result<()> {
    let name = name.trim();
    if !name.is_empty() && name.len() <= 200 {
        c.execute(
            "INSERT OR REPLACE INTO tags(hash,name,source,confidence) VALUES (?1,?2,?3,?4)",
            params![h, name, source, confidence],
        )?;
    }
    Ok(())
}
pub fn known(c: &Connection, path: &str, size: u64, mt: i64) -> Result<Option<String>> {
    Ok(c.query_row(
        "SELECT hash FROM locations WHERE path=?1 AND size=?2 AND mtime_ns=?3",
        params![path, size, mt],
        |r| r.get(0),
    )
    .optional()?)
}
pub fn has(c: &Connection, h: &str) -> Result<bool> {
    Ok(c.query_row(
        "SELECT EXISTS(SELECT 1 FROM assets WHERE hash=?1)",
        [h],
        |r| r.get(0),
    )?)
}
pub fn insert_asset(c: &Connection, h: &str, m: &Meta) -> Result<()> {
    c.execute("INSERT OR IGNORE INTO assets(hash,kind,size,width,height,duration,codec,capture_ts,date_source,device,lat,lon,colors,color,phash,frame_hashes,frame_times,fingerprint,warning) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)",params![h,m.kind,m.size,m.width,m.height,m.duration,m.codec,m.capture_ts,m.date_source,m.device,m.latitude,m.longitude,m.colors,m.color,m.phash,serde_json::to_string(&m.frame_hashes)?,serde_json::to_string(&m.frame_times)?,m.fingerprint,m.warning])?;
    tag(c, h, &m.kind, "metadata", 1.)?;
    tag(c, h, &m.color, "metadata", 1.)?;
    tag(c, h, &date_string(m.capture_ts), "metadata", 1.)?;
    if m.width > 0 {
        tag(
            c,
            h,
            if m.width > m.height {
                "landscape"
            } else if m.height > m.width {
                "portrait"
            } else {
                "square"
            },
            "metadata",
            1.,
        )?;
        tag(
            c,
            h,
            if m.width.max(m.height) >= 3840 {
                "4K or larger"
            } else if m.width.max(m.height) >= 1920 {
                "HD or larger"
            } else {
                "small resolution"
            },
            "metadata",
            1.,
        )?;
    }
    tag(
        c,
        h,
        if m.size < 1_048_576 {
            "under 1 MB"
        } else if m.size < 10_485_760 {
            "1–10 MB"
        } else if m.size < 104_857_600 {
            "10–100 MB"
        } else {
            "100 MB or larger"
        },
        "metadata",
        1.,
    )?;
    Ok(())
}
pub fn link(
    c: &Connection,
    p: &str,
    h: &str,
    size: u64,
    mt: i64,
    root: &str,
    seen: i64,
) -> Result<()> {
    let old: Option<(String, i64)> = c
        .query_row(
            "SELECT hash,present FROM locations WHERE path=?1",
            [p],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if old.as_ref().is_none_or(|(o, pr)| o != h || *pr == 0) {
        c.execute(
            "INSERT INTO path_history(path,hash,action) VALUES (?1,?2,'observed')",
            params![p, h],
        )?;
    }
    c.execute("INSERT INTO locations(path,hash,size,mtime_ns,root,seen,present) VALUES (?1,?2,?3,?4,?5,?6,1) ON CONFLICT(path) DO UPDATE SET hash=excluded.hash,size=excluded.size,mtime_ns=excluded.mtime_ns,root=excluded.root,seen=excluded.seen,present=1",params![p,h,size,mt,root,seen])?;
    if let Some((old, pr)) = old {
        if old != h {
            refresh(c, &old)?;
        }
        if old != h || pr == 0 {
            refresh(c, h)?;
        }
    } else {
        refresh(c, h)?;
    }
    Ok(())
}
/// Mark an unchanged, already indexed path as seen in this scan (no search refresh needed).
pub fn touch(c: &Connection, path: &str, seen: i64) -> Result<usize> {
    Ok(
        c.prepare_cached("UPDATE locations SET seen=?2 WHERE path=?1 AND present=1")?
            .execute(rusqlite::params![path, seen])?,
    )
}
pub fn error(c: &Connection, path: &str, e: &str) {
    let _=c.execute("INSERT INTO errors(path,message) VALUES (?1,?2) ON CONFLICT(path) DO UPDATE SET message=excluded.message,updated=unixepoch()",params![path,e]);
}
pub fn best_path(c: &Connection, h: &str) -> Result<String> {
    let mut s =
        c.prepare("SELECT path FROM locations WHERE hash=?1 AND present=1 ORDER BY (lower(path) LIKE '%copy%' OR lower(path) LIKE '%backup%'), length(path), path")?;
    let paths = s.query_map([h], |r| r.get::<_, String>(0))?;
    for p in paths {
        let p = p?;
        if Path::new(&p).is_file() {
            return Ok(p);
        }
    }
    anyhow::bail!("No accessible indexed path")
}
pub fn stats(c: &Connection) -> Result<Value> {
    // One indexed pass over assets that still have a file on disk.
    let mut v = c.query_row(
        r#"SELECT count(*), COALESCE(sum(copies),0), COALESCE(sum(ai_state='done'),0), COALESCE(sum(ai_state='pending'),0),
                  COALESCE(sum(ai_state='error'),0), COALESCE(sum(kind='image'),0), COALESCE(sum(kind='video'),0),
                  COALESCE(sum(copies>1),0), COALESCE(sum(size),0)
           FROM assets WHERE copies>0"#,
        [],
        |r| {
            Ok(json!({"assets":r.get::<_,i64>(0)?,"files":r.get::<_,i64>(1)?,"ai_done":r.get::<_,i64>(2)?,"ai_pending":r.get::<_,i64>(3)?,"ai_errors":r.get::<_,i64>(4)?,"images":r.get::<_,i64>(5)?,"videos":r.get::<_,i64>(6)?,"duplicates":r.get::<_,i64>(7)?,"bytes":r.get::<_,i64>(8)?}))
        },
    )?;
    v["people"] = json!(c
        .query_row("SELECT count(DISTINCT person_id) FROM faces", [], |r| r
            .get::<_, i64>(0))?);
    v["events"] = json!(c.query_row(
        "SELECT count(*) FROM events WHERE item_count>0",
        [],
        |r| r.get::<_, i64>(0)
    )?);
    v["errors"] = json!(c.query_row("SELECT count(*) FROM errors", [], |r| r.get::<_, i64>(0))?);
    Ok(v)
}
pub fn detail(c: &Connection, h: &str) -> Result<Value> {
    let mut a=c.query_row("SELECT hash,kind,size,width,height,duration,codec,capture_ts,date_source,device,lat,lon,colors,color,phash,frame_hashes,fingerprint,warning,caption,ai_state,ai_error,event_id FROM assets WHERE hash=?1",[h],|r|Ok(json!({"hash":r.get::<_,String>(0)?,"kind":r.get::<_,String>(1)?,"size":r.get::<_,i64>(2)?,"width":r.get::<_,i64>(3)?,"height":r.get::<_,i64>(4)?,"duration":r.get::<_,f64>(5)?,"codec":r.get::<_,String>(6)?,"capture_ts":r.get::<_,i64>(7)?,"date_source":r.get::<_,String>(8)?,"device":r.get::<_,String>(9)?,"lat":r.get::<_,Option<f64>>(10)?,"lon":r.get::<_,Option<f64>>(11)?,"colors":r.get::<_,String>(12)?,"color":r.get::<_,String>(13)?,"phash":r.get::<_,String>(14)?,"frame_hashes":r.get::<_,String>(15)?,"fingerprint":r.get::<_,String>(16)?,"warning":r.get::<_,String>(17)?,"caption":r.get::<_,String>(18)?,"ai_state":r.get::<_,String>(19)?,"ai_error":r.get::<_,String>(20)?,"event_id":r.get::<_,Option<i64>>(21)?})))?;
    let mut s = c.prepare("SELECT path,present FROM locations WHERE hash=?1")?;
    a["paths"] = json!(s
        .query_map([h], |r| Ok(
            json!({"path":r.get::<_,String>(0)?,"present":r.get::<_,bool>(1)?})
        ))?
        .collect::<rusqlite::Result<Vec<_>>>()?);
    let mut s =
        c.prepare("SELECT name,source,confidence FROM tags WHERE hash=?1 ORDER BY source,name")?;
    a["tags"]=json!(s.query_map([h],|r|Ok(json!({"name":r.get::<_,String>(0)?,"source":r.get::<_,String>(1)?,"confidence":r.get::<_,f32>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?);
    let mut s=c.prepare("SELECT f.id,p.id,p.name,f.bbox,f.frame,f.score FROM faces f JOIN people p ON p.id=f.person_id WHERE f.hash=?1")?;
    a["faces"]=json!(s.query_map([h],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"person_id":r.get::<_,i64>(1)?,"name":r.get::<_,String>(2)?,"bbox":r.get::<_,String>(3)?,"frame":r.get::<_,f64>(4)?,"score":r.get::<_,f32>(5)?})))?.collect::<rusqlite::Result<Vec<_>>>()?);
    let mut s=c.prepare("SELECT path,observed,action FROM path_history WHERE hash=?1 ORDER BY observed DESC LIMIT 100")?;
    a["history"]=json!(s.query_map([h],|r|Ok(json!({"path":r.get::<_,String>(0)?,"observed":r.get::<_,i64>(1)?,"action":r.get::<_,String>(2)?})))?.collect::<rusqlite::Result<Vec<_>>>()?);
    Ok(a)
}
#[derive(Default, serde::Deserialize)]
#[serde(default)]
pub struct Filter {
    pub q: String,
    pub kind: String,
    pub color: String,
    pub device: String,
    pub from: String,
    pub to: String,
    pub min_mb: f64,
    pub max_mb: f64,
    pub min_duration: f64,
    pub max_duration: f64,
    pub min_width: u32,
    pub min_height: u32,
    pub codec: String,
    pub orientation: String,
    pub person: i64,
    pub event: i64,
    pub tag: String,
    pub offset: i64,
    pub limit: i64,
    pub sort: String,
    pub duplicates: bool,
    pub missing: bool,
}
/// Library search. The WHERE clause is assembled from only the active filters so SQLite can
/// drive each query from the right index; per-row extras (path, tags) are computed only for
/// the page being returned.
pub fn search(c: &Connection, f: &Filter) -> Result<Vec<Value>> {
    use rusqlite::types::Value as V;
    let mut wh: Vec<String> = vec![];
    let mut ps: Vec<V> = vec![];
    let arg = |v: V, ps: &mut Vec<V>| {
        ps.push(v);
        format!("?{}", ps.len())
    };
    if f.missing {
        wh.push("a.hash IN (SELECT hash FROM locations WHERE present=0)".into());
    } else {
        wh.push("a.copies>0".into());
    }
    if f.duplicates {
        wh.push("a.copies>1".into());
    }
    // Rough match counts decide the plan: frequent terms are found fastest by walking the
    // sort index and probing a set; rare ones by collecting matches and sorting them.
    let mut estimate = i64::MAX;
    let q = fts_query(&f.q);
    if !q.is_empty() {
        estimate = estimate.min(
            c.prepare_cached("SELECT count(*) FROM search_index WHERE search_index MATCH ?1")?
                .query_row([&q], |r| r.get(0))?,
        );
        let p = arg(V::Text(q), &mut ps);
        wh.push(format!(
            "a.rowid IN (SELECT rowid FROM search_index WHERE search_index MATCH {p})"
        ));
    }
    for (col, val) in [
        ("a.kind", &f.kind),
        ("a.color", &f.color),
        ("a.codec", &f.codec),
    ] {
        if !val.is_empty() {
            let p = arg(V::Text(val.clone()), &mut ps);
            wh.push(format!("{col}={p}"));
        }
    }
    if !f.device.is_empty() {
        let p = arg(V::Text(format!("%{}%", f.device)), &mut ps);
        wh.push(format!("a.device LIKE {p}"));
    }
    if let Some(t) = day_start(&f.from) {
        let p = arg(V::Integer(t), &mut ps);
        wh.push(format!("a.capture_ts>={p}"));
    }
    if let Some(t) = day_start(&f.to) {
        let p = arg(V::Integer(t + 86_400), &mut ps);
        wh.push(format!("a.capture_ts<{p}"));
    }
    if f.min_mb > 0. {
        let p = arg(V::Integer((f.min_mb * 1048576.) as i64), &mut ps);
        wh.push(format!("a.size>={p}"));
    }
    if f.max_mb > 0. {
        let p = arg(V::Integer((f.max_mb * 1048576.) as i64), &mut ps);
        wh.push(format!("a.size<={p}"));
    }
    if f.min_duration > 0. {
        let p = arg(V::Real(f.min_duration), &mut ps);
        wh.push(format!("a.duration>={p}"));
    }
    if f.max_duration > 0. {
        let p = arg(V::Real(f.max_duration), &mut ps);
        wh.push(format!("a.duration<={p}"));
    }
    if f.min_width > 0 {
        let p = arg(V::Integer(f.min_width as i64), &mut ps);
        wh.push(format!("a.width>={p}"));
    }
    if f.min_height > 0 {
        let p = arg(V::Integer(f.min_height as i64), &mut ps);
        wh.push(format!("a.height>={p}"));
    }
    match f.orientation.as_str() {
        "landscape" => wh.push("a.width>a.height".into()),
        "portrait" => wh.push("a.height>a.width".into()),
        "square" => wh.push("a.width=a.height AND a.width>0".into()),
        _ => {}
    }
    if !f.tag.is_empty() {
        estimate = estimate.min(
            c.prepare_cached("SELECT count(*) FROM tags WHERE name=?1")?
                .query_row([&f.tag], |r| r.get(0))?,
        );
        let p = arg(V::Text(f.tag.clone()), &mut ps);
        wh.push(format!("a.hash IN (SELECT hash FROM tags WHERE name={p})"));
    }
    let selective = f.person > 0 || f.event > 0 || f.missing || f.duplicates;
    if f.person > 0 {
        let p = arg(V::Integer(f.person), &mut ps);
        wh.push(format!(
            "a.hash IN (SELECT hash FROM faces WHERE person_id={p})"
        ));
    }
    if f.event > 0 {
        let p = arg(V::Integer(f.event), &mut ps);
        wh.push(format!("a.event_id={p}"));
    }
    let (order, index) = match f.sort.as_str() {
        "oldest" => ("a.capture_ts ASC, a.hash ASC", "a_date_hash"),
        "largest" => ("a.size DESC, a.hash DESC", "a_size_hash"),
        "smallest" => ("a.size ASC, a.hash ASC", "a_size_hash"),
        _ => ("a.capture_ts DESC, a.hash DESC", "a_date_hash"),
    };
    let walk = !selective && estimate != i64::MAX && estimate > 1500;
    let from = if walk {
        format!("assets a INDEXED BY {index}")
    } else {
        "assets a".to_string()
    };
    // Validated integers, inlined: a literal LIMIT lets SQLite stop the index scan early.
    let limit = if f.limit == 0 {
        80
    } else {
        f.limit.clamp(1, 200)
    };
    let offset = f.offset.clamp(0, 10_000_000);
    let sql = format!(
        r#"SELECT a.hash,a.kind,a.size,a.width,a.height,a.duration,a.capture_ts,a.color,a.caption,a.ai_state,
  COALESCE((SELECT path FROM locations WHERE hash=a.hash AND present=1 ORDER BY (lower(path) LIKE '%copy%' OR lower(path) LIKE '%backup%'), length(path), path LIMIT 1),
           (SELECT path FROM locations WHERE hash=a.hash LIMIT 1),''),
  a.copies,
  COALESCE((SELECT group_concat(name,', ') FROM tags WHERE hash=a.hash AND source IN ('ai','user') AND name NOT IN ('no detected faces','people')),'')
FROM (SELECT a.hash FROM {from} WHERE {} ORDER BY {order} LIMIT {limit} OFFSET {offset}) page
JOIN assets a ON a.hash=page.hash ORDER BY {order}"#,
        wh.join(" AND ")
    );
    let mut s = c.prepare_cached(&sql)?;
    let rows = s.query_map(rusqlite::params_from_iter(ps), |r| {
        Ok(json!({"hash":r.get::<_,String>(0)?,"kind":r.get::<_,String>(1)?,"size":r.get::<_,i64>(2)?,"width":r.get::<_,i64>(3)?,"height":r.get::<_,i64>(4)?,"duration":r.get::<_,f64>(5)?,"capture_ts":r.get::<_,i64>(6)?,"color":r.get::<_,String>(7)?,"caption":r.get::<_,String>(8)?,"ai_state":r.get::<_,String>(9)?,"path":r.get::<_,String>(10)?,"copies":r.get::<_,i64>(11)?,"tags":r.get::<_,String>(12)?}))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
/// Every word must match, each as a prefix ("wed" finds wedding).
pub fn fts_query(q: &str) -> String {
    q.split_whitespace()
        .take(20)
        .map(|w| format!("\"{}\"*", w.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" AND ")
}
fn day_start(d: &str) -> Option<i64> {
    chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|d| d.and_utc().timestamp())
}
pub fn similar(c: &Connection, h: &str) -> Result<Vec<Value>> {
    let (ph, em, frames, kind): (String, Option<Vec<u8>>, String, String) = c.query_row(
        "SELECT phash,embedding,frame_hashes,kind FROM assets WHERE hash=?1",
        [h],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let fs: Vec<String> = serde_json::from_str(&frames).unwrap_or_default();
    let mut s = c.prepare(
        "SELECT hash,phash,embedding,frame_hashes FROM assets WHERE hash!=?1 AND kind=?2",
    )?;
    let mut rows = s.query(params![h, kind])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let other: String = r.get(0)?;
        let p: String = r.get(1)?;
        let e: Option<Vec<u8>> = r.get(2)?;
        let g: Vec<String> = serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default();
        let d = if fs.is_empty() {
            fingerprint::distance(&ph, &p)
        } else if !g.is_empty() {
            let distances: Vec<u32> = fs
                .iter()
                .filter_map(|a| g.iter().filter_map(|b| fingerprint::distance(a, b)).min())
                .collect();
            if distances.is_empty() {
                None
            } else {
                Some(distances.iter().sum::<u32>() / distances.len() as u32)
            }
        } else {
            None
        };
        let sim = em
            .as_ref()
            .zip(e.as_ref())
            .map(|(a, b)| fingerprint::cosine(a, b));
        if d.is_some_and(|x| x <= 12) || sim.is_some_and(|x| x >= 0.75) {
            let rank = d
                .map(|x| 1. - x as f32 / 64.)
                .unwrap_or(0.)
                .max(sim.unwrap_or(0.));
            out.push((
                rank,
                json!({"hash":other,"hamming":d,"semantic":sim,"score":rank}),
            ));
            if out.len() > 400 {
                out.sort_by(|a, b| b.0.total_cmp(&a.0));
                out.truncate(100);
            }
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(out.into_iter().take(100).map(|x| x.1).collect())
}
pub fn rename_person(c: &Connection, id: i64, name: &str) -> Result<()> {
    c.execute(
        "UPDATE people SET name=?1 WHERE id=?2",
        params![name.trim(), id],
    )?;
    let mut s = c.prepare("SELECT DISTINCT hash FROM faces WHERE person_id=?1")?;
    for h in s.query_map([id], |r| r.get::<_, String>(0))? {
        refresh(c, &h?)?;
    }
    Ok(())
}
pub fn rename_event(c: &Connection, id: i64, name: &str) -> Result<()> {
    c.execute(
        "UPDATE events SET name=?1 WHERE id=?2",
        params![name.trim(), id],
    )?;
    let mut s = c.prepare("SELECT hash FROM assets WHERE event_id=?1")?;
    for h in s.query_map([id], |r| r.get::<_, String>(0))? {
        refresh(c, &h?)?;
    }
    Ok(())
}
pub fn lists(c: &Connection, what: &str) -> Result<Vec<Value>> {
    let sql = match what {
        // People with at least one face in a file still on disk; clearest face as cover.
        "people" => {
            r#"SELECT p.id, p.name, x.n,
                (SELECT hash FROM faces WHERE person_id=p.id ORDER BY score DESC, id LIMIT 1),
                (SELECT id FROM faces WHERE person_id=p.id ORDER BY score DESC, id LIMIT 1),
                0, 0, ''
              FROM (SELECT f.person_id pid, count(DISTINCT f.hash) n FROM faces f JOIN assets a ON a.hash=f.hash AND a.copies>0 GROUP BY f.person_id) x
              JOIN people p ON p.id=x.pid
              ORDER BY (p.name!='') DESC, x.n DESC, p.id"#
        }
        "events" => {
            r#"SELECT id, name, item_count, cover, 0, start, end, top_tags
              FROM events WHERE item_count>0 ORDER BY start DESC"#
        }
        _ => anyhow::bail!("Unknown list"),
    };
    let mut s = c.prepare_cached(sql)?;
    let rows = s.query_map([], |r| {
        Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"count":r.get::<_,i64>(2)?,"hash":r.get::<_,String>(3)?,"face":r.get::<_,i64>(4)?,"start":r.get::<_,i64>(5)?,"end":r.get::<_,i64>(6)?,"tags":r.get::<_,String>(7)?}))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
/// Instant-search suggestions: named people and events matching any word prefix.
pub fn suggest_people(c: &Connection, q: &str) -> Result<Vec<Value>> {
    let mut s = c.prepare_cached(
        r#"SELECT p.id, p.name,
             (SELECT count(DISTINCT hash) FROM faces WHERE person_id=p.id),
             (SELECT hash FROM faces WHERE person_id=p.id ORDER BY score DESC, id LIMIT 1),
             (SELECT id FROM faces WHERE person_id=p.id ORDER BY score DESC, id LIMIT 1)
           FROM people p WHERE p.name!='' AND (p.name LIKE ?1||'%' OR p.name LIKE '% '||?1||'%')
           ORDER BY 3 DESC LIMIT 6"#,
    )?;
    let rows = s.query_map([q], |r| {
        Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"count":r.get::<_,i64>(2)?,"hash":r.get::<_,Option<String>>(3)?,"face":r.get::<_,Option<i64>>(4)?}))
    })?;
    Ok(rows
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter(|v| !v["hash"].is_null())
        .collect())
}
pub fn suggest_events(c: &Connection, q: &str) -> Result<Vec<Value>> {
    let mut s = c.prepare_cached(
        r#"SELECT id, name, item_count, cover, start, end, top_tags FROM events
           WHERE item_count>0 AND (name LIKE ?1||'%' OR name LIKE '% '||?1||'%' OR top_tags LIKE ?1||'%' OR top_tags LIKE '%|'||?1||'%')
           ORDER BY (name!='') DESC, item_count DESC LIMIT 4"#,
    )?;
    let rows = s.query_map([q], |r| {
        Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"count":r.get::<_,i64>(2)?,"hash":r.get::<_,String>(3)?,"start":r.get::<_,i64>(4)?,"end":r.get::<_,i64>(5)?,"tags":r.get::<_,String>(6)?}))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
pub fn face_cluster(
    c: &Connection,
    h: &str,
    bbox: &str,
    frame: f64,
    emb: &[u8],
    score: f32,
    threshold: f32,
    exclude: &[i64],
) -> Result<i64> {
    let mut s = c.prepare_cached("SELECT id,exemplar FROM people WHERE exemplar IS NOT NULL")?;
    let mut rows = s.query([])?;
    let mut best = (0, threshold);
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        // Two faces in the same picture are never the same person.
        if exclude.contains(&id) {
            continue;
        }
        let e: Vec<u8> = r.get(1)?;
        let sim = fingerprint::cosine(&e, emb);
        if sim > best.1 {
            best = (id, sim)
        }
    }
    drop(rows);
    drop(s);
    let id = if best.0 == 0 {
        c.execute("INSERT INTO people(exemplar) VALUES (?1)", [emb])?;
        c.last_insert_rowid()
    } else {
        best.0
    };
    c.execute(
        "INSERT INTO faces(hash,person_id,bbox,frame,embedding,score) VALUES (?1,?2,?3,?4,?5,?6)",
        params![h, id, bbox, frame, emb, score],
    )?;
    Ok(id)
}
pub fn verify(c: &Connection, h: &str) -> Result<Value> {
    let p = best_path(c, h)?;
    let actual = fingerprint::exact(Path::new(&p))?;
    Ok(json!({"path":p,"expected":h,"actual":actual,"match":actual==h}))
}
/// Every descriptive tag with how many files carry it. Callers cache this (see main.rs):
/// it reads the whole tag index, which is too costly to repeat on each keystroke.
pub fn tag_counts(c: &Connection) -> Result<Vec<(String, i64, bool)>> {
    let mut s = c.prepare_cached(
        r#"SELECT name, count(*) n, max(source='user') FROM tags
           WHERE source IN ('ai','user','event-inferred') AND name NOT IN ('no detected faces','person')
             AND name NOT GLOB '*[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]*' 
           GROUP BY name ORDER BY n DESC, name"#,
    )?;
    let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Meta;
    fn db() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let c = open(dir.path()).unwrap();
        init(&c).unwrap();
        (dir, c)
    }
    fn add(c: &Connection, n: u8, path: &str, ts: i64, size: u64) -> String {
        let h = format!("{:064x}", n);
        let m = Meta {
            kind: "image".into(),
            size,
            width: 800,
            height: 600,
            capture_ts: ts,
            color: "blue".into(),
            ..Default::default()
        };
        insert_asset(c, &h, &m).unwrap();
        link(c, path, &h, size, 1, "/p", 1).unwrap();
        h
    }
    fn hashes(c: &Connection, f: Filter) -> Vec<String> {
        search(c, &f)
            .unwrap()
            .into_iter()
            .map(|v| v["hash"].as_str().unwrap().to_string())
            .collect()
    }
    #[test]
    fn search_filters_triggers_and_lists() {
        let (_d, c) = db();
        let a = add(&c, 1, "/p/wedding/ceremony.jpg", 1_700_000_000, 2_000_000);
        let b = add(&c, 2, "/p/beach.jpg", 1_710_000_000, 500_000);
        tag(&c, &a, "wedding", "ai", 0.8).unwrap();
        refresh(&c, &a).unwrap();
        // Newest first, text prefix, tag, size and date filters.
        assert_eq!(
            hashes(
                &c,
                Filter {
                    limit: 10,
                    ..Default::default()
                }
            ),
            [b.clone(), a.clone()]
        );
        assert_eq!(
            hashes(
                &c,
                Filter {
                    q: "wed".into(),
                    ..Default::default()
                }
            ),
            [a.clone()]
        );
        assert_eq!(
            hashes(
                &c,
                Filter {
                    tag: "wedding".into(),
                    ..Default::default()
                }
            ),
            [a.clone()]
        );
        assert_eq!(
            hashes(
                &c,
                Filter {
                    min_mb: 1.0,
                    ..Default::default()
                }
            ),
            [a.clone()]
        );
        assert_eq!(
            hashes(
                &c,
                Filter {
                    from: "2024-03-01".into(),
                    ..Default::default()
                }
            ),
            [b.clone()]
        );
        assert!(hashes(
            &c,
            Filter {
                q: "mountain".into(),
                ..Default::default()
            }
        )
        .is_empty());
        // A second copy makes a duplicate; the trigger keeps the count exact.
        link(&c, "/p/backup/ceremony.jpg", &a, 2_000_000, 1, "/p", 1).unwrap();
        assert_eq!(
            hashes(
                &c,
                Filter {
                    duplicates: true,
                    ..Default::default()
                }
            ),
            [a.clone()]
        );
        // Both copies gone: hidden from the library, listed under missing, not counted.
        c.execute("UPDATE locations SET present=0 WHERE hash=?1", [&a])
            .unwrap();
        assert_eq!(hashes(&c, Filter::default()), [b.clone()]);
        assert_eq!(
            hashes(
                &c,
                Filter {
                    missing: true,
                    ..Default::default()
                }
            ),
            [a.clone()]
        );
        let s = stats(&c).unwrap();
        assert_eq!(
            (
                s["assets"].as_i64(),
                s["duplicates"].as_i64(),
                s["bytes"].as_i64()
            ),
            (Some(1), Some(0), Some(500_000))
        );
        // Search entries are replaced, not duplicated, on refresh.
        refresh(&c, &b).unwrap();
        refresh(&c, &b).unwrap();
        let n: i64 = c
            .query_row("SELECT count(*) FROM search_index", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2);
        assert_eq!(tag_counts(&c).unwrap()[0].0, "wedding");
        lists(&c, "people").unwrap();
        lists(&c, "events").unwrap();
        refresh_event_summaries(&c).unwrap();
    }
}
#[cfg(test)]
mod bench {
    // TAGS_BENCH_DB=/path/library.sqlite3 cargo test --release bench_ -- --nocapture --ignored
    #[test]
    #[ignore]
    fn bench_queries() {
        let Some(p) = std::env::var_os("TAGS_BENCH_DB") else {
            return;
        };
        let c = super::open(std::path::Path::new(&p).parent().unwrap()).unwrap();
        let run = |name: &str, f: super::Filter| {
            let t = std::time::Instant::now();
            let n = super::search(&c, &f).unwrap().len();
            println!(
                "{name:18} {:7.1} ms  rows={n}",
                t.elapsed().as_secs_f64() * 1000.
            );
        };
        for _ in 0..2 {
            run(
                "page",
                super::Filter {
                    limit: 120,
                    ..Default::default()
                },
            );
            run(
                "beach",
                super::Filter {
                    q: "beach".into(),
                    limit: 120,
                    ..Default::default()
                },
            );
            run(
                "tag pet",
                super::Filter {
                    tag: "pet".into(),
                    limit: 120,
                    ..Default::default()
                },
            );
            run(
                "largest",
                super::Filter {
                    sort: "largest".into(),
                    limit: 120,
                    ..Default::default()
                },
            );
            run(
                "mou",
                super::Filter {
                    q: "mou".into(),
                    limit: 120,
                    ..Default::default()
                },
            );
            run(
                "w",
                super::Filter {
                    q: "w".into(),
                    limit: 24,
                    ..Default::default()
                },
            );
            run(
                "iphone 2019",
                super::Filter {
                    q: "iphone 2019".into(),
                    limit: 120,
                    ..Default::default()
                },
            );
            run(
                "rare: receipt",
                super::Filter {
                    q: "receipt".into(),
                    limit: 120,
                    ..Default::default()
                },
            );
            run(
                "tag snow",
                super::Filter {
                    tag: "snowy mountains".into(),
                    limit: 120,
                    ..Default::default()
                },
            );
            let t = std::time::Instant::now();
            let n = super::tag_counts(&c).unwrap().len();
            println!(
                "tag_counts         {:7.1} ms  rows={n}",
                t.elapsed().as_secs_f64() * 1000.
            );
            let t = std::time::Instant::now();
            let n = super::lists(&c, "people").unwrap().len();
            println!(
                "people             {:7.1} ms  rows={n}",
                t.elapsed().as_secs_f64() * 1000.
            );
        }
        println!("sqlite {}", rusqlite::version());
    }
}
