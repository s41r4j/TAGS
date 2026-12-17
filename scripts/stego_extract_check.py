#!/usr/bin/env python3
"""Checks that what the hidden-content detector extracts is what was hidden.

Runs the tags-stego `extract_check` example over the test set made by
scripts/stego_test_set.py, then compares each extracted file with the payload the generator
put in: the ZIP (it must open and hold the message), the message text, or the random bytes.

    python3 scripts/stego_extract_check.py   # needs photos/test-set/stego (make it first)
"""
import importlib.util, io, json, subprocess, sys, tempfile, zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SET = ROOT / "photos" / "test-set" / "stego"

spec = importlib.util.spec_from_file_location("gen", ROOT / "scripts" / "stego_test_set.py")
gen = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gen)
TEXT = gen.TEXT
ZIP = gen.zip_bytes()
# The random payloads, made again with the generator's own seeds.
RANDOM = {
    "container/exif_usercomment.jpg": bytes(gen.message(6000, 5)),
    "container/private_chunk.png": bytes(gen.message(20000, 6)),
    "container/text_hex.png": bytes(gen.message(3000, 7)),
}


def standalone_zip(b):
    """The files in a ZIP whose offsets are its own (not counted from a larger file), else None."""
    import struct
    e = b.rfind(b"PK\x05\x06")
    if e < 0:
        return None
    size, off = struct.unpack("<II", b[e + 12:e + 20])
    if off + size != e:
        return None
    with zipfile.ZipFile(io.BytesIO(b)) as z:
        return {n: z.read(n) for n in z.namelist()}


def holds_message(b):
    if b[:2] == b"PK":
        try:
            with zipfile.ZipFile(io.BytesIO(b)) as z:
                return z.read("plans.txt") == TEXT
        except Exception:
            return False
    return TEXT in b


def main():
    if not (SET / "expected.json").exists():
        sys.exit("make the test set first: python3 scripts/stego_test_set.py")
    with tempfile.TemporaryDirectory() as out:
        run = subprocess.run(["cargo", "run", "-q", "-p", "tags-stego", "--release", "--example", "extract_check", "--", str(SET), out],
                             cwd=ROOT, capture_output=True, text=True, check=True)
        rows = [json.loads(l) for l in run.stdout.splitlines() if l.strip()]
        fails = 0
        for r in rows:
            files = [x for x in r["extracted"] if "file" in x]
            blobs = {x["file"]: (Path(out) / x["file"]).read_bytes() for x in files}
            want = RANDOM.get(r["file"])
            if want is not None:
                ok = any(want in b for b in blobs.values())
                what = f"the {len(want)} hidden bytes"
            elif r["method"] == "polyglot":
                # The ZIP inside the picture, cut out, must open on its own (offsets its own).
                ok = any(standalone_zip(b) == {"readme.txt": b"polyglot"} for b in blobs.values())
                what = "the ZIP, standing alone"
            else:
                ok = any(holds_message(b) for b in blobs.values())
                what = "the message" + (" in a ZIP that opens" if any(b[:2] == b"PK" for b in blobs.values()) else "")
            fails += not ok
            sizes = ", ".join(f'{x["ext"]} {x["bytes"]} B' for x in files) or "nothing"
            errs = "; ".join(x["error"] for x in r["extracted"] if "error" in x)
            print(f'{"ok  " if ok else "FAIL"} {r["file"]:<44} {what}: {sizes}{" (" + errs + ")" if errs else ""}')
        print(f"{len(rows) - fails} of {len(rows)} extracted intact")
        sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
