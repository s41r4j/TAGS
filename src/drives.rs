//! External drives: USB sticks, memory cards and external disks.
//!
//! Tags notices a drive a few seconds after it is plugged in and asks once whether to index
//! it; the answer is remembered per drive. An indexed drive's photos stay in the library
//! while it is unplugged: still searchable, with their thumbnails, tags and names, and shown
//! as on a drive that isn't connected (never as moved or deleted). When the drive comes
//! back, even under another name or drive letter, Tags knows it by its volume ID and moves
//! its paths over instead of reading every file again. Nothing is written to the drive.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    /// The volume's own ID (UUID or serial number), so a drive is known under any name.
    pub id: String,
    pub name: String,
    pub mount: PathBuf,
    pub total: u64,
}

/// What the system said about each mounted volume, asked once per mount.
type Seen = HashMap<(PathBuf, String), Option<Volume>>;
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
/// Volumes mounted when Tags started (Windows: a USB disk calls itself "fixed", so a fixed
/// disk counts as external only when it arrives while Tags runs).
static AT_START: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// A mounted volume, before deciding whether it's an external drive.
struct Mount {
    path: PathBuf,
    /// Tells two volumes mounted at the same place apart (device name or number).
    device: String,
    total: u64,
    /// What sysinfo says (Windows and Linux); a Mac asks diskutil instead.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    removable: bool,
}

/// Mounted volumes. On a Mac every drive appears in /Volumes, read directly (sysinfo leaves
/// out volumes hidden from Finder).
#[cfg(target_os = "macos")]
fn mounts() -> Vec<Mount> {
    use std::os::unix::fs::MetadataExt;
    let root = std::fs::metadata("/").map(|m| m.dev()).unwrap_or(0);
    std::fs::read_dir("/Volumes")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let dev = std::fs::metadata(e.path()).ok()?.dev();
            (dev != root).then(|| Mount { path: e.path(), device: dev.to_string(), total: 0, removable: false })
        })
        .collect()
}
#[cfg(not(target_os = "macos"))]
fn mounts() -> Vec<Mount> {
    use sysinfo::{DiskRefreshKind, Disks};
    Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing().with_storage())
        .list()
        .iter()
        .map(|d| Mount { path: d.mount_point().to_path_buf(), device: d.name().to_string_lossy().to_string(), total: d.total_space(), removable: d.is_removable() })
        .collect()
}

/// The external drives mounted now. Cheap after the first call for each drive.
pub fn mounted() -> Vec<Volume> {
    let all = mounts();
    AT_START.get_or_init(|| all.iter().map(|m| m.path.clone()).collect());
    let mut g = SEEN.lock().unwrap();
    let cache = g.get_or_insert_with(HashMap::new);
    let mut live = vec![];
    let mut out: Vec<Volume> = vec![];
    for d in &all {
        let key = (d.path.clone(), d.device.clone());
        live.push(key.clone());
        if let Some(v) = cache.entry(key).or_insert_with(|| external(d)) {
            if !out.iter().any(|o| o.id == v.id) {
                out.push(v.clone());
            }
        }
    }
    cache.retain(|k, _| live.contains(k));
    out.sort_by(|a, b| a.mount.cmp(&b.mount));
    out
}

/// Whether a mount point belongs to an external drive (as `mounted` decided).
pub fn is_external(mount: &Path) -> bool {
    SEEN.lock()
        .unwrap()
        .as_ref()
        .is_some_and(|m| m.iter().any(|((p, _), v)| p == mount && v.is_some()))
}

fn name_of(m: &Path) -> String {
    m.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| m.to_string_lossy().trim_end_matches(['\\', '/']).to_string())
}

/// When the system gives no volume ID: the name and size, which rarely change.
fn fallback_id(name: &str, total: u64) -> String {
    format!("{name}-{total}")
}

#[cfg(target_os = "macos")]
fn external(d: &Mount) -> Option<Volume> {
    let m = d.path.as_path();
    if !m.starts_with("/Volumes/") || m.canonicalize().ok()? == Path::new("/") {
        return None;
    }
    let mut cmd = std::process::Command::new("/usr/sbin/diskutil");
    cmd.args(["info", "-plist"]).arg(m);
    let out = crate::media::command_output(cmd, 5, 1 << 20).ok()?;
    let s = String::from_utf8_lossy(&out);
    let internal = plist_bool(&s, "Internal").unwrap_or(true);
    // Mounted disk images are installers and archives, not drives (tests can opt in).
    let image = plist_string(&s, "BusProtocol").as_deref() == Some("Disk Image");
    if internal || (image && std::env::var_os("TAGS_TEST_DISK_IMAGES").is_none()) {
        return None;
    }
    let name = plist_string(&s, "VolumeName").filter(|n| !n.is_empty()).unwrap_or_else(|| name_of(m));
    let total = plist_int(&s, "TotalSize").unwrap_or(d.total);
    let id = plist_string(&s, "VolumeUUID").or_else(|| plist_string(&s, "DiskUUID")).unwrap_or_else(|| fallback_id(&name, total));
    Some(Volume { id, name, mount: m.to_path_buf(), total })
}
#[cfg(target_os = "macos")]
fn plist_int(s: &str, key: &str) -> Option<u64> {
    let r = plist_after(s, key)?.strip_prefix("<integer>")?;
    r[..r.find("</integer>")?].trim().parse().ok()
}

#[cfg(target_os = "macos")]
fn plist_after<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("<key>{key}</key>");
    let i = s.find(&k)?;
    Some(s[i + k.len()..].trim_start())
}
#[cfg(target_os = "macos")]
fn plist_bool(s: &str, key: &str) -> Option<bool> {
    let r = plist_after(s, key)?;
    r.starts_with("<true/>").then_some(true).or(r.starts_with("<false/>").then_some(false))
}
#[cfg(target_os = "macos")]
fn plist_string(s: &str, key: &str) -> Option<String> {
    let r = plist_after(s, key)?.strip_prefix("<string>")?;
    let v = &r[..r.find("</string>")?];
    Some(v.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"))
}

#[cfg(windows)]
fn external(d: &Mount) -> Option<Volume> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW;
    let m = d.path.as_path();
    let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_uppercase();
    if m.to_string_lossy().to_uppercase().starts_with(&system) {
        return None;
    }
    let arrived = AT_START.get().is_some_and(|v| !v.iter().any(|p| p == m));
    if !d.removable && !arrived {
        return None;
    }
    let root: Vec<u16> = m.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut label = [0u16; 261];
    let mut serial = 0u32;
    // SAFETY: the buffers outlive the call and their sizes are passed with them.
    let ok = unsafe {
        GetVolumeInformationW(root.as_ptr(), label.as_mut_ptr(), label.len() as u32, &mut serial, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0)
    } != 0;
    let label = String::from_utf16_lossy(&label[..label.iter().position(|&c| c == 0).unwrap_or(0)]);
    let name = if label.is_empty() { format!("Drive {}", m.to_string_lossy().trim_end_matches('\\')) } else { label };
    let id = if ok && serial != 0 { format!("{serial:08X}") } else { fallback_id(&name, d.total) };
    Some(Volume { id, name, mount: m.to_path_buf(), total: d.total })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn external(d: &Mount) -> Option<Volume> {
    let m = d.path.as_path();
    let desktop = m.starts_with("/media/") || m.starts_with("/run/media/");
    if !desktop && !d.removable {
        return None;
    }
    if m == Path::new("/") || m.starts_with("/boot") {
        return None;
    }
    // The filesystem UUID, from the /dev/disk/by-uuid link that points at this device.
    let dev = Path::new(&d.device).canonicalize().ok();
    let uuid = std::fs::read_dir("/dev/disk/by-uuid").ok().and_then(|rd| {
        rd.flatten()
            .find(|e| dev.is_some() && e.path().canonicalize().ok() == dev)
            .map(|e| e.file_name().to_string_lossy().to_string())
    });
    let name = name_of(m);
    let id = uuid.unwrap_or_else(|| fallback_id(&name, d.total));
    Some(Volume { id, name, mount: m.to_path_buf(), total: d.total })
}

/// A quick look before asking: photos and videos on the drive, counted by name for at most
/// `budget`. Returns the count and whether the look was complete.
pub fn estimate(mount: &Path, budget: Duration, skip: impl Fn(&Path, bool) -> bool) -> (u64, bool) {
    let t = Instant::now();
    let mut n = 0;
    for e in walkdir::WalkDir::new(mount)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !skip(e.path(), e.file_type().is_dir()))
    {
        if t.elapsed() > budget {
            return (n, false);
        }
        let Ok(e) = e else { continue };
        if e.file_type().is_file() && crate::media::kind(e.path()).is_some() && !crate::worker::tiny(e.path(), e.metadata().map(|m| m.len()).unwrap_or(0)) {
            n += 1;
        }
    }
    (n, true)
}

/// The answer for each drive: "ask" (not yet asked, or "Not now"), "yes" or "no".
pub fn decision(c: &Connection, id: &str) -> Result<Option<String>> {
    Ok(c.query_row("SELECT decision FROM drives WHERE id=?1", [id], |r| r.get(0)).optional()?)
}

pub fn decide(c: &Connection, id: &str, decision: &str) -> Result<()> {
    anyhow::ensure!(matches!(decision, "ask" | "yes" | "no"), "Unknown choice");
    anyhow::ensure!(c.execute("UPDATE drives SET decision=?2 WHERE id=?1", params![id, decision])? == 1, "No such drive");
    Ok(())
}

/// Note a mounted drive. When an indexed drive is back under another mount point, its
/// library paths move there; returns true when that happened.
pub fn seen(c: &Connection, v: &Volume) -> Result<bool> {
    let m = v.mount.to_string_lossy().to_string();
    let old: Option<(String, String)> = c
        .query_row("SELECT mount, decision FROM drives WHERE id=?1", [&v.id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    c.execute(
        "INSERT INTO drives(id,name,mount,total) VALUES (?1,?2,?3,?4)
         ON CONFLICT(id) DO UPDATE SET name=excluded.name, mount=excluded.mount, total=excluded.total, last_seen=unixepoch()",
        params![v.id, v.name, m, v.total as i64],
    )?;
    match old {
        Some((was, _)) if was != m => {
            remap(c, &was, &m)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Move every library path under `from` to the same place under `to`.
pub fn remap(c: &Connection, from: &str, to: &str) -> Result<usize> {
    let sep = std::path::MAIN_SEPARATOR;
    let (from, to) = (from.trim_end_matches(['/', '\\']), to.trim_end_matches(['/', '\\']));
    let under = format!("{from}{sep}");
    let tx = c.unchecked_transaction()?;
    // A path already listed at the new place (read there before) wins; the old one goes.
    tx.execute(
        "DELETE FROM locations WHERE substr(path,1,length(?1))=?1
           AND ?2 || substr(path,length(?3)+1) IN (SELECT path FROM locations)",
        params![under, to, from],
    )?;
    let n = tx.execute(
        "UPDATE locations SET path = ?2 || substr(path,length(?3)+1),
                              root = CASE WHEN root=?3 OR substr(root,1,length(?1))=?1 THEN ?2 || substr(root,length(?3)+1) ELSE root END
         WHERE substr(path,1,length(?1))=?1",
        params![under, to, from],
    )?;
    tx.execute("DELETE FROM queue WHERE root=?1 OR substr(root,1,length(?2))=?2", params![from, under])?;
    tx.execute("DELETE FROM errors WHERE substr(path,1,length(?1))=?1", [&under])?;
    tx.commit()?;
    Ok(n)
}

/// Every known drive, for Settings, with how many library items it holds.
pub fn list(c: &Connection, now: &[Volume]) -> Result<Vec<Value>> {
    let mut s = c.prepare("SELECT id,name,mount,decision,total,first_seen,last_seen FROM drives ORDER BY last_seen DESC")?;
    let rows = s
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?, r.get::<_, i64>(6)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let sep = std::path::MAIN_SEPARATOR;
    rows.into_iter()
        .map(|(id, name, mount, decision, total, last_seen)| {
            let items: i64 = c.query_row(
                "SELECT count(DISTINCT hash) FROM locations WHERE substr(path,1,length(?1))=?1",
                [format!("{}{sep}", mount.trim_end_matches(['/', '\\']))],
                |r| r.get(0),
            )?;
            let connected = now.iter().any(|v| v.id == id);
            Ok(json!({"id":id,"name":name,"mount":mount,"decision":decision,"total":total,"last_seen":last_seen,"items":items,"connected":connected}))
        })
        .collect()
}

/// The drive a path is on, among those Tags knows: its name and mount point.
pub fn of_path(c: &Connection, path: &str) -> Result<Option<(String, String)>> {
    let sep = std::path::MAIN_SEPARATOR;
    let mut s = c.prepare_cached("SELECT name, mount FROM drives")?;
    let all = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(all.into_iter().find(|(_, m)| path.starts_with(&format!("{}{sep}", m.trim_end_matches(['/', '\\'])))))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `TAGS_TEST_DISK_IMAGES=1 cargo test --release probe_drives -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn probe_drives() {
        for m in mounts() {
            println!("{:?} {} removable={} total={}", m.path, m.device, m.removable, m.total);
        }
        let t = Instant::now();
        println!("{:?} in {:?}", mounted(), t.elapsed());
        let t = Instant::now();
        mounted();
        println!("again in {:?}", t.elapsed());
    }
    #[test]
    fn a_drive_back_under_another_name_keeps_its_items() {
        let c = Connection::open_in_memory().unwrap();
        crate::db::init(&c).unwrap();
        let sep = std::path::MAIN_SEPARATOR;
        let p = |m: &str, f: &str| format!("{m}{sep}DCIM{sep}{f}");
        let v = Volume { id: "UUID-1".into(), name: "CARD".into(), mount: "/Volumes/CARD".into(), total: 64 };
        assert!(!seen(&c, &v).unwrap());
        assert_eq!(decision(&c, "UUID-1").unwrap().as_deref(), Some("ask"));
        decide(&c, "UUID-1", "yes").unwrap();
        for (f, h) in [("a.jpg", "h1"), ("b.jpg", "h2")] {
            c.execute("INSERT INTO assets(hash,kind,size) VALUES (?1,'image',1)", [h]).unwrap();
            c.execute("INSERT INTO locations(path,hash,size,mtime_ns,root,seen,present) VALUES (?1,?2,1,1,'/Volumes/CARD',1,1)", params![p("/Volumes/CARD", f), h]).unwrap();
        }
        let back = Volume { mount: "/Volumes/CARD 1".into(), ..v.clone() };
        assert!(seen(&c, &back).unwrap());
        let paths: Vec<(String, String)> = c
            .prepare("SELECT path, root FROM locations ORDER BY path")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(paths, [(p("/Volumes/CARD 1", "a.jpg"), "/Volumes/CARD 1".to_string()), (p("/Volumes/CARD 1", "b.jpg"), "/Volumes/CARD 1".to_string())]);
        assert_eq!(decision(&c, "UUID-1").unwrap().as_deref(), Some("yes"));
        let l = list(&c, std::slice::from_ref(&back)).unwrap();
        assert_eq!((l[0]["items"].as_i64(), l[0]["connected"].as_bool()), (Some(2), Some(true)));
        assert_eq!(of_path(&c, &p("/Volumes/CARD 1", "a.jpg")).unwrap().map(|x| x.0).as_deref(), Some("CARD"));
        // Another drive whose name starts the same isn't touched.
        assert_eq!(remap(&c, "/Volumes/CARD", "/Volumes/X").unwrap(), 0);
        assert!(decide(&c, "UUID-1", "maybe").is_err());
    }
}
