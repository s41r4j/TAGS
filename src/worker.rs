use crate::{ai, config::Config, db, events, fingerprint, media};
use anyhow::Result;
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use sysinfo::{Disks, System};
use walkdir::WalkDir;
/// A cache entry: when it was made, the library generation it reflects, and the value.
pub type Cached<T> = Mutex<Option<(Instant, u64, std::sync::Arc<T>)>>;
/// Reuses a computed value for 20 times as long as it took to compute (1.2 to 10 s), so
/// the status card's polling stays cheap on a large library and live on a small one.
fn cached(slot: &Mutex<Option<(Instant, Duration, Value)>>, f: impl FnOnce() -> Result<Value>) -> Result<Value> {
    if let Some((t, took, v)) = slot.lock().unwrap().as_ref() {
        if t.elapsed() < (*took * 20).clamp(Duration::from_millis(1200), Duration::from_secs(10)) {
            return Ok(v.clone());
        }
    }
    let t = Instant::now();
    let v = f()?;
    *slot.lock().unwrap() = Some((Instant::now(), t.elapsed(), v.clone()));
    Ok(v)
}

pub struct State {
    pub data: PathBuf,
    pub assets: PathBuf,
    pub cfg: Mutex<Config>,
    pub paused: AtomicBool,
    pub requested: AtomicBool,
    pub stopping: AtomicBool,
    pub status: Mutex<Value>,
    pub preview_cache: Mutex<std::collections::VecDeque<(String, Vec<u8>)>>,
    /// Short-lived caches for the hot read paths: library counters and tag counts.
    pub stats_cache: Mutex<Option<(Instant, Duration, Value)>>,
    /// What the status card shows beside the counts: text read, and what's left of the stage running now.
    progress_cache: Mutex<Option<(Instant, Duration, Value)>>,
    pub tag_cache: Cached<Vec<(String, i64, bool)>>,
    pub people_cache: Cached<Value>,
    /// Bumped whenever the worker commits library changes; caches compare against it.
    pub vectors: Mutex<Option<Arc<crate::vindex::Index>>>,
    pub generation: std::sync::atomic::AtomicU64,
    /// Live view of the pipeline for the queue panel.
    pub progress: Mutex<Progress>,
    /// Set by the window: asks the app to quit.
    pub on_quit: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
    /// The worker has stopped.
    pub finished: AtomicBool,
    /// Nobody is at the computer and it's on mains power: indexing uses more cores (idle.rs).
    pub away: AtomicBool,
    /// External drives plugged in now, and the mount points of those you said yes to.
    pub drives: Mutex<Vec<crate::drives::Volume>>,
    pub drive_roots: Mutex<Vec<PathBuf>>,
    /// The drive Tags is asking about, shown in the window until answered.
    pub drive_offer: Mutex<Option<Value>>,
    /// Drives answered "Not now": not asked again while they stay plugged in.
    pub drive_snoozed: Mutex<Vec<String>>,
}
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
#[derive(Clone, Default, Serialize)]
pub struct Active {
    pub stage: &'static str,
    pub path: String,
    pub hash: String,
    pub started: i64,
}
#[derive(Clone, Default, Serialize)]
pub struct Finished {
    pub stage: &'static str,
    pub path: String,
    pub hash: String,
    pub ms: i64,
    pub ok: bool,
    pub error: String,
    pub at: i64,
}
#[derive(Clone, Default, Serialize)]
pub struct Discovery {
    pub running: bool,
    pub root: String,
    pub found: u64,
    pub queued: u64,
    pub started: i64,
    pub finished: i64,
}
/// Items per minute, smoothed.
#[derive(Clone, Default, Serialize)]
pub struct Rate {
    pub per_min: f64,
    pub session: u64,
    #[serde(skip)]
    window: std::collections::VecDeque<i64>,
}
impl Rate {
    fn tick(&mut self) {
        let t = now_ms();
        self.session += 1;
        self.window.push_back(t);
        while self.window.front().is_some_and(|x| t - x > 60_000) {
            self.window.pop_front();
        }
        let span = (t - self.window.front().copied().unwrap_or(t)).max(1) as f64;
        self.per_min = if self.window.len() < 2 {
            0.
        } else {
            (self.window.len() - 1) as f64 * 60_000. / span
        };
    }
}
#[derive(Clone, Default, Serialize)]
pub struct Progress {
    pub discovery: Discovery,
    pub active: Vec<Active>,
    pub recent: std::collections::VecDeque<Finished>,
    pub index: Rate,
    pub ai: Rate,
    pub index_workers: usize,
}
impl Progress {
    fn start(&mut self, stage: &'static str, path: &str, hash: &str) {
        self.active.retain(|a| a.path != path);
        self.active.push(Active {
            stage,
            path: path.into(),
            hash: hash.into(),
            started: now_ms(),
        });
    }
    fn finish(&mut self, stage: &'static str, path: &str, hash: &str, err: Option<String>) {
        let started = self
            .active
            .iter()
            .find(|a| a.path == path && a.stage == stage)
            .map(|a| a.started)
            .unwrap_or_else(now_ms);
        self.active.retain(|a| !(a.path == path && a.stage == stage));
        if stage == "index" {
            self.index.tick()
        } else {
            self.ai.tick()
        }
        self.recent.push_front(Finished {
            stage,
            path: path.into(),
            hash: hash.into(),
            ms: now_ms() - started,
            ok: err.is_none(),
            error: err.unwrap_or_default(),
            at: now_ms(),
        });
        self.recent.truncate(40);
    }
}
impl State {
    pub fn new(data: PathBuf, assets: PathBuf, cfg: Config) -> Self {
        Self {
            data,
            assets,
            cfg: Mutex::new(cfg),
            paused: AtomicBool::new(false),
            requested: AtomicBool::new(true),
            stopping: AtomicBool::new(false),
            status: Mutex::new(json!({"phase":"starting"})),
            preview_cache: Mutex::new(std::collections::VecDeque::new()),
            stats_cache: Mutex::new(None),
            progress_cache: Mutex::new(None),
            tag_cache: Mutex::new(None),
            people_cache: Mutex::new(None),
            vectors: Mutex::new(None),
            generation: std::sync::atomic::AtomicU64::new(0),
            progress: Mutex::new(Progress::default()),
            on_quit: std::sync::OnceLock::new(),
            finished: AtomicBool::new(false),
            away: AtomicBool::new(false),
            drives: Mutex::new(vec![]),
            drive_roots: Mutex::new(vec![]),
            drive_offer: Mutex::new(None),
            drive_snoozed: Mutex::new(vec![]),
        }
    }
    pub fn config(&self) -> Config {
        self.cfg.lock().unwrap().clone()
    }
    pub fn stats(&self, c: &rusqlite::Connection) -> Result<Value> {
        cached(&self.stats_cache, || db::stats(c))
    }
    /// Text read, and how much is left of the stage running now, for the status card.
    pub fn progress(&self, c: &rusqlite::Connection) -> Result<Value> {
        let phase = self.status.lock().unwrap()["phase"].as_str().unwrap_or("").to_string();
        let v = cached(&self.progress_cache, || {
            let (read, total) = crate::ocr::counts(c)?;
            let left = match phase.as_str() {
                "reading text" => Some(crate::ocr::left(c, &self.assets)?),
                "describing photos" => Some(crate::describe::left(c)?),
                "listening to videos" => Some(crate::speech::left(c)?),
                "checking for hidden content" => Some(crate::stego::unchecked(c)),
                _ => None,
            };
            Ok(json!({"phase":phase,"text":{"read":read,"total":total},"left":left}))
        })?;
        // A new stage starts with a fresh count.
        if v["phase"] != json!(phase) {
            *self.progress_cache.lock().unwrap() = None;
            return self.progress(c);
        }
        Ok(v)
    }
    fn gen(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }
    pub fn changed(&self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
    }
    /// A cache entry is fresh when nothing changed since it was built, and is reused for a
    /// few seconds even while indexing runs so busy periods don't recompute on every request.
    fn fresh(&self, built: Instant, gen: u64, min_age: Duration) -> bool {
        gen == self.gen() || built.elapsed() < min_age
    }
    /// Tag counts across the library, cached.
    pub fn tags(&self, c: &rusqlite::Connection) -> Result<Arc<Vec<(String, i64, bool)>>> {
        if let Some((t, g, v)) = self.tag_cache.lock().unwrap().as_ref() {
            if self.fresh(*t, *g, Duration::from_secs(15)) {
                return Ok(v.clone());
            }
        }
        let g = self.gen();
        let v = Arc::new(db::tag_counts(c)?);
        *self.tag_cache.lock().unwrap() = Some((Instant::now(), g, v.clone()));
        Ok(v)
    }
    /// The People list, cached.
    pub fn people(&self, c: &rusqlite::Connection) -> Result<Arc<Value>> {
        if let Some((t, g, v)) = self.people_cache.lock().unwrap().as_ref() {
            if self.fresh(*t, *g, Duration::from_secs(10)) {
                return Ok(v.clone());
            }
        }
        let g = self.gen();
        let v = Arc::new(json!(db::lists(c, "people")?));
        *self.people_cache.lock().unwrap() = Some((Instant::now(), g, v.clone()));
        Ok(v)
    }
    pub fn invalidate(&self) {
        *self.tag_cache.lock().unwrap() = None;
        *self.stats_cache.lock().unwrap() = None;
        *self.progress_cache.lock().unwrap() = None;
        *self.people_cache.lock().unwrap() = None;
        self.changed();
    }
    pub fn status(&self, phase: &str, path: &str, cpu: f32, mem: u64) {
        *self.status.lock().unwrap() = json!({"phase":phase,"path":path,"cpu":cpu,"available_mb":mem,"paused":self.paused.load(Ordering::Relaxed),"away":self.away.load(Ordering::Relaxed)})
    }
    fn halt(&self) -> bool {
        self.stopping.load(Ordering::Relaxed) || self.paused.load(Ordering::Relaxed)
    }
}
/// Decides when background work may run. CPU load is measured for other programs only:
/// counting Tags' own work made indexing pause itself and stutter.
struct Governor {
    sys: System,
    pid: sysinfo::Pid,
    cores: f32,
    last: Instant,
    cpu: f32,
    mem: u64,
    /// The system reported heat: no background work before this.
    cool_until: Option<Instant>,
}
impl Governor {
    fn new() -> Self {
        let mut s = System::new();
        s.refresh_cpu_usage();
        s.refresh_memory();
        let cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4) as f32;
        Self {
            sys: s,
            pid: sysinfo::Pid::from_u32(std::process::id()),
            cores,
            last: Instant::now() - Duration::from_secs(2),
            cpu: 0.,
            mem: 0,
            cool_until: None,
        }
    }
    fn refresh(&mut self) {
        if self.last.elapsed() > Duration::from_millis(900) {
            self.sys.refresh_cpu_usage();
            self.sys.refresh_memory();
            self.sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[self.pid]), true);
            let own = self
                .sys
                .process(self.pid)
                .map(|p| p.cpu_usage() / self.cores)
                .unwrap_or(0.);
            self.cpu = (self.sys.global_cpu_usage() - own).max(0.);
            self.mem = available_mb(&self.sys);
            self.last = Instant::now();
        }
    }
    fn allowed(&mut self, state: &State) -> bool {
        self.refresh();
        if crate::idle::hot() {
            self.cool_until = Some(Instant::now() + Duration::from_secs(60));
        }
        if self.cool_until.is_some_and(|t| Instant::now() < t) {
            return false;
        }
        let c = state.config();
        !state.halt() && self.cpu < c.max_cpu && self.mem >= c.min_available_mb
    }
}
/// Rest after a piece of model work that started at `began` (idle.rs), in short steps so a
/// pause, a new folder or quitting still takes effect right away.
fn rest(state: &State, began: Instant, fast: bool, mains: bool) {
    let until = Instant::now() + crate::idle::rest_for(began.elapsed(), fast, mains);
    while !state.halt() && !state.requested.load(Ordering::Relaxed) {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        thread::sleep(left.min(Duration::from_millis(100)));
    }
}
/// Memory that can be used without hurting the system. macOS keeps RAM full on purpose
/// (cache and compressed pages), so "available bytes" is often below any fixed floor even
/// when there is no pressure at all; that stalled indexing for minutes. There we use the
/// kernel's own free-memory level, the figure behind Activity Monitor's pressure graph.
fn available_mb(sys: &System) -> u64 {
    #[cfg(target_os = "macos")]
    {
        let mut level: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>();
        let name = c"kern.memorystatus_level";
        let ok = unsafe {
            libc::sysctlbyname(
                name.as_ptr(),
                &mut level as *mut _ as *mut libc::c_void,
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        } == 0;
        if ok && (0..=100).contains(&level) {
            return sys.total_memory() / 1048576 * level as u64 / 100;
        }
    }
    sys.available_memory() / 1048576
}
/// The folders to walk: the ones you chose, the drives you said yes to, and with "Index the
/// whole computer" the system disk and other internal disks. External drives are never
/// walked without a yes, and each root is walked on its own (the others are skipped inside
/// it), so unplugging a drive never makes its photos look deleted.
pub fn roots(c: &Config, drives: &[PathBuf]) -> Vec<PathBuf> {
    let mut chosen: Vec<PathBuf> = c.roots.iter().chain(drives).filter_map(|p| p.canonicalize().ok()).filter(|p| p.is_dir()).collect();
    chosen.sort_by_key(|p| p.components().count());
    let mut out: Vec<PathBuf> = vec![];
    for p in chosen {
        if !out.iter().any(|r| p.starts_with(r)) {
            out.push(p)
        }
    }
    if c.whole_computer {
        let disks = Disks::new_with_refreshed_list_specifics(sysinfo::DiskRefreshKind::nothing());
        let mut mounts: Vec<PathBuf> = if cfg!(windows) { vec![] } else { vec![PathBuf::from("/")] };
        for d in disks.list() {
            let p = d.mount_point();
            let other_disk = cfg!(windows) || p.starts_with("/Volumes") || p.starts_with("/mnt") || p.starts_with("/media");
            if other_disk && !crate::drives::is_external(p) {
                mounts.push(p.to_path_buf());
            }
        }
        for m in mounts.into_iter().filter_map(|p| p.canonicalize().ok()).filter(|p| p.is_dir()) {
            // A chosen folder that is itself a disk adds nothing.
            out.retain(|r| r != &m);
            if !out.contains(&m) {
                out.push(m);
            }
        }
    }
    out
}

/// Every few seconds: which external drives are plugged in. Each is noted (and its paths
/// moved if it came back under another name); a drive you said yes to is scanned as it
/// arrives; the first drive not yet answered is offered, with a quick count of its photos.
pub fn watch_drives(c: &rusqlite::Connection, state: &State, cfg: &Config) -> Result<()> {
    let now = crate::drives::mounted();
    let mut yes = vec![];
    let mut offer = None;
    let mut moved = false;
    for v in &now {
        moved |= crate::drives::seen(c, v)?;
        match crate::drives::decision(c, &v.id)?.as_deref() {
            Some("yes") => yes.push(v.mount.clone()),
            Some("ask") if offer.is_none() && cfg.ask_drives && !state.drive_snoozed.lock().unwrap().contains(&v.id) => offer = Some(v.clone()),
            _ => {}
        }
    }
    state.drive_snoozed.lock().unwrap().retain(|id| now.iter().any(|v| &v.id == id));
    let shown = state.drive_offer.lock().unwrap().clone();
    let next = match offer {
        Some(v) if shown.as_ref().is_some_and(|s| s["id"] == json!(v.id)) => shown,
        Some(v) => {
            let (found, complete) = crate::drives::estimate(&v.mount, Duration::from_secs(2), |p, dir| skip(p, dir, true, false, &[], state, cfg));
            Some(json!({"id":v.id,"name":v.name,"total":v.total,"found":found,"complete":complete}))
        }
        None => None,
    };
    *state.drive_offer.lock().unwrap() = next;
    let before = std::mem::replace(&mut *state.drive_roots.lock().unwrap(), yes.clone());
    if moved || yes.iter().any(|m| !before.contains(m)) {
        state.requested.store(true, Ordering::Relaxed);
    }
    if moved || before != yes {
        state.invalidate();
    }
    *state.drives.lock().unwrap() = now;
    Ok(())
}

/// Whether a root is (or is inside) a folder the user added, which is walked in full.
fn roots_chosen(cfg: &Config, root: &Path) -> bool {
    cfg.roots.iter().filter_map(|p| p.canonicalize().ok()).any(|p| root.starts_with(&p))
}

/// Images under 16 KB, which a broad scan leaves out: icons, buttons and thumbnails.
pub fn tiny(p: &Path, size: u64) -> bool {
    size < 16 * 1024 && media::kind(p) == Some("image")
}

/// The user's own Library folder on a Mac: app data, never their photos.
fn home_library() -> Option<&'static str> {
    static H: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    H.get_or_init(|| {
        cfg!(target_os = "macos")
            .then(|| directories::BaseDirs::new().map(|d| d.home_dir().join("Library").to_string_lossy().to_lowercase()))
            .flatten()
    })
    .as_deref()
}

/// Thumbnails written before Tags 0.0.1's 768 px size are remade from the original, oldest
/// first, `n` per call; returns how many were remade (0 when none are left). Unreadable
/// originals keep their old thumbnail. Progress lives in the `thumb_v` table.
fn sharpen_thumbs(c: &rusqlite::Connection, state: &State, n: usize) -> Result<usize> {
    let rows: Vec<(String, String)> = c
        .prepare(
            "SELECT a.hash, l.path FROM assets a JOIN locations l ON l.hash=a.hash AND l.present=1
             WHERE a.kind='image' AND a.copies>0 AND NOT EXISTS(SELECT 1 FROM thumb_v t WHERE t.hash=a.hash AND t.v>=2)
             GROUP BY a.hash ORDER BY a.rowid LIMIT ?1",
        )?
        .query_map([n as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut done = 0;
    for (h, p) in rows {
        if state.requested.load(Ordering::Relaxed) || state.stopping.load(Ordering::Relaxed) {
            break;
        }
        // Small originals already had full-size thumbnails; only bigger ones gain.
        if let Ok(im) = media::read_image(Path::new(&p), &state.assets) {
            if im.width().max(im.height()) > 512 {
                if let Some(b) = media::small(&im) {
                    media::save_thumb(&state.data, &h, &b)?;
                }
            }
        }
        c.execute("INSERT OR REPLACE INTO thumb_v(hash, v) VALUES (?1, 2)", [&h])?;
        done += 1;
    }
    Ok(done)
}
/// Whether a walk leaves this file or folder out. `broad` scans (the whole computer, a
/// drive) also leave out hidden folders, apps, code projects, packages and system folders,
/// which on a typical Mac hold 99% of the pictures and none of the photos. `others` are
/// roots walked on their own; `top` is set when walking the system disk from `/`.
fn skip(p: &Path, dir: bool, broad: bool, top: bool, others: &[PathBuf], state: &State, cfg: &Config) -> bool {
    let whole = broad;
    if p.starts_with(&state.data) || p.starts_with(&state.assets) {
        return true;
    }
    if cfg.ignored.iter().any(|x| p.starts_with(x)) {
        return true;
    }
    let n = p.file_name().and_then(|x| x.to_str()).unwrap_or("");
    // Linux desktops keep the Trash here (files moved there must not come back).
    if n == "Trash" && p.parent().is_some_and(|x| x.ends_with(".local/share")) {
        return true;
    }
    if [
        ".git",
        "node_modules",
        "$RECYCLE.BIN",
        "System Volume Information",
        ".Trash",
        ".Trashes",
        ".cache",
        ".npm",
        ".cargo",
    ]
    .iter()
    .any(|x| n.eq_ignore_ascii_case(x))
    {
        return true;
    }
    if dir && others.iter().any(|o| o == p) {
        return true;
    }
    if whole {
        if n.starts_with('.') && n.len() > 1 {
            return true;
        }
        let l = p.to_string_lossy().to_lowercase().replace('\\', "/");
        if dir {
            let ln = n.to_lowercase();
            // Apps, plug-ins and code: their pictures are artwork, not photos.
            if [".app", ".framework", ".bundle", ".xcassets", ".lproj", ".plugin", ".appex", ".kext"].iter().any(|x| ln.ends_with(x))
                || ["site-packages", "dist-packages", "pods", "deriveddata", "$winreagent", "windows.old", "perflogs", "msocache", "recovery", "onedrivetemp"].contains(&ln.as_str())
                || p.join(".git").exists()
            {
                return true;
            }
            if top && home_library().is_some_and(|h| l == h) {
                return true;
            }
            // Other disks are their own roots (or, for external drives, only with a yes).
            if top && ["/volumes", "/mnt", "/media", "/run/media"].iter().any(|x| l == *x) {
                return true;
            }
        }
        // System folders, by where they sit on the system disk (walked from `/`).
        if top && [
            "/tmp",
            "/private/tmp",
            "/opt",
            "/nix",
            "/snap",
            "/cores",
            "/proc",
            "/sys",
            "/dev",
            "/run",
            "/boot",
            "/usr",
            "/var",
            "/etc",
            "/bin",
            "/sbin",
            "/lib",
            "/lib64",
            "/system",
            "/library",
            "/applications",
            "/private/var",
            "/private/etc",
        ]
        .iter()
        .any(|x| l == *x || l.starts_with(&format!("{x}/")))
        {
            return true;
        }
        if [
            "windows",
            "program files",
            "program files (x86)",
            "programdata",
            "appdata",
            "caches",
            "cache",
        ]
        .iter()
        .any(|x| n.eq_ignore_ascii_case(x))
        {
            return true;
        }
    }
    false
}
/// Index one queued file: content hash, metadata, thumbnail, then a database row.
/// Returns the content hash and whether the library changed.
fn one(
    c: &rusqlite::Connection,
    p: &Path,
    root: &str,
    seen: i64,
    state: &State,
    cfg: &Config,
) -> Result<(String, bool)> {
    let path = p
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("Non-UTF8 path not supported"))?;
    let k = media::kind(p).ok_or_else(|| anyhow::anyhow!("Not a photo or video"))?;
    let (size, mt) = media::mtime(p)?;
    if let Some(h) = db::known(c, path, size, mt)? {
        if db::touch(c, path, seen)? == 0 {
            db::link(c, path, &h, size, mt, root, seen)?;
            return Ok((h, true));
        }
        return Ok((h, false));
    }
    let h = fingerprint::exact(p)?;
    let exists = db::has(c, &h)?;
    let metadata = if exists {
        None
    } else {
        let m = media::analyze(p, &state.assets, k, cfg.video_frames)?;
        // An image that cannot be decoded is not a usable asset: report it instead of
        // indexing it as a 0×0 picture. Videos stay indexed when only the bundled tools are
        // missing, because their bytes and hash are still meaningful.
        if k == "image" && m.width == 0 {
            let why = if m.warning.is_empty() {
                "unknown decoder error".to_string()
            } else {
                m.warning.clone()
            };
            return Err(anyhow::anyhow!(
                "This file can't be read as an image ({why})"
            ));
        }
        Some(m)
    };
    if media::mtime(p)? != (size, mt) {
        return Err(anyhow::anyhow!("Changed while reading; it will be read again"));
    }
    let fresh_thumb = metadata
        .as_ref()
        .and_then(|m| m.thumb.as_ref())
        .is_some_and(|t| media::save_thumb(&state.data, &h, t).is_ok());
    // IMMEDIATE: several readers write in parallel; take the write lock up front so a
    // read-then-write upgrade can never fail with SQLITE_BUSY.
    let tx = rusqlite::Transaction::new_unchecked(c, rusqlite::TransactionBehavior::Immediate)?;
    if let Some(m) = metadata {
        db::insert_asset(&tx, &h, &m)?;
    }
    db::link(&tx, path, &h, size, mt, root, seen)?;
    tx.execute("DELETE FROM errors WHERE path=?1", [path])?;
    if fresh_thumb {
        tx.execute("INSERT OR REPLACE INTO thumb_v(hash, v) VALUES (?1, 2)", [&h])?;
    }
    tx.commit()?;
    Ok((h, true))
}

/// Stage 1, discovery: walk the folders in a fixed order (sorted by name) and only look at
/// file names and sizes. Unchanged files are marked seen; new and changed ones join the
/// queue. Cheap and deterministic, so it runs first and is never throttled for CPU.
fn discover(c: &rusqlite::Connection, state: &State) -> Result<bool> {
    let cfg = state.config();
    let seen = now_ms();
    let drive_roots = state.drive_roots.lock().unwrap().clone();
    let roots = roots(&cfg, &drive_roots);
    let mut changed = false;
    // Roots walked to the end: their unseen files are checked once every root is done.
    let mut complete_roots: Vec<PathBuf> = vec![];
    {
        let mut p = state.progress.lock().unwrap();
        p.discovery = Discovery {
            running: true,
            started: seen,
            ..Default::default()
        };
    }
    // Forget queued files from folders that are no longer in the library.
    let names: Vec<String> = roots.iter().map(|r| r.to_string_lossy().into()).collect();
    let queued_roots: Vec<String> = c
        .prepare("SELECT DISTINCT root FROM queue")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for r in queued_roots {
        if !names.contains(&r) {
            c.execute("DELETE FROM queue WHERE root=?1", [&r])?;
        }
    }
    let (mut found, mut queued) = (0u64, 0u64);
    for root in roots.iter().cloned() {
        let r = root.to_string_lossy().to_string();
        state.progress.lock().unwrap().discovery.root = r.clone();
        let mut complete = true;
        // Folders you chose are walked in full; disks and drives with the broad rules.
        let broad = drive_roots.contains(&root) || (cfg.whole_computer && !roots_chosen(&cfg, &root));
        let top = root == Path::new("/");
        let others: Vec<PathBuf> = roots.iter().filter(|o| **o != root).cloned().collect();
        let mut tx = rusqlite::Transaction::new_unchecked(c, rusqlite::TransactionBehavior::Immediate)?;
        let mut pending = 0;
        for entry in WalkDir::new(&root)
            .follow_links(false)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !skip(e.path(), e.file_type().is_dir(), broad, top, &others, state, &cfg))
        {
            if state.stopping.load(Ordering::Relaxed) {
                tx.commit()?;
                return Ok(changed);
            }
            while state.paused.load(Ordering::Relaxed) && !state.stopping.load(Ordering::Relaxed) {
                state.status("paused", "", 0., 0);
                thread::sleep(Duration::from_millis(300));
            }
            let e = match entry {
                Ok(e) => e,
                Err(e) => {
                    complete = false;
                    let p = e.path().map(|p| p.to_string_lossy().to_string()).unwrap_or(r.clone());
                    db::error(&tx, &p, &e.to_string());
                    continue;
                }
            };
            if !e.file_type().is_file() {
                continue;
            }
            let Some(kind) = media::kind(e.path()) else { continue };
            let Some(path) = e.path().to_str() else {
                db::error(&tx, &e.path().to_string_lossy(), "Non-UTF8 path not supported");
                continue;
            };
            let Ok(md) = e.metadata() else {
                complete = false;
                continue;
            };
            let size = md.len();
            if broad && tiny(e.path(), size) {
                continue;
            }
            let mt = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos().min(i64::MAX as u128) as i64)
                .unwrap_or(0);
            found += 1;
            match db::known(&tx, path, size, mt)? {
                Some(h) => {
                    if db::touch(&tx, path, seen)? == 0 {
                        // A path that had gone missing (a reconnected drive) comes back.
                        db::link(&tx, path, &h, size, mt, &r, seen)?;
                        changed = true;
                    }
                }
                None => {
                    // Keep a changed file's old location "seen" until it is re-read.
                    db::touch(&tx, path, seen)?;
                    db::enqueue(&tx, path, &r, kind, size, mt, seen)?;
                    queued += 1;
                }
            }
            pending += 1;
            if pending >= 400 {
                tx.commit()?;
                tx = rusqlite::Transaction::new_unchecked(c, rusqlite::TransactionBehavior::Immediate)?;
                pending = 0;
                let mut p = state.progress.lock().unwrap();
                p.discovery.found = found;
                p.discovery.queued = queued;
                drop(p);
                state.status("discovering", path, 0., 0);
            }
        }
        tx.commit()?;
        if complete {
            complete_roots.push(root);
        }
    }
    // Files not seen in a complete walk: gone (moved or deleted), or still there but now left
    // out by the rules, which leave the library quietly. A drive unplugged during the walk
    // is not "complete", and its files keep their place.
    for root in complete_roots {
        if !root.is_dir() {
            continue;
        }
        let r = root.to_string_lossy().to_string();
        let unseen = c
            .prepare("SELECT path,hash FROM locations WHERE root=?1 AND seen!=?2 AND present=1")?
            .query_map(rusqlite::params![r, seen], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let (left_out, gone): (Vec<_>, Vec<_>) = unseen.into_iter().partition(|(p, _)| Path::new(p).exists());
        if !left_out.is_empty() {
            let paths: Vec<String> = left_out.into_iter().map(|(p, _)| p).collect();
            changed |= db::forget_paths(c, &paths)? > 0;
        }
        let tx = rusqlite::Transaction::new_unchecked(c, rusqlite::TransactionBehavior::Immediate)?;
        for (p, h) in gone {
            changed = true;
            tx.execute("UPDATE locations SET present=0 WHERE path=?1", [&p])?;
            tx.execute("INSERT INTO path_history(path,hash,action) VALUES (?1,?2,'missing')", rusqlite::params![p, h])?;
            db::refresh(&tx, &h)?;
        }
        // Queued files that vanished before they were read.
        tx.execute("DELETE FROM queue WHERE root=?1 AND seen!=?2", rusqlite::params![r, seen])?;
        tx.commit()?;
    }
    {
        let mut p = state.progress.lock().unwrap();
        p.discovery.found = found;
        p.discovery.queued = queued;
        p.discovery.running = false;
        p.discovery.finished = now_ms();
    }
    if changed {
        events::correlate(c, cfg.event_gap_minutes)?;
        state.invalidate();
    }
    Ok(changed)
}

/// Stage 2, indexing: read recently modified files first with a few parallel readers.
/// Each item shows up in the library the moment its row is committed. Returns how many
/// items changed the library; stops early when discovery or a pause is requested.
fn index_queue(state: &State, g: &mut Governor) -> Result<usize> {
    let cfg = state.config();
    let workers = if state.away.load(Ordering::Relaxed) { cfg.away_index_workers() } else { cfg.index_workers() };
    state.progress.lock().unwrap().index_workers = workers;
    let c = db::open(&state.data)?;
    let changed = std::sync::atomic::AtomicUsize::new(0);
    loop {
        if state.halt() || state.requested.load(Ordering::Relaxed) || !g.allowed(state) {
            break;
        }
        let batch = db::queue_batch(&c, workers * 8)?;
        if batch.is_empty() {
            break;
        }
        state.status("indexing", &batch[0].path, g.cpu, g.mem);
        let next = std::sync::atomic::AtomicUsize::new(0);
        thread::scope(|s| {
            for _ in 0..workers {
                s.spawn(|| {
                    crate::config::background_priority();
                    let Ok(c) = db::open(&state.data) else { return };
                    loop {
                        if state.halt() || state.requested.load(Ordering::Relaxed) {
                            return;
                        }
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(q) = batch.get(i) else { return };
                        state.progress.lock().unwrap().start("index", &q.path, "");
                        let r = one(&c, Path::new(&q.path), &q.root, q.seen, state, &cfg);
                        let _ = c.execute("DELETE FROM queue WHERE id=?1", [q.id]);
                        match r {
                            Ok((h, ch)) => {
                                if ch {
                                    changed.fetch_add(1, Ordering::Relaxed);
                                    state.changed();
                                }
                                state.progress.lock().unwrap().finish("index", &q.path, &h, None);
                            }
                            Err(e) => {
                                db::error(&c, &q.path, &e.to_string());
                                state
                                    .progress
                                    .lock()
                                    .unwrap()
                                    .finish("index", &q.path, "", Some(e.to_string()));
                            }
                        }
                    }
                });
            }
        });
        state.progress.lock().unwrap().active.retain(|a| a.stage != "index");
    }
    Ok(changed.into_inner())
}

pub fn run(state: Arc<State>) {
    // A bug that panics shouldn't leave the sidebar frozen on its last stage with nothing
    // running: the worker notes it in Diagnostics and starts again, up to 3 times in 10
    // minutes, then says it stopped.
    let mut crashes: Vec<Instant> = vec![];
    loop {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| inner(&state))) {
            Ok(Ok(())) => break,
            // A passing database error (busy, disk full for a moment) counts the same.
            failed => {
                let msg = match failed {
                    Ok(r) => r.err().map(|e| e.to_string()),
                    Err(p) => p
                        .downcast_ref::<&str>()
                        .map(|s| s.to_string())
                        .or_else(|| p.downcast_ref::<String>().cloned()),
                }
                .unwrap_or_else(|| "unknown problem".into());
                if let Ok(c) = db::open(&state.data) {
                    db::error(&c, "<worker>", &format!("Stopped by a problem and restarted: {msg}"));
                }
                crashes.retain(|t| t.elapsed() < Duration::from_secs(600));
                crashes.push(Instant::now());
                if crashes.len() > 3 || state.stopping.load(Ordering::Relaxed) {
                    state.status(&format!("worker stopped: {msg}"), "", 0., 0);
                    break;
                }
                state.status("restarting", "", 0., 0);
                thread::sleep(Duration::from_secs(3));
            }
        }
    }
    state.finished.store(true, Ordering::Relaxed);
}
fn inner(state: &Arc<State>) -> Result<()> {
    let c = db::open(&state.data)?;
    crate::places::load(&state.assets);
    // Items still listed from folders the user ignores leave the library (files untouched).
    for p in state.config().ignored {
        if db::forget_under(&c, &p.to_string_lossy()).unwrap_or(0) > 0 {
            state.invalidate();
        }
    }
    if let Ok(n) = db::tag_places(&c) {
        if n > 0 {
            state.invalidate();
        }
    }
    let mut g = Governor::new();
    let mut last = Instant::now() - Duration::from_secs(3600);
    let mut engine: Option<ai::Engine> = None;
    let mut reader: Option<crate::ocr::Reader> = None;
    // Photo descriptions (describe.rs): loaded while there are photos to describe.
    let mut describer: Option<crate::describe::Describer> = None;
    let mut describe_retry = Instant::now() - Duration::from_secs(600);
    let mut last_describe = Instant::now();
    // Speech in videos (speech.rs).
    let mut listener: Option<crate::speech::Listener> = None;
    let mut listen_retry = Instant::now() - Duration::from_secs(600);
    let mut last_listen = Instant::now();
    let mut ocr_retry = Instant::now() - Duration::from_secs(300);
    let mut last_ocr = Instant::now();
    let mut faces = db::FaceIndex::default();
    let mut ocr_queue = crate::ocr::Queue::default();
    let mut ai_retry = Instant::now() - Duration::from_secs(300);
    // Whether text, speech and descriptions have work waiting. Asking costs a scan of the
    // library when nothing is left (0.3 s at 100,000 items), so the answers are kept until
    // something changes, or for 30 s.
    let mut waiting: (u64, [bool; 5], Instant, [bool; 3]) = (u64::MAX, [false; 5], Instant::now(), [false; 3]);
    let mut last_ai = Instant::now();
    let mut since_events = 0;
    let mut consolidated = false;
    let mut thumbs_done = false;
    let mut quality_done = false;
    let mut hidden_checked: Option<(u64, Instant)> = None;
    let mut scenes_done = false;
    let (tx, rx) = std::sync::mpsc::channel();
    use notify::Watcher;
    // Tags' own files (thumbnails, the database) inside a watched folder aren't news: they
    // would start a new walk of the whole folder again and again.
    let own = state.data.canonicalize().unwrap_or_else(|_| state.data.clone());
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(e) = res {
            if !e.paths.is_empty() && e.paths.iter().all(|p| p.starts_with(&own)) {
                return;
            }
            use notify::{event::ModifyKind, EventKind};
            // Folders moved or renamed into the library arrive as a rename of the folder
            // itself (macOS), so structural events count even when no photo is named.
            let structural = matches!(
                e.kind,
                EventKind::Create(_)
                    | EventKind::Remove(_)
                    | EventKind::Modify(ModifyKind::Name(_))
                    | EventKind::Any
            );
            let access = matches!(e.kind, EventKind::Access(_));
            if structural || (!access && e.paths.iter().any(|p| media::kind(p).is_some())) {
                let _ = tx.send(());
            }
        }
    })
    .ok();
    let mut watched: Vec<PathBuf> = vec![];
    let mut dirty: Option<Instant> = None;
    let mut walk_took = Duration::ZERO;
    let mut hold_until = Instant::now();
    let mut away = crate::idle::Away::new();
    // Learned tags: what they were last learned from, and when that was checked.
    let mut learned_from = String::new();
    let mut learn_checked = Instant::now() - Duration::from_secs(60);
    let mut threads_now = 0;
    let mut drives_checked = Instant::now() - Duration::from_secs(60);
    loop {
        if state.stopping.load(Ordering::Relaxed) {
            break;
        }
        // Scene tags for items analysed before they existed (indoors/outdoors, subject…). Reads
        // only the database, so it runs right away rather than waiting for idle time.
        if !scenes_done {
            match crate::scene::backfill(&c, &state.assets, 200) {
                Ok(0) | Err(_) => scenes_done = true,
                Ok(_) => state.invalidate(),
            }
        }
        let cfg = state.config();
        if drives_checked.elapsed() > Duration::from_secs(3) {
            drives_checked = Instant::now();
            if let Err(e) = watch_drives(&c, state, &cfg) {
                db::error(&c, "<drives>", &e.to_string());
            }
        }
        let drive_roots = state.drive_roots.lock().unwrap().clone();
        let current = roots(&cfg, &drive_roots);
        if watched != current {
            if let Some(w) = watcher.as_mut() {
                for p in &watched {
                    let _ = w.unwatch(p);
                }
                if !cfg.whole_computer {
                    // On Windows a watched folder can't be ejected, so drives are rescanned
                    // when plugged in and on the usual schedule instead.
                    for p in current.iter().filter(|p| !(cfg!(windows) && drive_roots.iter().any(|d| p.starts_with(d)))) {
                        let _ = w.watch(p, notify::RecursiveMode::Recursive);
                    }
                }
            }
            watched = current;
        }
        if rx.try_recv().is_ok() {
            while rx.try_recv().is_ok() {}
            dirty = Some(Instant::now());
        }
        if state.paused.load(Ordering::Relaxed) {
            if let Some(e) = engine.as_mut() {
                e.release();
            }
            reader = None;
            state.status("paused", "", g.cpu, g.mem);
            thread::sleep(Duration::from_millis(400));
            continue;
        }
        // 1. Discovery: as soon as folders change or a scan is asked for.
        let discover_due = state.requested.load(Ordering::Relaxed)
            || (cfg.auto_scan
                && (last.elapsed() > Duration::from_secs(cfg.scan_interval_secs.max(60))
                    // Folders that change all the time are walked at most a tenth of the time.
                    || (last.elapsed() > walk_took * 10
                        && dirty.is_some_and(|t| t.elapsed() > Duration::from_millis(1500)))));
        if discover_due {
            state.requested.store(false, Ordering::Relaxed);
            state.status("discovering", "", g.cpu, g.mem);
            let began = Instant::now();
            if let Err(e) = discover(&c, state) {
                db::error(&c, "<discovery>", &e.to_string());
                state.progress.lock().unwrap().discovery.running = false;
            }
            walk_took = began.elapsed();
            last = Instant::now();
            dirty = None;
            continue;
        }
        // More cores while nobody is at the computer; models are reloaded with the new count.
        let fast = away.update(g.cpu) && cfg.faster_when_away;
        state.away.store(fast, Ordering::Relaxed);
        let threads = if fast { cfg.away_ai_workers() } else { cfg.ai_workers() };
        if threads != threads_now {
            if let Some(e) = engine.as_mut() {
                e.release();
            }
            reader = None;
            describer = None;
            listener = None;
            threads_now = threads;
        }
        let queued = db::queue_len(&c)?;
        // A model installed or removed, or text reading switched, asks again at once.
        let setup = [
            cfg.read_text,
            crate::ocr::available(&state.assets),
            crate::ocr::plus(&state.assets),
            crate::speech::available(&state.assets),
            crate::describe::available(&state.assets),
        ];
        if waiting.1 != setup || waiting.2.elapsed() > Duration::from_secs(30)
            || (waiting.0 != state.gen() && waiting.2.elapsed() > Duration::from_secs(5)) {
            waiting = (
                state.gen(),
                setup,
                Instant::now(),
                [
                    cfg.read_text && crate::ocr::available(&state.assets) && crate::ocr::pending(&c, &state.assets).unwrap_or(false),
                    crate::speech::available(&state.assets) && crate::speech::pending(&c).unwrap_or(false),
                    crate::describe::available(&state.assets) && crate::describe::pending(&c).unwrap_or(false),
                ],
            );
        }
        let [text_waiting, speech_waiting, describe_waiting] = waiting.3;
        let ai_waiting = cfg.auto_ai && ai::available(&state.assets) && c.prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM assets WHERE ai_state='pending' AND copies>0)"
        )?.query_row([], |r| r.get::<_, bool>(0))?;
        let hidden_waiting = cfg.check_hidden && hidden_checked.is_none_or(|(gen, t)| {
            gen != state.gen() || t.elapsed() >= Duration::from_secs(60)
        });
        let work_left = queued > 0 || ai_waiting || text_waiting || describe_waiting || speech_waiting || hidden_waiting;
        if work_left && (Instant::now() < hold_until || !g.allowed(state)) {
            // Models were in use: wait a while before loading them again, or a computer at the
            // edge of its limits would load and drop them over and over.
            if reader.is_some() || describer.is_some() || listener.is_some() || last_ai.elapsed() < Duration::from_secs(5) {
                hold_until = Instant::now() + Duration::from_secs(10);
                last_ai = Instant::now() - Duration::from_secs(5);
            }
            if let Some(e) = engine.as_mut() {
                e.release();
            }
            reader = None;
            describer = None;
            listener = None;
            state.status("waiting for resources", "", g.cpu, g.mem);
            thread::sleep(Duration::from_millis(800));
            continue;
        }
        // 2. Index: read every queued file before any AI runs, so the library fills fast.
        if queued > 0 {
            if let Some(e) = engine.as_mut() {
                e.release();
            }
            let n = index_queue(state, &mut g)?;
            since_events += n;
            if db::queue_len(&c)? == 0 {
                if since_events > 0 {
                    events::correlate(&c, cfg.event_gap_minutes)?;
                    state.invalidate();
                }
                since_events = 0;
            }
            continue;
        }
        // Every stage below rests after each item (see `rest`).
        let began = Instant::now();
        // 3. AI: tags, faces and captions, one item at a time.
        if !ai_waiting && last_ai.elapsed() > Duration::from_secs(15) {
            if let Some(e) = engine.as_mut() { e.release(); }
            faces = db::FaceIndex::default();
        }
        if ai_waiting {
            ai::THREADS.store(threads, Ordering::Relaxed);
            if engine.is_none() && ai_retry.elapsed() > Duration::from_secs(120) {
                match ai::Engine::new(&state.assets) {
                    Ok(e) => engine = Some(e),
                    Err(e) => {
                        ai_retry = Instant::now();
                        db::error(&c, "<AI setup>", &e.to_string())
                    }
                }
            }
            if let Some(e) = engine.as_mut() {
                let mut current = String::new();
                let mut decoded = None;
                let r = ai::next(&c, e, &state.assets, &cfg, &mut decoded, &mut faces, &mut |h, p| {
                    current = p.to_string();
                    state.status("AI tagging", p, g.cpu, g.mem);
                    state.progress.lock().unwrap().start("ai", p, h);
                })?;
                if let Some((h, outcome)) = r {
                    let success = outcome.is_ok();
                    state
                        .progress
                        .lock()
                        .unwrap()
                        .finish("ai", &current, &h, outcome.err());
                    last_ai = Instant::now();
                    since_events += 1;
                    state.changed();
                    if success && cfg.read_text && setup[1] && !state.halt() {
                        if let Some(image) = decoded {
                            if reader.as_ref().is_some_and(|r| r.plus != setup[2]) {
                                reader = None;
                            }
                            if reader.is_none() && ocr_retry.elapsed() > Duration::from_secs(120) {
                                match crate::ocr::Reader::new(&state.assets) {
                                    Ok(r) => reader = Some(r),
                                    Err(e) => {
                                        ocr_retry = Instant::now();
                                        db::error(&c, "<Text reading setup>", &e.to_string());
                                    }
                                }
                            }
                            if let Some(reader) = reader.as_mut() {
                                state.status("reading text", &current, g.cpu, g.mem);
                                crate::ocr::read_decoded(&c, reader, &h, &image)?;
                                last_ocr = Instant::now();
                                state.changed();
                            }
                        }
                    }
                    rest(state, began, fast, away.mains);
                    continue;
                }
            }
        }
        // 4. Text in pictures, once every picture has its tags. One picture per pass, so a
        // new folder or a pause still takes effect right away.
        // Drain deferred work immediately even if the last pending poll was during tagging.
        if since_events > 0 || c.query_row("SELECT EXISTS(SELECT 1 FROM event_dirty)", [], |r| r.get::<_,bool>(0))? {
            events::correlate(&c, cfg.event_gap_minutes)?;
            since_events = 0;
            consolidated = false;
            state.invalidate();
            waiting.2 = Instant::now() - Duration::from_secs(31);
            continue;
        }
        if cfg.read_text && crate::ocr::available(&state.assets) && ai::runtime_present(&state.assets) {
            // The larger models were installed or removed: start again with the right ones.
            if reader.as_ref().is_some_and(|r| r.plus != crate::ocr::plus(&state.assets)) {
                reader = None;
                ocr_retry = Instant::now() - Duration::from_secs(600);
            }
            if reader.is_none() && text_waiting && ocr_retry.elapsed() > Duration::from_secs(120) {
                ai::THREADS.store(threads, Ordering::Relaxed);
                match crate::ocr::Reader::new(&state.assets) {
                    Ok(r) => reader = Some(r),
                    Err(e) => {
                        ocr_retry = Instant::now();
                        db::error(&c, "<Text reading setup>", &e.to_string())
                    }
                }
            }
            if let Some(r) = reader.as_mut() {
                state.status("reading text", "", g.cpu, g.mem);
                if crate::ocr::next(&c, r, &state.assets, &mut ocr_queue)?.is_some() {
                    last_ocr = Instant::now();
                    state.changed();
                    rest(state, began, fast, away.mains);
                    continue;
                }
                if last_ocr.elapsed() > Duration::from_secs(15) {
                    reader = None;
                }
            }
        } else {
            reader = None;
        }
        // 5. What's said in videos (the "Speech in videos" pack): before descriptions, since
        // videos are few and quick to listen to.
        if crate::speech::available(&state.assets) && ai::runtime_present(&state.assets) {
            if listener.is_none() && speech_waiting && listen_retry.elapsed() > Duration::from_secs(120) {
                ai::THREADS.store(threads, Ordering::Relaxed);
                match crate::speech::Listener::new(&state.assets) {
                    Ok(l) => listener = Some(l),
                    Err(e) => {
                        listen_retry = Instant::now();
                        db::error(&c, "<Speech setup>", &e.to_string())
                    }
                }
            }
            if let Some(l) = listener.as_mut() {
                state.status("listening to videos", "", g.cpu, g.mem);
                if crate::speech::next(&c, l, &state.assets)?.is_some() {
                    last_listen = Instant::now();
                    state.changed();
                    rest(state, began, fast, away.mains);
                    continue;
                }
                if last_listen.elapsed() > Duration::from_secs(15) {
                    listener = None;
                }
            }
        } else {
            listener = None;
        }
        // 6. Photo descriptions, once tags and text are done (the "Describe photos" pack).
        if crate::describe::available(&state.assets) && ai::runtime_present(&state.assets) {
            if describer.is_none() && describe_waiting && describe_retry.elapsed() > Duration::from_secs(120) {
                ai::THREADS.store(threads, Ordering::Relaxed);
                match crate::describe::Describer::new(&state.assets) {
                    Ok(d) => describer = Some(d),
                    Err(e) => {
                        describe_retry = Instant::now();
                        db::error(&c, "<Photo descriptions setup>", &e.to_string())
                    }
                }
            }
            if let Some(d) = describer.as_mut() {
                state.status("describing photos", "", g.cpu, g.mem);
                if crate::describe::next(&c, d, &state.assets)?.is_some() {
                    last_describe = Instant::now();
                    state.changed();
                    rest(state, began, fast, away.mains);
                    continue;
                }
                if last_describe.elapsed() > Duration::from_secs(15) {
                    describer = None;
                }
            }
        } else {
            describer = None;
        }
        if !consolidated {
            consolidated = true;
            if db::consolidate_people(&c)? > 0 {
                state.invalidate();
            }
        }
        // Learn the user's own tags again when their examples or the library changed.
        if learn_checked.elapsed() > Duration::from_secs(5) {
            learn_checked = Instant::now();
            let sig: String = c.query_row(
                "SELECT (SELECT count(*)||':'||COALESCE(sum(rowid),0) FROM tags WHERE source='user')||'/'||(SELECT count(*) FROM rejected_tags)||'/'||(SELECT count(*) FROM assets WHERE ai_state='done')",
                [],
                |r| r.get(0),
            )?;
            if sig != learned_from {
                state.status("learning your tags", "", g.cpu, g.mem);
                match crate::vindex::get(state, &c).and_then(|ix| crate::learn::run(&c, &ix)) {
                    Ok(n) if n > 0 => state.invalidate(),
                    Ok(_) => {}
                    Err(e) => db::error(&c, "<Learned tags>", &e.to_string()),
                }
                learned_from = sig;
            }
        }
        // While idle, score photos analysed before quality scores existed.
        if !quality_done {
            match crate::quality::backfill(&c, &state.data, 40) {
                Ok(n) if n > 0 => state.invalidate(),
                Ok(_) => quality_done = true,
                Err(e) => db::error(&c, "<Photo quality>", &e.to_string()),
            }
        }
        // While idle, remake older, softer image thumbnails a few at a time.
        if !thumbs_done {
            match sharpen_thumbs(&c, state, 6) {
                Ok(0) => thumbs_done = true,
                Ok(_) => state.invalidate(),
                Err(_) => thumbs_done = true,
            }
        }
        // While idle, check items for hidden content a few seconds at a time, newest first.
        if hidden_waiting && !crate::stego::pending(&c) {
            hidden_checked = Some((state.gen(), Instant::now()));
        } else if hidden_waiting {
            state.status("checking for hidden content", "", g.cpu, g.mem);
            match crate::stego::backfill(&c, &state.assets, Duration::from_secs(3)) {
                Ok((n, _)) if n > 0 => {
                    state.changed();
                    rest(state, began, fast, away.mains);
                    continue;
                }
                Ok(_) => {}
                Err(e) => db::error(&c, "<Hidden content>", &e.to_string()),
            }
        }
        state.status("idle", "", g.cpu, g.mem);
        // Sleep in short steps so a new folder starts discovery right away.
        for _ in 0..9 {
            if state.requested.load(Ordering::Relaxed) || state.stopping.load(Ordering::Relaxed) {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
    Ok(())
}

#[cfg(test)]
mod whole_probe {
    use super::*;
    /// Discovery over the whole computer, into a scratch library (file names only; nothing
    /// is read or written outside TAGS_DATA). `TAGS_DATA=<scratch> cargo test --release
    /// probe_whole -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn probe_whole() {
        let data = crate::config::data_dir().unwrap();
        assert!(std::env::var_os("TAGS_DATA").is_some(), "set TAGS_DATA to a scratch folder");
        std::fs::create_dir_all(&data).unwrap();
        let cfg = Config { whole_computer: true, roots: vec![], ..Default::default() };
        let c = db::open(&data).unwrap();
        db::init(&c).unwrap();
        let st = State::new(data.clone(), PathBuf::from("assets"), cfg);
        for pass in ["first", "again"] {
            let t = Instant::now();
            discover(&c, &st).unwrap();
            let q: i64 = c.query_row("SELECT count(*) FROM queue", [], |r| r.get(0)).unwrap();
            println!("{pass}: {:.2} s, {q} queued, {} found", t.elapsed().as_secs_f64(), st.progress.lock().unwrap().discovery.found);
        }
        let mut s = c.prepare("SELECT substr(path,1,instr(substr(path,8),'/')+7) d, count(*) FROM queue GROUP BY d ORDER BY 2 DESC LIMIT 6").unwrap();
        for r in s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).unwrap().flatten() {
            println!("  {:6} {}", r.1, r.0);
        }
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::*;
    use rusqlite::OptionalExtension;
    fn indexed(c: &rusqlite::Connection, p: &Path, root: &Path, h: &str) {
        let (size, mt) = media::mtime(p).unwrap();
        c.execute("INSERT INTO assets(hash,kind,size) VALUES (?1,'image',?2)", rusqlite::params![h, size as i64]).unwrap();
        db::link(c, p.to_str().unwrap(), h, size, mt, &root.to_string_lossy(), 0).unwrap();
    }
    #[test]
    fn deleted_files_go_missing_and_left_out_files_leave_quietly() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("lib");
        std::fs::create_dir_all(&data).unwrap();
        let folder = tmp.path().join("photos").canonicalize().unwrap_or_else(|_| {
            std::fs::create_dir_all(tmp.path().join("photos")).unwrap();
            tmp.path().join("photos").canonicalize().unwrap()
        });
        let drive = tmp.path().join("drive");
        std::fs::create_dir_all(drive.join("DCIM")).unwrap();
        let drive = drive.canonicalize().unwrap();
        let big = vec![7u8; 40_000];
        std::fs::write(folder.join("keep.jpg"), &big).unwrap();
        std::fs::write(folder.join("gone.jpg"), &big).unwrap();
        std::fs::write(drive.join("DCIM/photo.jpg"), &big).unwrap();
        std::fs::write(drive.join("DCIM/icon.png"), [1u8; 900]).unwrap();
        let c = db::open(&data).unwrap();
        db::init(&c).unwrap();
        indexed(&c, &folder.join("keep.jpg"), &folder, "k");
        indexed(&c, &folder.join("gone.jpg"), &folder, "g");
        indexed(&c, &drive.join("DCIM/photo.jpg"), &drive, "p");
        indexed(&c, &drive.join("DCIM/icon.png"), &drive, "i");
        std::fs::remove_file(folder.join("gone.jpg")).unwrap();
        let cfg = Config { roots: vec![folder.clone()], ..Default::default() };
        let st = State::new(data, PathBuf::from("assets"), cfg);
        *st.drive_roots.lock().unwrap() = vec![drive.clone()];
        discover(&c, &st).unwrap();
        let present = |p: PathBuf| -> Option<i64> {
            c.query_row("SELECT present FROM locations WHERE path=?1", [p.to_str().unwrap()], |r| r.get(0)).optional().unwrap()
        };
        assert_eq!(present(folder.join("keep.jpg")), Some(1));
        assert_eq!(present(folder.join("gone.jpg")), Some(0), "deleted: moved or deleted");
        assert_eq!(present(drive.join("DCIM/photo.jpg")), Some(1));
        assert_eq!(present(drive.join("DCIM/icon.png")), None, "a tiny image on a drive leaves the library");
        // The drive unplugged: its photos keep their place.
        *st.drive_roots.lock().unwrap() = vec![];
        std::fs::remove_dir_all(&drive).unwrap();
        discover(&c, &st).unwrap();
        assert_eq!(present(drive.join("DCIM/photo.jpg")), Some(1));
    }
}
