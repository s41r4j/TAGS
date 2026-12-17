#!/usr/bin/env python3
"""Frame-exact and in-sync checks for the video editor, on the desktop and on Android.

    python3 scripts/video_checks.py make      # the test clips, in photos/test-set/video/
    python3 scripts/video_checks.py desktop   # render the jobs with the desktop's exporter, check
    python3 scripts/video_checks.py android   # the same on a phone or emulator (debug APK, adb)

Every clip carries, in each frame, its frame number as a bar of 16 black-and-white cells along
the top (between guard cells, so it can be read whichever way the output is turned), the
number itself (ffmpeg's testsrc), and every 2 seconds a white flash with a 1 kHz beep under
it. The checks read the bar from each frame of the edited video and the beeps from its sound:

* a trim starts and ends on the right frame (±1, as a re-encode may);
* speed and joins keep the frames in order, from the right clips;
* each flash is within a frame of its beep (sound in sync);
* the length, the shape (a turned clip comes out upright), and the sound track are right.

Clips: 24, 30 and 60 fps; variable frame rate; turned 90° in the metadata; 4K at 60 fps in
HEVC; HDR (HLG, 10-bit HEVC); no sound. Needs numpy and an ffmpeg with testsrc and geq
(FFMPEG=..., else the one on PATH, else assets/bin/ffmpeg). Results go to
photos/results/video_checks_<desktop|android>.json.
"""
import argparse, base64, json, math, os, pathlib, shutil, subprocess, sys, tempfile, time

import numpy as np

ROOT = pathlib.Path(__file__).resolve().parent.parent
SET = ROOT / "photos" / "test-set" / "video"
RESULTS = ROOT / "photos" / "results"
CELLS = 20  # white, black, 16 bits (least significant first), white, black
PKG = "in.s41r4j.tags.debug"

CLIPS = [
    {"name": "fps24.mp4", "fps": 24, "size": [1280, 720], "secs": 10},
    {"name": "fps30.mp4", "fps": 30, "size": [1280, 720], "secs": 10},
    {"name": "fps60.mp4", "fps": 60, "size": [1280, 720], "secs": 10},
    {"name": "vfr.mp4", "fps": 30, "size": [1280, 720], "secs": 10, "vfr": True},
    {"name": "rotated90.mp4", "fps": 30, "size": [1280, 720], "secs": 10, "rotate": 90},
    {"name": "uhd60_hevc.mp4", "fps": 60, "size": [3840, 2160], "secs": 8, "codec": "hevc"},
    {"name": "hlg_hevc.mp4", "fps": 30, "size": [1920, 1080], "secs": 8, "codec": "hevc", "hlg": True},
    {"name": "no_audio.mp4", "fps": 30, "size": [1280, 720], "secs": 10, "audio": False},
]


def tool(name):
    ff = os.environ.get("FFMPEG") or shutil.which("ffmpeg") or str(ROOT / "assets" / "bin" / "ffmpeg")
    return str(pathlib.Path(ff).with_name(name)) if name != "ffmpeg" else ff


def run(cmd, **kw):
    return subprocess.run(cmd, check=True, capture_output=True, **kw)


def encoders():
    out = run([tool("ffmpeg"), "-hide_banner", "-encoders"], text=True).stdout
    return {l.split()[1] for l in out.splitlines()[10:] if len(l.split()) > 1}


def make():
    SET.mkdir(parents=True, exist_ok=True)
    enc = encoders()
    for c in CLIPS:
        out = SET / c["name"]
        fps, (w, h), secs = c["fps"], c["size"], c["secs"]
        bar = (f"geq=lum='if(eq(X\\,0)+eq(X\\,{CELLS - 2})\\,255\\,if(eq(X\\,1)+eq(X\\,{CELLS - 1})\\,0\\,"
               f"255*bitand(floor(N/pow(2\\,X-2))\\,1)))':cb=128:cr=128,scale={w}:{h // 12}:flags=neighbor")
        flash = f"lt(mod(t+0.001\\,2)\\,{1 / fps:.6f})"
        box = f"x={int(w * 0.4)}:y={int(h * 0.6)}:w={int(w * 0.2)}:h={int(h * 0.3)}"
        graph = (f"[1:v]{bar}[bar];[0:v][bar]overlay=0:0,drawbox={box}:color=black:t=fill,"
                 f"drawbox={box}:color=white:t=fill:enable='{flash}'")
        if c.get("hlg"):
            # Newer ffmpeg takes the colour tags from the frames.
            graph += ",setparams=color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc"
        if c.get("vfr"):
            # Drop about one frame in five (never a flash frame), keeping the others' times.
            graph += ",select='eq(mod(n\\,60)\\,0)+not(eq(mod(n\\,7)\\,3))*not(eq(mod(n\\,11)\\,5))*not(eq(mod(n\\,13)\\,8))'"
        cmd = [tool("ffmpeg"), "-hide_banner", "-loglevel", "error", "-y",
               "-f", "lavfi", "-i", f"testsrc=size={w}x{h}:rate={fps}:duration={secs}",
               "-f", "lavfi", "-i", f"color=black:size={CELLS}x2:rate={fps}:duration={secs}"]
        if c.get("audio", True):
            cmd += ["-f", "lavfi", "-i", f"aevalsrc='if(lt(mod(t,2),0.05),0.5*sin(2*PI*1000*t),0)':s=48000:d={secs}"]
        cmd += ["-filter_complex", graph + "[v]", "-map", "[v]"]
        if c.get("audio", True):
            cmd += ["-map", "2:a", "-c:a", "aac", "-b:a", "128k"]
        if c.get("vfr"):
            cmd += ["-fps_mode", "vfr"]
        if c.get("codec") == "hevc":
            ten = c.get("hlg")
            if "libx265" in enc:
                cmd += ["-c:v", "libx265", "-preset", "fast", "-x265-params", "log-level=error", "-crf", "20", "-tag:v", "hvc1"]
                cmd += ["-pix_fmt", "yuv420p10le", "-profile:v", "main10"] if ten else ["-pix_fmt", "yuv420p"]
            else:
                cmd += ["-c:v", "hevc_videotoolbox", "-b:v", "30M" if w > 2000 else "10M", "-tag:v", "hvc1"]
                cmd += ["-pix_fmt", "p010le", "-profile:v", "main10"] if ten else ["-pix_fmt", "yuv420p"]
            if ten:
                cmd += ["-color_primaries", "bt2020", "-color_trc", "arib-std-b67", "-colorspace", "bt2020nc"]
        elif "libx264" in enc:
            cmd += ["-c:v", "libx264", "-preset", "fast", "-crf", "18", "-pix_fmt", "yuv420p", "-g", str(fps * 2)]
        else:
            cmd += ["-c:v", "h264_videotoolbox", "-b:v", "8M", "-pix_fmt", "yuv420p", "-g", str(fps * 2)]
        tmp = out.with_suffix(".tmp.mp4")
        run(cmd + ["-movflags", "+faststart", str(tmp if c.get("rotate") else out)])
        if c.get("rotate"):
            # Turned in the metadata only, as phones record upright video held sideways.
            try:
                run([tool("ffmpeg"), "-hide_banner", "-loglevel", "error", "-y", "-display_rotation:v:0", str(-c["rotate"]), "-i", str(tmp), "-c", "copy", str(out)])
            except subprocess.CalledProcessError:
                run([tool("ffmpeg"), "-hide_banner", "-loglevel", "error", "-y", "-i", str(tmp), "-c", "copy", "-metadata:s:v:0", f"rotate={c['rotate']}", str(out)])
            tmp.unlink()
        print("made", out.name, flush=True)
    (SET / "expected.json").write_text(json.dumps({"cells": CELLS, "clips": CLIPS}, indent=1))


# ---------- reading a video back ----------

def probe(path):
    v = json.loads(run([tool("ffprobe"), "-v", "error", "-print_format", "json", "-show_streams", "-show_format", str(path)]).stdout)
    vs = next(s for s in v["streams"] if s["codec_type"] == "video")
    rot = 0
    for sd in vs.get("side_data_list", []):
        if "rotation" in sd:
            rot = int(sd["rotation"])
    rot = int(vs.get("tags", {}).get("rotate", rot))
    w, h = vs["width"], vs["height"]
    if abs(rot) % 180 == 90:
        w, h = h, w
    return {"width": w, "height": h, "duration": float(v["format"]["duration"]),
            "audio": any(s["codec_type"] == "audio" for s in v["streams"]), "codec": vs["codec_name"]}


def frames(path):
    """Each frame's time and number (from the bar), and whether it flashes."""
    side = 240
    cmd = [tool("ffmpeg"), "-hide_banner", "-loglevel", "info", "-i", str(path), "-map", "0:v:0",
           "-vf", f"scale={side}:{side},format=gray,showinfo", "-fps_mode", "passthrough", "-f", "rawvideo", "-"]
    p = subprocess.run(cmd, capture_output=True)
    if p.returncode:
        cmd[cmd.index("-fps_mode"):cmd.index("-fps_mode") + 2] = ["-vsync", "0"]
        p = subprocess.run(cmd, capture_output=True, check=True)
    times = [float(l.split("pts_time:")[1].split()[0]) for l in p.stderr.decode(errors="replace").splitlines() if "pts_time:" in l and "showinfo" in l]
    a = np.frombuffer(p.stdout, np.uint8).reshape(-1, side, side)
    turn = None
    out = []
    for t, f in zip(times, a):
        ks = [turn] if turn is not None else range(4)
        num = None
        for k in ks:
            g = np.rot90(f, k)
            row = g[side // 24 - 1: side // 24 + 2, :].mean(axis=0)
            cells = [row[int((i + 0.5) * side / CELLS)] > 128 for i in range(CELLS)]
            if cells[0] and not cells[1] and cells[CELLS - 2] and not cells[CELLS - 1]:
                num = sum(1 << i for i, b in enumerate(cells[2:CELLS - 2]) if b)
                turn = k
                break
        if num is None:
            out.append({"t": t, "n": None, "flash": False})
            continue
        g = np.rot90(f, turn)
        box = g[int(side * 0.65): int(side * 0.85), int(side * 0.43): int(side * 0.57)]
        out.append({"t": t, "n": num, "flash": bool(box.mean() > 160)})
    return out, turn


def beeps(path):
    p = subprocess.run([tool("ffmpeg"), "-hide_banner", "-loglevel", "error", "-i", str(path), "-map", "0:a:0", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"], capture_output=True)
    if p.returncode or not p.stdout:
        return []
    s = np.frombuffer(p.stdout, np.int16).astype(np.float64)
    win = 96  # 2 ms
    e = np.sqrt((s[: len(s) // win * win].reshape(-1, win) ** 2).mean(axis=1))
    if e.max() < 300:
        return []
    on = e > e.max() * 0.3
    starts, quiet = [], 1000
    for i, x in enumerate(on):
        if x and quiet > 100:  # 200 ms of quiet before a beep
            starts.append(i * win / 48000)
        quiet = 0 if x else quiet + 1
    return starts


# ---------- the jobs ----------

ONLY = None
SKIP = None


def jobs():
    """(name, recipe, files used, what to expect) for each check."""
    exp = json.loads((SET / "expected.json").read_text())
    clips = {c["name"]: c for c in exp["clips"]}
    out = []

    def clip(name, a, b, speed=1.0):
        return {"hash": name, "kind": "video", "in": a, "out": b, "speed": speed, "volume": 1}

    def recipe(*cs):
        return {"v": 1, "clips": list(cs), "aspect": "original", "fit": "fill", "filter": "none", "adj": {},
                "transition": "none", "fade": 0.5, "cover": -1, "size": 1080, "mute": False}

    for name, c in clips.items():
        out.append((f"trim {name}", recipe(clip(name, 2.5, 6.5)), [name],
                    {"parts": [(name, 2.5, 6.5, 1.0)], "length": 4.0, "rotate": c.get("rotate", 0), "audio": c.get("audio", True), "vfr": c.get("vfr", False)}))
    out.append(("2x speed fps30.mp4", recipe(clip("fps30.mp4", 1.0, 9.0, 2.0)), ["fps30.mp4"],
                {"parts": [("fps30.mp4", 1.0, 9.0, 2.0)], "length": 4.0, "rotate": 0, "audio": True}))
    out.append(("half speed fps24.mp4", recipe(clip("fps24.mp4", 3.0, 5.0, 0.5)), ["fps24.mp4"],
                {"parts": [("fps24.mp4", 3.0, 5.0, 0.5)], "length": 4.0, "rotate": 0, "audio": True}))
    out.append(("join fps30 + fps60", recipe(clip("fps30.mp4", 2.5, 4.5), clip("fps60.mp4", 3.5, 5.5)), ["fps30.mp4", "fps60.mp4"],
                {"parts": [("fps30.mp4", 2.5, 4.5, 1.0), ("fps60.mp4", 3.5, 5.5, 1.0)], "length": 4.0, "rotate": 0, "audio": True}))
    return clips, [j for j in out if (not ONLY or ONLY in j[0]) and not (SKIP and SKIP in j[0])]


def check(path, want, clips):
    """Compares a rendered video with what its recipe asks for; returns (ok, notes, numbers)."""
    notes, ok = [], True
    p = probe(path)
    fr, turn = frames(path)
    read = [f for f in fr if f["n"] is not None]
    if len(read) < len(fr) * 0.95 or not read:
        return False, [f"bar read on only {len(read)} of {len(fr)} frames"], {}
    out_fps = (len(fr) - 1) / (fr[-1]["t"] - fr[0]["t"]) if len(fr) > 1 else 30
    tol_t = 1 / out_fps + 0.06
    if abs(p["duration"] - want["length"]) > tol_t:
        ok = False
        notes.append(f"length {p['duration']:.3f} s, wanted {want['length']}")
    # Upright: a clip turned 90° in its metadata comes out portrait.
    src = clips[want["parts"][0][0]]
    portrait = abs(want.get("rotate", 0)) % 180 == 90
    shape = (src["size"][1] > src["size"][0]) != portrait
    if (p["height"] > p["width"]) != shape:
        ok = False
        notes.append(f"shape {p['width']}x{p['height']}")
    # Frame numbers, part by part: each part's first and last frame, in order.
    nums = [f["n"] for f in read]
    parts, cur = [], [nums[0]]
    for a, b in zip(nums, nums[1:]):
        # A new clip starts where the numbers go back or jump ahead.
        if b < a or b - a > 8:
            parts.append(cur)
            cur = []
        cur.append(b)
    parts.append(cur)
    stats = {"frames": len(fr), "out_fps": round(out_fps, 3), "parts": []}
    if len(parts) != len(want["parts"]):
        ok = False
        notes.append(f"{len(parts)} runs of frame numbers, wanted {len(want['parts'])}")
    for got, (name, a, b, speed) in zip(parts, want["parts"]):
        fps = clips[name]["fps"]
        first, last = math.ceil(a * fps - 1e-6), math.ceil(b * fps - 1e-6) - 1
        # Source frames per output frame: more than one when sped up or joined to a slower clip.
        per = speed * fps / out_fps
        slack = max(1, math.ceil(per))
        stats["parts"].append({"clip": name, "first": got[0], "last": got[-1], "wanted": [first, last]})
        if clips[name].get("vfr"):
            # The kept frames nearest the trim (the clip has gaps).
            if not (first - 3 <= got[0] <= first + 3 and last - 3 <= got[-1] <= last + 3):
                ok = False
                notes.append(f"{name}: frames {got[0]}–{got[-1]}, wanted about {first}–{last}")
        elif abs(got[0] - first) > slack or abs(got[-1] - last) > slack:
            ok = False
            notes.append(f"{name}: frames {got[0]}–{got[-1]}, wanted {first}–{last} (±{slack})")
        steps = np.diff(got)
        if not clips[name].get("vfr") and len(steps) and steps.max() > max(1, math.ceil(per)):
            ok = False
            notes.append(f"{name}: {int((steps > 1).sum())} frames skipped")
    # Sound in sync: every flash has a beep within a frame.
    if want.get("audio"):
        if not p["audio"]:
            ok = False
            notes.append("no sound track")
        else:
            on = beeps(path)
            flashes = [f["t"] for f in read if f["flash"]]
            # One time per flash (slow motion repeats the flash frame).
            fl = [t for i, t in enumerate(flashes) if i == 0 or t - flashes[i - 1] > 0.3]
            offs = []
            for t in fl:
                if on:
                    near = min(on, key=lambda x: abs(x - t))
                    offs.append(near - t)
            stats["flashes"], stats["beeps"] = len(fl), len(on)
            stats["sync_ms"] = [round(o * 1000) for o in offs]
            if not fl:
                ok = False
                notes.append("no flash seen")
            elif len(offs) < len(fl) or max(abs(o) for o in offs) > 1 / out_fps + 0.02:
                ok = False
                notes.append(f"sound off by {[round(o * 1000) for o in offs]} ms (flashes {len(fl)}, beeps {len(on)})")
    elif p["audio"] and not want.get("audio"):
        notes.append("has a (silent) sound track")
    return ok, notes, stats


def report(where, results):
    RESULTS.mkdir(parents=True, exist_ok=True)
    (RESULTS / f"video_checks_{where}.json").write_text(json.dumps(results, indent=1))
    good = sum(r["ok"] for r in results)
    for r in results:
        print(("ok  " if r["ok"] else "FAIL") + f" {r['job']:<26} {'; '.join(r['notes'])}  {json.dumps(r['stats'].get('parts', []))[:150]} sync {r['stats'].get('sync_ms')}")
    print(f"{good} of {len(results)} passed ({where})")
    return good == len(results)


def desktop(keep=None):
    clips, js = jobs()
    results = []
    with tempfile.TemporaryDirectory() as d:
        d = keep or d
        spec = []
        for i, (name, recipe, files, want) in enumerate(js):
            spec.append({"recipe": recipe, "files": {f: str(SET / f) for f in files}, "out": f"{d}/job{i}.mp4"})
        (pathlib.Path(d) / "jobs.json").write_text(json.dumps(spec))
        env = dict(os.environ, TAGS_VIDEO_JOBS=f"{d}/jobs.json")
        t0 = time.time()
        p = subprocess.run(["cargo", "test", "--release", "-q", "--bin", "tags", "video_edit::tests::render_recipes", "--", "--ignored", "--exact", "--nocapture"],
                           cwd=ROOT, env=env, capture_output=True, text=True)
        if p.returncode:
            sys.exit(p.stdout[-3000:] + p.stderr[-3000:])
        took = {l.split()[1]: float(l.split()[3]) for l in p.stderr.splitlines() if l.startswith("rendered ")}
        for i, (name, recipe, files, want) in enumerate(js):
            out = f"{d}/job{i}.mp4"
            ok, notes, stats = check(out, want, clips)
            stats["seconds"] = took.get(out)
            results.append({"job": name, "ok": ok, "notes": notes, "stats": stats})
        print(f"rendered {len(js)} jobs in {time.time() - t0:.0f} s")
    return report("desktop", results)


def adb(*a, check=True):
    sdk = os.environ.get("ANDROID_HOME", "/opt/homebrew/share/android-commandlinetools")
    exe = shutil.which("adb") or f"{sdk}/platform-tools/adb"
    return subprocess.run([exe, *a], capture_output=True, check=check)


def android(keep=None):
    clips, js = jobs()
    folder = "/sdcard/Movies/tags-video-checks"
    adb("shell", "mkdir", "-p", folder)
    uris = {}
    for name in clips:
        adb("push", str(SET / name), f"{folder}/{name}")
        adb("shell", "am", "broadcast", "-a", "android.intent.action.MEDIA_SCANNER_SCAN_FILE", "-d", f"file://{folder}/{name}")
    time.sleep(3)
    rows = adb("shell", "content", "query", "--uri", "content://media/external/video/media", "--projection", "_id:_display_name:relative_path").stdout.decode()
    for line in rows.splitlines():
        if "tags-video-checks" in line:
            f = dict(x.split("=", 1) for x in line.split(", ") if "=" in x)
            name, vid = f.get("_display_name"), f.get("Row: 0 _id", f.get("_id"))
            vid = vid or line.split("_id=")[1].split(",")[0]
            uris[name] = f"content://media/external/video/media/{vid.split()[-1]}"
    missing = [n for n in clips if n not in uris]
    if missing:
        sys.exit(f"not in the phone's media: {missing}")
    results = []
    with tempfile.TemporaryDirectory() as d:
        d = keep or d
        for i, (name, recipe, files, want) in enumerate(js):
            r = json.loads(json.dumps(recipe))
            for c in r["clips"]:
                c["uri"] = uris[c.pop("hash")]
            # Only lines logged after this job's broadcast: `logcat -c` isn't always immediate
            # (Android 11), and an older job's line would be taken for this one's.
            # Seconds since 1970 with milliseconds: whole seconds would let the last job's line,
            # logged in the same second, through.
            since = adb("shell", "date +%s.%N").stdout.decode().strip()[:14]
            b64 = base64.b64encode(json.dumps(r).encode()).decode()
            # -f 32: deliver even when the app was just installed and hasn't been opened.
            adb("shell", "am", "broadcast", "-f", "32", "-a", "app.tags.DEBUG_EDIT", "-p", PKG, "--es", "recipe64", b64)
            line, t0 = "", time.time()
            while time.time() - t0 < 1500:
                log = adb("shell", f"logcat -d -T '{since}' -s TagsCheck").stdout.decode(errors="replace")
                hit = [l for l in log.splitlines() if "edit recipe ->" in l or "edit failed" in l]
                if hit:
                    line = hit[-1]
                    break
                time.sleep(2)
            if "edit recipe ->" not in line:
                # A job still running would slow the next one down.
                adb("shell", "am", "force-stop", PKG)
                results.append({"job": name, "ok": False, "notes": [line or "timed out"], "stats": {}})
                continue
            out = pathlib.Path(d) / f"job{i}.mp4"
            out.write_bytes(adb("exec-out", "run-as", PKG, "cat", "files/debug-recipe.mp4").stdout)
            ok, notes, stats = check(out, want, clips)
            stats["ms"] = int(line.rsplit(" ", 1)[1].rstrip("ms")) if line.endswith("ms") else None
            results.append({"job": name, "ok": ok, "notes": notes, "stats": stats})
            print(("ok  " if ok else "FAIL"), name, flush=True)
    return report("android", results)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("what", choices=["make", "desktop", "android"])
    ap.add_argument("--keep", help="a folder to keep the rendered videos in")
    ap.add_argument("--only", help="run only the jobs whose name contains this")
    ap.add_argument("--skip", help="leave out the jobs whose name contains this (the Android emulator can't decode HEVC 10-bit or 4K60 reliably: --skip hevc)")
    a = ap.parse_args()
    if a.keep:
        pathlib.Path(a.keep).mkdir(parents=True, exist_ok=True)
    ONLY, SKIP = a.only, a.skip
    if a.what == "make":
        make()
    else:
        sys.exit(0 if (desktop(a.keep) if a.what == "desktop" else android(a.keep)) else 1)
