#!/usr/bin/env python3
"""Compare local desktop and Android test libraries on the same named fixtures.

Run scripts/android_check.py --push on a test emulator. Index the contents of
site/demo/photos, site/demo/faces and the files listed in photos/test-set/expected.json
on desktop. Then run python3 scripts/index_parity.py PATH/TO/library.sqlite3
(with the debug emulator attached) or add --android PATH/TO/tags.db.
"""
import argparse
import json
import sqlite3
import tempfile
from pathlib import Path

from android_check import ROOT, pictures, pull_db


def desktop(db):
    # Reuse the known-answer checks without changing either library.
    db.create_function("basename", 1, lambda path: path.replace(chr(92), "/").split("/")[-1])
    db.executescript("""
    CREATE TEMP VIEW items AS
      SELECT a.hash AS id, basename(l.path) AS name,
             CASE ai_state WHEN 'done' THEN 1 WHEN 'error' THEN 2 ELSE 0 END AS ai,
             ai_error AS error, CASE WHEN date_source LIKE 'exif%' THEN
               unixepoch(capture_ts,'unixepoch','utc') ELSE capture_ts END*1000 AS taken
      FROM assets a JOIN locations l ON l.hash=a.hash WHERE l.present=1;
    CREATE TEMP VIEW tags AS SELECT hash AS item,name,source FROM main.tags;
    CREATE TEMP VIEW faces AS SELECT hash AS item,person_id AS person FROM main.faces;
    CREATE TEMP VIEW ocr AS SELECT hash AS item,text FROM main.ocr;
    """)


def values(db):
    result = {}
    for key, name, ai in db.execute("SELECT id,name,ai FROM items"):
        if name in result:
            raise ValueError(f"Ambiguous fixture name: {name}")
        if ai != 1:
            continue
        tags = sorted(r[0] for r in db.execute(
            "SELECT name FROM tags WHERE item=? AND source='ai' AND name!='no detected faces'", (key,)))
        faces = db.execute("SELECT count(*) FROM faces WHERE item=?", (key,)).fetchone()[0]
        text = db.execute("SELECT text FROM ocr WHERE item=?", (key,)).fetchone()
        result[name] = dict(tags=tags, faces=faces, text=" ".join(text[0].lower().split()) if text else None)
    return result


def compare(pc, phone):
    desktop(pc)
    answers = {"desktop": pictures(pc), "android": pictures(phone)}
    sides = [values(pc), values(phone)]
    fixture = ROOT / "photos" / "test-set" / "expected.json"
    expected = {name for name, case in json.loads(fixture.read_text()).items() if not case.get("broken")}
    for folder in ("photos", "faces"):
        expected.update(p.name for p in (ROOT / "site" / "demo" / folder).glob("*")
                        if p.suffix.lower() in {".png", ".jpg", ".jpeg", ".webp"})
    shared = sorted(expected.intersection(*sides))
    report = {"shared": len(shared), "missing": sorted(expected.difference(shared))}
    for label, checks in answers.items():
        report[label] = dict(total=len(checks), failures=[r for r in checks if not r["ok"]])
    for field in ("tags", "faces", "text"):
        diff = {}
        for name in shared:
            a, b = [side[name][field] for side in sides]
            if a != b:
                diff[name] = {"desktop": a, "android": b}
        report[field] = diff
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("desktop", type=Path)
    parser.add_argument("--android", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as t:
        path = args.android or Path(t) / "tags.db"
        if not args.android:
            pull_db(path)
        def connect(p):
            return sqlite3.connect(p.resolve().as_uri() + "?mode=ro", uri=True)
        with connect(args.desktop) as pc, connect(path) as phone:
            report = compare(pc, phone)
    args.out.write_text(json.dumps(report, indent=2, ensure_ascii=False))
    print("Shared", report["shared"], "missing", len(report["missing"]))
    for key in ("desktop", "android"):
        n = report[key]["total"]
        print(key, n - len(report[key]["failures"]), "of", n, "known answers")
    for key in ("tags", "faces", "text"):
        print(key, len(report[key]), "differences")
    if report["missing"] or any(report[k]["failures"] for k in ("desktop", "android")):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
