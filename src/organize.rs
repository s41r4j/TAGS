use crate::{db, fingerprint, media};
use anyhow::{anyhow, Context, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
#[derive(Deserialize)]
pub struct Request {
    pub hashes: Vec<String>,
    pub destination: PathBuf,
    pub mode: String,
    pub operation: String,
    #[serde(default)]
    pub device_marker: bool,
    #[serde(default)]
    pub execute: bool,
}
#[derive(Serialize)]
struct Entry {
    hash: String,
    source: PathBuf,
    destination: PathBuf,
    category: String,
}
fn safe_name(p: &Path, h: &str, marker: Option<&str>) -> String {
    let stem = p.file_stem().and_then(|x| x.to_str()).unwrap_or("media");
    let stem: String = stem
        .chars()
        .take(100)
        .map(|x| {
            if x.is_control() || "<>:\"/\\|?*".contains(x) {
                '_'
            } else {
                x
            }
        })
        .collect();
    let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("bin");
    format!(
        "{}-{}{}.{}",
        stem,
        &h[..12],
        marker
            .map(|m| format!("-{}", &m[..m.len().min(12)]))
            .unwrap_or_default(),
        ext
    )
}
pub fn run(
    c: &Connection,
    r: &Request,
    device_id: &str,
    allowed_marker: bool,
    excluded: &[&Path],
) -> Result<Value> {
    if !matches!(r.mode.as_str(), "unified" | "categorized") {
        return Err(anyhow!("Choose unified or categorized"));
    }
    if !matches!(r.operation.as_str(), "copy" | "move") {
        return Err(anyhow!("Choose copy or move"));
    }
    if r.hashes.len() > 1000 {
        return Err(anyhow!("Batch limit: 1000 assets"));
    }
    if !r.destination.is_absolute() {
        return Err(anyhow!("Destination must be absolute"));
    }
    let dest = r
        .destination
        .canonicalize()
        .context("Destination must already exist")?;
    if !dest.is_dir() || excluded.iter().any(|p| dest.starts_with(p)) {
        return Err(anyhow!("Invalid destination"));
    }
    if r.device_marker && !allowed_marker {
        return Err(anyhow!("Device marker disabled in settings"));
    }
    let mut entries = vec![];
    for h in &r.hashes {
        if h.len() != 64 || !h.bytes().all(|x| x.is_ascii_hexdigit()) {
            return Err(anyhow!("Invalid hash"));
        }
        let src = PathBuf::from(db::best_path(c, h)?);
        let (faces, ai): (i64, String) = c.query_row(
            "SELECT (SELECT count(*) FROM faces WHERE hash=?1),ai_state FROM assets WHERE hash=?1",
            [h],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let category = if r.mode == "unified" {
            ""
        } else if faces > 0 {
            "People"
        } else if ai == "done" {
            "Non-People"
        } else {
            return Err(anyhow!(
                "Categorized mode requires completed face analysis for every selected file"
            ));
        };
        let dst = dest.join(category).join(safe_name(
            &src,
            h,
            if r.device_marker {
                Some(device_id)
            } else {
                None
            },
        ));
        if dst == src || dst.exists() {
            return Err(anyhow!("Destination conflict: {}", dst.display()));
        }
        entries.push(Entry {
            hash: h.clone(),
            source: src,
            destination: dst,
            category: category.into(),
        });
    }
    if !r.execute {
        return Ok(json!({"preview":entries,"executed":false}));
    }
    let mut result = vec![];
    for e in &entries {
        let operation = (|| -> Result<()> {
            let parent = e.destination.parent().unwrap();
            fs::create_dir_all(parent)?;
            let canon = parent.canonicalize()?;
            if !canon.starts_with(&dest) {
                return Err(anyhow!("Destination escapes selected directory"));
            }
            if fingerprint::exact(&e.source)? != e.hash {
                return Err(anyhow!("Source changed"));
            }
            let mut temp = tempfile::NamedTempFile::new_in(parent)?;
            std::io::copy(&mut fs::File::open(&e.source)?, temp.as_file_mut())?;
            temp.as_file_mut().flush()?;
            // NamedTempFile is created owner-only; give the copy the source's permissions and
            // modified time so organizing does not silently change who can open the file.
            let src_meta = fs::metadata(&e.source)?;
            fs::set_permissions(temp.path(), src_meta.permissions())?;
            if let Ok(modified) = src_meta.modified() {
                let _ = temp.as_file().set_modified(modified);
            }
            temp.as_file().sync_all()?;
            if fingerprint::exact(temp.path())? != e.hash {
                return Err(anyhow!("Copy verification failed"));
            }
            temp.persist_noclobber(&e.destination)
                .map_err(|e| e.error)?;
            let (size, mt) = media::mtime(&e.destination)?;
            let tx = c.unchecked_transaction()?;
            db::link(
                &tx,
                &e.destination.to_string_lossy(),
                &e.hash,
                size,
                mt,
                &dest.to_string_lossy(),
                0,
            )?;
            if r.operation == "move" {
                if fingerprint::exact(&e.source)? != e.hash {
                    return Err(anyhow!(
                        "Source changed after copy; verified destination retained"
                    ));
                }
                fs::remove_file(&e.source)?;
                tx.execute(
                    "UPDATE locations SET present=0 WHERE path=?1",
                    [e.source.to_string_lossy().as_ref()],
                )?;
                tx.execute(
                    "INSERT INTO path_history(path,hash,action) VALUES (?1,?2,'moved')",
                    rusqlite::params![e.source.to_string_lossy(), e.hash],
                )?;
                db::refresh(&tx, &e.hash)?;
            }
            tx.commit()?;
            Ok(())
        })();
        result.push(json!({"source":e.source,"destination":e.destination,"ok":operation.is_ok(),"error":operation.err().map(|e|e.to_string())}));
    }
    Ok(json!({"executed":true,"results":result}))
}

/* ---------- Move to Trash ---------- */

/// The files a Trash request would move: every copy on disk of `hashes`, plus `paths` (each
/// must be a copy the library knows). Never anything inside a Photos or Photo Booth library,
/// which those apps manage themselves.
pub fn trash_plan(c: &Connection, hashes: &[String], paths: &[String]) -> Result<Value> {
    let mut files: Vec<(String, String, i64)> = vec![];
    let mut q = c.prepare("SELECT path,hash,COALESCE(size,0) FROM locations WHERE hash=?1 AND present=1")?;
    for h in hashes {
        for r in q.query_map([h], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
            files.push(r?);
        }
    }
    let mut one = c.prepare("SELECT path,hash,COALESCE(size,0) FROM locations WHERE path=?1 AND present=1")?;
    for p in paths {
        match one.query_row([p], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))) {
            Ok(r) => files.push(r),
            Err(rusqlite::Error::QueryReturnedNoRows) => return Err(anyhow!("Not a file in the library: {p}")),
            Err(e) => return Err(e.into()),
        }
    }
    files.sort();
    files.dedup();
    let (ok, protected): (Vec<_>, Vec<_>) = files.into_iter().partition(|(p, ..)| !crate::tools::in_library_package(Path::new(p)));
    let bytes: i64 = ok.iter().map(|f| f.2).sum();
    Ok(json!({
        "files": ok.iter().map(|(p, h, s)| json!({"path": p, "hash": h, "size": s})).collect::<Vec<_>>(),
        "bytes": bytes,
        "protected": protected.iter().map(|f| &f.0).collect::<Vec<_>>(),
    }))
}

/// Move files to the system Trash (macOS, Windows and Linux desktops), then take those copies
/// out of the library. Their tags, names and faces stay stored, so a file put back from the
/// Trash returns as it was on the next scan.
pub fn trash(c: &Connection, plan: &Value) -> Result<Value> {
    #[cfg(target_os = "macos")]
    let ctx = {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        let mut t = trash::TrashContext::default();
        // NSFileManager: no Finder automation prompt.
        t.set_delete_method(DeleteMethod::NsFileManager);
        t
    };
    #[cfg(not(target_os = "macos"))]
    let ctx = trash::TrashContext::default();
    trash_with(c, plan, |p| ctx.delete(p).map_err(|e| anyhow!(e.to_string())))
}
/// `trash` with the move itself supplied, so tests never touch the real Trash.
pub fn trash_with(c: &Connection, plan: &Value, mut to_trash: impl FnMut(&Path) -> Result<()>) -> Result<Value> {
    let mut done = 0;
    let mut failed = vec![];
    for f in plan["files"].as_array().into_iter().flatten() {
        let (p, h) = (f["path"].as_str().unwrap_or(""), f["hash"].as_str().unwrap_or(""));
        let path = Path::new(p);
        if !path.exists() {
            // Already gone: just forget it.
        } else if let Err(e) = to_trash(path) {
            failed.push(json!({"path": p, "error": e.to_string()}));
            continue;
        }
        let tx = c.unchecked_transaction()?;
        tx.execute("INSERT INTO path_history(path,hash,action) VALUES (?1,?2,'trashed')", rusqlite::params![p, h])?;
        tx.execute("DELETE FROM locations WHERE path=?1", [p])?;
        tx.execute("DELETE FROM errors WHERE path=?1", [p])?;
        tx.execute("DELETE FROM queue WHERE path=?1", [p])?;
        db::refresh(&tx, h)?;
        tx.commit()?;
        done += 1;
    }
    if done > 0 {
        db::refresh_event_summaries(c)?;
    }
    Ok(json!({"trashed": done, "failed": failed}))
}

#[cfg(test)]
mod trash_tests {
    use super::*;
    #[test]
    fn trash_moves_every_copy_and_keeps_the_rest() {
        let d = tempfile::tempdir().unwrap();
        let c = Connection::open_in_memory().unwrap();
        db::init(&c).unwrap();
        let bin = d.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        let mut paths = vec![];
        for (i, h) in ["aa", "aa", "bb"].iter().enumerate() {
            let p = d.path().join(format!("f{i}.jpg"));
            std::fs::write(&p, b"x").unwrap();
            c.execute("INSERT OR IGNORE INTO assets(hash,kind,size) VALUES (?1,'image',1)", [h]).unwrap();
            c.execute("INSERT INTO locations(path,hash,size,present) VALUES (?1,?2,1,1)", rusqlite::params![p.to_string_lossy(), h]).unwrap();
            paths.push(p);
        }
        // Unknown paths are refused; Photos libraries are never touched.
        assert!(trash_plan(&c, &[], &["/etc/hosts".into()]).is_err());
        let plan = trash_plan(&c, &["aa".into()], &[]).unwrap();
        assert_eq!(plan["files"].as_array().unwrap().len(), 2);
        let r = trash_with(&c, &plan, |p| Ok(std::fs::rename(p, bin.join(p.file_name().unwrap()))?)).unwrap();
        assert_eq!(r["trashed"], 2);
        assert!(!paths[0].exists() && !paths[1].exists() && paths[2].exists());
        let left: i64 = c.query_row("SELECT COUNT(*) FROM locations", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 1);
        let hist: i64 = c.query_row("SELECT COUNT(*) FROM path_history WHERE action='trashed'", [], |r| r.get(0)).unwrap();
        assert_eq!(hist, 2);
        // Tags and names stay with the item, ready for a file put back from the Trash.
        let assets: i64 = c.query_row("SELECT COUNT(*) FROM assets WHERE hash='aa'", [], |r| r.get(0)).unwrap();
        assert_eq!(assets, 1);
    }
}
