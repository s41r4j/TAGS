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
}
impl Default for Config {
    fn default() -> Self {
        Self {
            roots: vec![],
            whole_computer: false,
            auto_scan: true,
            auto_ai: true,
            max_cpu: 65.,
            min_available_mb: 1400,
            scan_interval_secs: 900,
            video_frames: 5,
            event_gap_minutes: 45,
            device_id: Uuid::new_v4().simple().to_string(),
            device_marker: false,
            face_threshold: 0.50,
            caption_mode: "off".into(),
            external_url: String::new(),
            external_model: String::new(),
            allow_remote: false,
        }
    }
}
impl Config {
    pub fn load(dir: &Path) -> Result<Self> {
        let p = dir.join("config.json");
        if p.exists() {
            Ok(serde_json::from_slice(&fs::read(p)?)?)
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
pub fn data_dir() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("TAGS_DATA") {
        return Ok(p.into());
    }
    Ok(directories::ProjectDirs::from("app", "Tags", "Tags")
        .context("No user data directory")?
        .data_local_dir()
        .to_path_buf())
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
