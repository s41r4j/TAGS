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

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::thread;

/// An inclusive range. Never append a response for another offset (including a
/// server or cache silently returning the whole file).
fn range(agent: &ureq::Agent, url: &str, start: u64, end: u64, size: u64) -> Result<Option<ureq::Response>> {
    let r = match agent
        .get(url)
        .set("Accept-Encoding", "identity")
        .set("Range", &format!("bytes={start}-{end}"))
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::Status(416, _)) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if r.status() == 200 {
        return Ok(None);
    }
    let expected = format!("bytes {start}-{end}/{size}");
    anyhow::ensure!(
        r.status() == 206 && r.header("Content-Range") == Some(&expected),
        "Incorrect download range"
    );
    Ok(Some(r))
}

fn length(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// Four independent, contiguous ranges. Keep completed and interrupted ranges
/// across launches. Only the coordinator touches the UI or assembles the file.
fn parallel(url: &str, part: &Path, size: u64, progress: &mut impl FnMut(u64, u64) -> bool) -> Result<bool> {
    let agent = agent();
    let lanes: Vec<_> = (0..4)
        .map(|i| {
            let path = part.with_extension(format!("part.{size}.{i}"));
            (path, size * i / 4, size * (i + 1) / 4)
        })
        .collect();
    let done = AtomicU64::new(0);
    for (path, start, end) in &lanes {
        if length(path) > end - start {
            fs::remove_file(path)?;
        }
        done.fetch_add(length(path), Relaxed);
    }
    anyhow::ensure!(progress(done.load(Relaxed), size), "Stopped");
    let stop = AtomicBool::new(false);
    let unsupported = AtomicBool::new(false);
    let transfer = |(path, start, end): &(std::path::PathBuf, u64, u64)| -> Result<()> {
        let mut buf = vec![0; 128 << 10];
        let mut attempt = 0;
        loop {
            if stop.load(Relaxed) || unsupported.load(Relaxed) {
                return Ok(());
            }
            let offset = start + length(path);
            if offset == *end {
                return Ok(());
            }
            let attempt_result = (|| -> Result<()> {
                let Some(r) = range(&agent, url, offset, end - 1, size)? else {
                    unsupported.store(true, Relaxed);
                    return Ok(());
                };
                let mut reader = r.into_reader().take(end - offset);
                let mut file = fs::OpenOptions::new().create(true).append(true).open(path)?;
                while !stop.load(Relaxed) && !unsupported.load(Relaxed) {
                    let n = reader.read(&mut buf)?;
                    anyhow::ensure!(n > 0, "The download was cut short");
                    file.write_all(&buf[..n])?;
                    done.fetch_add(n as u64, Relaxed);
                    if reader.limit() == 0 {
                        break;
                    }
                }
                Ok(())
            })();
            match attempt_result {
                Ok(()) => return Ok(()),
                Err(e)
                    if (attempt == 2 && start + length(path) == offset)
                        || e.downcast_ref::<ureq::Error>()
                            .is_some_and(|err| matches!(err, ureq::Error::Status(403 | 404 | 410 | 429, _))) =>
                {
                    return Err(e)
                }
                // Give up only after three tries in a row that brought nothing.
                Err(_) if start + length(path) > offset => attempt = 0,
                Err(_) => attempt += 1,
            }
            thread::sleep(Duration::from_millis(300 << attempt));
        }
    };
    thread::scope(|scope| -> Result<()> {
        let workers: Vec<_> = lanes.iter().map(|lane| scope.spawn(|| transfer(lane))).collect();
        while workers.iter().any(|w| !w.is_finished()) {
            if !progress(done.load(Relaxed), size) {
                stop.store(true, Relaxed);
                break;
            }
            thread::sleep(Duration::from_millis(200));
        }
        for worker in workers {
            let result = worker.join().map_err(|_| anyhow!("Download worker stopped"))?;
            if !unsupported.load(Relaxed) && !stop.load(Relaxed) {
                result?;
            }
        }
        Ok(())
    })?;
    anyhow::ensure!(!stop.load(Relaxed) && progress(done.load(Relaxed), size), "Stopped");
    if !unsupported.load(Relaxed) {
        // Never expose a half-merged file as a legacy sequential partial.
        // A fixed name, so one left by a crash is overwritten rather than piling up.
        let merge = tempfile::TempPath::try_from_path(part.with_extension("part.merge"))?;
        let mut output = fs::File::create(&merge)?;
        for (path, start, end) in &lanes {
            anyhow::ensure!(
                std::io::copy(&mut fs::File::open(path)?, &mut output)? == end - start,
                "Incomplete range"
            );
        }
        output.sync_all()?;
        drop(output);
        merge.persist(part)?;
    }
    for (path, _, _) in lanes {
        let _ = fs::remove_file(path);
    }
    Ok(!unsupported.load(Relaxed))
}

fn single(url: &str, part: &Path, size: u64, progress: &mut impl FnMut(u64, u64) -> bool) -> Result<()> {
    let have = length(part);
    if size > 0 && have == size {
        return Ok(());
    }
    let agent = agent();
    let resumed = if have > 0 && have < size {
        range(&agent, url, have, size - 1, size)?
    } else {
        None
    };
    let mut done = if resumed.is_some() { have } else { 0 };
    let resp = match resumed {
        Some(r) => r,
        None => {
            let r = agent.get(url).set("Accept-Encoding", "identity").call()?;
            anyhow::ensure!(r.status() == 200, "Expected the complete download");
            r
        }
    };
    let total = if size == 0 {
        resp.header("Content-Length").and_then(|s| s.parse().ok()).unwrap_or(0)
    } else {
        size
    };
    let mut file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(done > 0)
        .truncate(done == 0)
        .open(part)?;
    let mut reader = resp.into_reader();
    let mut buf = vec![0; 128 << 10];
    let mut tick = std::time::Instant::now();
    loop {
        let n = reader.read(&mut buf).context("The download was interrupted")?;
        if n == 0 {
            break;
        }
        done += n as u64;
        anyhow::ensure!(total == 0 || done <= total, "Oversized download");
        file.write_all(&buf[..n])?;
        if tick.elapsed() >= Duration::from_millis(200) {
            anyhow::ensure!(progress(done, total), "Stopped");
            tick = std::time::Instant::now();
        }
    }
    anyhow::ensure!(total == 0 || done == total, "The download was cut short");
    anyhow::ensure!(progress(done, total), "Stopped");
    file.sync_all()?;
    Ok(())
}

pub fn download(url: &str, dest: &Path, size: u64, sha256: &str, mut progress: impl FnMut(u64, u64) -> bool) -> Result<()> {
    let part = dest.with_file_name(format!(
        "{}.part",
        dest.file_name().context("Missing filename")?.to_string_lossy()
    ));
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir)?;
    }
    anyhow::ensure!(progress(length(&part), size), "Stopped");
    if size < 8 << 20 || length(&part) > 0 || !parallel(url, &part, size, &mut progress)? {
        single(url, &part, size, &mut progress)?;
    }
    if !sha256_file(&part)?.eq_ignore_ascii_case(sha256) {
        let _ = fs::remove_file(&part);
        return Err(anyhow!("The download didn't match its checksum, so it was deleted"));
    }
    fs::rename(&part, dest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    #[test]
    fn resumes_ranges_and_retries_only_missing_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.zip");
        let size = 8 << 20;
        let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        let sha = format!("{:x}", Sha256::digest(&data));
        fs::write(dir.path().join(format!("test.zip.part.{size}.0")), &data[..777]).unwrap();
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", tcp.local_addr().unwrap());
        let server = thread::spawn(move || {
            let mut sent = 0;
            for _ in 0..5 {
                let (mut stream, _) = tcp.accept().unwrap();
                let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
                let range = lines
                    .find_map(|line| line.to_lowercase().strip_prefix("range: bytes=").map(str::to_owned))
                    .unwrap();
                let _ = lines.find(|s| s.is_empty());
                let (a, b) = range.split_once('-').unwrap();
                let (a, b) = (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap());
                write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {a}-{b}/{size}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b-a+1).unwrap();
                let bytes = if a == 777 { &data[a..900] } else { &data[a..=b] };
                stream.write_all(bytes).unwrap();
                sent += bytes.len();
            }
            sent
        });
        download(&url, &file, size as u64, &sha, |_, _| true).unwrap();
        assert_eq!(server.join().unwrap(), size - 777);
        assert_eq!(sha256_file(&file).unwrap(), sha);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn rejects_corrupt_complete_partial() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.zip");
        let part = file.with_extension("zip.part");
        fs::write(&part, b"bad").unwrap();
        assert!(download("", &file, 3, "wrong", |_, _| true).is_err());
        assert!(!part.exists() && !file.exists());
    }
}
