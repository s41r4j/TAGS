use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;
include!(concat!(env!("OUT_DIR"), "/embedded.rs"));
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub roots: Vec<PathBuf>,
    pub whole_computer: bool,
    pub auto_scan: bool,
    pub auto_ai: bool,
    /// Read the words in pictures so search finds them (on-device OCR).
    pub read_text: bool,
    pub max_cpu: f32,
    pub min_available_mb: u64,
    pub scan_interval_secs: u64,
    pub video_frames: usize,
    pub event_gap_minutes: i64,
    pub device_id: String,
    pub device_marker: bool,
    pub face_threshold: f32,
    pub caption_mode: String,
    pub external_url: String,
    pub external_model: String,
    pub allow_remote: bool,
    /// Files read in parallel while indexing (0 = automatic).
    pub index_threads: usize,
    /// CPU threads given to the on-device AI (0 = automatic).
    pub ai_threads: usize,
    /// Folders and files never scanned (Diagnostics → Ignore).
    pub ignored: Vec<PathBuf>,
    /// Check GitHub for new versions, download them and install them on restart (update.rs).
    pub auto_update: bool,
    /// Use more cores while nobody is at the computer and it's on mains power (idle.rs).
    pub faster_when_away: bool,
    /// Ask whether to index a USB stick, card or external disk when one is plugged in.
    pub ask_drives: bool,
    /// Check every item for hidden content while nothing else is waiting (stego.rs).
    pub check_hidden: bool,
}
/// Closest-face SFace similarity for "same person". Measured on LFW (6,000 pairs): only 0.1% of
/// different-people pairs score above 0.35. On a hand-labelled personal library, side profiles
/// matched the same person's other photos at 0.39-0.57 and anyone else at no more than 0.34.
/// Earlier defaults (0.50, then 0.40) split profiles off and are migrated to this value.
pub const FACE_THRESHOLD: f32 = 0.38;
impl Default for Config {
    fn default() -> Self {
        Self {
            roots: vec![],
            whole_computer: false,
            auto_scan: true,
            auto_ai: true,
            read_text: true,
            max_cpu: 65.,
            min_available_mb: 1400,
            scan_interval_secs: 900,
            video_frames: 5,
            event_gap_minutes: 45,
            device_id: Uuid::new_v4().simple().to_string(),
            device_marker: false,
            face_threshold: FACE_THRESHOLD,
            caption_mode: "off".into(),
            external_url: String::new(),
            external_model: String::new(),
            allow_remote: false,
            index_threads: 0,
            ai_threads: 0,
            ignored: vec![],
            auto_update: true,
            faster_when_away: true,
            ask_drives: true,
            check_hidden: true,
        }
    }
}
impl Config {
    pub fn load(dir: &Path) -> Result<Self> {
        let p = dir.join("config.json");
        if p.exists() {
            let mut c: Self = serde_json::from_slice(&fs::read(p)?)?;
            if c.face_threshold == 0.50 || c.face_threshold == 0.40 {
                c.face_threshold = FACE_THRESHOLD;
            }
            Ok(c)
        } else {
            let c = Self::default();
            c.save(dir)?;
            Ok(c)
        }
    }
    pub fn save(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        let mut t = tempfile::NamedTempFile::new_in(dir)?;
        use std::io::Write;
        t.write_all(&serde_json::to_vec_pretty(self)?)?;
        t.as_file().sync_all()?;
        t.persist(dir.join("config.json")).map_err(|e| e.error)?;
        Ok(())
    }
}
fn cores() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4)
}
impl Config {
    /// Parallel readers for the index stage: half the cores, at least 2, at most 6.
    pub fn index_workers(&self) -> usize {
        if self.index_threads > 0 {
            self.index_threads.min(16)
        } else {
            (cores() / 2).clamp(2, 6)
        }
    }
    /// Threads for the models while nobody is at the computer: the fast cores, at most 8. On a
    /// chip with performance and efficiency cores, a model split across both waits for the
    /// slow ones: on a 4+4-core Mac, 7 threads took 25 s for 60 photos where 4 took 22.
    pub fn away_ai_workers(&self) -> usize {
        fast_cores().saturating_sub(1).min(8).max(self.ai_workers())
    }
    /// Parallel readers while nobody is at the computer.
    pub fn away_index_workers(&self) -> usize {
        cores().saturating_sub(1).min(12).max(self.index_workers())
    }
    /// Threads for model inference: half the cores, at most 4.
    pub fn ai_workers(&self) -> usize {
        if self.ai_threads > 0 {
            self.ai_threads.min(16)
        } else {
            (cores() / 2).clamp(1, 4)
        }
    }
}
/// The library lives in `~/.tags` (override with `TAGS_DATA` or `--data`). A library kept in
/// the old per-platform location is moved here once.
pub fn data_dir() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("TAGS_DATA") {
        return Ok(p.into());
    }
    let home = directories::BaseDirs::new()
        .context("No home directory")?
        .home_dir()
        .to_path_buf();
    let dir = home.join(".tags");
    if !dir.exists() {
        if let Some(old) = directories::ProjectDirs::from("app", "Tags", "Tags")
            .map(|d| d.data_local_dir().to_path_buf())
            .filter(|p| p.join("library.sqlite3").is_file())
        {
            if fs::rename(&old, &dir).is_ok() {
                for stale in ["instance.lock", "instance.url"] {
                    let _ = fs::remove_file(dir.join(stale));
                }
                eprintln!("Moved the library from {} to {}", old.display(), dir.display());
            }
        }
    }
    Ok(dir)
}
pub fn assets_dir(data: &Path) -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("TAGS_ASSETS") {
        return Ok(p.into());
    }
    if !EMBEDDED.is_empty() {
        let root = data.join("embedded-assets");
        for (name, bytes) in EMBEDDED {
            let dst = root.join(name);
            if fs::metadata(&dst).map(|m| m.len()).ok() != Some(bytes.len() as u64) {
                fs::create_dir_all(dst.parent().unwrap())?;
                let mut tmp = tempfile::NamedTempFile::new_in(dst.parent().unwrap())?;
                use std::io::Write;
                tmp.write_all(bytes)?;
                tmp.persist(&dst).map_err(|e| e.error)?;
            }
            #[cfg(unix)]
            if name.starts_with("bin/") {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&dst, fs::Permissions::from_mode(0o700))?;
            }
        }
        return Ok(root);
    }
    // Look beside the executable first (packaged builds), then walk up from it so that
    // `cargo run` inside the project finds the repository's assets/ folder.
    let exe = std::env::current_exe()?;
    if let Some(res) = exe.parent().and_then(|p| p.parent()).map(|p| p.join("Resources/assets")) {
        if res.join("models").is_dir() || res.join("bin").is_dir() {
            return Ok(res);
        }
    }
    for dir in exe.ancestors().skip(1).take(5) {
        let candidate = dir.join("assets");
        if candidate.join("models").is_dir() || candidate.join("bin").is_dir() {
            return Ok(candidate);
        }
    }
    Ok(data.join("assets"))
}
pub fn tool(assets: &Path, name: &str) -> Option<PathBuf> {
    let n = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let p = assets.join("bin").join(n);
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

/// A child process that never opens a console window on Windows.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}
/// Run the calling thread at background priority, so indexing never slows the computer down.
/// Performance cores where the system says (Apple silicon), otherwise every core.
pub fn fast_cores() -> usize {
    #[cfg(target_os = "macos")]
    {
        let mut n: i32 = 0;
        let mut size = std::mem::size_of::<i32>();
        let name = c"hw.perflevel0.physicalcpu";
        let ok = unsafe { libc::sysctlbyname(name.as_ptr(), &mut n as *mut i32 as *mut _, &mut size, std::ptr::null_mut(), 0) } == 0;
        if ok && n > 0 {
            return n as usize;
        }
    }
    cores()
}
pub fn background_priority() {
    #[cfg(unix)]
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}
