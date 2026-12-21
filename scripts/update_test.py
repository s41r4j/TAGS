#!/usr/bin/env python3
"""End-to-end test of Tags updating itself (src/update.rs), without publishing anything.

Builds a fake newer release (a stand-in program that reports version 99.0.0, packaged like the
real thing), serves it on 127.0.0.1, and starts an "installed" copy of a debug build of Tags with
no window, pointed at it through TAGS_UPDATE_URL (honoured by debug builds only, which also
shorten every wait to 3 seconds). Tags should then, on its own: find the release, download and
verify it, test-run the new program, restart quietly, swap the files, and open the new version
without a window. The test checks every step's result.

    cargo build --no-default-features
    python3 scripts/update_test.py --exe target/debug/tags      # Linux: under xvfb-run

Runs on macOS, Windows and Linux; CI runs it on Windows and Linux (update-test.yml).
"""
import argparse
import compact_updates
import hashlib
import http.server
import json
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import zipfile
from functools import partial
from pathlib import Path

NEW = "99.0.0"
STUB = r"""
use std::io::Write;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(|a| a == "--version").unwrap_or(false) {
        println!("tags VERSION");
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let mut f = std::fs::OpenOptions::new().create(true).append(true)
        .open(exe.parent().unwrap().join("launched.txt")).unwrap();
    writeln!(f, "launched VERSION with: {}", args.join(" ")).unwrap();
}
""".replace("VERSION", NEW)
PLIST = """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>tags</string>
<key>CFBundleIdentifier</key><string>app.tags.UpdateTest</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
"""


def fail(msg, app_out=""):
    sys.exit(f"Update test failed: {msg}" + (f"\n--- Tags said ---\n{app_out}" if app_out else ""))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--mode", choices=["full", "compact", "fallback"], default="compact")
    p.add_argument("--exe", required=True, help="a debug build of Tags")
    p.add_argument("--timeout", type=int, default=300)
    a = p.parse_args()
    exe = Path(a.exe).resolve()
    system = platform.system()
    mac, win = system == "Darwin", system == "Windows"
    arch = "arm64" if platform.machine().lower() in ("arm64", "aarch64") else "x64"
    asset = {"Darwin": "Tags-macos-arm64.zip", "Windows": "Tags-windows-x64.zip"}.get(system, f"Tags-linux-{arch}.tar.gz")
    stem = asset.removesuffix(".zip").removesuffix(".tar.gz")
    name = "Tags.exe" if win else "tags"
    work = Path(tempfile.mkdtemp(prefix="tags-update-test-"))
    print(f"Working in {work}; package {asset}", flush=True)

    # The stand-in for the new version.
    (work / "stub.rs").write_text(STUB)
    stub = work / ("stub.exe" if win else "stub")
    subprocess.run(["rustc", "-O", "-o", str(stub), str(work / "stub.rs")], check=True)

    def layout(root: Path, program: Path, extra: str):
        """A package as the bundle scripts make it, with `program` as the app."""
        models = (root / "Contents/Resources" if mac else root) / "assets/models"
        models.mkdir(parents=True)
        old = extra == "old.txt" and a.mode == "fallback"
        (models / "test.bin").write_bytes(b"old" if old else b"new")
        if mac:
            c = root / "Contents"
            (c / "MacOS").mkdir(parents=True)
            (c / "Resources").mkdir(exist_ok=True)
            shutil.copy2(program, c / "MacOS" / "tags")
            (c / "Resources" / "PACKAGE").write_text(asset + "\n")
            (c / "Info.plist").write_text(PLIST)
            (c / "Resources" / extra).write_text(extra)
            return c / "MacOS" / "tags"
        (root / "assets").mkdir(parents=True, exist_ok=True)
        shutil.copy2(program, root / name)
        (root / "PACKAGE").write_text(asset + "\n")
        (root / "assets" / extra).write_text(extra)
        return root / name

    # The installed copy: today's build, plus a file of the user's that an update must keep.
    inst = work / "installed" / ("Tags.app" if mac else "Tags")
    installed = layout(inst, exe, "old.txt")
    if not mac:
        (inst / "keep.txt").write_text("not part of the package")

    # The release: the package, its checksum, and GitHub's answer.
    srv = work / "srv"
    srv.mkdir()
    pkg = work / "pkg"
    if mac:
        layout(pkg / "Tags.app", stub, "new.txt")
        subprocess.run(["ditto", "-c", "-k", "--keepParent", str(pkg / "Tags.app"), str(srv / asset)], check=True)
    else:
        layout(pkg / stem, stub, "new.txt")
        if win:
            with zipfile.ZipFile(srv / asset, "w", zipfile.ZIP_DEFLATED) as z:
                for f in sorted((pkg / stem).rglob("*")):
                    z.write(f, f.relative_to(pkg))
        else:
            with tarfile.open(srv / asset, "w:gz") as t:
                t.add(pkg / stem, arcname=stem)
    digest = hashlib.sha256((srv / asset).read_bytes()).hexdigest()
    (srv / "SHA256SUMS.txt").write_text(f"{digest}  {asset}\n")
    packages = [srv / asset]
    if a.mode != "full":
        compact = compact_updates.desktop(srv / asset)
        packages.append(compact)
        with (srv / "SHA256SUMS.txt").open("a") as sums:
            sums.write(f"{hashlib.sha256(compact.read_bytes()).hexdigest()}  {compact.name}\n")
        if a.mode == "compact":
            # The small package must work independently of the full download.
            (srv / asset).rename(work / asset)
            packages[0] = work / asset
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), partial(QuietHandler, directory=str(srv)))
    base = f"http://127.0.0.1:{server.server_address[1]}"
    (srv / "latest.json").write_text(json.dumps({
        "tag_name": f"v{NEW}",
        "html_url": f"https://github.com/s41r4j/TAGS/releases/tag/v{NEW}",
        "assets": [
            *({"name": f.name, "size": f.stat().st_size, "browser_download_url": f"{base}/{f.name}"} for f in packages),
            {"name": "SHA256SUMS.txt", "size": 90, "browser_download_url": f"{base}/SHA256SUMS.txt"},
        ],
    }))
    threading.Thread(target=server.serve_forever, daemon=True).start()

    # Start the installed copy with no window, as "Open at login" does.
    data, assets = work / "data", work / "assets"
    assets.mkdir()
    env = dict(os.environ, TAGS_UPDATE_URL=f"{base}/latest.json")
    env.pop("TAGS_NO_UPDATE", None)
    log = open(work / "app.log", "w+")
    app = subprocess.Popen([str(installed), "--data", str(data), "--assets", str(assets), "--hidden"],
                           stdout=log, stderr=subprocess.STDOUT, env=env)
    said = lambda: (log.flush(), (work / "app.log").read_text(errors="replace"))[1]
    deadline = time.time() + a.timeout
    try:
        app.wait(a.timeout)
    except subprocess.TimeoutExpired:
        app.kill()
        fail(f"Tags didn't restart for the update within {a.timeout}s", said())
    print(f"Tags quit by itself (exit {app.returncode}) to install the update", flush=True)

    # The install script runs after Tags has gone; wait for its result and the relaunch.
    result = data / "update" / "install.log"
    launched = installed.parent / "launched.txt"
    while time.time() < deadline and not (result.exists() and launched.exists()):
        time.sleep(1)
    if not result.exists():
        fail("the install script left no result", said())
    status = result.read_text().strip()
    print(f"install.log: {status}", flush=True)
    if status != f"ok {NEW}":
        fail(f"install.log says {status!r}", said())
    if not launched.exists():
        fail("the new version wasn't opened")
    opened = launched.read_text().strip()
    print(f"launched.txt: {opened}", flush=True)
    if "--hidden" not in opened.split():
        fail("the new version wasn't opened without a window")
    out = subprocess.run([str(installed), "--version"], capture_output=True, text=True, timeout=30).stdout.strip()
    if out != f"tags {NEW}":
        fail(f"the installed program reports {out!r}")
    files = inst / "Contents" / "Resources" if mac else inst / "assets"
    models = (files / "assets" if mac else files) / "models"
    if (models / "test.bin").read_bytes() != b"new":
        fail("missing or outdated model")
    if not (files / "new.txt").exists() or (files / "old.txt").exists():
        fail(f"the package's files weren't all replaced: {sorted(x.name for x in files.iterdir())}")
    if not mac:
        if not (inst / "keep.txt").exists():
            fail("a file that isn't part of the package was lost")
        if (inst / ".update").exists():
            fail(f"the staging folder was left behind: {sorted(x.name for x in (inst / '.update').iterdir())}")
    server.shutdown()
    shutil.rmtree(work, ignore_errors=True)
    print("Update test passed.")


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, fmt, *args):
        print("  served", args[0] if args else "", flush=True)


if __name__ == "__main__":
    main()
