#!/usr/bin/env python3
"""End-to-end check of a built Tags on this machine (macOS, Windows or Linux).

Indexes a few demo photos and a short video with the real app (its window hidden), then checks
what it found: AI tags, a face, the text in a photo and the video. Runs on CI for every system.

    python3 scripts/smoke_test.py --exe dist/Tags-linux-x64/tags --assets dist/Tags-linux-x64/assets

On Linux without a display, run it under `xvfb-run -a`. Python is used only for this check.
"""
import argparse, json, os, pathlib, shutil, sqlite3, subprocess, sys, tempfile, time

ROOT = pathlib.Path(__file__).resolve().parents[1]
PHOTOS = ROOT / "site" / "demo" / "photos"
# Demo photos (Unsplash licence) and what Tags must find in each.
CASES = {
    "1025.jpg": {"tag": "dog"},
    "274.jpg": {"text": "kodak"},
    "453.jpg": {"tag": "concert", "faces": 1},
    "906.jpg": {"tag": "mountains"},
    "431.jpg": {"text": "flat white"},
}


def run(cmd, **kw):
    print("$", " ".join(map(str, cmd)), flush=True)
    return subprocess.run(cmd, check=True, capture_output=True, text=True, timeout=120, **kw)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--exe", required=True)
    p.add_argument("--assets", required=True)
    p.add_argument("--timeout", type=int, default=1200)
    a = p.parse_args()
    exe, assets = pathlib.Path(a.exe).resolve(), pathlib.Path(a.assets).resolve()
    work = pathlib.Path(tempfile.mkdtemp(prefix="tags-smoke-"))
    data, pics = work / "library", work / "pictures"
    pics.mkdir(parents=True)
    for name in CASES:
        shutil.copy2(PHOTOS / name, pics / name)
    ffmpeg = assets / "bin" / ("ffmpeg.exe" if os.name == "nt" else "ffmpeg")
    run([ffmpeg, "-nostdin", "-loglevel", "error", "-loop", "1", "-i", pics / "906.jpg", "-t", "2",
         "-vf", "scale=640:-2", "-pix_fmt", "yuv420p", pics / "clip.mp4"])
    os.environ["TAGS_NO_UPDATE"] = "1"  # a check of this build, not of the latest release
    base = [exe, "--data", data, "--assets", assets]
    print(run(base + ["doctor"]).stdout, flush=True)
    run(base + ["scan", pics])
    app = subprocess.Popen(base + ["--hidden"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    db = data / "library.sqlite3"
    want = len(CASES) + 1
    deadline = time.time() + a.timeout
    try:
        while True:
            time.sleep(5)
            if app.poll() is not None:
                sys.exit(f"Tags exited early ({app.returncode}):\n{app.stdout.read()}")
            s = json.loads(run(base + ["status"]).stdout)
            with sqlite3.connect(f"file:{db}?mode=ro", uri=True) as c:
                read = c.execute("SELECT count(*) FROM ocr").fetchone()[0]
            print(f"  {s['assets']} items, {s['ai_done']} tagged, {read} read, {s['queued']} queued, {s['errors']} errors", flush=True)
            if s["assets"] >= want and s["ai_done"] >= want and s["queued"] == 0 and read >= len(CASES):
                break
            if time.time() > deadline:
                sys.exit("Timed out while indexing")
    finally:
        app.terminate()
        try:
            app.wait(30)
        except subprocess.TimeoutExpired:
            app.kill()
    failures = []
    with sqlite3.connect(f"file:{db}?mode=ro", uri=True) as c:
        for path, err in c.execute("SELECT path, message FROM errors"):
            failures.append(f"error on {path}: {err}")
        for name, want_ in CASES.items():
            row = c.execute("SELECT hash FROM locations WHERE path LIKE ?", (f"%{name}",)).fetchone()
            if not row:
                failures.append(f"{name}: not in the library")
                continue
            h = row[0]
            tags = {t for (t,) in c.execute("SELECT name FROM tags WHERE hash=?", (h,))}
            text = (c.execute("SELECT text FROM ocr WHERE hash=?", (h,)).fetchone() or [""])[0]
            faces = c.execute("SELECT count(*) FROM faces WHERE hash=?", (h,)).fetchone()[0]
            print(f"  {name}: {len(tags)} tags ({', '.join(sorted(tags)[:8])}), {faces} faces, text {text[:40]!r}")
            if "tag" in want_ and want_["tag"] not in tags:
                failures.append(f"{name}: no '{want_['tag']}' tag")
            if "text" in want_ and want_["text"] not in text.lower():
                failures.append(f"{name}: text '{want_['text']}' not read")
            if faces < want_.get("faces", 0):
                failures.append(f"{name}: no face found")
        video = c.execute("SELECT count(*) FROM assets WHERE kind='video' AND duration > 1").fetchone()[0]
        if not video:
            failures.append("clip.mp4: video not indexed")
    shutil.rmtree(work, ignore_errors=True)
    if failures:
        sys.exit("Smoke test failed:\n  " + "\n  ".join(failures))
    print("Smoke test passed.")


if __name__ == "__main__":
    main()
