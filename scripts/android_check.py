#!/usr/bin/env python3
"""Check Tags for Android against known answers, on a phone or emulator.

1. python3 scripts/android_test_photos.py         (makes photos/test-set/; already in the repo)
2. python3 scripts/android_check.py --push        (copies photos/test-set/* to the folders named
   in expected.json, the demo photos to DCIM/Camera and the demo faces to Pictures/Faces), then
   install the *debug* build (its DebugSearch receiver answers searches over adb), open it,
   allow access and let it index everything.
3. python3 scripts/android_check.py               (writes photos/results/*.json; --out DIR elsewhere)
4. python3 scripts/android_check.py --edits       (runs both editors through the debug build's
   DebugEdit receiver, pulls the saved copies and checks them; writes
   photos/results/editor_checks.json)

Pictures: every expected tag, text line, place, date, face and "same tags as" in
expected.json. Searches: photos/results/searches.json, words and by meaning, run through the
app's own search code.
"""
import json, re, shlex, sqlite3, subprocess, sys, tempfile, time
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PKG = "in.s41r4j.tags.debug"
OUT = ROOT / "photos" / "results"


def adb(*a, **k):
    return subprocess.run(["adb", *a], capture_output=True, **k)


def pull_db(dest: Path):
    adb("shell", f"run-as {PKG} rm -f cache/snap.db")
    adb("shell", f"run-as {PKG} sqlite3 databases/tags.db '.backup /data/data/{PKG}/cache/snap.db'")
    dest.write_bytes(adb("shell", f"run-as {PKG} cat cache/snap.db").stdout)


def pictures(c):
    exp = json.loads((ROOT / "photos" / "test-set" / "expected.json").read_text())
    items = {r[1]: dict(id=r[0], ai=r[2], err=r[3], taken=r[4]) for r in c.execute("select id,name,ai,error,taken from items")}
    tags = lambda i, src=None: [(n, s) for n, s in c.execute("select name, source from tags where item=?", (i,)) if src is None or s in src]
    text = lambda i: (c.execute("select text from ocr where item=?", (i,)).fetchone() or [""])[0]
    persons = lambda i: sorted(p for (p,) in c.execute("select person from faces where item=?", (i,)))
    words_of = lambda s: [w.lower() for w in re.findall(r"[\w@.%:+-]+", s)]
    out = []
    check = lambda name, what, ok, detail="": out.append(dict(ok=bool(ok), picture=name, check=what, detail=detail))
    for name, e in exp.items():
        it = items.get(name)
        if not it:
            check(name, "indexed", False, "not in library"); continue
        if e.get("broken"):
            check(name, "broken file fails cleanly", it["ai"] == 2 and it["err"], it["err"]); continue
        check(name, "analysed", it["ai"] == 1, it["err"])
        tg = {n for n, _ in tags(it["id"])}
        for t in e.get("tags", []):
            check(name, f'tag "{t}"', t in tg, ", ".join(sorted(n for n, _ in tags(it["id"], ("ai",)))))
        if "text" in e:
            got = text(it["id"]).split("\n")
            have = {w for g in got for w in words_of(g)}
            for line in e["text"]:
                missing = [w for w in words_of(line) if w not in have]
                whole = " ".join(line.split()) in [" ".join(g.split()) for g in got]
                check(name, f'text "{line}"', not missing, "whole line" if whole else (f"missing {missing}" if missing else "every word (line split)"))
        if "country" in e:
            pl = [n for n, _ in tags(it["id"], ("place",))]
            check(name, f'place {e["country"]}', e["country"] in pl, ", ".join(pl))
            check(name, f'city {e["city"]}', any(e["city"].lower() in p.lower() for p in pl), ", ".join(pl))
        if "year" in e:
            y = datetime.fromtimestamp(it["taken"] / 1000).year if it["taken"] else None
            check(name, f'date {e["year"]}', str(y) == e["year"], str(y))
        if "same_as" in e and e["same_as"] in items:
            a = {n for n, _ in tags(it["id"], ("ai",))}
            b = {n for n, _ in tags(items[e["same_as"]]["id"], ("ai",))}
            check(name, f'same AI tags as {e["same_as"]}', a == b, "" if a == b else f"only here {sorted(a - b)}, only there {sorted(b - a)}")
        if "min_faces" in e:
            n = len(persons(it["id"]))
            check(name, f'at least {e["min_faces"]} faces found', n >= e["min_faces"], str(n))
            mine = set(persons(it["id"]))
            for s in e.get("same_people_as", []):
                theirs = set(persons(items[s]["id"])) if s in items else set()
                check(name, f"person in {s} recognised", theirs & mine, f"{theirs} vs {mine}")
        if e.get("ok"):
            check(name, "no crash, analysed", it["ai"] == 1)
    return out


def searches():
    spec = json.loads((ROOT / "photos" / "results" / "searches.json").read_text())
    adb("logcat", "-c")
    for mode, q, _ in spec:
        adb("shell", f"am broadcast -n {PKG}/app.tags.DebugSearch -a app.tags.DEBUG_SEARCH --es q {shlex.quote(q)}"
            + (" --ez meaning true" if mode == "meaning" else ""))
        time.sleep(0.4 if mode == "words" else 1.5)
    time.sleep(3)
    log = adb("logcat", "-d", "-s", "TagsCheck", text=True).stdout
    got = {}
    for line in log.splitlines():
        m = re.search(r'TagsCheck: (words|meaning) "(.*?)"(?: near=\w+)? -> (.*)$', line)
        if m:
            raw = re.sub(r" \(\d+\)$", "", m.group(3))
            files = [x.strip().rsplit(" ", 1)[0] if m.group(1) == "meaning" else x.strip() for x in raw.split(",") if x.strip()]
            got[(m.group(1), m.group(2))] = (files, m.group(3))
    out = []
    for mode, q, want in spec:
        files, raw = got.get((mode, q), (None, "no answer"))
        if files is None:
            ok = False
        elif mode == "words":  # every expected photo found; an empty list means "finds nothing"
            ok = all(w in files for w in want) and (len(want) > 0 or len(files) == 0)
        else:  # the best match is one of the right photos
            ok = bool(files) and files[0] in want
        out.append(dict(ok=bool(ok), mode=mode, query=q, expected=want, got=raw[:200]))
    return out


def push():
    """Put every check picture where the phone's media index will find it."""
    exp = json.loads((ROOT / "photos" / "test-set" / "expected.json").read_text())
    folders = {"DCIM/Camera": [ROOT / "site" / "demo" / "photos"], "Pictures/Faces": [ROOT / "site" / "demo" / "faces"]}
    for folder in {"DCIM/Camera", "Pictures/Faces", *(v["folder"] for v in exp.values())}:
        adb("shell", f"mkdir -p /sdcard/{folder}")
    for folder, dirs in folders.items():
        for d in dirs:
            adb("push", f"{d}/.", f"/sdcard/{folder}/")
    for name, v in exp.items():
        adb("push", str(ROOT / "photos" / "test-set" / name), f"/sdcard/{v['folder']}/{name}")
    sdk = int(adb("shell", "getprop ro.build.version.sdk").stdout.strip() or 0)
    if sdk >= 30:
        adb("shell", "content call --uri content://media --method scan_volume --arg external_primary")
    else:  # Android 10: one file at a time
        adb("shell", 'for f in $(find /sdcard/DCIM /sdcard/Pictures /sdcard/Download -type f); do '
                     'am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d "file://$f" >/dev/null; done')
    print(f"pushed; let Tags index them, then run this again without --push")


def media(kind):
    """{display name: relative path} of the phone's images or videos."""
    out = adb("shell", f"content query --uri content://media/external/{kind}/media --projection _display_name:relative_path").stdout.decode()
    return dict(re.findall(r"_display_name=(.*?), relative_path=(.*)", out))


def run_edit(extras, want):
    """Ask DebugEdit for an edit, wait for its log line, return the saved file's name."""
    adb("logcat", "-c")
    adb("shell", "am broadcast -f 32 -a app.tags.DEBUG_EDIT -p " + PKG + " " + " ".join(extras))  # -f 32: even if not opened since install
    for _ in range(120):
        time.sleep(2)
        log = adb("logcat", "-d", "-s", "TagsCheck:*").stdout.decode()
        m = re.search(rf"edit {want} -> (.*)", log)
        if m:
            return m.group(1).strip()
        if "edit failed" in log:
            raise RuntimeError(log.strip().splitlines()[-1])
    raise TimeoutError(f"no {want} edit after 4 minutes")


def edits():
    """The photo and video editors on known pictures, checked from the files they save."""
    with tempfile.TemporaryDirectory() as t:
        db = Path(t) / "tags.db"
        pull_db(db)
        uri = dict(sqlite3.connect(db).execute("select name, uri from items"))
        res = []

        def check(name, ok, got):
            res.append(dict(check=name, ok=bool(ok), got=got))

        # Photo: Auto, a quarter turn, a square crop, Warm.
        saved = run_edit(["--es", "photo", uri["place_paris.jpg"]], "photo")
        folder = media("images").get(saved, "")
        local = Path(t) / "photo.jpg"
        local.write_bytes(adb("shell", f"cat {shlex.quote('/sdcard/' + folder + saved)}").stdout)
        check("photo saved beside the original", re.fullmatch(r"place_paris \(edited\)( \(\d+\))?\.jpg", saved) and folder == "DCIM/Camera/", f"{folder}{saved}")
        try:
            from PIL import Image
            im = Image.open(local)
            exif = im.getexif()
            check("photo cropped square", im.width == im.height, f"{im.width}x{im.height}")
            check("photo keeps its date", bool(exif.get_ifd(0x8769).get(0x9003) or exif.get(0x0132)), str(exif.get_ifd(0x8769).get(0x9003)))
            check("photo keeps its place", bool(exif.get_ifd(0x8825)), "GPS" if exif.get_ifd(0x8825) else "none")
        except ImportError:
            check("photo checked (needs Pillow)", False, "pip install pillow")

        # Video: the dog video at 2x, then the Paris photo for 3 s, Vintage, 9:16.
        saved = run_edit(["--es", "video", uri["clip_dog_sea.mp4"] + "," + uri["place_paris.jpg"], "--es", "filter", "vintage",
                          "--es", "aspect", "9:16", "--ef", "speed", "2"], "video")
        name = saved.split(" ")[0] if saved.startswith("clip_dog_sea") else saved
        name = re.match(r"(.*?\.mp4)", saved).group(1)
        folder = media("video").get(name, "")
        local = Path(t) / "video.mp4"
        local.write_bytes(adb("shell", f"cat {shlex.quote('/sdcard/' + folder + name)}").stdout)
        check("video saved beside the original", re.fullmatch(r"clip_dog_sea \(edited\)( \(\d+\))?\.mp4", name) and folder == "DCIM/Camera/", f"{folder}{name}")
        probe = ROOT / "assets" / "bin" / "ffprobe"
        if probe.exists():
            j = json.loads(subprocess.run([str(probe), "-v", "error", "-show_streams", "-show_format", "-of", "json", str(local)],
                                          capture_output=True).stdout)
            v = next(x for x in j["streams"] if x["codec_type"] == "video")
            w, h = v["width"], v["height"]
            rot = next((abs(int(d.get("rotation", 0))) for d in v.get("side_data_list", []) if "rotation" in d), 0)
            if rot in (90, 270):
                w, h = h, w
            length = float(j["format"]["duration"])
            check("video is 9:16, upright", (w, h) == (480, 854), f"{w}x{h}")
            check("video is 3 s of clip at 2x plus 3 s of photo", abs(length - 6.0) < 0.15, f"{length:.2f} s")
            check("video has sound", any(x["codec_type"] == "audio" for x in j["streams"]), [x["codec_name"] for x in j["streams"]])
        else:
            check("video checked (needs assets/bin/ffprobe from setup.sh)", False, "")
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "editor_checks.json").write_text(json.dumps(res, indent=1, ensure_ascii=False))
    for r in res:
        print("ok  " if r["ok"] else "FAIL", r["check"], "-", r["got"])
    sys.exit(0 if all(r["ok"] for r in res) else 1)


def main():
    global OUT
    if "--out" in sys.argv:  # e.g. to keep another Android version's results apart
        OUT = Path(sys.argv[sys.argv.index("--out") + 1])
    OUT.mkdir(parents=True, exist_ok=True)
    if "--push" in sys.argv:
        return push()
    if "--edits" in sys.argv:
        return edits()
    with tempfile.TemporaryDirectory() as t:
        db = Path(t) / "tags.db"
        pull_db(db)
        p = pictures(sqlite3.connect(db))
    s = searches()
    (OUT / "picture_checks.json").write_text(json.dumps(p, indent=1, ensure_ascii=False))
    (OUT / "search_checks.json").write_text(json.dumps(s, indent=1, ensure_ascii=False))
    for r in p + s:
        if not r["ok"]:
            print("FAIL", r)
    print(f'pictures {sum(r["ok"] for r in p)}/{len(p)}, searches {sum(r["ok"] for r in s)}/{len(s)}')
    sys.exit(0 if all(r["ok"] for r in p + s) else 1)


if __name__ == "__main__":
    main()
