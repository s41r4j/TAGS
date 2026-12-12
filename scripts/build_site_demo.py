#!/usr/bin/env python3
"""Build the data for the website's in-browser demo from a real Tags library.

The demo on the website shows what Tags itself found in a set of freely licensed photos:
nothing in it is written by hand. To rebuild it:

  1. Put the photos in a folder (the site uses Unsplash-licensed photos from picsum.photos,
     1600 pixels wide, https://picsum.photos/id/<id>/1600/<height>, saved as <picsum id>.jpg) and save picsum's list (https://picsum.photos/v2/list) as JSON.
  2. Index them with Tags into a separate library:
       tags --data /tmp/demo-lib scan /path/to/photos
       tags --data /tmp/demo-lib --hidden     # quit once `tags --data /tmp/demo-lib status` shows ai_pending 0
  3. python3 scripts/build_site_demo.py /tmp/demo-lib /path/to/photos picsum.json site/demo

Needs Pillow and numpy. Writes library.json, photos/, thumbs/ and faces/ into the output folder.
"""
import json
import os
import sqlite3
import sys

import numpy as np
from PIL import Image, ImageOps

LIB, PHOTOS, META, OUT = sys.argv[1:5]
# The version of Tags that made the library: the one in Cargo.toml, as the library is made with it.
VERSION = next(l.split('"')[1] for l in open(os.path.join(os.path.dirname(__file__), "..", "Cargo.toml")) if l.startswith("version"))
PHOTO_W, THUMB_W, FACE = 1400, 560, 160
# Curation, written down so nothing is hidden: photos left out of the demo (a walrus tagged
# "elephant", a husky tagged "bear", a pug and a ferris wheel taken for faces), faces a user would
# remove with "Not a face" (a puppet, a hand), and one face moved out of a wrong group ("Unmerge").
EXCLUDE = {"1084", "659", "1062", "639"}
# Face ids are those of the library the demo was last built from (Tags 0.0.4).
NOT_A_FACE = {2, 7}
UNMERGE = {12}
# Tags that describe the file rather than the picture are left out of the demo's tag lists.
SKIP = {"image", "jpeg", "under 1 MB", "HD", "Full HD", "4K", "landscape", "portrait", "square",
        "horizontal", "vertical", "no detected faces"}

meta = {m["id"]: m for m in json.load(open(META))}
db = sqlite3.connect(f"file:{os.path.join(LIB, 'library.sqlite3')}?mode=ro", uri=True)
rows = db.execute(
    "SELECT a.hash, l.path, a.width, a.height, a.colors, a.color, a.embedding "
    "FROM assets a JOIN locations l ON l.hash=a.hash AND l.present=1 WHERE a.kind='image'"
).fetchall()
for d in ("photos", "thumbs", "faces"):
    os.makedirs(os.path.join(OUT, d), exist_ok=True)

items, embs, by_hash = [], [], {}
for h, path, w, hgt, colors, color, emb in rows:
    pid = os.path.splitext(os.path.basename(path))[0]
    if pid in EXCLUDE:
        continue
    m = meta[pid]
    tags = {"ai": [], "scene": [], "detail": [], "color": []}
    for name, src, conf in db.execute(
        "SELECT name, source, confidence FROM tags WHERE hash=? ORDER BY confidence DESC, name", (h,)
    ):
        if src in tags and name not in SKIP:
            tags[src].append([name, round(conf, 2)])
    text = (db.execute("SELECT text FROM ocr WHERE hash=?", (h,)).fetchone() or [""])[0]
    it = {
        "id": pid,
        "file": m["url"].rstrip("/").rsplit("/", 1)[-1] + ".jpg",
        "w": w, "h": hgt,
        "author": m["author"], "source": m["url"],
        "palette": [c for c in (colors or "").split(",") if c],
        "colors": [c for c in (color or "").split(",") if c],
        "tags": tags,
        "text": text.strip(),
        "faces": [],
    }
    by_hash[h] = it
    items.append(it)
    embs.append(np.frombuffer(emb, dtype=np.int8).astype(np.float32) if emb else np.zeros(768, np.float32))

    im = ImageOps.exif_transpose(Image.open(path)).convert("RGB")
    for folder, width, q in (("photos", PHOTO_W, 80), ("thumbs", THUMB_W, 74)):
        r = im.resize((width, round(im.height * width / im.width)), Image.LANCZOS) if im.width > width else im
        r.save(os.path.join(OUT, folder, pid + ".jpg"), quality=q, optimize=True, progressive=True)

# Faces and the people Tags grouped them into.
people = {}
for fid, h, person, bbox in db.execute("SELECT id, hash, person_id, bbox FROM faces ORDER BY id"):
    it = by_hash.get(h)
    if not it or fid in NOT_A_FACE:
        continue
    if fid in UNMERGE:
        person = 1000 + fid
    x, y, bw, bh = json.loads(bbox)
    it["faces"].append({"person": person, "box": [round(v, 4) for v in (x, y, bw, bh)]})
    im = Image.open(os.path.join(PHOTOS, it["id"] + ".jpg")).convert("RGB")
    cx, cy, s = (x + bw / 2) * im.width, (y + bh / 2) * im.height, max(bw * im.width, bh * im.height) * 1.5
    crop = im.crop((int(cx - s / 2), int(cy - s / 2), int(cx + s / 2), int(cy + s / 2))).resize((FACE, FACE), Image.LANCZOS)
    name = f"{fid}.jpg"
    crop.save(os.path.join(OUT, "faces", name), quality=82)
    people.setdefault(person, []).append({"photo": it["id"], "face": name})

# "Looks similar": the same SigLIP 2 embeddings Tags uses, compared by cosine.
E = np.stack(embs)
E /= np.linalg.norm(E, axis=1, keepdims=True) + 1e-9
S = E @ E.T
for i, it in enumerate(items):
    order = [j for j in np.argsort(-S[i]) if j != i][:6]
    it["similar"] = [items[j]["id"] for j in order]

items.sort(key=lambda it: int(it["id"]))
out = {
    "generated_by": f"Tags {VERSION} (scripts/build_site_demo.py)",
    "items": items,
    "people": [{"id": k, "faces": v} for k, v in sorted(people.items(), key=lambda kv: -len(kv[1]))],
}
json.dump(out, open(os.path.join(OUT, "library.json"), "w"), separators=(",", ":"))
print(f"{len(items)} photos, {sum(len(v) for v in people.values())} faces, {len(people)} people")
