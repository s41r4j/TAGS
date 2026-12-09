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
