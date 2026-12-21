//! Automatic updates from GitHub Releases.
//!
//! A couple of minutes after launch, then twice a day (or when you click Check now), Tags asks
//! GitHub for the latest release. If it is newer, the package for this system is downloaded in
//! the background, checked against the release's SHA256SUMS.txt, unpacked, and its program is
//! test-run. It goes in when Tags quits or restarts: a small script waits for Tags to exit,
//! moves the old files aside, moves the new ones in, and puts the old ones back if anything
//! fails. When Tags is running with no window (closed on a Mac, or opened at login in the
//! background on any system), a ready update is installed by restarting Tags quietly once
//! there has been no window for a while: it reopens without one.
//!
//! Only packaged builds update themselves: the bundle scripts write a `PACKAGE` file naming the
//! release file to fetch. A build run with cargo never does, and neither does one started with
//! `TAGS_NO_UPDATE` set. The requests carry nothing about the library.
use crate::{config, net, worker::State};
use anyhow::{anyhow, Context, Result};
use serde::Serialize;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const LATEST: &str = "https://api.github.com/repos/s41r4j/TAGS/releases/latest";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const FIRST_CHECK: Duration = Duration::from_secs(120);
const EVERY: Duration = Duration::from_secs(12 * 3600);
const RETRY: Duration = Duration::from_secs(300);
/// How long the window must have been closed before a ready update restarts Tags by itself.
const IDLE_BEFORE_RESTART: Duration = Duration::from_secs(120);

/// What Settings shows.
#[derive(Clone, Serialize)]
pub struct Info {
    /// dev (not a package), off (TAGS_NO_UPDATE), idle, checking, current, available (newer,
    /// but Tags can't replace itself where it is), downloading, preparing, ready, error.
    pub state: &'static str,
    pub version: &'static str,
    pub latest: Option<String>,
    pub done: u64,
    pub total: u64,
    pub bytes_per_second: u64,
    /// Unix time of the last answer from GitHub.
    pub checked: Option<i64>,
    pub message: Option<String>,
    /// The release page.
    pub page: Option<String>,
    /// Set when this launch is the first of a version an update installed.
    pub updated: bool,
}
static INFO: Mutex<Info> = Mutex::new(Info {
    state: "idle",
    version: VERSION,
    latest: None,
    done: 0,
    total: 0,
    bytes_per_second: 0,
    checked: None,
    message: None,
    page: None,
    updated: false,
});
static CHECK_NOW: AtomicBool = AtomicBool::new(false);
static RELAUNCH: AtomicBool = AtomicBool::new(false);
static RELAUNCH_HIDDEN: AtomicBool = AtomicBool::new(false);
/// Whether the window is on screen (kept by app.rs).
pub static WINDOW_SHOWN: AtomicBool = AtomicBool::new(true);
static READY: Mutex<Option<Staged>> = Mutex::new(None);

/// Debug builds only: `TAGS_UPDATE_URL` points the check at a test release and shortens the
/// waits, so the whole update can be tried without publishing anything.
fn test_url() -> Option<String> {
    if cfg!(debug_assertions) {
        std::env::var("TAGS_UPDATE_URL").ok()
    } else {
        None
    }
}
fn wait(d: Duration) -> Duration {
    if test_url().is_some() {
        Duration::from_secs(3)
    } else {
        d
    }
}

fn set(f: impl FnOnce(&mut Info)) {
    f(&mut INFO.lock().unwrap_or_else(|e| e.into_inner()))
}
pub fn info() -> Info {
    INFO.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
pub fn check_now() {
    CHECK_NOW.store(true, Ordering::Relaxed);
}
/// Quit, install the ready update and open the new version.
pub fn restart(st: &State) -> Result<()> {
    if READY.lock().unwrap().is_none() {
        return Err(anyhow!("No update is ready"));
    }
    RELAUNCH.store(true, Ordering::Relaxed);
    st.stopping.store(true, Ordering::Relaxed);
    if let Some(f) = st.on_quit.get() {
        f()
    }
    Ok(())
}

/// The installed package: which release file it came from, and what an update replaces.
struct Package {
    asset: String,
    /// Tags.app on a Mac; the folder holding the program elsewhere.
    root: PathBuf,
}
fn package() -> Option<Package> {
    let exe = std::env::current_exe().ok()?;
    // Plain paths on Windows (C:\..., not \\?\C:\...), which the install script and Start-Process need.
    let exe = dunce::canonicalize(&exe).unwrap_or(exe);
    let dir = exe.parent()?;
    let (marker, root) = if cfg!(target_os = "macos") {
        let contents = dir.parent()?;
        (contents.join("Resources/PACKAGE"), contents.parent()?.to_path_buf())
    } else {
        (dir.join("PACKAGE"), dir.to_path_buf())
    };
    let asset = fs::read_to_string(marker).ok()?.trim().to_string();
    (!asset.is_empty()).then_some(Package { asset, root })
}
fn writable(dir: &Path) -> bool {
    tempfile::Builder::new().prefix(".tags-write-check").tempfile_in(dir).is_ok()
}
/// Why Tags can't replace itself where it is, if it can't.
fn blocked(p: &Package) -> Option<String> {
    // These are replaced as a whole, by the person: the AppImage is one read-only file and the
    // .deb is installed by the system's package manager.
    if p.asset.ends_with(".AppImage") {
        return Some("Download the new AppImage to update.".into());
    }
    if p.asset.ends_with(".deb") {
        return Some("Download the new .deb and install it to update.".into());
    }
    let s = p.root.to_string_lossy();
    if s.contains("/AppTranslocation/") {
        return Some("Move Tags to your Applications folder, and it will update itself.".into());
    }
    let parent = p.root.parent()?;
    let ok = if cfg!(target_os = "macos") { writable(parent) && writable(&p.root) } else { writable(&p.root) };
    (!ok).then(|| format!("Tags can't write to {}, so it can't update itself there.", p.root.display()))
}
/// Where a download is unpacked: on the same disk as the installed files, so swapping them is
/// a quick rename.
fn staging(data: &Path, p: &Package) -> PathBuf {
    if cfg!(target_os = "macos") {
        let parent = p.root.parent().unwrap_or(&p.root);
        if same_disk(data, parent) {
            data.join("update")
        } else {
            parent.join(".tags-update")
        }
    } else {
        p.root.join(".update")
    }
}
#[cfg(unix)]
fn same_disk(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    matches!((fs::metadata(a), fs::metadata(b)), (Ok(x), Ok(y)) if x.dev() == y.dev())
}
#[cfg(not(unix))]
fn same_disk(_: &Path, _: &Path) -> bool {
    false
}

fn parse(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v').split('.').map_while(|p| p.parse().ok()).collect()
}
fn newer(tag: &str, than: &str) -> bool {
    let (a, b) = (parse(tag), parse(than));
    !a.is_empty() && a > b
}

/// A new version unpacked, tested and waiting to go in.
struct Staged {
    version: String,
    /// (new file or folder, where it goes)
    pairs: Vec<(PathBuf, PathBuf)>,
    /// Where the replaced files wait until the swap has worked.
    old: PathBuf,
    /// Removed once the update is in.
    cleanup: PathBuf,
    /// The app or folder (the Mac reopens the app by it).
    #[cfg_attr(windows, allow(dead_code))]
    root: PathBuf,
    exe: PathBuf,
}

/// The update thread.
pub fn run(st: Arc<State>) {
    config::background_priority();
    let Some(pkg) = package() else {
        set(|i| i.state = "dev");
        return;
    };
    if std::env::var_os("TAGS_NO_UPDATE").is_some() {
        set(|i| i.state = "off");
        return;
    }
    let stage = staging(&st.data, &pkg);
    let log = st.data.join("update").join("install.log");
    // The result of the last install, and anything a stopped one left behind.
    let mut install_failed = false;
    if let Ok(s) = fs::read(&log) {
        // Windows writes its own error text in the system's code page, not UTF-8.
        let s = String::from_utf8_lossy(&s);
        let s = s.trim();
        if s == format!("ok {VERSION}") {
            set(|i| i.updated = true);
        } else if let Some(rest) = s.strip_prefix("failed ") {
            install_failed = true;
            set(|i| i.message = Some(format!("The last update couldn't be installed ({rest}). Tags will try again.")));
        }
        let _ = fs::remove_file(&log);
    }
    for d in ["new", "old"] {
        let _ = fs::remove_dir_all(stage.join(d));
    }
    let blocked = blocked(&pkg);
    let mut next = Instant::now() + wait(FIRST_CHECK);
    let mut hidden_since: Option<Instant> = None;
    let mut wasted = 0u32;
    while !st.stopping.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_secs(1));
        let auto = st.config().auto_update;
        let asked = CHECK_NOW.swap(false, Ordering::Relaxed);
        if asked || (auto && Instant::now() >= next) {
            match check(&st, &pkg, &stage, blocked.as_deref()) {
                Ok(()) => {
                    wasted = 0;
                    next = Instant::now() + EVERY;
                }
                Err(e) => {
                    let msg = e.to_string();
                    // GitHub out of reach costs nothing to ask again. A failed download or
                    // package can cost hundreds of MB each time, so wait longer and longer.
                    let retry = if info().state == "checking" {
                        RETRY
                    } else {
                        wasted += 1;
                        (RETRY * (1 << wasted.min(8))).min(EVERY)
                    };
                    set(|i| {
                        i.state = if READY.lock().unwrap().is_some() { "ready" } else { "error" };
                        i.message = (msg != "Stopped").then_some(msg);
                    });
                    next = Instant::now() + retry;
                }
            }
        }
        // Running with no window (closed on a Mac, or opened at login): nobody is using Tags, and
        // it may never be quit normally, so install a ready update by restarting quietly. Not
        // straight after an install that failed, which would restart and fail in a loop.
        let ready = READY.lock().unwrap().is_some();
        if ready && auto && !install_failed && !WINDOW_SHOWN.load(Ordering::Relaxed) {
            let since = *hidden_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= wait(IDLE_BEFORE_RESTART) {
                RELAUNCH.store(true, Ordering::Relaxed);
                RELAUNCH_HIDDEN.store(true, Ordering::Relaxed);
                st.stopping.store(true, Ordering::Relaxed);
                if let Some(f) = st.on_quit.get() {
                    f()
                }
                return;
            }
        } else {
            hidden_since = None;
        }
    }
}

/// Delete downloads in the staging folder, except those whose name starts with `keep`.
fn prune(stage: &Path, keep: Option<&str>) {
    for e in fs::read_dir(stage).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('v') && name.contains("Tags-") && !keep.is_some_and(|k| name.starts_with(k)) {
            let _ = fs::remove_file(e.path());
        }
    }
}
/// Fail before filling the disk: a download is assembled from its ranges, then unpacked.
fn room(stage: &Path, download: &str, size: u64) -> Result<()> {
    let have: u64 = fs::read_dir(stage)?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(download))
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum();
    let need = (size / 2 * 5).saturating_sub(have);
    // If the free space can't be read, try anyway.
    if fs2::available_space(stage).is_ok_and(|free| free < need) {
        return Err(anyhow!("There isn't enough free disk space to update (about {} MB is needed).", need.div_ceil(1 << 20)));
    }
    Ok(())
}

fn check(st: &State, pkg: &Package, stage: &Path, blocked: Option<&str>) -> Result<()> {
    set(|i| {
        i.state = "checking";
        i.message = None;
    });
    let url = test_url().unwrap_or_else(|| LATEST.to_string());
    let rel: Value = match net::agent().get(&url).set("Accept", "application/vnd.github+json").call() {
        Ok(r) => r.into_json()?,
        // No release yet.
        Err(ureq::Error::Status(404, _)) => {
            set(|i| {
                i.state = "current";
                i.checked = Some(chrono::Utc::now().timestamp());
            });
            return Ok(());
        }
        Err(ureq::Error::Status(code, _)) => return Err(anyhow!("GitHub answered {code}; Tags will try again later.")),
        Err(_) => return Err(anyhow!("Couldn't reach GitHub; Tags will try again later.")),
    };
    let tag = rel["tag_name"].as_str().context("GitHub's answer had no version")?.to_string();
    anyhow::ensure!(tag.bytes().all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b)), "Invalid release tag");
    let page = rel["html_url"].as_str().map(str::to_string);
    set(|i| {
        i.checked = Some(chrono::Utc::now().timestamp());
        i.latest = Some(tag.clone());
        i.page = page.clone();
    });
    if !newer(&tag, VERSION) {
        set(|i| i.state = "current");
        return Ok(());
    }
    if READY.lock().unwrap().as_ref().is_some_and(|s| s.version == tag) {
        set(|i| i.state = "ready");
        return Ok(());
    }
    if let Some(why) = blocked {
        set(|i| {
            i.state = "available";
            i.message = Some(why.to_string());
        });
        return Ok(());
    }
    let assets = rel["assets"].as_array().cloned().unwrap_or_default();
    let find = |name: &str| assets.iter().find(|a| a["name"].as_str() == Some(name));
    let Some(asset) = find(&pkg.asset) else {
        set(|i| {
            i.state = "current";
            i.message = Some(format!("{tag} has no download for this system yet."));
        });
        return Ok(());
    };
    let sums_url = find("SHA256SUMS.txt")
        .and_then(|a| a["browser_download_url"].as_str())
        .context("The release has no checksums, so it can't be checked")?;
    let sums = net::agent().get(sums_url).call()?.into_string()?;
    fs::create_dir_all(stage)?;
    // Partial downloads of other versions will never be finished.
    prune(stage, Some(&format!("{tag}-")));
    let fetch = |asset: &Value, name: &str, compact: bool| -> Result<Staged> {
        let url = asset["browser_download_url"].as_str().context("No download address")?;
        let size = asset["size"].as_u64().unwrap_or(0);
        let want = sums.lines().filter_map(|l| l.split_once(char::is_whitespace))
            .find(|(_, file)| file.trim().trim_start_matches('*') == name)
            .map(|(h, _)| h.trim()).context("Missing release checksum")?;
        let file = stage.join(format!("{tag}-{name}"));
        room(stage, &format!("{tag}-{name}"), size)?;
        let download = |from: &str| {
            let mut sample: Option<(Instant, u64)> = None;
            set(|i| {
                i.state = "downloading";
                i.done = 0;
                i.total = size;
                i.bytes_per_second = 0;
            });
            net::download(from, &file, size, want, |done, total| {
                set(|i| {
                    i.done = done;
                    i.total = total;
                    if let Some((time, before)) = sample {
                        let elapsed = time.elapsed().as_secs_f64();
                        if elapsed >= 1.0 {
                            i.bytes_per_second = (done.saturating_sub(before) as f64 / elapsed) as u64;
                            sample = Some((Instant::now(), done));
                        }
                    } else if done > 0 {
                        sample = Some((Instant::now(), done));
                    }
                });
                !st.stopping.load(Ordering::Relaxed)
            })
        };
        // The mirror only stores compact packages. The release checksum remains authoritative.
        let mirror = format!("https://s41r4j.github.io/TAGS/updates/{tag}/{name}");
        if !compact || test_url().is_some() || download(&mirror).is_err() {
            anyhow::ensure!(!st.stopping.load(Ordering::Relaxed), "Stopped");
            download(url)?;
        }
        set(|i| i.state = "preparing");
        // An older update that was ready is unpacked in the same place: from here on, quitting
        // must not install what is there until the new one is whole.
        *READY.lock().unwrap() = None;
        let result = unpack(&file, &tag, pkg, stage, compact);
        if result.is_err() {
            let _ = fs::remove_dir_all(stage.join("new"));
        }
        let _ = fs::remove_file(&file);
        result
    };
    let small = format!("compact-{}", pkg.asset);
    let staged = match find(&small).map(|a| fetch(a, &small, true)) {
        Some(Ok(staged)) => staged,
        _ => {
            anyhow::ensure!(!st.stopping.load(Ordering::Relaxed), "Stopped");
            fetch(asset, &pkg.asset, false)?
        }
    };
    prune(stage, None);
    *READY.lock().unwrap() = Some(staged);
    set(|i| i.state = "ready");
    Ok(())
}

/// Unpack the download, check it is a whole package of the same kind, and run its program once.
fn unpack(file: &Path, tag: &str, pkg: &Package, stage: &Path, compact: bool) -> Result<Staged> {
    let new = stage.join("new");
    let _ = fs::remove_dir_all(&new);
    fs::create_dir_all(&new)?;
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = config::command("ditto");
        c.args(["-x", "-k"]).arg(file).arg(&new);
        c
    } else if cfg!(windows) {
        // Windows' own tar (bsdtar) reads zip files; another tar earlier on PATH may not.
        let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let mut c = config::command(sys.join("System32").join("tar.exe"));
        c.arg("-xf").arg(file).arg("-C").arg(&new);
        c
    } else {
        let mut c = config::command("tar");
        c.arg("-xzf").arg(file).arg("-C").arg(&new);
        c
    };
    let out = cmd.output().context("Couldn't unpack the update")?;
    if !out.status.success() {
        return Err(anyhow!("Couldn't unpack the update: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let stem = pkg.asset.trim_end_matches(".zip").trim_end_matches(".tar.gz");
    let (root, marker, exe) = if cfg!(target_os = "macos") {
        let app = new.join("Tags.app");
        (app.clone(), app.join("Contents/Resources/PACKAGE"), app.join("Contents/MacOS/tags"))
    } else {
        let dir = new.join(stem);
        let exe = dir.join(if cfg!(windows) { "Tags.exe" } else { "tags" });
        (dir.clone(), dir.join("PACKAGE"), exe)
    };
    if fs::read_to_string(&marker).map(|s| s.trim().to_string()).ok().as_deref() != Some(pkg.asset.as_str()) {
        return Err(anyhow!("The download isn't a Tags package for this system"));
    }
    if compact {
        let models: std::collections::BTreeMap<String, String> =
            serde_json::from_slice(&fs::read(new.join("reuse.json"))?)?;
        anyhow::ensure!(!models.is_empty(), "Missing model manifest");
        let dir = if cfg!(target_os = "macos") { "Contents/Resources/assets/models" } else { "assets/models" };
        let target = root.join(dir);
        fs::create_dir_all(&target)?;
        for (name, digest) in models {
            anyhow::ensure!(Path::new(&name).file_name() == Some(name.as_ref()) && !name.contains(['/', '\\', ':']), "Invalid model name");
            let dest = target.join(&name);
            fs::copy(pkg.root.join(dir).join(name), &dest)?;
            anyhow::ensure!(net::sha256_file(&dest)? == digest, "The installed models differ");
        }
    }
    // The new program must start and report the version it claims.
    let mut c = config::command(&exe);
    c.arg("--version").stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let mut child = c.spawn().context("The new version didn't start")?;
    use wait_timeout::ChildExt;
    let status = child.wait_timeout(Duration::from_secs(30))?;
    if status.is_none() {
        let _ = child.kill();
        return Err(anyhow!("The new version didn't start"));
    }
    let mut said = String::new();
    if let Some(mut o) = child.stdout.take() {
        use std::io::Read;
        let _ = o.read_to_string(&mut said);
    }
    let want = tag.trim_start_matches('v');
    if !said.split_whitespace().any(|w| w == want) {
        return Err(anyhow!("The new version reported {:?}, not {want}", said.trim()));
    }
    let pairs = if cfg!(target_os = "macos") {
        vec![(root, pkg.root.clone())]
    } else {
        let mut v = vec![];
        for e in fs::read_dir(&root)? {
            let e = e?;
            v.push((e.path(), pkg.root.join(e.file_name())));
        }
        v
    };
    let installed_exe = if cfg!(target_os = "macos") {
        pkg.root.clone()
    } else {
        pkg.root.join(exe.file_name().unwrap())
    };
    Ok(Staged {
        version: tag.to_string(),
        pairs,
        old: stage.join("old"),
        cleanup: if cfg!(target_os = "macos") { new } else { stage.to_path_buf() },
        root: pkg.root.clone(),
        exe: installed_exe,
    })
}

/// Called as Tags exits: start the script that installs a ready update.
pub fn install_on_exit(data: &Path) {
    let Some(s) = READY.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    let dir = data.join("update");
    let relaunch = RELAUNCH.load(Ordering::Relaxed);
    let hidden = RELAUNCH_HIDDEN.load(Ordering::Relaxed);
    if let Err(e) = fs::create_dir_all(&dir).map_err(anyhow::Error::from).and_then(|_| installer(&s, &dir, relaunch, hidden)) {
        eprintln!("Couldn't start the update: {e}");
    }
}

#[cfg(unix)]
fn installer(s: &Staged, dir: &Path, relaunch: bool, hidden: bool) -> Result<()> {
    let q = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', "'\\''"));
    let mut steps = String::new();
    for (i, (new, dst)) in s.pairs.iter().enumerate() {
        let name = dst.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| format!("item{i}"));
        steps.push_str(&format!("  step {} {} {} &&\n", q(new), q(dst), q(Path::new(&name))));
    }
    let args = if hidden { " --hidden" } else { "" };
    let open = if !relaunch {
        String::new()
    } else if cfg!(target_os = "macos") {
        format!("open {}{}\n", q(&s.root), if hidden { " --args --hidden" } else { "" })
    } else {
        format!("nohup {}{args} >/dev/null 2>&1 &\n", q(&s.exe))
    };
    let script = format!(
        r#"#!/bin/sh
# Installs a Tags update once Tags has quit. Written by Tags (src/update.rs).
PID={pid}
OLD={old}
LOG={log}
TAB=$(printf '\t')
i=0
while kill -0 "$PID" 2>/dev/null; do
  i=$((i+1)); [ $i -gt 600 ] && {{ echo "failed {ver}: Tags didn't quit" > "$LOG"; exit 1; }}
  sleep 0.2
done
step() {{
  if [ -e "$2" ] || [ -L "$2" ]; then mv "$2" "$OLD/$3" || return 1; fi
  printf '%s\t%s\n' "$2" "$3" >> "$OLD/.swapped"
  mv "$1" "$2"
}}
restore() {{
  while IFS="$TAB" read -r dst name; do
    rm -rf "$dst"
    if [ -e "$OLD/$name" ] || [ -L "$OLD/$name" ]; then mv "$OLD/$name" "$dst"; fi
  done < "$OLD/.swapped"
}}
if ! {{ rm -rf "$OLD" && mkdir -p "$OLD" && touch "$OLD/.swapped"; }}; then
  echo "failed {ver}: the files couldn't be replaced" > "$LOG"
elif
{steps}  true
then
  echo "ok {ver}" > "$LOG"
  rm -rf "$OLD" {cleanup}
else
  restore
  echo "failed {ver}: the files couldn't be replaced" > "$LOG"
fi
{open}"#,
        pid = std::process::id(),
        old = q(&s.old),
        log = q(&dir.join("install.log")),
        ver = s.version.trim_start_matches('v'),
        cleanup = q(&s.cleanup),
    );
    let path = dir.join("install.sh");
    fs::write(&path, script)?;
    let mut c = std::process::Command::new("/bin/sh");
    c.arg(&path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    {
        use std::os::unix::process::CommandExt;
        // Its own session, so it outlives Tags and the terminal Tags may have started from.
        unsafe {
            c.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
    c.spawn()?;
    Ok(())
}

#[cfg(windows)]
fn installer(s: &Staged, dir: &Path, relaunch: bool, hidden: bool) -> Result<()> {
    let q = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', "''"));
    let mut steps = String::new();
    for (i, (new, dst)) in s.pairs.iter().enumerate() {
        let name = dst.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| format!("item{i}"));
        steps.push_str(&format!("  Step {} {} {}\n", q(new), q(dst), q(Path::new(&name))));
    }
    let open = if relaunch {
        format!(
            "Start-Process -FilePath {}{}\n",
            q(&s.exe),
            if hidden { " -ArgumentList '--hidden'" } else { "" }
        )
    } else {
        String::new()
    };
    let script = format!(
        r#"# Installs a Tags update once Tags has quit. Written by Tags (src/update.rs).
$ErrorActionPreference = 'Stop'
$old = {old}
$log = {log}
Wait-Process -Id {pid} -Timeout 120 -ErrorAction SilentlyContinue
if (Get-Process -Id {pid} -ErrorAction SilentlyContinue) {{ "failed {ver}: Tags didn't quit" | Set-Content -LiteralPath $log; exit 1 }}
Start-Sleep -Milliseconds 500
$swapped = New-Object System.Collections.ArrayList
function Retry([scriptblock]$f) {{
  for ($i = 0; ; $i++) {{ try {{ & $f; return }} catch {{ if ($i -ge 20) {{ throw }}; Start-Sleep -Milliseconds 500 }} }}
}}
function Step($new, $dst, $name) {{
  if (Test-Path -LiteralPath $dst) {{ Retry {{ Move-Item -LiteralPath $dst -Destination (Join-Path $old $name) }} }}
  [void]$swapped.Add(@($dst, $name))
  Retry {{ Move-Item -LiteralPath $new -Destination $dst }}
}}
try {{
  if (Test-Path -LiteralPath $old) {{ Remove-Item -LiteralPath $old -Recurse -Force }}
  New-Item -ItemType Directory -Force -Path $old | Out-Null
{steps}  "ok {ver}" | Set-Content -LiteralPath $log
  Remove-Item -LiteralPath {cleanup} -Recurse -Force -ErrorAction SilentlyContinue
}} catch {{
  for ($i = $swapped.Count - 1; $i -ge 0; $i--) {{
    $dst = $swapped[$i][0]; $name = $swapped[$i][1]
    if (Test-Path -LiteralPath $dst) {{ Remove-Item -LiteralPath $dst -Recurse -Force -ErrorAction SilentlyContinue }}
    $o = Join-Path $old $name
    if (Test-Path -LiteralPath $o) {{ Move-Item -LiteralPath $o -Destination $dst -ErrorAction SilentlyContinue }}
  }}
  "failed {ver}: $($_.Exception.Message)" | Set-Content -LiteralPath $log
}}
{open}"#,
        pid = std::process::id(),
        old = q(&s.old),
        log = q(&dir.join("install.log")),
        ver = s.version.trim_start_matches('v'),
        cleanup = q(&s.cleanup),
    );
    let path = dir.join("install.ps1");
    // Windows PowerShell reads a script without a byte-order mark in the system's code page,
    // which garbles paths such as C:\Users\José.
    fs::write(&path, format!("\u{feff}{script}"))?;
    config::command("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"])
        .arg(&path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(newer("v0.0.4", "0.0.3"));
        assert!(newer("v0.1.0", "0.0.9"));
        assert!(newer("v1.0", "0.9.9"));
        assert!(!newer("v0.0.3", "0.0.3"));
        assert!(!newer("v0.0.2", "0.0.3"));
        assert!(!newer("latest", "0.0.3"));
    }
}
