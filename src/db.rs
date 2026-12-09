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
    Ok(())
}
pub fn refresh(c: &Connection, h: &str) -> Result<()> {
    c.execute("DELETE FROM search_index WHERE hash=?1", [h])?;
    c.execute(r#"INSERT INTO search_index(hash,content) SELECT a.hash, a.kind||' '||COALESCE(a.caption,'')||' '||COALESCE(a.device,'')||' '||COALESCE(a.color,'')||' '||COALESCE(a.codec,'')||' '||COALESCE(strftime('%Y-%m-%d',a.capture_ts,'unixepoch'),'')||' '||COALESCE((SELECT group_concat(path,' ') FROM locations WHERE hash=a.hash AND present=1),'')||' '||COALESCE((SELECT group_concat(name,' ') FROM tags WHERE hash=a.hash),'')||' '||COALESCE((SELECT group_concat(p.name,' ') FROM faces f JOIN people p ON p.id=f.person_id WHERE f.hash=a.hash),'')||' '||COALESCE((SELECT name FROM events WHERE id=a.event_id),'') FROM assets a WHERE a.hash=?1"#,[h])?;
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
    // Count only assets that still have at least one file on disk; an edited file leaves
    // its previous version behind as history, which must not inflate the library size.
    Ok(c.query_row(
        r#"WITH live AS (SELECT a.* FROM assets a WHERE EXISTS(SELECT 1 FROM locations l WHERE l.hash=a.hash AND l.present=1))
SELECT (SELECT count(*) FROM live),
       (SELECT count(*) FROM locations WHERE present=1),
       (SELECT count(*) FROM live WHERE ai_state='done'),
       (SELECT count(*) FROM live WHERE ai_state='pending'),
       (SELECT count(DISTINCT p.id) FROM people p JOIN faces f ON f.person_id=p.id),
       (SELECT count(*) FROM events e WHERE EXISTS(SELECT 1 FROM assets a WHERE a.event_id=e.id)),
       (SELECT count(*) FROM errors),
       (SELECT count(*) FROM live WHERE ai_state='error'),
       (SELECT count(*) FROM live WHERE kind='image'),
       (SELECT count(*) FROM live WHERE kind='video'),
       (SELECT count(*) FROM live WHERE (SELECT count(*) FROM locations l WHERE l.hash=live.hash AND l.present=1)>1),
       (SELECT COALESCE(sum(size),0) FROM live)"#,
        [],
        |r| {
            Ok(json!({"assets":r.get::<_,i64>(0)?,"files":r.get::<_,i64>(1)?,"ai_done":r.get::<_,i64>(2)?,"ai_pending":r.get::<_,i64>(3)?,"people":r.get::<_,i64>(4)?,"events":r.get::<_,i64>(5)?,"errors":r.get::<_,i64>(6)?,"ai_errors":r.get::<_,i64>(7)?,"images":r.get::<_,i64>(8)?,"videos":r.get::<_,i64>(9)?,"duplicates":r.get::<_,i64>(10)?,"bytes":r.get::<_,i64>(11)?}))
        },
    )?)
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
pub fn search(c: &Connection, f: &Filter) -> Result<Vec<Value>> {
    let q =
        f.q.split_whitespace()
            .take(20)
            .map(|w| format!("\"{}\"*", w.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" AND ");
    let order = match f.sort.as_str() {
        "oldest" => "a.capture_ts ASC",
        "largest" => "a.size DESC",
        "smallest" => "a.size ASC",
        _ => "a.capture_ts DESC",
    };
    let sql = format!(
        r#"SELECT a.hash,a.kind,a.size,a.width,a.height,a.duration,a.capture_ts,a.color,a.caption,a.ai_state,COALESCE((SELECT path FROM locations WHERE hash=a.hash AND present=1 ORDER BY (lower(path) LIKE '%copy%' OR lower(path) LIKE '%backup%'), length(path), path LIMIT 1),''),(SELECT count(*) FROM locations WHERE hash=a.hash AND present=1),COALESCE((SELECT group_concat(name,', ') FROM tags WHERE hash=a.hash AND source!='metadata'),'') FROM assets a WHERE (?1='' OR a.hash IN (SELECT hash FROM search_index WHERE search_index MATCH CASE WHEN ?1='' THEN '"__empty__"' ELSE ?1 END)) AND (?2='' OR kind=?2) AND (?3='' OR color=?3) AND (?4='' OR device LIKE '%'||?4||'%') AND (?5='' OR date(capture_ts,'unixepoch')>=?5) AND (?6='' OR date(capture_ts,'unixepoch')<=?6) AND size>=?7 AND (?8<=0 OR size<=?8) AND duration>=?9 AND (?10<=0 OR duration<=?10) AND width>=?11 AND height>=?12 AND (?13='' OR codec=?13) AND (?14='' OR EXISTS(SELECT 1 FROM tags WHERE hash=a.hash AND name=?14)) AND (?15=0 OR EXISTS(SELECT 1 FROM faces WHERE hash=a.hash AND person_id=?15)) AND (?16=0 OR event_id=?16) AND (?17='' OR EXISTS(SELECT 1 FROM tags WHERE hash=a.hash AND name=?17 COLLATE NOCASE)) AND (?18=0 OR (SELECT count(*) FROM locations WHERE hash=a.hash AND present=1)>1) AND ((?19=0 AND EXISTS(SELECT 1 FROM locations WHERE hash=a.hash AND present=1)) OR (?19=1 AND EXISTS(SELECT 1 FROM locations WHERE hash=a.hash AND present=0))) ORDER BY {order},a.hash LIMIT ?20 OFFSET ?21"#
    );
    let mut s = c.prepare(&sql)?;
    let rows=s.query_map(params![q,f.kind,f.color,f.device,f.from,f.to,(f.min_mb.max(0.)*1048576.) as i64,(f.max_mb.max(0.)*1048576.) as i64,f.min_duration.max(0.),f.max_duration.max(0.),f.min_width,f.min_height,f.codec,f.orientation,f.person,f.event,f.tag,f.duplicates,f.missing,if f.limit==0{80}else{f.limit.clamp(1,200)},f.offset.max(0)],|r|Ok(json!({"hash":r.get::<_,String>(0)?,"kind":r.get::<_,String>(1)?,"size":r.get::<_,i64>(2)?,"width":r.get::<_,i64>(3)?,"height":r.get::<_,i64>(4)?,"duration":r.get::<_,f64>(5)?,"capture_ts":r.get::<_,i64>(6)?,"color":r.get::<_,String>(7)?,"caption":r.get::<_,String>(8)?,"ai_state":r.get::<_,String>(9)?,"path":r.get::<_,String>(10)?,"copies":r.get::<_,i64>(11)?,"tags":r.get::<_,String>(12)?})))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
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
        // Representative face = the most confident detection; people seen in more photos first.
        "people" => {
            r#"SELECT p.id,p.name,count(DISTINCT f.hash),
                (SELECT hash FROM faces WHERE person_id=p.id ORDER BY score DESC,id LIMIT 1),
                (SELECT id FROM faces WHERE person_id=p.id ORDER BY score DESC,id LIMIT 1),
                0,0,''
              FROM people p JOIN faces f ON p.id=f.person_id
              WHERE EXISTS(SELECT 1 FROM locations l WHERE l.hash=f.hash AND l.present=1)
              GROUP BY p.id ORDER BY (p.name!='') DESC, 3 DESC, p.id"#
        }
        // Cover = an image from the event when there is one; top AI tags describe it.
        "events" => {
            r#"SELECT e.id,e.name,count(a.hash),
                COALESCE((SELECT hash FROM assets WHERE event_id=e.id AND kind='image' ORDER BY capture_ts LIMIT 1),min(a.hash)),
                0,e.start,e.end,
                COALESCE((SELECT group_concat(name,'|') FROM (SELECT t.name FROM tags t JOIN assets x ON x.hash=t.hash
                   WHERE x.event_id=e.id AND t.source='ai' AND t.name NOT IN ('no detected faces','people','person')
                   GROUP BY t.name ORDER BY count(*) DESC, max(t.confidence) DESC LIMIT 3)),'')
              FROM events e JOIN assets a ON a.event_id=e.id
              WHERE EXISTS(SELECT 1 FROM locations l WHERE l.hash=a.hash AND l.present=1)
              GROUP BY e.id ORDER BY e.start DESC"#
        }
        _ => anyhow::bail!("Unknown list"),
    };
    let mut s = c.prepare(sql)?;
    let rows = s.query_map([], |r| {
        Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"count":r.get::<_,i64>(2)?,"hash":r.get::<_,String>(3)?,"face":r.get::<_,i64>(4)?,"start":r.get::<_,i64>(5)?,"end":r.get::<_,i64>(6)?,"tags":r.get::<_,String>(7)?}))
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
) -> Result<()> {
    let mut s = c.prepare("SELECT id,exemplar FROM people WHERE exemplar IS NOT NULL")?;
    let mut rows = s.query([])?;
    let mut best = (0, threshold);
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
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
    Ok(())
}
pub fn verify(c: &Connection, h: &str) -> Result<Value> {
    let p = best_path(c, h)?;
    let actual = fingerprint::exact(Path::new(&p))?;
    Ok(json!({"path":p,"expected":h,"actual":actual,"match":actual==h}))
}
/// Most used descriptive tags across files that still exist, for the library tag strip.
pub fn top_tags(c: &Connection) -> Result<Vec<Value>> {
    let mut s = c.prepare(
        r#"SELECT t.name, count(DISTINCT t.hash) n, max(t.source='user')
           FROM tags t
           WHERE t.source IN ('ai','user','event-inferred')
             AND t.name NOT IN ('no detected faces','person')
             AND EXISTS(SELECT 1 FROM locations l WHERE l.hash=t.hash AND l.present=1)
           GROUP BY t.name ORDER BY n DESC, t.name LIMIT 40"#,
    )?;
    let rows = s.query_map([], |r| {
        Ok(json!({"name":r.get::<_,String>(0)?,"count":r.get::<_,i64>(1)?,"user":r.get::<_,bool>(2)?}))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
