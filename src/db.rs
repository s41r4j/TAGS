use crate::{
    fingerprint,
    media::{date_string, Meta},
};
use anyhow::{Context, Result};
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
CREATE TABLE IF NOT EXISTS ocr(hash TEXT PRIMARY KEY, text TEXT NOT NULL DEFAULT '', v INTEGER NOT NULL);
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
    // What's said in each video (speech.rs). Made first: the search text reads it.
    tx.execute_batch("CREATE TABLE IF NOT EXISTS speech(hash TEXT PRIMARY KEY, text TEXT NOT NULL DEFAULT '', lang TEXT NOT NULL DEFAULT '', v INTEGER NOT NULL DEFAULT 0);")?;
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
    if !has_column(&tx, "assets", "quality")? {
        // How good each photo looks (quality.rs), filled in as photos are analysed and, for
        // older ones, from their thumbnails while the computer is idle.
        tx.execute_batch("ALTER TABLE assets ADD COLUMN quality REAL;")?;
    }
    if !has_column(&tx, "assets", "described")? {
        // Which version of on-device photo descriptions has seen each photo (describe.rs).
        tx.execute_batch("ALTER TABLE assets ADD COLUMN described INTEGER NOT NULL DEFAULT 0;")?;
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
    if version < 4 {
        // Schema 4: 540-label vocabulary, colours measured by coverage, faces grouped against
        // every face of a person. Analyse everything again (names and merges are kept), and
        // replace the old resolution tags with 8K / 4K / Full HD / HD / SD.
        tx.execute_batch(&format!(
            "UPDATE assets SET ai_state='pending', ai_error='' WHERE ai_state IN ('done','error');
             DELETE FROM tags WHERE source='metadata' AND name IN ('4K or larger','HD or larger','small resolution');
             INSERT OR REPLACE INTO tags(hash,name,source,confidence)
               SELECT hash, CASE WHEN max(width,height)>=7680 THEN '8K' WHEN max(width,height)>=3840 THEN '4K'
                 WHEN max(width,height)>=1920 THEN 'Full HD' WHEN max(width,height)>=1280 THEN 'HD' ELSE 'SD' END,
                 'metadata', 1 FROM assets WHERE width>0;
             DELETE FROM search_index;
             INSERT INTO search_index(rowid,hash,content) SELECT a.rowid, a.hash, {SEARCH_CONTENT} FROM assets a;
             PRAGMA user_version=4;"
        ))?;
    }
    if version < 5 {
        // File-type tags for files indexed before they existed.
        tx.execute_batch("CREATE TABLE IF NOT EXISTS rejected_tags(hash TEXT NOT NULL, name TEXT NOT NULL, PRIMARY KEY(hash, name));")?;
        let rows: Vec<(String, String)> = tx
            .prepare("SELECT path, hash FROM locations")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (p, h) in rows {
            tag_format(&tx, &p, &h)?;
        }
        tx.execute_batch(&format!(
            "DELETE FROM search_index;
             INSERT INTO search_index(rowid,hash,content) SELECT a.rowid, a.hash, {SEARCH_CONTENT} FROM assets a;
             PRAGMA user_version=5;"
        ))?;
    }
    tx.execute_batch(r#"
CREATE INDEX IF NOT EXISTS tags_src_name ON tags(source, name);
CREATE INDEX IF NOT EXISTS a_date_hash ON assets(capture_ts, hash);
CREATE INDEX IF NOT EXISTS a_size_hash ON assets(size, hash);
CREATE INDEX IF NOT EXISTS a_quality_hash ON assets(quality, hash);
CREATE TABLE IF NOT EXISTS drives(id TEXT PRIMARY KEY, name TEXT NOT NULL, mount TEXT NOT NULL, decision TEXT NOT NULL DEFAULT 'ask', total INTEGER NOT NULL DEFAULT 0, first_seen INTEGER NOT NULL DEFAULT (unixepoch()), last_seen INTEGER NOT NULL DEFAULT (unixepoch()));
CREATE TABLE IF NOT EXISTS albums(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, filter TEXT NOT NULL, created INTEGER DEFAULT (unixepoch()));
CREATE INDEX IF NOT EXISTS a_copies ON assets(copies);
CREATE INDEX IF NOT EXISTS tags_name_hash ON tags(name, hash);
CREATE INDEX IF NOT EXISTS loc_missing ON locations(present, hash);
CREATE TABLE IF NOT EXISTS queue(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, root TEXT NOT NULL, kind TEXT NOT NULL, size INTEGER NOT NULL, mtime_ns INTEGER NOT NULL, seen INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS queue_root ON queue(root, seen);
CREATE INDEX IF NOT EXISTS a_ai_created ON assets(ai_state, created);
CREATE TABLE IF NOT EXISTS not_same(a INTEGER NOT NULL, b INTEGER NOT NULL, PRIMARY KEY(a, b));
CREATE TABLE IF NOT EXISTS merges(id INTEGER PRIMARY KEY, into_id INTEGER NOT NULL, into_name TEXT NOT NULL DEFAULT '', from_id INTEGER NOT NULL, from_name TEXT NOT NULL DEFAULT '', from_exemplar BLOB, faces TEXT NOT NULL, created INTEGER DEFAULT (unixepoch()));
CREATE INDEX IF NOT EXISTS merges_into ON merges(into_id);
CREATE TABLE IF NOT EXISTS rejected_tags(hash TEXT NOT NULL, name TEXT NOT NULL, PRIMARY KEY(hash, name));
CREATE TABLE IF NOT EXISTS thumb_v(hash TEXT PRIMARY KEY, v INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS scene_v(hash TEXT PRIMARY KEY, v INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS rejected_faces(id INTEGER PRIMARY KEY, hash TEXT NOT NULL, bbox TEXT NOT NULL, frame REAL DEFAULT 0, data TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS rejected_faces_hash ON rejected_faces(hash);
CREATE INDEX IF NOT EXISTS queue_recent ON queue(mtime_ns DESC,id);
CREATE TABLE IF NOT EXISTS event_dirty(id INTEGER PRIMARY KEY);
CREATE TRIGGER IF NOT EXISTS event_tag_removed AFTER DELETE ON tags
WHEN OLD.source='ai' AND OLD.name IN ('wedding','wedding ceremony','birthday party','Christmas celebration','Diwali celebration','festival','graduation','concert','sports event','family gathering')
BEGIN INSERT OR IGNORE INTO event_dirty VALUES(1); END;
CREATE TRIGGER IF NOT EXISTS event_tag_added AFTER INSERT ON tags
WHEN NEW.source='ai' AND NEW.name IN ('wedding','wedding ceremony','birthday party','Christmas celebration','Diwali celebration','festival','graduation','concert','sports event','family gathering')
BEGIN INSERT OR IGNORE INTO event_dirty VALUES(1); END;
CREATE TABLE IF NOT EXISTS face_revision(id INTEGER PRIMARY KEY, revision INTEGER NOT NULL);
INSERT OR IGNORE INTO face_revision VALUES(1,0);
CREATE TRIGGER IF NOT EXISTS face_insert AFTER INSERT ON faces BEGIN UPDATE face_revision SET revision=revision+1; END;
CREATE TRIGGER IF NOT EXISTS face_delete AFTER DELETE ON faces BEGIN UPDATE face_revision SET revision=revision+1; END;
CREATE TRIGGER IF NOT EXISTS face_update AFTER UPDATE ON faces BEGIN UPDATE face_revision SET revision=revision+1; END;
CREATE TRIGGER IF NOT EXISTS person_name AFTER UPDATE OF name ON people BEGIN UPDATE face_revision SET revision=revision+1; END;
CREATE TABLE IF NOT EXISTS stage_retry(hash TEXT NOT NULL, stage TEXT NOT NULL, due INTEGER NOT NULL, attempts INTEGER NOT NULL, error TEXT NOT NULL, PRIMARY KEY(hash,stage));
CREATE TABLE IF NOT EXISTS vector_changes(seq INTEGER PRIMARY KEY AUTOINCREMENT, hash TEXT UNIQUE NOT NULL, rebuild INTEGER NOT NULL);
CREATE TRIGGER IF NOT EXISTS vector_change AFTER UPDATE OF embedding,ai_state,copies ON assets
WHEN (OLD.ai_state='done' OR NEW.ai_state='done') AND
  (OLD.ai_state!=NEW.ai_state OR (OLD.copies>0)!=(NEW.copies>0) OR OLD.embedding IS NOT NEW.embedding)
BEGIN
  INSERT INTO vector_changes(hash,rebuild) VALUES(NEW.hash,OLD.ai_state='done' AND OLD.copies>0)
  ON CONFLICT(hash) DO UPDATE SET seq=(SELECT max(seq)+1 FROM vector_changes),rebuild=1;
END;
CREATE TRIGGER IF NOT EXISTS vector_remove AFTER DELETE ON assets WHEN OLD.ai_state='done' BEGIN
  INSERT INTO vector_changes(hash,rebuild) VALUES(OLD.hash,1)
  ON CONFLICT(hash) DO UPDATE SET seq=(SELECT max(seq)+1 FROM vector_changes),rebuild=1;
END;
CREATE TABLE IF NOT EXISTS frame_vecs(hash TEXT NOT NULL, t REAL NOT NULL, embedding BLOB NOT NULL, PRIMARY KEY(hash, t));
CREATE TABLE IF NOT EXISTS undo_log(id INTEGER PRIMARY KEY, label TEXT NOT NULL, data TEXT NOT NULL, created INTEGER DEFAULT (unixepoch()));
CREATE TABLE IF NOT EXISTS hidden(hash TEXT PRIMARY KEY, likelihood REAL NOT NULL, verdict TEXT NOT NULL, methods TEXT NOT NULL DEFAULT '', v INTEGER NOT NULL, checked INTEGER DEFAULT (unixepoch()));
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
/// Keep failures distinct from a successful empty result. Back off from 30 minutes to one day.
pub fn defer(c: &Connection, hash: &str, stage: &str, error: &anyhow::Error) -> Result<()> {
    c.execute(
        "INSERT INTO stage_retry VALUES(?1,?2,unixepoch()+1800,1,?3)
         ON CONFLICT(hash,stage) DO UPDATE SET attempts=attempts+1,
         due=unixepoch()+min(86400,1800 << min(attempts,6)), error=excluded.error",
        params![hash, stage, error.to_string().chars().take(300).collect::<String>()],
    )?;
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
/// people's names, the event name, the words read in the picture and the words said in a video. The FTS row id equals
/// the asset row id.
const SEARCH_CONTENT: &str = "a.kind||' '||COALESCE(a.caption,'')||' '||COALESCE(a.device,'')||' '||COALESCE(a.color,'')||' '||COALESCE(a.codec,'')||' '||COALESCE(strftime('%Y-%m-%d',a.capture_ts,'unixepoch'),'')||' '||COALESCE((SELECT group_concat(path,' ') FROM locations WHERE hash=a.hash AND present=1),'')||' '||COALESCE((SELECT group_concat(name,' ') FROM tags WHERE hash=a.hash),'')||' '||COALESCE((SELECT group_concat(p.name,' ') FROM faces f JOIN people p ON p.id=f.person_id WHERE f.hash=a.hash),'')||' '||COALESCE((SELECT name FROM events WHERE id=a.event_id),'')||' '||COALESCE((SELECT text FROM ocr WHERE hash=a.hash),'')||' '||COALESCE((SELECT text FROM speech WHERE hash=a.hash),'')";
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
        c.prepare_cached("INSERT OR REPLACE INTO tags(hash,name,source,confidence) VALUES (?1,?2,?3,?4)")?
            .execute(params![h, name, source, confidence])?;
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
/// Add a discovered file to the index queue, or refresh it if it is already queued. The row
/// keeps its ID. Recent file changes go first, with discovery order breaking ties.
#[allow(clippy::too_many_arguments)]
pub fn enqueue(
    c: &Connection,
    path: &str,
    root: &str,
    kind: &str,
    size: u64,
    mt: i64,
    seen: i64,
) -> Result<()> {
    c.prepare_cached("INSERT INTO queue(path,root,kind,size,mtime_ns,seen) VALUES (?1,?2,?3,?4,?5,?6) ON CONFLICT(path) DO UPDATE SET root=excluded.root,kind=excluded.kind,size=excluded.size,mtime_ns=excluded.mtime_ns,seen=excluded.seen")?
        .execute(params![path, root, kind, size, mt, seen])?;
    Ok(())
}
pub struct Queued {
    pub id: i64,
    pub path: String,
    pub root: String,
    pub seen: i64,
}
pub fn queue_batch(c: &Connection, n: usize) -> Result<Vec<Queued>> {
    let mut s = c.prepare_cached("SELECT id,path,root,seen FROM queue ORDER BY mtime_ns DESC,id LIMIT ?1")?;
    let rows = s.query_map([n as i64], |r| {
        Ok(Queued {
            id: r.get(0)?,
            path: r.get(1)?,
            root: r.get(2)?,
            seen: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}
pub fn queue_len(c: &Connection) -> Result<i64> {
    Ok(c.query_row("SELECT count(*) FROM queue", [], |r| r.get(0))?)
}
/// What the queue panel shows: files waiting to be read and items waiting for AI.
pub fn queue_view(c: &Connection, n: usize) -> Result<Value> {
    let mut s = c.prepare_cached(
        "SELECT path,kind,size FROM queue ORDER BY mtime_ns DESC,id LIMIT ?1",
    )?;
    let upcoming = s
        .query_map([n as i64], |r| {
            Ok(json!({"path":r.get::<_,String>(0)?,"kind":r.get::<_,String>(1)?,"size":r.get::<_,i64>(2)?}))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut s = c.prepare_cached(
        "SELECT a.hash,a.kind,(SELECT path FROM locations l WHERE l.hash=a.hash AND l.present=1 LIMIT 1) FROM assets a WHERE a.ai_state='pending' AND a.copies>0 ORDER BY a.created DESC, a.rowid DESC LIMIT ?1",
    )?;
    let ai = s
        .query_map([n as i64], |r| {
            Ok(json!({"hash":r.get::<_,String>(0)?,"kind":r.get::<_,String>(1)?,"path":r.get::<_,Option<String>>(2)?.unwrap_or_default()}))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let by_kind = c.query_row(
        "SELECT COALESCE(sum(kind='image'),0),COALESCE(sum(kind='video'),0),COALESCE(sum(size),0) FROM queue",
        [],
        |r| Ok(json!({"images":r.get::<_,i64>(0)?,"videos":r.get::<_,i64>(1)?,"bytes":r.get::<_,i64>(2)?})),
    )?;
    Ok(json!({"index_pending":queue_len(c)?,"index_upcoming":upcoming,"index_mix":by_kind,"ai_upcoming":ai}))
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
    for (name, share) in &m.color_cover {
        tag(c, h, name, "color", *share)?;
    }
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
        tag(c, h, crate::media::quality(m.width, m.height), "metadata", 1.)?;
    }
    if let (Some(lat), Some(lon)) = (m.latitude, m.longitude) {
        tag_place(c, h, lat, lon)?;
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
/// Take everything at or under `prefix` out of the library: its locations are forgotten (the
/// files are not touched), so items only found there disappear, with their errors. Used when
/// the user ignores a file or folder; stopping ignoring brings them back on the next scan.
pub fn forget_under(c: &Connection, prefix: &str) -> Result<usize> {
    let p = prefix.trim_end_matches(['/', '\\']);
    let under = format!("{p}{}", std::path::MAIN_SEPARATOR);
    let tx = c.unchecked_transaction()?;
    let hashes: Vec<String> = tx
        .prepare("SELECT DISTINCT hash FROM locations WHERE path=?1 OR substr(path,1,length(?2))=?2")?
        .query_map(params![p, under], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    tx.execute(
        "INSERT INTO path_history(path,hash,action) SELECT path,hash,'ignored' FROM locations WHERE path=?1 OR substr(path,1,length(?2))=?2",
        params![p, under],
    )?;
    let n = tx.execute("DELETE FROM locations WHERE path=?1 OR substr(path,1,length(?2))=?2", params![p, under])?;
    tx.execute("DELETE FROM errors WHERE path=?1 OR substr(path,1,length(?2))=?2", params![p, under])?;
    tx.execute("DELETE FROM queue WHERE path=?1 OR substr(path,1,length(?2))=?2", params![p, under])?;
    for h in &hashes {
        refresh(&tx, h)?;
    }
    refresh_event_summaries(&tx)?;
    tx.commit()?;
    Ok(n)
}
/// Like `forget_under` for single files, in one transaction: files the scan now leaves out
/// (an icon or app picture a whole-computer scan once took) leave the library quietly
/// instead of showing as moved or deleted.
pub fn forget_paths(c: &Connection, paths: &[String]) -> Result<usize> {
    let tx = c.unchecked_transaction()?;
    let mut hashes = std::collections::HashSet::new();
    let mut n = 0;
    for p in paths {
        if let Some(h) = tx.query_row("SELECT hash FROM locations WHERE path=?1", [p], |r| r.get::<_, String>(0)).optional()? {
            tx.execute("INSERT INTO path_history(path,hash,action) VALUES (?1,?2,'ignored')", params![p, h])?;
            n += tx.execute("DELETE FROM locations WHERE path=?1", [p])?;
            tx.execute("DELETE FROM errors WHERE path=?1", [p])?;
            hashes.insert(h);
        }
    }
    for h in &hashes {
        refresh(&tx, h)?;
    }
    if n > 0 {
        refresh_event_summaries(&tx)?;
    }
    tx.commit()?;
    Ok(n)
}
/// Every tag `format_tag` can give.
pub const FORMAT_TAGS: &[&str] = &[
    "jpeg", "png", "gif", "heic", "webp", "avif", "tiff", "bmp", "svg", "raw", "mp4", "mov", "mkv",
    "webm", "avi", "3gp",
];
/// File type as a tag ("jpeg", "png", "gif", "heic", "raw", "mp4"…), from the extension.
pub fn format_tag(p: &str) -> Option<&'static str> {
    let ext = Path::new(p).extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "jpg" | "jpeg" | "jpe" | "jfif" => "jpeg",
        "png" => "png",
        "gif" => "gif",
        "heic" | "heif" => "heic",
        "webp" => "webp",
        "avif" => "avif",
        "tif" | "tiff" => "tiff",
        "bmp" => "bmp",
        "svg" => "svg",
        "dng" | "cr2" | "cr3" | "nef" | "arw" | "raf" | "orf" | "rw2" | "pef" | "srw" => "raw",
        "mp4" | "m4v" => "mp4",
        "mov" => "mov",
        "mkv" => "mkv",
        "webm" => "webm",
        "avi" => "avi",
        "3gp" => "3gp",
        _ => return None,
    })
}
fn tag_format(c: &Connection, p: &str, h: &str) -> Result<()> {
    if let Some(t) = format_tag(p) {
        c.execute(
            "INSERT OR IGNORE INTO tags(hash,name,source,confidence) SELECT ?1,?2,'format',1 WHERE NOT EXISTS(SELECT 1 FROM rejected_tags WHERE hash=?1 AND name=?2)",
            params![h, t],
        )?;
    }
    Ok(())
}
/// City, region and country tags for an item with GPS coordinates (offline lookup).
pub fn tag_place(c: &Connection, h: &str, lat: f64, lon: f64) -> Result<()> {
    if let Some(p) = crate::places::nearest(lat, lon) {
        for name in [&p.name, &p.region, &p.country] {
            if !name.is_empty() {
                c.execute(
                    "INSERT OR IGNORE INTO tags(hash,name,source,confidence) SELECT ?1,?2,'place',1 WHERE NOT EXISTS(SELECT 1 FROM rejected_tags WHERE hash=?1 AND name=?2)",
                    params![h, name],
                )?;
            }
        }
    }
    Ok(())
}
/// Name the places of items indexed before place names existed. Returns how many were named.
pub fn tag_places(c: &Connection) -> Result<usize> {
    let rows: Vec<(String, f64, f64)> = c
        .prepare("SELECT hash, lat, lon FROM assets WHERE lat IS NOT NULL AND lon IS NOT NULL AND NOT EXISTS(SELECT 1 FROM tags t WHERE t.hash=assets.hash AND t.source='place')")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let tx = c.unchecked_transaction()?;
    let mut n = 0;
    for (h, lat, lon) in rows {
        if crate::places::nearest(lat, lon).is_some() {
            tag_place(&tx, &h, lat, lon)?;
            refresh(&tx, &h)?;
            n += 1;
        }
    }
    tx.commit()?;
    Ok(n)
}
#[test]
fn format_tags_are_listed() {
    for p in ["a.JPG", "b.png", "c.gif", "d.HEIC", "e.cr3", "f.mov", "g.webm", "h.3gp"] {
        assert!(FORMAT_TAGS.contains(&format_tag(p).unwrap()), "{p}");
    }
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
    tag_format(c, p, h)?;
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
    v["queued"] = json!(queue_len(c)?);
    Ok(v)
}
pub fn detail(c: &Connection, h: &str) -> Result<Value> {
    let mut a=c.query_row("SELECT hash,kind,size,width,height,duration,codec,capture_ts,date_source,device,lat,lon,colors,color,phash,frame_hashes,fingerprint,warning,caption,ai_state,ai_error,event_id FROM assets WHERE hash=?1",[h],|r|Ok(json!({"hash":r.get::<_,String>(0)?,"kind":r.get::<_,String>(1)?,"size":r.get::<_,i64>(2)?,"width":r.get::<_,i64>(3)?,"height":r.get::<_,i64>(4)?,"duration":r.get::<_,f64>(5)?,"codec":r.get::<_,String>(6)?,"capture_ts":r.get::<_,i64>(7)?,"date_source":r.get::<_,String>(8)?,"device":r.get::<_,String>(9)?,"lat":r.get::<_,Option<f64>>(10)?,"lon":r.get::<_,Option<f64>>(11)?,"colors":r.get::<_,String>(12)?,"color":r.get::<_,String>(13)?,"phash":r.get::<_,String>(14)?,"frame_hashes":r.get::<_,String>(15)?,"fingerprint":r.get::<_,String>(16)?,"warning":r.get::<_,String>(17)?,"caption":r.get::<_,String>(18)?,"ai_state":r.get::<_,String>(19)?,"ai_error":r.get::<_,String>(20)?,"event_id":r.get::<_,Option<i64>>(21)?})))?;
    a["quality"] = json!(c.query_row("SELECT quality FROM assets WHERE hash=?1", [h], |r| r.get::<_, Option<f64>>(0))?);
    a["speech"] = json!(c.query_row("SELECT text FROM speech WHERE hash=?1", [h], |r| r.get::<_, String>(0)).optional()?.unwrap_or_default());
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
    a["text"] = json!(c
        .query_row("SELECT text FROM ocr WHERE hash=?1", [h], |r| r.get::<_, String>(0))
        .optional()?
        .unwrap_or_default());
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
    /// Content hash: only items taken within about 1 km of it.
    pub near: String,
    pub tag: String,
    pub offset: i64,
    pub limit: i64,
    pub sort: String,
    pub duplicates: bool,
    pub missing: bool,
    /// Hidden-content check results: "yes" (flagged), "no" (checked, nothing found),
    /// "checked". Also written in the search box as `hidden:yes`.
    pub hidden: String,
}
/// The columns of one library item as the wall shows it (`row_json` reads them).
const ROW_COLS: &str = r#"a.hash,a.kind,a.size,a.width,a.height,a.duration,a.capture_ts,a.color,a.caption,a.ai_state,
  COALESCE((SELECT path FROM locations WHERE hash=a.hash AND present=1 ORDER BY (lower(path) LIKE '%copy%' OR lower(path) LIKE '%backup%'), length(path), path LIMIT 1),
           (SELECT path FROM locations WHERE hash=a.hash LIMIT 1),''),
  a.copies, a.quality,
  COALESCE((SELECT group_concat(name,', ') FROM tags WHERE hash=a.hash AND source IN ('ai','detail','user','learned') AND name NOT IN ('no detected faces','people')),'')"#;
fn row_json(r: &rusqlite::Row) -> rusqlite::Result<Value> {
    Ok(json!({"hash":r.get::<_,String>(0)?,"kind":r.get::<_,String>(1)?,"size":r.get::<_,i64>(2)?,"width":r.get::<_,i64>(3)?,"height":r.get::<_,i64>(4)?,"duration":r.get::<_,f64>(5)?,"capture_ts":r.get::<_,i64>(6)?,"color":r.get::<_,String>(7)?,"caption":r.get::<_,String>(8)?,"ai_state":r.get::<_,String>(9)?,"path":r.get::<_,String>(10)?,"copies":r.get::<_,i64>(11)?,"quality":r.get::<_,Option<f64>>(12)?,"tags":r.get::<_,String>(13)?}))
}
/// Library items in the order given (items no longer in the library are left out).
pub fn rows(c: &Connection, hashes: &[&str]) -> Result<Vec<Value>> {
    let mut s = c.prepare_cached(&format!("SELECT {ROW_COLS} FROM assets a WHERE a.hash=?1 AND a.copies>0"))?;
    let mut out = vec![];
    for h in hashes {
        if let Some(v) = s.query_row([h], row_json).optional()? {
            out.push(v);
        }
    }
    Ok(out)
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
    // `hidden:yes|no|checked` in the search box is a filter, not a word to look for.
    let mut hidden = f.hidden.clone();
    let words: Vec<&str> = f
        .q
        .split_whitespace()
        .filter(|w| match w.to_lowercase().strip_prefix("hidden:") {
            Some(v) => {
                hidden = v.to_string();
                false
            }
            None => true,
        })
        .collect();
    match hidden.as_str() {
        "yes" | "true" | "found" => wh.push("a.hash IN (SELECT hash FROM hidden WHERE likelihood>=0.5)".into()),
        "no" | "false" | "clean" => wh.push("a.hash IN (SELECT hash FROM hidden WHERE likelihood<0.5)".into()),
        "checked" | "any" => wh.push("a.hash IN (SELECT hash FROM hidden)".into()),
        _ => {}
    }
    let q = fts_query(&words.join(" "));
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
    if !f.color.is_empty() {
        let p = arg(V::Text(format!("%,{},%", f.color)), &mut ps);
        wh.push(format!("(','||a.color||',') LIKE {p}"));
    }
    for (col, val) in [("a.kind", &f.kind), ("a.codec", &f.codec)] {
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
    if f.near.len() == 64 {
        let at: Option<(f64, f64)> = c
            .query_row("SELECT lat, lon FROM assets WHERE hash=?1 AND lat IS NOT NULL", [&f.near], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        let (lat, lon) = at.context("That item has no location")?;
        let dlon = 0.01 / lat.to_radians().cos().max(0.05);
        wh.push(format!(
            "a.lat BETWEEN {} AND {} AND a.lon BETWEEN {} AND {}",
            lat - 0.01, lat + 0.01, lon - dlon, lon + dlon
        ));
    }
    let selective = f.person > 0 || f.event > 0 || f.missing || f.duplicates || f.near.len() == 64;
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
        // Photos not scored yet (NULL) come last.
        "best" => ("a.quality DESC, a.hash DESC", "a_quality_hash"),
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
        r#"SELECT {ROW_COLS}
FROM (SELECT a.hash FROM {from} WHERE {} ORDER BY {order} LIMIT {limit} OFFSET {offset}) page
JOIN assets a ON a.hash=page.hash ORDER BY {order}"#,
        wh.join(" AND ")
    );
    let mut s = c.prepare_cached(&sql)?;
    let rows = s.query_map(rusqlite::params_from_iter(ps), row_json)?;
    let mut out: Vec<Value> = rows.collect::<rusqlite::Result<_>>()?;
    if f.person > 0 {
        // Where this person is in each picture, so a group photo can highlight them.
        let mut s = c.prepare_cached(
            "SELECT (SELECT bbox FROM faces WHERE hash=?1 AND person_id=?2 ORDER BY score DESC LIMIT 1),
                    (SELECT count(*) FROM faces WHERE hash=?1 AND frame=(SELECT frame FROM faces WHERE hash=?1 AND person_id=?2 ORDER BY score DESC LIMIT 1))",
        )?;
        for it in out.iter_mut() {
            let h = it["hash"].as_str().unwrap_or_default().to_string();
            let (bbox, n): (Option<String>, i64) = s.query_row(params![h, f.person], |r| Ok((r.get(0)?, r.get(1)?)))?;
            if let Some(b) = bbox.and_then(|b| serde_json::from_str::<Value>(&b).ok()) {
                it["focus"] = b;
                it["faces"] = json!(n);
            }
        }
    }
    Ok(out)
}
/// Every word must match, each as a prefix ("wed" finds wedding).
/// Each word must match (as a prefix). A word also matches its singular ("beaches" finds
/// beach) and the tags it means ("outside" finds outdoors; see `scene::synonyms`).
pub fn fts_query(q: &str) -> String {
    q.split_whitespace()
        .take(20)
        .map(|w| {
            let lw = w.to_lowercase();
            let mut alts = vec![lw.clone()];
            if lw.len() > 4 && lw.ends_with("es") && !lw.ends_with("ses") {
                alts.push(lw[..lw.len() - 2].to_string());
            }
            if lw.len() > 3 && lw.ends_with('s') && !lw.ends_with("ss") {
                alts.push(lw[..lw.len() - 1].to_string());
            }
            alts.extend(crate::scene::synonyms(&lw).iter().map(|x| x.to_string()));
            alts.dedup();
            let terms: Vec<String> = alts.iter().map(|a| format!("\"{}\"*", a.replace('"', "\"\""))).collect();
            if terms.len() == 1 {
                terms[0].clone()
            } else {
                format!("({})", terms.join(" OR "))
            }
        })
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
                (SELECT count(*) FROM merges WHERE into_id=p.id), 0, ''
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
    let mut out: Vec<Value> = rows.collect::<rusqlite::Result<_>>()?;
    if what == "people" {
        // Column 5 carries how many people were merged into this one (for "Unmerge").
        for p in out.iter_mut() {
            p["merged"] = p["start"].clone();
        }
    }
    Ok(out)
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
/// Assign a face to a person. A person's identity is every face already filed under them, not
/// one sample face: the same person seen from the front, in profile or wearing a mask can differ
/// a lot from any single picture, but is usually close to at least one of them. A face joins a
/// person when its closest face there reaches `threshold` (SFace cosine; its authors'
/// same-person cut-off is 0.363).
///
/// Faces in one picture are usually different people, so a person who already has a face in
/// this picture (or video) is only joined on stronger evidence: that face itself is close
/// (≥ SAME_PICTURE), or a face in another picture is very close (≥ STRONG). That keeps two
/// friends in a selfie apart but lets a triptych or photo strip of one person stay one person.
///
/// Among candidates prefer the closest, using names to break ties; the face's previous person
/// (`previous`, when the picture is analysed again) gets a small edge so groups stay stable.
/// With no match it returns to a previous person, else starts a new one, so re-analysis keeps
/// names and "same as" merges.
#[allow(clippy::too_many_arguments)] // one face's facts, passed as they come from the detector
#[cfg(test)]
pub fn face_cluster(
    c: &Connection,
    h: &str,
    bbox: &str,
    frame: f64,
    emb: &[u8],
    score: f32,
    threshold: f32,
    previous: &[i64],
) -> Result<i64> {
    FaceIndex::default().cluster(c, h, bbox, frame, emb, score, threshold, previous)
}

struct IndexedFace {
    person: i64,
    hash: String,
    emb: Vec<u8>,
    norm: f32,
    named: bool,
}

#[derive(Default)]
pub struct FaceIndex {
    revision: Option<i64>,
    rows: Vec<IndexedFace>,
}

fn norm(e: &[u8]) -> f32 {
    e.iter().map(|&x| (x as i8 as i32).pow(2)).sum::<i32>() as f32
}

impl FaceIndex {
    fn sync(&mut self, c: &Connection) -> Result<i64> {
        let rev = c
            .prepare_cached("SELECT revision FROM face_revision WHERE id=1")?
            .query_row([], |r| r.get(0))?;
        if self.revision != Some(rev) {
            self.rows = c
                .prepare_cached(
                    "SELECT f.person_id,f.hash,f.embedding,p.name!='' FROM faces f JOIN people p ON p.id=f.person_id",
                )?
                .query_map([], |r| {
                    let emb: Vec<u8> = r.get(2)?;
                    Ok(IndexedFace {
                        person: r.get(0)?,
                        hash: r.get(1)?,
                        norm: norm(&emb),
                        emb,
                        named: r.get(3)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            self.revision = Some(rev);
        }
        Ok(rev)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn cluster(
        &mut self,
        c: &Connection,
        h: &str,
        bbox: &str,
        frame: f64,
        emb: &[u8],
        score: f32,
        threshold: f32,
        previous: &[i64],
    ) -> Result<i64> {
        const SAME_PICTURE: f32 = 0.45;
        const STRONG: f32 = 0.55;
        // person -> (closest face elsewhere, closest face in this picture, named)
        let mut close: std::collections::HashMap<i64, (f32, f32, bool)> = Default::default();
        let rev = self.sync(c)?;
        let query_norm = norm(emb);
        for face in &self.rows {
            let same = face.hash == h;
            if face.emb.len() != emb.len() || emb.is_empty() {
                continue;
            }
            let dot: i32 = face
                .emb
                .iter()
                .zip(emb)
                .map(|(&a, &b)| a as i8 as i32 * b as i8 as i32)
                .sum();
            let sim = dot as f32 / (face.norm * query_norm).sqrt().max(1e-9);
            if !same && sim < threshold {
                continue;
            }
            let x = close.entry(face.person).or_insert((-1., -1., face.named));
            if same {
                x.1 = x.1.max(sim);
            } else {
                x.0 = x.0.max(sim);
            }
        }
        let usable = |(other, same, _): &(f32, f32, bool)| {
            let in_picture = *same > -1.;
            other.max(*same) >= threshold && (!in_picture || *same >= SAME_PICTURE || *other >= STRONG)
        };
        let pick = close
            .iter()
            .filter(|(_, x)| usable(x))
            .max_by(|a, b| {
                let rank = |(id, (other, same, named)): &(&i64, &(f32, f32, bool))| {
                    let edge = if previous.contains(id) { 0.05 } else { 0. };
                    (*named, other.max(*same) + edge)
                };
                let (ra, rb) = (rank(a), rank(b));
                ra.1.total_cmp(&rb.1).then(ra.0.cmp(&rb.0)).then_with(|| b.0.cmp(a.0))
            })
            .map(|(id, _)| *id);
        let reuse = || -> Result<Option<i64>> {
            for id in previous {
                // Not a person already holding a different face of this picture.
                if close.get(id).is_some_and(|x| x.1 > -1.) {
                    continue;
                }
                if c.query_row("SELECT EXISTS(SELECT 1 FROM people WHERE id=?1)", [id], |r| r.get(0))? {
                    return Ok(Some(*id));
                }
            }
            Ok(None)
        };
        let id = match pick {
            Some(id) => id,
            None => match reuse()? {
                Some(id) => id,
                None => {
                    c.execute("INSERT INTO people(exemplar) VALUES (?1)", [emb])?;
                    c.last_insert_rowid()
                }
            },
        };
        c.execute(
            "INSERT INTO faces(hash,person_id,bbox,frame,embedding,score) VALUES (?1,?2,?3,?4,?5,?6)",
            params![h, id, bbox, frame, emb, score],
        )?;
        let named = c
            .prepare_cached("SELECT name!='' FROM people WHERE id=?1")?
            .query_row([id], |r| r.get(0))?;
        self.rows.push(IndexedFace {
            person: id,
            hash: h.to_owned(),
            emb: emb.to_owned(),
            norm: query_norm,
            named,
        });
        self.revision = Some(rev + 1);
        Ok(id)
    }
}

/// Other people ranked by how alike their closest faces are to this person's, for "Same as…".
pub fn similar_people(c: &Connection, id: i64) -> Result<Vec<Value>> {
    let mut s = c.prepare_cached(
        "SELECT f.person_id, f.embedding FROM faces f JOIN assets a ON a.hash=f.hash AND a.copies>0 WHERE f.person_id IS NOT NULL",
    )?;
    let rows: Vec<(i64, Vec<u8>)> = s
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mine: Vec<&Vec<u8>> = rows.iter().filter(|r| r.0 == id).map(|r| &r.1).collect();
    let mut best: std::collections::HashMap<i64, f32> = Default::default();
    for (pid, e) in rows.iter().filter(|r| r.0 != id) {
        let sim = mine.iter().map(|m| fingerprint::cosine(m, e)).fold(-1., f32::max);
        let b = best.entry(*pid).or_insert(-1.);
        *b = b.max(sim);
    }
    let all = lists(c, "people")?;
    let mut out: Vec<Value> = all
        .into_iter()
        .filter(|p| p["id"].as_i64() != Some(id))
        .map(|mut p| {
            let sim = best.get(&p["id"].as_i64().unwrap_or(0)).copied().unwrap_or(-1.);
            p["similarity"] = json!((sim * 100.).round() / 100.);
            p
        })
        .collect();
    out.sort_by(|a, b| {
        b["similarity"].as_f64().unwrap_or(-1.).total_cmp(&a["similarity"].as_f64().unwrap_or(-1.))
    });
    Ok(out)
}
/// Pairs of people who may be one person: their closest faces are alike but fell short of the
/// automatic threshold. Compares up to eight clearest faces per person; pairs the user marked
/// "not the same" are left out.
pub fn merge_suggestions(c: &Connection, threshold: f32) -> Result<Vec<Value>> {
    let people = lists(c, "people")?;
    let mut faces: Vec<(i64, Vec<u8>)> = vec![];
    {
        let mut s = c.prepare_cached(
            "SELECT f.embedding FROM faces f JOIN assets a ON a.hash=f.hash AND a.copies>0 WHERE f.person_id=?1 ORDER BY f.score DESC LIMIT 8",
        )?;
        for p in people.iter().take(400) {
            let id = p["id"].as_i64().unwrap_or(0);
            for e in s.query_map([id], |r| r.get::<_, Vec<u8>>(0))? {
                faces.push((id, e?));
            }
        }
    }
    let mut no = std::collections::HashSet::new();
    {
        let mut s = c.prepare_cached("SELECT a, b FROM not_same")?;
        for r in s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            no.insert(r?);
        }
    }
    let mut best: std::collections::HashMap<(i64, i64), f32> = Default::default();
    for (i, (a, ea)) in faces.iter().enumerate() {
        for (b, eb) in &faces[i + 1..] {
            if a == b {
                continue;
            }
            let key = ((*a).min(*b), (*a).max(*b));
            if no.contains(&key) {
                continue;
            }
            let sim = fingerprint::cosine(ea, eb);
            let x = best.entry(key).or_insert(-1.);
            *x = x.max(sim);
        }
    }
    let lo = (threshold - 0.12).max(0.2);
    let mut pairs: Vec<((i64, i64), f32)> = best.into_iter().filter(|(_, s)| *s >= lo).collect();
    pairs.sort_by(|a, b| b.1.total_cmp(&a.1));
    let find = |id: i64| people.iter().find(|p| p["id"].as_i64() == Some(id)).cloned();
    Ok(pairs
        .into_iter()
        .take(12)
        .filter_map(|((a, b), sim)| Some(json!({"a":find(a)?,"b":find(b)?,"similarity":(sim * 100.).round() / 100.})))
        .collect())
}
/// Join people who clearly are one person: a face of one is very close (≥ 0.60 SFace cosine) to a
/// face of the other in a different picture. Different people stay far below that (in Tags'
/// test library at most 0.27), so this only repairs splits left by the order in which pictures
/// were analysed, such as one person's triptych analysed before their other photos. Pairs the
/// user marked "not the same" are never joined. Returns how many people were folded in.
pub fn consolidate_people(c: &Connection) -> Result<usize> {
    const JOIN: f32 = 0.60;
    let people = lists(c, "people")?;
    let mut faces: Vec<(i64, String, Vec<u8>)> = vec![];
    {
        let mut s = c.prepare_cached(
            "SELECT f.hash, f.embedding FROM faces f JOIN assets a ON a.hash=f.hash AND a.copies>0 WHERE f.person_id=?1 ORDER BY f.score DESC LIMIT 12",
        )?;
        for p in people.iter().take(600) {
            let id = p["id"].as_i64().unwrap_or(0);
            for r in s.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)))? {
                let (h, e) = r?;
                faces.push((id, h, e));
            }
        }
    }
    let mut no = std::collections::HashSet::new();
    {
        let mut s = c.prepare_cached("SELECT a, b FROM not_same")?;
        for r in s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
            no.insert(r?);
        }
    }
    // Union-find over people.
    let mut parent: std::collections::HashMap<i64, i64> = Default::default();
    fn root(p: &mut std::collections::HashMap<i64, i64>, x: i64) -> i64 {
        let mut r = x;
        while let Some(&n) = p.get(&r) {
            if n == r {
                break;
            }
            r = n;
        }
        p.insert(x, r);
        r
    }
    for (i, (a, ha, ea)) in faces.iter().enumerate() {
        for (b, hb, eb) in &faces[i + 1..] {
            if a == b || ha == hb || no.contains(&((*a).min(*b), (*a).max(*b))) {
                continue;
            }
            if fingerprint::cosine(ea, eb) >= JOIN {
                let (ra, rb) = (root(&mut parent, *a), root(&mut parent, *b));
                if ra != rb {
                    parent.insert(ra, ra);
                    parent.insert(rb, ra);
                }
            }
        }
    }
    let ids: Vec<i64> = parent.keys().copied().collect();
    let mut groups: std::collections::HashMap<i64, Vec<i64>> = Default::default();
    for id in ids {
        let r = root(&mut parent, id);
        groups.entry(r).or_default().push(id);
    }
    let info = |id: i64| people.iter().find(|p| p["id"].as_i64() == Some(id));
    let mut folded = 0;
    for (_, mut members) in groups.into_iter().filter(|(_, m)| m.len() > 1) {
        // Keep the named person, else the one with the most photos.
        members.sort_by_key(|id| {
            let p = info(*id);
            let named = p.is_some_and(|p| p["name"].as_str().is_some_and(|n| !n.is_empty()));
            std::cmp::Reverse((named, p.and_then(|p| p["count"].as_i64()).unwrap_or(0)))
        });
        folded += members.len() - 1;
        merge_people(c, members[0], &members[1..])?;
    }
    Ok(folded)
}
pub fn not_same(c: &Connection, a: i64, b: i64) -> Result<()> {
    c.execute("INSERT OR IGNORE INTO not_same(a,b) VALUES (?1,?2)", params![a.min(b), a.max(b)])?;
    Ok(())
}
/// What a merge did, for undo and "Unmerge".
#[derive(Debug, Default)]
pub struct Merged {
    pub faces: usize,
    /// Rows of the `merges` table written by this merge, one per person folded in.
    pub records: Vec<i64>,
}
/// File every face of the `from` people under `into` ("these are the same person"). The merged
/// person keeps `into`'s name, or the first name among `from` when `into` has none. Each folded
/// person is recorded in `merges` (their id, name, sample face and exact faces) so the merge can
/// be taken back later with `edits::unmerge`, even after other changes.
pub fn merge_people(c: &Connection, into: i64, from: &[i64]) -> Result<Merged> {
    let from: Vec<i64> = from.iter().copied().filter(|x| *x != into && *x > 0).collect();
    let mut out = Merged::default();
    if from.is_empty() {
        return Ok(out);
    }
    let tx = c.unchecked_transaction()?;
    let exists: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM people WHERE id=?1)", [into], |r| r.get(0))?;
    if !exists {
        anyhow::bail!("That person no longer exists");
    }
    let mut hashes = std::collections::BTreeSet::new();
    for id in &from {
        let Some((name, exemplar)): Option<(String, Option<Vec<u8>>)> = tx
            .query_row("SELECT name, exemplar FROM people WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
        else {
            continue;
        };
        let into_name: String = tx.query_row("SELECT name FROM people WHERE id=?1", [into], |r| r.get(0))?;
        let faces: Vec<i64> = tx
            .prepare("SELECT id FROM faces WHERE person_id=?1")?
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        tx.execute(
            "INSERT INTO merges(into_id, into_name, from_id, from_name, from_exemplar, faces) VALUES (?1,?2,?3,?4,?5,?6)",
            params![into, into_name, id, name, exemplar, serde_json::to_string(&faces)?],
        )?;
        out.records.push(tx.last_insert_rowid());
        if !name.is_empty() {
            tx.execute("UPDATE people SET name=?1 WHERE id=?2 AND name=''", params![name, into])?;
        }
        {
            let mut s = tx.prepare("SELECT DISTINCT hash FROM faces WHERE person_id=?1")?;
            for h in s.query_map([id], |r| r.get::<_, String>(0))? {
                hashes.insert(h?);
            }
        }
        out.faces += tx.execute("UPDATE faces SET person_id=?1 WHERE person_id=?2", params![into, id])?;
        tx.execute("DELETE FROM people WHERE id=?1", [id])?;
        tx.execute("DELETE FROM not_same WHERE a=?1 OR b=?1", [id])?;
    }
    for h in &hashes {
        refresh(&tx, h)?;
    }
    tx.commit()?;
    Ok(out)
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
           WHERE source IN ('ai','detail','user','event-inferred','format','place','scene') AND name NOT IN ('no detected faces','person')
             AND name NOT GLOB '*[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]*' 
           GROUP BY name ORDER BY max(source='format'), n DESC, name"#,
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
    #[test]
    fn search_understands_synonyms_and_plurals() {
        let (_d, c) = db();
        let a = add(&c, 1, "/p/a.jpg", 1_700_000_000, 10);
        let b = add(&c, 2, "/p/b.jpg", 1_700_000_100, 10);
        tag(&c, &a, "outdoors", "scene", 1.).unwrap();
        tag(&c, &a, "beach", "ai", 1.).unwrap();
        tag(&c, &b, "indoors", "scene", 1.).unwrap();
        refresh(&c, &a).unwrap();
        refresh(&c, &b).unwrap();
        let find = |q: &str| -> Vec<String> {
            search(&c, &Filter { q: q.into(), limit: 10, ..Default::default() }).unwrap().iter().map(|v| v["hash"].as_str().unwrap().to_string()).collect()
        };
        assert_eq!(find("outside"), vec![a.clone()]);
        assert_eq!(find("inside"), vec![b.clone()]);
        assert_eq!(find("beaches"), vec![a.clone()]);
        assert_eq!(find("outside beach"), vec![a]);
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
    fn face_index_prefers_evidence_and_tracks_edits() {
        let (_d, c) = db();
        let h: Vec<_> = (1..=4).map(|n| add(&c, n, &format!("/p/{n}.jpg"), 1, 10)).collect();
        let mut ix = FaceIndex::default();
        let mut put = |i: usize, v: &[f32]| {
            ix.cluster(&c, &h[i], "[]", 0., &fingerprint::compact(v), 0.9, 0.38, &[])
                .unwrap()
        };
        let a = put(0, &[1., 0.]);
        let b = put(1, &[0., 1.]);
        rename_person(&c, a, "Sam").unwrap();
        assert_eq!(put(2, &[0.45, 0.89]), b);
        merge_people(&c, a, &[b]).unwrap();
        assert_eq!(put(3, &[0., 1.]), a);
    }

    #[test]
    fn vectors_append_replace_and_remove() {
        let (dir, c) = db();
        let state = crate::worker::State::new(dir.path().into(), Default::default(), Default::default());
        let index = || crate::vindex::get(&state, &c).unwrap();
        assert_eq!(index().len(), 0);
        let a = add(&c, 1, "/p/a.jpg", 1000, 10);
        let b = add(&c, 2, "/p/b.jpg", 1200, 10);
        for (i, h) in [&a, &b].iter().enumerate() {
            c.execute(
                "UPDATE assets SET ai_state='done',embedding=zeroblob(768) WHERE hash=?1",
                [h],
            )
            .unwrap();
            assert_eq!(index().len(), i + 1);
        }
        c.execute(
            "UPDATE assets SET embedding=?1 WHERE hash=?2",
            params![vec![7u8; 768], a],
        )
        .unwrap();
        let old = index();
        assert_eq!(old.vector(old.position(&a).unwrap())[0], 7);
        c.execute("UPDATE locations SET present=0 WHERE hash=?1", [&a]).unwrap();
        assert_eq!(index().len(), 1);
        assert_eq!(old.len(), 2);
        c.execute("UPDATE locations SET present=1 WHERE hash=?1", [&a]).unwrap();
        assert_eq!(index().len(), 2);
    }

    #[test]
    fn retries_are_independent_and_delayed() {
        let (_d, c) = db();
        let h = add(&c, 1, "/p/a.jpg", 1000, 10);
        c.execute("UPDATE assets SET ai_state='done'", []).unwrap();
        assert!(crate::describe::pending(&c).unwrap());
        let err = anyhow::anyhow!("temporary offline file");
        defer(&c, &h, "describe", &err).unwrap();
        assert!(!crate::describe::pending(&c).unwrap());
        assert!(crate::ocr::pending(&c, Path::new(".")).unwrap());
        defer(&c, &h, "ocr", &err).unwrap();
        defer(&c, &h, "ocr", &err).unwrap();
        assert!(!crate::ocr::pending(&c, Path::new(".")).unwrap());
        let wait: i64 = c
            .query_row("SELECT due-unixepoch() FROM stage_retry WHERE stage='ocr'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!((3595..=3600).contains(&wait));
        c.execute("UPDATE stage_retry SET due=0", []).unwrap();
        assert!(crate::describe::pending(&c).unwrap());
        assert!(crate::ocr::pending(&c, Path::new(".")).unwrap());
    }

    #[test]
    fn obsolete_event_labels_leave_search() {
        let (_d, c) = db();
        let a = add(&c, 1, "/p/a.jpg", 1000, 10);
        let b = add(&c, 2, "/p/b.jpg", 1200, 10);
        for h in [&a, &b] {
            tag(&c, h, "concert", "ai", 1.).unwrap();
        }
        crate::events::correlate(&c, 45).unwrap();
        let count = || {
            c.query_row("SELECT count(*) FROM tags WHERE source='event-inferred'", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
        };
        assert_eq!(count(), 2);
        c.execute("DELETE FROM tags WHERE hash=?1 AND source='ai'", [&b])
            .unwrap();
        crate::events::correlate(&c, 45).unwrap();
        assert_eq!(count(), 0);
        assert!(hashes(
            &c,
            Filter {
                q: "concert".into(),
                limit: 10,
                ..Default::default()
            }
        )
        .iter()
        .all(|h| h != &b));
    }

    #[test]
    fn faces_group_by_closest_face_and_merge() {
        let (_d, c) = db();
        let v = |x: &[f32]| fingerprint::compact(x);
        let h: Vec<String> = (1..=4).map(|n| add(&c, n, &format!("/p/{n}.jpg"), 1, 10)).collect();
        // Front view, then a profile close to the front view, then a stranger.
        let front = face_cluster(&c, &h[0], "[]", 0., &v(&[1., 0., 0., 0.]), 0.9, 0.4, &[]).unwrap();
        let profile = face_cluster(&c, &h[1], "[]", 0., &v(&[0.6, 0.8, 0., 0.]), 0.9, 0.4, &[]).unwrap();
        assert_eq!(front, profile);
        // Close to the profile but not to the front view: joins through the profile.
        let masked = face_cluster(&c, &h[2], "[]", 0., &v(&[0.1, 0.9, 0.42, 0.]), 0.9, 0.4, &[]).unwrap();
        assert_eq!(masked, front);
        let stranger = face_cluster(&c, &h[3], "[]", 0., &v(&[0., 0., 0., 1.]), 0.9, 0.4, &[]).unwrap();
        assert_ne!(stranger, front);
        rename_person(&c, stranger, "Sam").unwrap();
        assert!(similar_people(&c, front).unwrap()[0]["id"] == stranger);
        assert_eq!(merge_people(&c, front, &[stranger]).unwrap().faces, 1);
        let people = lists(&c, "people").unwrap();
        assert_eq!(people.len(), 1);
        assert_eq!(people[0]["name"], "Sam");
        assert_eq!(people[0]["count"], 4);
    }
    #[test]
    fn consolidation_joins_clear_splits_only() {
        let (_d, c) = db();
        let v = |x: &[f32]| fingerprint::compact(x);
        let h: Vec<String> = (1..=3).map(|n| add(&c, n, &format!("/p/{n}.jpg"), 1, 10)).collect();
        let a = face_cluster(&c, &h[0], "[]", 0., &v(&[1., 0., 0.]), 0.9, 0.95, &[]).unwrap();
        let b = face_cluster(&c, &h[1], "[]", 0., &v(&[0.8, 0.6, 0.]), 0.9, 0.95, &[]).unwrap();
        let x = face_cluster(&c, &h[2], "[]", 0., &v(&[0., 0., 1.]), 0.9, 0.95, &[]).unwrap();
        assert!(a != b && b != x);
        assert_eq!(consolidate_people(&c).unwrap(), 1);
        assert_eq!(lists(&c, "people").unwrap().len(), 2);
    }
    #[test]
    fn faces_in_one_picture() {
        let (_d, c) = db();
        let v = |x: &[f32]| fingerprint::compact(x);
        let selfie = add(&c, 1, "/p/selfie.jpg", 1, 10);
        let strip = add(&c, 2, "/p/strip.jpg", 1, 10);
        // Two friends in one selfie stay two people even at a loose threshold.
        let a = face_cluster(&c, &selfie, "[]", 0., &v(&[1., 0., 0.]), 0.9, 0.2, &[]).unwrap();
        let b = face_cluster(&c, &selfie, "[]", 0., &v(&[0.3, 0.95, 0.]), 0.9, 0.2, &[]).unwrap();
        assert_ne!(a, b);
        // A photo strip of one person: views close to each other are one person.
        let x = face_cluster(&c, &strip, "[]", 0., &v(&[0., 0., 1.]), 0.9, 0.4, &[]).unwrap();
        let y = face_cluster(&c, &strip, "[]", 0., &v(&[0., 0.5, 0.87]), 0.9, 0.4, &[]).unwrap();
        assert_eq!(x, y);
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
            std::slice::from_ref(&a)
        );
        assert_eq!(
            hashes(
                &c,
                Filter {
                    tag: "wedding".into(),
                    ..Default::default()
                }
            ),
            std::slice::from_ref(&a)
        );
        assert_eq!(
            hashes(
                &c,
                Filter {
                    min_mb: 1.0,
                    ..Default::default()
                }
            ),
            std::slice::from_ref(&a)
        );
        assert_eq!(
            hashes(
                &c,
                Filter {
                    from: "2024-03-01".into(),
                    ..Default::default()
                }
            ),
            std::slice::from_ref(&b)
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
            std::slice::from_ref(&a)
        );
        // Both copies gone: hidden from the library, listed under missing, not counted.
        c.execute("UPDATE locations SET present=0 WHERE hash=?1", [&a])
            .unwrap();
        assert_eq!(hashes(&c, Filter::default()), std::slice::from_ref(&b));
        assert_eq!(
            hashes(
                &c,
                Filter {
                    missing: true,
                    ..Default::default()
                }
            ),
            std::slice::from_ref(&a)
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
