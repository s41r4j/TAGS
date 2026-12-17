#!/usr/bin/env python3
"""Makes the hidden-content test set: clean pictures and the same pictures with data hidden
in them by known methods at known payloads, and writes expected.json listing what each one
holds. Everything is generated from the project's own demo photos and screenshots, with a
fixed seed, so the set is the same on every machine and isn't stored in git.

    python3 -m pip install numpy pillow jpeglib conseal
    python3 scripts/stego_test_set.py            # → photos/test-set/stego/
    cargo run -p tags-stego --release --example eval -- photos/test-set/stego

The embedders are used for testing only; none of them ships with Tags.

- JPEG (the coefficients of each demo photo, its own quantisation tables kept):
  JSteg (written here, as lukechampine/jsteg and the original jsteg do it: sequential, in
  file order, skipping 0 and 1), F5 and nsF5, J-UNIWARD and UERD (from conseal, by Beneš
  et al.), at 0.05, 0.1, 0.2 and 0.4 bits per non-zero AC coefficient.
- PNG (the demo photos downscaled to 640 px, which removes JPEG traces): LSB replacement
  in sequence and at random places, and LSB matching (±1), at 0.05, 0.1, 0.2 and 0.4 bits
  per sample; and real messages written by the conventions of common tools (Stegano's
  "length:text", zsteg-readable plain text, a 32-bit length header).
- Containers and metadata: an appended ZIP, a PNG private chunk, a JPEG that is also a ZIP,
  EXIF and XMP payloads, an MKV attachment, an MP4 with data no track refers to, and a WAV
  with LSB-hidden audio.
- Clean only: the PNG screenshots in photos/screenshots and site/assets (flat graphics, the
  usual cause of false alarms) and the demo photos re-saved at several qualities.
"""
import io, json, os, pathlib, random, struct, subprocess, sys, zipfile, zlib

import numpy as np
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parent.parent
ARGS = [a for a in sys.argv[1:] if not a.startswith("--")]
ONLY = [a[2:] for a in sys.argv[1:] if a.startswith("--")]  # e.g. --containers: remake one group
OUT = (pathlib.Path(ARGS[0]) if ARGS else ROOT / "photos/test-set/stego").resolve()
PAYLOADS = [0.05, 0.1, 0.2, 0.4]
PER_METHOD = 24  # covers per method and payload
SEED = 2026

try:
    import jpeglib
    import conseal as cl
except ImportError:
    sys.exit("Needs: python3 -m pip install numpy pillow jpeglib conseal")

rng = random.Random(SEED)
demo = sorted((ROOT / "site/demo/photos").glob("*.jpg"), key=lambda p: int(p.stem))
# Screenshots and graphics: app screenshots (saved as JPEG, decoded to PNG here: flat areas
# and sharp edges) and the site's own PNGs.
shots = sorted((ROOT / "photos/screenshots").glob("*.*")) + sorted((ROOT / "site/assets/img").rglob("*.png")) + sorted((ROOT / "site/assets/img/app").glob("*.jpg"))
expected = []


def add(path, kind, method="", payload=0.0, note=""):
    expected.append({"file": str(path.relative_to(OUT)), "hidden": kind == "stego", "group": group_of(path),
                     "method": method, "payload": payload, "note": note})


def group_of(p):
    return p.parent.name


def message(n_bytes, seed):
    # Encrypted-looking payload: what real tools embed after their own encryption.
    return np.random.default_rng(seed).integers(0, 256, n_bytes, dtype=np.uint8)


def bits_of(b):
    return np.unpackbits(np.frombuffer(bytes(b), dtype=np.uint8))


# ---------- JPEG ----------
def nzac(y):
    ac = y.copy().reshape(-1, 64)
    ac[:, 0] = 0
    return int(np.count_nonzero(ac))


def jsteg(im, rate, seed):
    """Sequential LSB replacement over coefficients ≠ 0, 1 in MCU order (all components)."""
    comps = [im.Y] + ([im.Cb, im.Cr] if im.Cb is not None else [])
    n_bits = int(rate * sum(nzac(c) for c in comps))
    bits = np.random.default_rng(seed).integers(0, 2, n_bits)
    # File order for 4:2:0 / 4:4:4: one MCU holds the luma blocks then one Cb and one Cr.
    hs = [round(im.Y.shape[1] / im.Cb.shape[1]), round(im.Y.shape[0] / im.Cb.shape[0])] if im.Cb is not None else [1, 1]
    k = 0
    zz = [0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63]
    flat = [c.reshape(c.shape[0], c.shape[1], 64) for c in comps]
    mcu_h, mcu_w = (comps[1].shape[0], comps[1].shape[1]) if len(comps) > 1 else (comps[0].shape[0], comps[0].shape[1])
    def blocks():
        for my in range(mcu_h):
            for mx in range(mcu_w):
                if len(comps) == 1:
                    yield flat[0][my, mx]
                    continue
                for v in range(hs[1]):
                    for h in range(hs[0]):
                        by, bx = my * hs[1] + v, mx * hs[0] + h
                        if by < flat[0].shape[0] and bx < flat[0].shape[1]:
                            yield flat[0][by, bx]
                yield flat[1][my, mx]
                yield flat[2][my, mx]
    for blk in blocks():
        for z in zz[1:]:
            v = int(blk[z])
            if v in (0, 1):
                continue
            if k >= n_bits:
                break
            # Replace the lowest bit in two's complement: −1 ↔ −2, 2 ↔ 3, …
            nv = (v & ~1) | int(bits[k])
            if nv not in (0, 1):
                blk[z] = nv
            k += 1
        if k >= n_bits:
            break
    im.Y = flat[0].reshape(im.Y.shape)
    if len(comps) > 1:
        im.Cb = flat[1].reshape(im.Cb.shape)
        im.Cr = flat[2].reshape(im.Cr.shape)
    return im


def jpeg_set():
    d = OUT / "jpeg"
    d.mkdir(parents=True, exist_ok=True)
    covers = demo[:]
    for p in covers:
        q = d / f"clean_{p.stem}.jpg"
        q.write_bytes(p.read_bytes())
        add(q, "clean", note="demo photo as downloaded")
    # The covers exactly as the embedders write them (read and written back unchanged).
    for p in covers:
        q = d / f"clean_{p.stem}_rewritten.jpg"
        jpeglib.read_dct(str(p)).write_dct(str(q))
        add(q, "clean", note="coefficients written back unchanged")
    # Re-saved copies: double compression is a known source of false alarms for calibration.
    for p in covers[:24]:
        for quality in (75, 92):
            q = d / f"clean_{p.stem}_resaved{quality}.jpg"
            Image.open(p).convert("RGB").save(q, quality=quality)
            add(q, "clean", note=f"re-saved at quality {quality}")
    methods = {
        "jsteg": lambda im, a, s: jsteg(im, a, s),
        "f5": lambda im, a, s: set_y(im, cl.F5.simulate_single_channel(y0=im.Y, alpha=a, seed=s)),
        "nsf5": lambda im, a, s: set_y(im, cl.nsF5.simulate_single_channel(y0=im.Y, alpha=a, seed=s)),
        "uerd": lambda im, a, s: set_y(im, cl.uerd.simulate_single_channel(y0=im.Y, qt=im.qt[0], alpha=a, seed=s)),
        "juniward": lambda im, a, s: set_y(im, cl.juniward.simulate_single_channel(x0=luma(im), y0=im.Y, qt=im.qt[0], alpha=a, seed=s)),
    }
    for name, fn in methods.items():
        for a in PAYLOADS:
            for i, p in enumerate(rng.sample(covers, PER_METHOD)):
                im = jpeglib.read_dct(str(p))
                im = fn(im, a, SEED + i)
                q = d / f"{name}_{a}_{p.stem}.jpg"
                im.write_dct(str(q))
                add(q, "stego", name, a)
        print(f"jpeg {name} done", flush=True)


def set_y(im, y):
    im.Y = y
    return im


def luma(im):
    # Decompress Y the plain way: dequantise and inverse DCT.
    from scipy.fft import idctn
    q = im.qt[0]
    y = im.Y.astype(np.float64) * q
    blocks = idctn(y, axes=(2, 3), norm="ortho") + 128
    return np.clip(np.round(blocks.transpose(0, 2, 1, 3).reshape(y.shape[0] * 8, y.shape[1] * 8)), 0, 255).astype(np.uint8)


# ---------- PNG ----------
def small_pngs():
    covers = []
    for p in demo:
        im = Image.open(p).convert("RGB")
        im.thumbnail((640, 640), Image.LANCZOS)
        covers.append((p.stem, np.asarray(im).copy()))
    return covers


def lsb_seq(x, rate, seed):
    y = x.reshape(-1).copy()
    n = int(rate * y.size)
    y[:n] = (y[:n] & 0xFE) | np.random.default_rng(seed).integers(0, 2, n, dtype=np.uint8)
    return y.reshape(x.shape)


def lsb_rand(x, rate, seed):
    y = x.reshape(-1).copy()
    r = np.random.default_rng(seed)
    idx = r.choice(y.size, int(rate * y.size), replace=False)
    y[idx] = (y[idx] & 0xFE) | r.integers(0, 2, idx.size, dtype=np.uint8)
    return y.reshape(x.shape)


def lsbm(x, rate, seed):
    y = x.reshape(-1).astype(np.int16)
    r = np.random.default_rng(seed)
    idx = r.choice(y.size, int(rate * y.size), replace=False)
    bits = r.integers(0, 2, idx.size)
    change = (y[idx] & 1) != bits
    step = np.where(r.integers(0, 2, idx.size) == 1, 1, -1)
    step = np.where(y[idx] == 0, 1, np.where(y[idx] == 255, -1, step))
    y[idx] = np.where(change, y[idx] + step, y[idx])
    return y.astype(np.uint8).reshape(x.shape)


def write_bits_lsb(x, data, channels="rgb"):
    """Writes bytes into the LSBs, MSB first, pixel by pixel, in the given channel order."""
    y = x.copy()
    order = ["rgb".index(c) for c in channels]
    flat = y.reshape(-1, 3)[:, order].reshape(-1)
    b = bits_of(data)
    flat[: b.size] = (flat[: b.size] & 0xFE) | b
    out = y.reshape(-1, 3)
    out[:, order] = flat.reshape(-1, len(order))
    return y


TEXT = (b"Meet at the old harbour at nine. Bring the second key and the map from the blue folder. "
        b"Don't use the phone; they're listening. " * 3)


def png_set():
    d = OUT / "png"
    d.mkdir(parents=True, exist_ok=True)
    covers = small_pngs()
    for stem, x in covers:
        q = d / f"clean_{stem}.png"
        Image.fromarray(x).save(q)
        add(q, "clean", note="demo photo downscaled to 640 px")
    for p in shots:
        q = d / f"clean_shot_{p.parent.name}_{p.stem}.png"
        im = Image.open(p)
        if im.mode not in ("RGB", "RGBA", "L", "P"):
            im = im.convert("RGB")
        im.save(q)
        add(q, "clean", note="screenshot or graphic")
    for name, fn in {"lsb_seq": lsb_seq, "lsb_rand": lsb_rand, "lsbm": lsbm}.items():
        for a in PAYLOADS:
            for i, (stem, x) in enumerate(rng.sample(covers, PER_METHOD)):
                q = d / f"{name}_{a}_{stem}.png"
                Image.fromarray(fn(x, a, SEED + i)).save(q)
                add(q, "stego", name, a)
        print(f"png {name} done", flush=True)
    # Messages in the formats of common tools, for trial extraction.
    for i, (stem, x) in enumerate(rng.sample(covers, 8)):
        kinds = [
            ("stegano", f"{len(TEXT)}:".encode() + TEXT, "rgb"),
            ("plaintext", TEXT, "rgb"),
            ("len32", struct.pack(">I", len(TEXT)) + TEXT, "rgb"),
            ("zip_bgr", zip_bytes(), "bgr"),
        ]
        kind, data, ch = kinds[i % len(kinds)]
        q = d / f"message_{kind}_{stem}.png"
        Image.fromarray(write_bits_lsb(x, data, ch)).save(q)
        add(q, "stego", "message_" + kind, round(len(data) * 8 / x.size, 4))


def zip_bytes():
    b = io.BytesIO()
    with zipfile.ZipFile(b, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("plans.txt", TEXT.decode())
    return b.getvalue()


# ---------- containers and metadata ----------
def png_chunk(typ, data):
    return struct.pack(">I", len(data)) + typ + data + struct.pack(">I", zlib.crc32(typ + data) & 0xFFFFFFFF)


def containers():
    d = OUT / "container"
    d.mkdir(parents=True, exist_ok=True)
    base = demo[0].read_bytes()
    z = zip_bytes()
    def w(name, b):
        (d / name).write_bytes(b)
        return d / name
    add(w("appended_zip.jpg", base + z), "stego", "appended", len(z))
    # A JPEG that is also a ZIP: the archive's offsets count from the file's start.
    poly = io.BytesIO()
    poly.write(base)
    with zipfile.ZipFile(poly, "a") as zz:
        zz.writestr("readme.txt", "polyglot")
    add(w("polyglot_zip.jpg", poly.getvalue()), "stego", "polyglot", 0)
    # Comment segment carrying base64 of a ZIP.
    import base64
    b64 = base64.b64encode(z)
    com = b"\xff\xfe" + struct.pack(">H", len(b64) + 2) + b64
    add(w("comment_base64.jpg", base[:2] + com + base[2:]), "stego", "metadata", len(z))
    # XMP with a base64 blob.
    xmp = b'http://ns.adobe.com/xap/1.0/\0<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:my="http://example.com/"><my:blob>' + b64 + b"</my:blob></rdf:Description></rdf:RDF></x:xmpmeta>"
    app1 = b"\xff\xe1" + struct.pack(">H", len(xmp) + 2) + xmp
    add(w("xmp_base64.jpg", base[:2] + app1 + base[2:]), "stego", "metadata", len(z))
    # EXIF UserComment with 6 KB of random bytes.
    payload = bytes(message(6000, 5))
    add(w("exif_usercomment.jpg", base[:2] + exif_with_comment(payload) + base[2:]), "stego", "metadata", len(payload))
    # PNG private chunk and a text chunk of hex.
    png = (OUT / "png" / f"clean_{demo[1].stem}.png").read_bytes()
    iend = png.rfind(b"IEND") - 4
    add(w("private_chunk.png", png[:iend] + png_chunk(b"stEg", bytes(message(20000, 6))) + png[iend:]), "stego", "chunk", 20000)
    hexed = b"Comment\0" + bytes(message(3000, 7)).hex().encode()
    add(w("text_hex.png", png[:iend] + png_chunk(b"tEXt", hexed) + png[iend:]), "stego", "metadata", 3000)
    # Clean controls with the same structure.
    add(w("clean_comment.jpg", base[:2] + b"\xff\xfe\x00\x1aCreated with GIMP 2.10" + b"\0" * 2 + base[2:]), "clean", note="ordinary comment")
    # Video: ffmpeg is needed for these.
    ff = os.environ.get("FFMPEG") or str(ROOT / "assets/bin/ffmpeg")
    clip = ROOT / "photos/test-set/clip_dog_sea.mp4"
    if pathlib.Path(ff).exists() and clip.exists():
        att = d / "secret.zip"
        att.write_bytes(z)
        mkv = d / "attachment.mkv"
        subprocess.run([ff, "-v", "error", "-y", "-i", str(clip), "-c", "copy", "-attach", str(att), "-metadata:s:t", "mimetype=application/zip", str(mkv)], check=True)
        att.unlink()
        add(mkv, "stego", "attachment", len(z))
        clean_mkv = d / "clean_remux.mkv"
        subprocess.run([ff, "-v", "error", "-y", "-i", str(clip), "-c", "copy", str(clean_mkv)], check=True)
        add(clean_mkv, "clean", note="plain remux")
        clean_mp4 = d / "clean_clip.mp4"
        clean_mp4.write_bytes(clip.read_bytes())
        add(clean_mp4, "clean", note="phone-style clip")
        add(w("mdat_gap.mp4", mdat_gap(clip.read_bytes(), z)), "stego", "unreferenced", len(z))
    # WAV: 3 s of a tone with noise; a copy with 40% of sample LSBs replaced.
    sr = 44100
    t = np.arange(sr * 3) / sr
    s = np.round(np.sin(2 * np.pi * 440 * t) * 6000 + np.sin(2 * np.pi * 97 * t) * 3000 + np.sin(2 * np.pi * 1630 * t) * 800 + np.random.default_rng(8).normal(0, 2, t.size)).astype(np.int16)
    add(w("clean_tone.wav", wav(s, sr)), "clean", note="tone with noise")
    s2 = s.copy()
    idx = np.random.default_rng(9).choice(s2.size, int(0.4 * s2.size), replace=False)
    s2[idx] = (s2[idx] & ~1) | np.random.default_rng(10).integers(0, 2, idx.size).astype(np.int16)
    add(w("lsb_tone.wav", wav(s2, sr)), "stego", "audio_lsb", 0.4)
    s3 = s.copy()
    data = struct.pack(">I", len(TEXT)) + TEXT
    b = bits_of(data)
    s3[: b.size] = (s3[: b.size] & ~1) | b.astype(np.int16)
    add(w("message_tone.wav", wav(s3, sr)), "stego", "audio_message", len(TEXT))


def wav(s, sr):
    data = s.tobytes()
    fmt = struct.pack("<HHIIHH", 1, 1, sr, sr * 2, 2, 16)
    return b"RIFF" + struct.pack("<I", 36 + len(data)) + b"WAVEfmt " + struct.pack("<I", 16) + fmt + b"data" + struct.pack("<I", len(data)) + data


def exif_with_comment(payload):
    # TIFF: IFD0 with an Exif pointer; Exif IFD with UserComment (undefined, "ASCII\0\0\0" prefix).
    uc = b"\0\0\0\0\0\0\0\0" + payload
    ifd0 = struct.pack("<H", 1) + struct.pack("<HHII", 0x8769, 4, 1, 26) + struct.pack("<I", 0)
    exif_ifd = struct.pack("<H", 1) + struct.pack("<HHII", 0x9286, 7, len(uc), 44) + struct.pack("<I", 0)
    tiff = b"II*\0" + struct.pack("<I", 8) + ifd0 + exif_ifd + uc
    body = b"Exif\0\0" + tiff
    return b"\xff\xe1" + struct.pack(">H", len(body) + 2) + body


def mdat_gap(mp4, extra):
    """Inserts `extra` at the start of mdat and moves every chunk offset past it, so the
    bytes sit inside mdat but no track refers to them."""
    b = bytearray(mp4)
    def boxes(start, end):
        i = start
        while i + 8 <= end:
            size, typ = struct.unpack(">I4s", b[i:i + 8])
            hdr = 8
            if size == 1:
                size = struct.unpack(">Q", b[i + 8:i + 16])[0]
                hdr = 16
            if size < 8:
                break
            yield i, size, typ, hdr
            i += size
    top = list(boxes(0, len(b)))
    mdat = next(x for x in top if x[2] == b"mdat")
    moov = next(x for x in top if x[2] == b"moov")
    shift = len(extra)
    def fix(start, end):
        for i, size, typ, hdr in boxes(start, end):
            if typ in (b"trak", b"mdia", b"minf", b"stbl"):
                fix(i + hdr, i + size)
            elif typ == b"stco":
                n = struct.unpack(">I", b[i + 12:i + 16])[0]
                for k in range(n):
                    o = i + 16 + 4 * k
                    v = struct.unpack(">I", b[o:o + 4])[0]
                    if v >= mdat[0]:
                        b[o:o + 4] = struct.pack(">I", v + shift)
            elif typ == b"co64":
                n = struct.unpack(">I", b[i + 12:i + 16])[0]
                for k in range(n):
                    o = i + 16 + 8 * k
                    v = struct.unpack(">Q", b[o:o + 8])[0]
                    if v >= mdat[0]:
                        b[o:o + 8] = struct.pack(">Q", v + shift)
    fix(moov[0] + 8, moov[0] + moov[1])
    i, size, typ, hdr = mdat
    assert hdr == 8
    b[i:i + 4] = struct.pack(">I", size + shift)
    return bytes(b[:i + 8]) + extra + bytes(b[i + 8:])


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    groups = {"png": png_set, "jpeg": jpeg_set, "container": containers}
    if ONLY:
        old = json.loads((OUT / "expected.json").read_text())["files"]
        expected.extend(e for e in old if e["group"] not in ONLY)
    for name, fn in groups.items():
        if not ONLY or name in ONLY:
            fn()
    (OUT / "expected.json").write_text(json.dumps({"seed": SEED, "files": expected}, indent=1))
    n = sum(1 for e in expected if e["hidden"])
    print(f"{len(expected)} files ({n} with hidden data) in {OUT}")


if __name__ == "__main__":
    main()
