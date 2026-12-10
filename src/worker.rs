use crate::{ai, config::Config, db, events, fingerprint, media};
use anyhow::Result;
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
    pub stats_cache: Mutex<Option<(Instant, Value)>>,
    pub tag_cache: Mutex<Option<(Instant, u64, std::sync::Arc<Vec<(String, i64, bool)>>)>>,
    pub people_cache: Mutex<Option<(Instant, u64, std::sync::Arc<Value>)>>,
    /// Bumped whenever the worker commits library changes; caches compare against it.
    pub generation: std::sync::atomic::AtomicU64,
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
            tag_cache: Mutex::new(None),
            people_cache: Mutex::new(None),
            generation: std::sync::atomic::AtomicU64::new(0),
        }
    }
    pub fn config(&self) -> Config {
        self.cfg.lock().unwrap().clone()
    }
    pub fn stats(&self, c: &rusqlite::Connection) -> Result<Value> {
        if let Some((t, v)) = self.stats_cache.lock().unwrap().as_ref() {
            if t.elapsed() < Duration::from_millis(1500) {
                return Ok(v.clone());
            }
        }
        let v = db::stats(c)?;
        *self.stats_cache.lock().unwrap() = Some((Instant::now(), v.clone()));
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
        *self.people_cache.lock().unwrap() = None;
        self.changed();
    }
    pub fn status(&self, phase: &str, path: &str, cpu: f32, mem: u64) {
        *self.status.lock().unwrap() = json!({"phase":phase,"path":path,"cpu":cpu,"available_mb":mem,"paused":self.paused.load(Ordering::Relaxed)})
    }
}
struct Governor {
    sys: System,
    last: Instant,
    cpu: f32,
    mem: u64,
}
impl Governor {
    fn new() -> Self {
        let mut s = System::new();
        s.refresh_cpu_usage();
        s.refresh_memory();
        Self {
            sys: s,
            last: Instant::now() - Duration::from_secs(2),
            cpu: 0.,
            mem: 0,
        }
    }
    fn refresh(&mut self) {
        if self.last.elapsed() > Duration::from_millis(800) {
            self.sys.refresh_cpu_usage();
            self.sys.refresh_memory();
            self.cpu = self.sys.global_cpu_usage();
            self.mem = self.sys.available_memory() / 1048576;
            self.last = Instant::now();
        }
    }
    fn allowed(&mut self, state: &State) -> bool {
        self.refresh();
        let c = state.config();
        !state.paused.load(Ordering::Relaxed)
            && !state.stopping.load(Ordering::Relaxed)
            && self.cpu < c.max_cpu
            && self.mem >= c.min_available_mb
    }
    fn wait(&mut self, state: &State) -> bool {
        while !self.allowed(state) {
            if state.stopping.load(Ordering::Relaxed) {
                return false;
            }
            state.status(
                if state.paused.load(Ordering::Relaxed) {
                    "paused"
                } else {
                    "waiting for resources"
                },
                "",
                self.cpu,
                self.mem,
            );
            thread::sleep(Duration::from_millis(800));
        }
        true
    }
}
pub fn roots(c: &Config) -> Vec<PathBuf> {
    let mut v = c.roots.clone();
    if c.whole_computer {
        if cfg!(windows) {
            for d in Disks::new_with_refreshed_list().list() {
                v.push(d.mount_point().to_path_buf());
            }
        } else {
            v.push(PathBuf::from("/"));
            for d in Disks::new_with_refreshed_list().list() {
                let p = d.mount_point();
                if p.starts_with("/Volumes") || p.starts_with("/mnt") || p.starts_with("/media") {
                    v.push(p.to_path_buf());
                }
            }
        }
    }
    let mut out: Vec<PathBuf> = v
        .into_iter()
        .filter_map(|p| p.canonicalize().ok())
        .filter(|p| p.is_dir())
        .collect();
    out.sort_by_key(|p| p.components().count());
    let mut clean: Vec<PathBuf> = vec![];
    for p in out {
        if !clean.iter().any(|r| p.starts_with(r)) {
            clean.push(p)
        }
    }
    clean
}
fn skip(p: &Path, state: &State, whole: bool) -> bool {
    if p.starts_with(&state.data) || p.starts_with(&state.assets) {
        return true;
    }
    let n = p.file_name().and_then(|x| x.to_str()).unwrap_or("");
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
    if whole {
        if n.starts_with('.') && n.len() > 1 {
            return true;
        }
        let l = p.to_string_lossy().to_lowercase().replace('\\', "/");
        if [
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
fn one(
    c: &rusqlite::Connection,
    p: &Path,
    root: &str,
    seen: i64,
    state: &State,
    cfg: &Config,
) -> Result<bool> {
    let path = p
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("Non-UTF8 path not supported"))?;
    let k = media::kind(p).unwrap();
    let (size, mt) = media::mtime(p)?;
    if let Some(h) = db::known(c, path, size, mt)? {
        // Unchanged file: just mark it seen. A path that had gone missing (for example on a
        // reconnected drive) is restored through link(), which also refreshes search.
        if db::touch(c, path, seen)? == 0 {
            db::link(c, path, &h, size, mt, root, seen)?;
            return Ok(true);
        }
        return Ok(false);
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
        return Err(anyhow::anyhow!("Changed during scan; retry next scan"));
    }
    if let Some(t) = metadata.as_ref().and_then(|m| m.thumb.as_ref()) {
        let _ = media::save_thumb(&state.data, &h, t);
    }
    let tx = c.unchecked_transaction()?;
    if let Some(m) = metadata {
        db::insert_asset(&tx, &h, &m)?;
    }
    db::link(&tx, path, &h, size, mt, root, seen)?;
    tx.execute("DELETE FROM errors WHERE path=?1", [path])?;
    tx.commit()?;
    Ok(true)
}
fn scan(c: &rusqlite::Connection, state: &State, g: &mut Governor) -> Result<()> {
    let cfg = state.config();
    let seen = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64;
    let mut changed = false;
    for root in roots(&cfg) {
        let r = root.to_string_lossy().to_string();
        let mut complete = true;
        for entry in WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !skip(e.path(), state, cfg.whole_computer))
        {
            if !g.wait(state) {
                return Ok(());
            }
            match entry {
                Ok(e) => {
                    if !e.file_type().is_file() || media::kind(e.path()).is_none() {
                        continue;
                    }
                    state.status("indexing", &e.path().to_string_lossy(), g.cpu, g.mem);
                    match one(c, e.path(), &r, seen, state, &cfg) {
                        Ok(true) => {
                            changed = true;
                            state.changed();
                        }
                        Ok(false) => {}
                        Err(err) => {
                            db::error(c, &e.path().to_string_lossy(), &err.to_string());
                            complete = false;
                        }
                    }
                }
                Err(e) => {
                    complete = false;
                    db::error(
                        c,
                        &e.path()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or(r.clone()),
                        &e.to_string(),
                    );
                }
            }
        }
        if complete {
            let tx = c.unchecked_transaction()?;
            let mut s = tx.prepare(
                "SELECT path,hash FROM locations WHERE root=?1 AND seen!=?2 AND present=1",
            )?;
            let missing = s
                .query_map(rusqlite::params![r, seen], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(s);
            for (p, h) in missing {
                changed = true;
                tx.execute("UPDATE locations SET present=0 WHERE path=?1", [&p])?;
                tx.execute(
                    "INSERT INTO path_history(path,hash,action) VALUES (?1,?2,'missing')",
                    rusqlite::params![p, h],
                )?;
                db::refresh(&tx, &h)?;
            }
            tx.commit()?;
        }
    }
    // Regrouping events reads the whole library, so only do it when files changed.
    if changed {
        events::correlate(c, cfg.event_gap_minutes)?;
        state.changed();
    }
    Ok(())
}
pub fn run(state: Arc<State>) {
    if let Err(e) = inner(&state) {
        state.status(&format!("worker stopped: {e}"), "", 0., 0);
    }
}
fn inner(state: &Arc<State>) -> Result<()> {
    let c = db::open(&state.data)?;
    let mut g = Governor::new();
    let mut last = Instant::now() - Duration::from_secs(3600);
    let mut engine: Option<ai::Engine> = None;
    let mut ai_retry = Instant::now() - Duration::from_secs(300);
    let mut last_ai = Instant::now();
    let mut since_events = 0;
    let (tx, rx) = std::sync::mpsc::channel();
    use notify::Watcher;
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(e) = res {
            if e.paths.iter().any(|p| media::kind(p).is_some())
                || matches!(
                    e.kind,
                    notify::EventKind::Create(_) | notify::EventKind::Remove(_)
                )
            {
                let _ = tx.send(());
            }
        }
    })
    .ok();
    let mut watched: Vec<PathBuf> = vec![];
    let mut dirty: Option<Instant> = None;
    loop {
        if state.stopping.load(Ordering::Relaxed) {
            break;
        }
        let cfg = state.config();
        let current = roots(&cfg);
        if watched != current {
            if let Some(w) = watcher.as_mut() {
                for p in &watched {
                    let _ = w.unwatch(p);
                }
                if !cfg.whole_computer {
                    for p in &current {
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
        let scan_due = state.requested.load(Ordering::Relaxed)
            || (cfg.auto_scan
                && (last.elapsed() > Duration::from_secs(cfg.scan_interval_secs.max(60))
                    || dirty.is_some_and(|t| t.elapsed() > Duration::from_secs(3))));
        if !g.allowed(state) {
            if let Some(e) = engine.as_mut() {
                e.release();
            }
            state.status(
                if state.paused.load(Ordering::Relaxed) {
                    "paused"
                } else {
                    "waiting for resources"
                },
                "",
                g.cpu,
                g.mem,
            );
            thread::sleep(Duration::from_secs(1));
            continue;
        }
        if scan_due {
            state.requested.store(false, Ordering::Relaxed);
            if let Some(e) = engine.as_mut() {
                e.release();
            }
            if let Err(e) = scan(&c, state, &mut g) {
                db::error(&c, "<scan>", &e.to_string());
            }
            last = Instant::now();
            dirty = None;
            continue;
        }
        if cfg.auto_ai && ai::available(&state.assets) {
            if engine.is_none() && ai_retry.elapsed() > Duration::from_secs(120) {
                ai_retry = Instant::now();
                match ai::Engine::new(&state.assets) {
                    Ok(e) => engine = Some(e),
                    Err(e) => db::error(&c, "<AI setup>", &e.to_string()),
                }
            }
            if let Some(e) = engine.as_mut() {
                state.status("AI tagging", "", g.cpu, g.mem);
                if ai::next(&c, e, &state.assets, &cfg)? {
                    last_ai = Instant::now();
                    since_events += 1;
                    state.changed();
                    if since_events >= 400 {
                        events::correlate(&c, cfg.event_gap_minutes)?;
                        since_events = 0;
                    }
                    continue;
                }
                if last_ai.elapsed() > Duration::from_secs(15) {
                    e.release();
                }
            }
        }
        if since_events > 0 {
            events::correlate(&c, cfg.event_gap_minutes)?;
            since_events = 0;
            state.changed();
        }
        state.status("idle", "", g.cpu, g.mem);
        thread::sleep(Duration::from_millis(900));
    }
    Ok(())
}
