mod ai;
mod config;
mod db;
mod events;
mod fingerprint;
mod media;
mod organize;
mod worker;
use anyhow::{anyhow, Context, Result};
use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
    sync::{atomic::Ordering, Arc},
    thread,
    time::Duration,
};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};
use uuid::Uuid;
use worker::State;
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Mode>,
    #[arg(long, global = true)]
    data: Option<PathBuf>,
    #[arg(long, global = true)]
    assets: Option<PathBuf>,
}
#[derive(Subcommand)]
enum Mode {
    Serve {
        #[arg(long)]
        headless: bool,
    },
    Scan {
        paths: Vec<PathBuf>,
        #[arg(long)]
        whole: bool,
    },
    Status,
    Verify {
        hash: String,
    },
    Autostart {
        #[arg(default_value = "install")]
        action: String,
    },
    Doctor,
}
fn launch_browser(url: &str) {
    let mut c = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        Command::new("xdg-open")
    };
    let _ = c.arg(url).spawn();
}
fn autostart(action: &str) -> Result<()> {
    if !matches!(action, "install" | "remove") {
        return Err(anyhow!("Use install or remove"));
    }
    let exe = std::env::current_exe()?;
    let home = directories::BaseDirs::new()
        .context("Home unavailable")?
        .home_dir()
        .to_path_buf();
    if cfg!(target_os = "macos") {
        let p = home.join("Library/LaunchAgents/app.tags.plist");
        if action == "remove" {
            if p.exists() {
                fs::remove_file(p)?;
            }
        } else {
            let e = exe
                .to_string_lossy()
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            fs::create_dir_all(p.parent().unwrap())?;
            fs::write(
                p,
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>Label</key><string>app.tags</string><key>ProgramArguments</key><array><string>{e}</string><string>serve</string><string>--headless</string></array><key>RunAtLoad</key><true/></dict></plist>"#
                ),
            )?;
        }
    } else if cfg!(windows) {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let mut cmd = Command::new("reg");
        if action == "install" {
            cmd.args([
                "add",
                key,
                "/v",
                "Tags",
                "/t",
                "REG_SZ",
                "/d",
                &format!("\"{}\" serve --headless", exe.display()),
                "/f",
            ]);
        } else {
            cmd.args(["delete", key, "/v", "Tags", "/f"]);
        }
        if !cmd.status()?.success() {
            return Err(anyhow!("Registry command failed"));
        }
    } else {
        let p = home.join(".config/autostart/tags.desktop");
        if action == "remove" {
            if p.exists() {
                fs::remove_file(p)?;
            }
        } else {
            fs::create_dir_all(p.parent().unwrap())?;
            let e = exe
                .to_string_lossy()
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('`', "\\`")
                .replace('$', "\\$")
                .replace('%', "%%");
            fs::write(p,format!("[Desktop Entry]\nType=Application\nName=Tags\nExec=\"{e}\" serve --headless\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"))?;
        }
    }
    println!("Autostart {action}; effective on next login.");
    Ok(())
}
fn main() -> Result<()> {
    let cli = Cli::parse();
    if let Some(p) = cli.data {
        std::env::set_var("TAGS_DATA", p)
    }
    if let Some(p) = cli.assets {
        std::env::set_var("TAGS_ASSETS", p)
    }
    let data = config::data_dir()?;
    fs::create_dir_all(&data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
    }
    let data = data.canonicalize()?;
    let assets = config::assets_dir(&data)?;
    let assets = assets.canonicalize().unwrap_or(assets);
    let c = db::open(&data)?;
    db::init(&c)?;
    let mut cfg = config::Config::load(&data)?;
    match cli.command.unwrap_or(Mode::Serve { headless: false }) {
        Mode::Status => println!("{}", serde_json::to_string_pretty(&db::stats(&c)?)?),
        Mode::Verify { hash } => {
            println!("{}", serde_json::to_string_pretty(&db::verify(&c, &hash)?)?)
        }
        Mode::Doctor => println!(
            "{}",
            serde_json::to_string_pretty(
                &json!({"data":data,"assets":assets,"ai_feature":cfg!(feature="ai"),"ai_weights":ai::available(&assets),"ffmpeg":config::tool(&assets,"ffmpeg"),"ffprobe":config::tool(&assets,"ffprobe"),"caption_tool":config::tool(&assets,"llama-mtmd-cli")})
            )?
        ),
        Mode::Autostart { action } => autostart(&action)?,
        Mode::Scan { paths, whole } => {
            if paths.is_empty() && !whole {
                return Err(anyhow!("Supply folders or --whole"));
            }
            cfg.roots = paths;
            cfg.whole_computer = whole;
            cfg.save(&data)?;
            println!("Scan configured. Start the app to run it.");
        }
        Mode::Serve { headless } => {
            drop(c);
            serve(data, assets, cfg, headless)?;
        }
    }
    Ok(())
}
fn header(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap()
}
fn respond(r: Request, status: u16, kind: &str, body: Vec<u8>) {
    respond_cached(r, status, kind, body, "no-store")
}
/// Previews are keyed by content hash, so the browser may keep them for the session.
fn respond_cached(r: Request, status: u16, kind: &str, body: Vec<u8>, cache: &str) {
    let res=Response::from_data(body).with_status_code(StatusCode(status)).with_header(header("Content-Type",kind)).with_header(header("Cache-Control",cache)).with_header(header("X-Content-Type-Options","nosniff")).with_header(header("Referrer-Policy","no-referrer")).with_header(header("X-Frame-Options","DENY")).with_header(header("Content-Security-Policy","default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"));
    let _ = r.respond(res);
}
fn query(u: &url::Url, k: &str) -> String {
    u.query_pairs()
        .find(|(a, _)| a == k)
        .map(|(_, b)| b.into_owned())
        .unwrap_or_default()
}
fn body(r: &mut Request) -> Result<Value> {
    let mut s = String::new();
    r.as_reader().take(1024 * 1024 + 1).read_to_string(&mut s)?;
    if s.len() > 1024 * 1024 {
        return Err(anyhow!("Request too large"));
    }
    if s.trim().is_empty() {
        Ok(json!({}))
    } else {
        Ok(serde_json::from_str(&s)?)
    }
}
fn strv<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().with_context(|| format!("Missing {k}"))
}
fn serve(data: PathBuf, assets: PathBuf, cfg: config::Config, headless: bool) -> Result<()> {
    let lock = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(data.join("instance.lock"))?;
    if fs2::FileExt::try_lock_exclusive(&lock).is_err() {
        let url = fs::read_to_string(data.join("instance.url"))
            .context("Another instance is running; no URL yet")?;
        if !headless {
            launch_browser(url.trim());
        }
        println!("Another instance is already running.");
        return Ok(());
    }
    let server = Arc::new(Server::http("127.0.0.1:0").map_err(|e| anyhow!("HTTP bind: {e}"))?);
    let addr = server
        .server_addr()
        .to_ip()
        .context("No loopback address")?
        .to_string();
    let token = Uuid::new_v4().simple().to_string();
    let u = format!("http://{addr}/#{token}");
    fs::write(data.join("instance.url"), &u)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(data.join("instance.url"), fs::Permissions::from_mode(0o600))?;
    }
    let state = Arc::new(State::new(data.clone(), assets, cfg));
    {
        // Warm the caches so the first screens open instantly.
        let st = state.clone();
        thread::spawn(move || {
            if let Ok(c) = db::open(&st.data) {
                let _ = st.tags(&c);
                let _ = st.people(&c);
                let _ = st.stats(&c);
            }
        });
    }
    let w = state.clone();
    thread::spawn(move || {
        #[cfg(unix)]
        unsafe {
            libc::setpriority(libc::PRIO_PROCESS, 0, 10);
        };
        worker::run(w)
    });
    println!("Tags is running at {u}");
    if !headless {
        launch_browser(&u);
    }
    let mut pool = vec![];
    for _ in 0..8 {
        let s = server.clone();
        let st = state.clone();
        let t = token.clone();
        let a = addr.clone();
        pool.push(thread::spawn(move || {
            while !st.stopping.load(Ordering::Relaxed) {
                match s.recv_timeout(Duration::from_millis(500)) {
                    Ok(Some(r)) => handle(r, &st, &t, &a),
                    Ok(None) => {}
                    Err(_) => break,
                }
            }
        }));
    }
    for t in pool {
        let _ = t.join();
    }
    let _ = fs::remove_file(data.join("instance.url"));
    Ok(())
}
fn handle(mut r: Request, st: &State, token: &str, addr: &str) {
    let host = r
        .headers()
        .iter()
        .find(|h| h.field.equiv("Host"))
        .map(|h| h.value.as_str())
        .unwrap_or("");
    if host != addr {
        respond(r, 403, "text/plain", b"Forbidden host".to_vec());
        return;
    }
    let u = match url::Url::parse(&format!("http://{addr}{}", r.url())) {
        Ok(x) => x,
        Err(_) => {
            respond(r, 400, "text/plain", b"Bad URL".to_vec());
            return;
        }
    };
    let path = u.path().to_string();
    if *r.method() == Method::Get {
        let static_file = match path.as_str() {
            "/" => Some((
                "text/html; charset=utf-8",
                include_bytes!("../ui/index.html").as_slice(),
            )),
            "/app.js" => Some((
                "text/javascript; charset=utf-8",
                include_bytes!("../ui/app.js").as_slice(),
            )),
            "/style.css" => Some((
                "text/css; charset=utf-8",
                include_bytes!("../ui/style.css").as_slice(),
            )),
            "/theme.js" => Some((
                "text/javascript; charset=utf-8",
                include_bytes!("../ui/theme.js").as_slice(),
            )),
            "/favicon.svg" => Some((
                "image/svg+xml",
                include_bytes!("../ui/favicon.svg").as_slice(),
            )),
            "/fonts/geist.woff2" => Some((
                "font/woff2",
                include_bytes!("../ui/fonts/geist.woff2").as_slice(),
            )),
            _ => None,
        };
        if let Some((kind, b)) = static_file {
            respond(r, 200, kind, b.to_vec());
            return;
        }
    }
    let supplied = r
        .headers()
        .iter()
        .find(|h| h.field.equiv("X-Indexer-Token"))
        .map(|h| h.value.as_str())
        .unwrap_or("");
    let media_get =
        matches!(path.as_str(), "/api/preview" | "/api/file") && *r.method() == Method::Get;
    if supplied != token && !(media_get && query(&u, "token") == token) {
        respond(
            r,
            403,
            "application/json",
            br#"{"error":"Session token required"}"#.to_vec(),
        );
        return;
    }
    if path == "/api/file" && *r.method() == Method::Get {
        if let Err(e) = stream_video(r, st, &query(&u, "hash")) {
            eprintln!("Video stream: {e}");
        }
        return;
    }
    let res = (|| -> Result<(String, Vec<u8>)> {
        let c = db::open(&st.data)?;
        let get = *r.method() == Method::Get;
        let v = if get {
            json!({})
        } else if *r.method() == Method::Post {
            body(&mut r)?
        } else {
            return Err(anyhow!("Unsupported method"));
        };
        let response = match (get, path.as_str()) {
            (true, "/api/status") => {
                json!({"stats":st.stats(&c)?,"worker":st.status.lock().unwrap().clone(),"ai_assets":ai::available(&st.assets),"video_tools":config::tool(&st.assets,"ffmpeg").is_some()&&config::tool(&st.assets,"ffprobe").is_some()})
            }
            (true, "/api/config") => {
                let mut v = serde_json::to_value(st.config())?;
                v["device_id"] = json!("hidden");
                v
            }
            (false, "/api/config") => {
                let mut cfg = st.cfg.lock().unwrap();
                let mut current = serde_json::to_value(&*cfg)?;
                let obj = current.as_object_mut().unwrap();
                for (k, val) in v.as_object().context("Config object expected")? {
                    if k != "device_id" && obj.contains_key(k) {
                        obj.insert(k.clone(), val.clone());
                    }
                }
                let mut next: config::Config = serde_json::from_value(current)?;
                next.max_cpu = next.max_cpu.clamp(15., 90.);
                next.min_available_mb = next.min_available_mb.clamp(512, 4096);
                next.video_frames = next.video_frames.clamp(3, 9);
                next.event_gap_minutes = next.event_gap_minutes.clamp(5, 180);
                next.scan_interval_secs = next.scan_interval_secs.clamp(60, 86400);
                if !matches!(
                    next.caption_mode.as_str(),
                    "off" | "smolvlm" | "external" | "florence"
                ) {
                    return Err(anyhow!("Unknown caption mode"));
                }
                for p in &next.roots {
                    if !p.is_absolute() || !p.is_dir() {
                        return Err(anyhow!("Invalid root: {}", p.display()));
                    }
                }
                next.save(&st.data)?;
                *cfg = next;
                st.requested.store(true, Ordering::Relaxed);
                json!({"ok":true})
            }
            (false, "/api/scan") => {
                st.requested.store(true, Ordering::Relaxed);
                json!({"ok":true})
            }
            (false, "/api/pause") => {
                st.paused
                    .store(v["paused"].as_bool().unwrap_or(true), Ordering::Relaxed);
                json!({"ok":true})
            }
            (false, "/api/search") => json!(db::search(&c, &serde_json::from_value(v)?)?),
            (true, "/api/detail") => db::detail(&c, &query(&u, "hash"))?,
            (true, "/api/similar") => json!(db::similar(&c, &query(&u, "hash"))?),
            (true, "/api/preview") => {
                let h = query(&u, "hash");
                let plain = query(&u, "frame").is_empty()
                    && query(&u, "face").is_empty()
                    && query(&u, "size").is_empty();
                // Grid thumbnails come straight from the on-disk cache written at index time.
                if plain {
                    if let Some(p) = media::thumb_path(&st.data, &h) {
                        if let Ok(b) = fs::read(&p) {
                            return Ok(("image/jpeg".into(), b));
                        }
                    }
                }
                let max = if query(&u, "size") == "large" {
                    1600
                } else {
                    media::THUMB_MAX
                };
                let key = format!("{}:{}:{}:{}", h, query(&u, "frame"), query(&u, "face"), max);
                if let Some((_, b)) = st
                    .preview_cache
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(k, _)| k == &key)
                {
                    return Ok(("image/jpeg".into(), b.clone()));
                }
                let p = db::best_path(&c, &h)?;
                let at = query(&u, "frame")
                    .parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite() && *x >= 0.);
                let mut bytes = media::preview(Path::new(&p), &st.assets, at, max)?;
                let face = query(&u, "face").parse::<i64>().ok();
                if let Some(id) = face {
                    let (bbox, frame): (String, f64) = c.query_row(
                        "SELECT bbox,frame FROM faces WHERE hash=?1 AND id=?2",
                        rusqlite::params![h, id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    let b: [f32; 4] = serde_json::from_str(&bbox)?;
                    let im = if media::kind(Path::new(&p)) == Some("video") {
                        media::frame(Path::new(&p), &st.assets, frame)?
                    } else {
                        media::read_image(Path::new(&p), &st.assets)?
                    };
                    let w = im.width();
                    let h = im.height();
                    let x = (b[0] * w as f32) as u32;
                    let y = (b[1] * h as f32) as u32;
                    let x = x.min(w.saturating_sub(1));
                    let y = y.min(h.saturating_sub(1));
                    let ww = ((b[2] * w as f32) as u32).max(1).min(w - x);
                    let hh = ((b[3] * h as f32) as u32).max(1).min(h - y);
                    // Square, padded crop so face portraits sit centred in round avatars.
                    let side = ww.max(hh) as f32 * 1.5;
                    let cx = x as f32 + ww as f32 / 2.;
                    let cy = y as f32 + hh as f32 / 2.;
                    let side = side.min(w as f32).min(h as f32).max(1.);
                    let sx = (cx - side / 2.).clamp(0., w as f32 - side) as u32;
                    let sy = (cy - side / 2.).clamp(0., h as f32 - side) as u32;
                    let im = im.crop_imm(sx, sy, side as u32, side as u32).resize(
                        320,
                        320,
                        image::imageops::FilterType::CatmullRom,
                    );
                    bytes = media::encode_jpeg(&im, 84)?;
                }
                if plain {
                    // Backfill items indexed before thumbnails were stored.
                    let _ = media::save_thumb(&st.data, &h, &bytes);
                }
                {
                    let mut cache = st.preview_cache.lock().unwrap();
                    if bytes.len() < 2 * 1024 * 1024 {
                        while cache.iter().map(|(_, b)| b.len()).sum::<usize>() + bytes.len()
                            > 32 * 1024 * 1024
                            || cache.len() >= 128
                        {
                            cache.pop_front();
                        }
                        cache.push_back((key, bytes.clone()));
                    }
                }
                return Ok(("image/jpeg".into(), bytes));
            }
            (false, "/api/tag") => {
                let h = strv(&v, "hash")?;
                let n = strv(&v, "name")?;
                let tx = c.unchecked_transaction()?;
                if v["remove"].as_bool().unwrap_or(false) {
                    tx.execute(
                        "DELETE FROM tags WHERE hash=?1 AND name=?2 AND source='user'",
                        rusqlite::params![h, n],
                    )?;
                } else {
                    db::tag(&tx, h, n, "user", 1.)?;
                }
                db::refresh(&tx, h)?;
                tx.commit()?;
                st.invalidate();
                json!({"ok":true})
            }
            (true, "/api/tags") => {
                let all = st.tags(&c)?;
                json!(all
                    .iter()
                    .take(40)
                    .map(|(n, k, u)| json!({"name":n,"count":k,"user":u}))
                    .collect::<Vec<_>>())
            }
            (true, "/api/suggest") => {
                // Instant search: one round trip returns people, tags, events and items.
                let raw = query(&u, "q");
                let q = raw.trim();
                if q.is_empty() {
                    json!({"people":[],"tags":[],"events":[],"items":[]})
                } else {
                    let lower = q.to_lowercase();
                    let all = st.tags(&c)?;
                    let tags: Vec<_> = all
                        .iter()
                        .filter(|(n, _, _)| {
                            let n = n.to_lowercase();
                            n.starts_with(&lower) || n.split(' ').any(|w| w.starts_with(&lower))
                        })
                        .take(8)
                        .map(|(n, k, u)| json!({"name":n,"count":k,"user":u}))
                        .collect();
                    let items = db::search(
                        &c,
                        &db::Filter {
                            q: q.to_string(),
                            limit: 24,
                            ..Default::default()
                        },
                    )?;
                    json!({"people":db::suggest_people(&c, q)?,"tags":tags,"events":db::suggest_events(&c, q)?,"items":items})
                }
            }
            (true, "/api/people") => (*st.people(&c)?).clone(),
            (true, "/api/events") => json!(db::lists(&c, "events")?),
            (false, "/api/person") => {
                db::rename_person(
                    &c,
                    v["id"].as_i64().context("Missing id")?,
                    strv(&v, "name")?,
                )?;
                st.invalidate();
                json!({"ok":true})
            }
            (false, "/api/event") => {
                db::rename_event(
                    &c,
                    v["id"].as_i64().context("Missing id")?,
                    strv(&v, "name")?,
                )?;
                st.invalidate();
                json!({"ok":true})
            }
            (false, "/api/face-reassign") => {
                let id = v["face_id"].as_i64().context("Missing face_id")?;
                let new = v["person_id"].as_i64().unwrap_or(0);
                let tx = c.unchecked_transaction()?;
                let (h, e): (String, Vec<u8>) =
                    tx.query_row("SELECT hash,embedding FROM faces WHERE id=?1", [id], |r| {
                        Ok((r.get(0)?, r.get(1)?))
                    })?;
                let person = if new == 0 {
                    tx.execute(
                        "INSERT INTO people(exemplar,name) VALUES (?1,?2)",
                        rusqlite::params![e, v["name"].as_str().unwrap_or("")],
                    )?;
                    tx.last_insert_rowid()
                } else {
                    new
                };
                tx.execute(
                    "UPDATE faces SET person_id=?1 WHERE id=?2",
                    rusqlite::params![person, id],
                )?;
                db::refresh(&tx, &h)?;
                tx.commit()?;
                st.invalidate();
                json!({"ok":true,"person_id":person})
            }
            (false, "/api/verify") => db::verify(&c, strv(&v, "hash")?)?,
            (false, "/api/retry-ai") => {
                if let Some(h) = v["hash"].as_str() {
                    c.execute(
                        "UPDATE assets SET ai_state='pending',ai_error='' WHERE hash=?1",
                        [h],
                    )?;
                } else {
                    c.execute(
                        "UPDATE assets SET ai_state='pending',ai_error='' WHERE ai_state='error'",
                        [],
                    )?;
                }
                json!({"ok":true})
            }
            (false, "/api/organize") => {
                let cfg = st.config();
                let req: organize::Request = serde_json::from_value(v)?;
                let x = organize::run(
                    &c,
                    &req,
                    &cfg.device_id,
                    cfg.device_marker,
                    &[&st.data, &st.assets],
                )?;
                if req.execute {
                    st.requested.store(true, Ordering::Relaxed);
                }
                x
            }
            (true, "/api/dirs") => {
                let p = query(&u, "path");
                let p = if p.is_empty() {
                    directories::BaseDirs::new()
                        .context("No home")?
                        .home_dir()
                        .to_path_buf()
                } else {
                    PathBuf::from(p)
                };
                let p = p.canonicalize()?;
                if !p.is_dir() {
                    return Err(anyhow!("Not a directory"));
                }
                let mut dirs = vec![];
                for e in fs::read_dir(&p)?.flatten() {
                    if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                        dirs.push(e.path());
                    }
                }
                dirs.sort();
                json!({"path":p,"parent":p.parent(),"dirs":dirs.into_iter().take(1000).collect::<Vec<_>>()})
            }
            (true, "/api/errors") => {
                let mut s = c.prepare(
                    "SELECT path,message,updated FROM errors ORDER BY updated DESC LIMIT 200",
                )?;
                let rows=s.query_map([],|r|Ok(json!({"path":r.get::<_,String>(0)?,"message":r.get::<_,String>(1)?,"updated":r.get::<_,i64>(2)?})))?;
                json!(rows.collect::<rusqlite::Result<Vec<_>>>()?)
            }
            (false, "/api/autostart") => {
                autostart(strv(&v, "action")?)?;
                json!({"ok":true})
            }
            (false, "/api/stop") => {
                st.stopping.store(true, Ordering::Relaxed);
                json!({"ok":true})
            }
            _ => return Err(anyhow!("Unknown API route")),
        };
        Ok((
            "application/json; charset=utf-8".into(),
            serde_json::to_vec(&response)?,
        ))
    })();
    match res {
        Ok((kind, b)) if path == "/api/preview" => {
            respond_cached(r, 200, &kind, b, "private, max-age=86400")
        }
        Ok((kind, b)) => respond(r, 200, &kind, b),
        Err(e) => respond(
            r,
            400,
            "application/json",
            serde_json::to_vec(&json!({"error":e.to_string()})).unwrap_or_default(),
        ),
    }
}

/// Serve an indexed video's bytes with HTTP Range support, so browsers (Safari in
/// particular) can play and seek it in the viewer. Only indexed videos are served.
fn stream_video(r: Request, st: &State, hash: &str) -> Result<()> {
    use std::io::{Seek, SeekFrom};
    let c = db::open(&st.data)?;
    let kind: String = c.query_row("SELECT kind FROM assets WHERE hash=?1", [hash], |x| {
        x.get(0)
    })?;
    if kind != "video" {
        respond(r, 404, "text/plain", b"Not a video".to_vec());
        return Ok(());
    }
    let p = PathBuf::from(db::best_path(&c, hash)?);
    let mime = match p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        _ => "application/octet-stream",
    };
    let mut f = fs::File::open(&p)?;
    let len = f.metadata()?.len();
    let range = r
        .headers()
        .iter()
        .find(|h| h.field.equiv("Range"))
        .and_then(|h| h.value.as_str().strip_prefix("bytes=").map(str::to_string));
    let (start, end) = match range.as_deref().and_then(|v| v.split_once('-')) {
        Some((a, b)) => {
            let start = if a.is_empty() {
                len.saturating_sub(b.parse::<u64>().unwrap_or(0))
            } else {
                a.parse::<u64>().unwrap_or(0)
            };
            let end = if a.is_empty() || b.is_empty() {
                len.saturating_sub(1)
            } else {
                b.parse::<u64>()
                    .unwrap_or(len - 1)
                    .min(len.saturating_sub(1))
            };
            (start, end)
        }
        None => (0, len.saturating_sub(1)),
    };
    if len == 0 || start > end || start >= len {
        let res = Response::empty(StatusCode(416))
            .with_header(header("Content-Range", &format!("bytes */{len}")));
        let _ = r.respond(res);
        return Ok(());
    }
    let partial = range.is_some();
    // Cap ranged responses so one request never holds a huge read; players ask again.
    let end = if partial {
        end.min(start + 8 * 1024 * 1024 - 1)
    } else {
        end
    };
    f.seek(SeekFrom::Start(start))?;
    let body = f.take(end - start + 1);
    let res = Response::new(
        StatusCode(if partial { 206 } else { 200 }),
        vec![
            header("Content-Type", mime),
            header("Accept-Ranges", "bytes"),
            header("Cache-Control", "no-store"),
            header("X-Content-Type-Options", "nosniff"),
        ],
        body,
        Some((end - start + 1) as usize),
        None,
    );
    let res = if partial {
        res.with_header(header(
            "Content-Range",
            &format!("bytes {start}-{end}/{len}"),
        ))
    } else {
        res
    };
    let _ = r.respond(res);
    Ok(())
}
