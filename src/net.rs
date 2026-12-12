//! The few network requests Tags makes, all over HTTPS and none carrying anything about the
//! library: the update check and its download (`update.rs`), and the editor's Remove background
//! model, fetched the first time it is used (`tools.rs`). Downloads resume where they stopped
//! and are kept only if their SHA-256 matches.
use anyhow::{anyhow, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    time::Duration,
};

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .user_agent(&format!("Tags/{}", env!("CARGO_PKG_VERSION")))
        .build()
}

/// SHA-256 of a file, as lowercase hex.
pub fn sha256_file(p: &Path) -> Result<String> {
    let mut f = fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Download `url` to `dest`, resuming a `.part` file left by an earlier try. `progress` gets
/// (bytes done, bytes in all) and returns false to stop. With `sha256`, a file that doesn't
/// match is deleted and the download fails.
pub fn download(url: &str, dest: &Path, sha256: Option<&str>, mut progress: impl FnMut(u64, u64) -> bool) -> Result<()> {
    let part = dest.with_extension(format!(
        "{}part",
        dest.extension().map(|e| format!("{}.", e.to_string_lossy())).unwrap_or_default()
    ));
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir)?;
    }
    let have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    let mut req = agent().get(url);
    if have > 0 {
        req = req.set("Range", &format!("bytes={have}-"));
    }
    let resp = match req.call() {
        // The .part file is already whole.
        Err(ureq::Error::Status(416, _)) if have > 0 => None,
        Err(ureq::Error::Status(code, _)) => return Err(anyhow!("The server answered {code}")),
        Err(e) => return Err(anyhow!("Couldn't connect: {e}")),
        Ok(r) => Some(r),
    };
    if let Some(resp) = resp {
        let resumed = resp.status() == 206;
        let len: u64 = resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
        let mut done = if resumed { have } else { 0 };
        let total = if len > 0 { done + len } else { 0 };
        let mut f = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumed)
            .truncate(!resumed)
            .open(&part)?;
        let mut r = resp.into_reader();
        let mut buf = vec![0u8; 256 << 10];
        loop {
            let n = r.read(&mut buf).context("The download was interrupted")?;
            if n == 0 {
                break;
            }
            f.write_all(&buf[..n])?;
            done += n as u64;
            if !progress(done, total) {
                return Err(anyhow!("Stopped"));
            }
        }
        f.sync_all()?;
        if total > 0 && done != total {
            return Err(anyhow!("The download was cut short"));
        }
    }
    if let Some(want) = sha256 {
        let got = sha256_file(&part)?;
        if !got.eq_ignore_ascii_case(want) {
            let _ = fs::remove_file(&part);
            return Err(anyhow!("The download didn't match its checksum, so it was deleted"));
        }
    }
    fs::rename(&part, dest)?;
    Ok(())
}
