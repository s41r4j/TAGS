// A window app on Windows: no console opens with it. Commands run from a terminal still print
// there (see `attach_console`).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod ai;
mod albums;
mod api;
mod app;
mod config;
mod db;
mod describe;
mod drives;
mod edits;
mod events;
mod fingerprint;
mod idle;
mod learn;
mod meaning;
mod media;
mod models;
mod quality;
mod net;
mod places;
mod ocr;
mod scene;
#[cfg(feature = "ai")]
mod seq2seq;
mod speech;
mod stego;
mod video_edit;
mod tools;
mod organize;
mod update;
mod vindex;
mod vocab;
mod worker;
use anyhow::{anyhow, Context, Result};
use clap::{Parser, Subcommand};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{atomic::Ordering, Arc},
    thread,
    time::Duration,
};
use worker::State;
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Mode>,
    /// Start with the window hidden (used when opening at login).
    #[arg(long, global = true)]
    hidden: bool,
    #[arg(long, global = true)]
    data: Option<PathBuf>,
    #[arg(long, global = true)]
    assets: Option<PathBuf>,
}
#[derive(Subcommand)]
enum Mode {
    /// Open the app (the default).
    Open,
    /// Kept for old launchers: same as `--hidden`.
    #[command(hide = true)]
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
/// Show a file in Finder (or the platform's file manager).
pub fn reveal(p: &Path) {
    let _ = if cfg!(target_os = "macos") {
        Command::new("open").arg("-R").arg(p).spawn()
    } else if cfg!(windows) {
        config::command("explorer").arg(format!("/select,{}", p.display())).spawn()
    } else {
        Command::new("xdg-open")
            .arg(p.parent().unwrap_or(p))
            .spawn()
    };
}
/// Whether Tags is set to open at login (the entry `autostart("install")` writes).
pub fn autostart_on() -> bool {
    let Some(home) = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()) else {
        return false;
    };
    if cfg!(target_os = "macos") {
        home.join("Library/LaunchAgents/app.tags.plist").is_file()
    } else if cfg!(windows) {
        config::command("reg")
            .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "Tags"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    } else {
        home.join(".config/autostart/tags.desktop").is_file()
    }
}
pub fn autostart(action: &str) -> Result<()> {
    if !matches!(action, "install" | "remove") {
        return Err(anyhow!("Use install or remove"));
    }
    // An AppImage runs from a mount whose path changes every launch: start the AppImage itself.
    let exe = match std::env::var_os("APPIMAGE").filter(|_| cfg!(target_os = "linux")) {
        Some(p) => PathBuf::from(p),
        None => std::env::current_exe()?,
    };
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
                    r#"<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd"><plist version="1.0"><dict><key>Label</key><string>app.tags</string><key>ProgramArguments</key><array><string>{e}</string><string>--hidden</string></array><key>RunAtLoad</key><true/></dict></plist>"#
                ),
            )?;
        }
    } else if cfg!(windows) {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let mut cmd = config::command("reg");
        if action == "install" {
            cmd.args([
                "add",
                key,
                "/v",
                "Tags",
                "/t",
                "REG_SZ",
                "/d",
                &format!("\"{}\" --hidden", exe.display()),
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
            fs::write(p,format!("[Desktop Entry]\nType=Application\nName=Tags\nExec=\"{e}\" --hidden\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"))?;
        }
    }
    println!("Autostart {action}; effective on next login.");
    Ok(())
}
/// A window app on Windows has no console of its own: when started from a terminal, print there.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
fn main() -> Result<()> {
    #[cfg(windows)]
    attach_console();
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
    match cli.command.unwrap_or(Mode::Open) {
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
        Mode::Open => {
            drop(c);
            open(data, assets, cfg, cli.hidden)?;
        }
        Mode::Serve { headless } => {
            drop(c);
            open(data, assets, cfg, cli.hidden || headless)?;
        }
    }
    Ok(())
}
/// Start the app: one instance per library. A second launch shows the first one's window.
fn open(data: PathBuf, assets: PathBuf, cfg: config::Config, hidden: bool) -> Result<()> {
    let lock = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(data.join("instance.lock"))?;
    let request = data.join("show.request");
    if fs2::FileExt::try_lock_exclusive(&lock).is_err() {
        if !hidden {
            fs::write(&request, b"show")?;
        }
        println!("Tags is already running.");
        return Ok(());
    }
    let _ = fs::remove_file(&request);
    let _ = fs::remove_file(data.join("instance.url"));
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
        config::background_priority();
        worker::run(w)
    });
    let u = state.clone();
    thread::spawn(move || update::run(u));
    let (tx, rx) = std::sync::mpsc::channel();
    {
        let st = state.clone();
        thread::spawn(move || {
            while !st.stopping.load(Ordering::Relaxed) {
                if fs::remove_file(&request).is_ok() && tx.send(()).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(300));
            }
        });
    }
    app::run(state, hidden, rx)?;
    drop(lock);
    Ok(())
}
