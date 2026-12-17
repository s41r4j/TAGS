#!/usr/bin/env python3
"""Build the Android app's bundled assets from the desktop's (run ./scripts/setup.sh first).

    python3 -m pip install onnx onnxruntime numpy pillow tokenizers==0.21.4
    python3 scripts/android_assets.py

Writes android/app/src/main/assets/ (not committed):

* models/*.ort: the same models the desktop runs (SigLIP 2 vision, YuNet, SFace, PP-OCRv6
  small detection and recognition) with their weights *stored* in 16 bits and turned back into
  32 bits as each layer runs (a Cast after each weight). The arithmetic stays 32-bit, so tags
  and faces match the desktop's; the APK carries half the bytes. They are saved in ONNX
  Runtime's own format, which the phone reads straight out of the memory-mapped APK: the
  weights are never copied into memory, and constant folding is off so they are not expanded
  to 32 bits up front either (that alone would cost the phone 400 MB). Each converted model is
  checked against the original on real pictures and the build stops if they disagree.
* vocab.json: LABELS, PEOPLE_DETAILS and PARENTS read from src/vocab.rs, plus each label's
  reference mean from labels.json.
* labels.bin: the label vectors from labels.json, unit length, float32 little-endian, in
  vocab.json order (labels, then people details).
* scene.json, ocr_dict.json, places.tsv: copied as they are.

And android/app/src/full/assets/meaning/ (the "full" APK only; `--no-meaning` skips it), for
search by meaning with SigLIP 2's text half, the partner of the image model:

* text.ort: the text model without its word table, which it takes as input instead (16-bit
  storage, 32-bit arithmetic, as above).
* words.bin: the word table (256,000 tokens × 768), 8-bit with a 16-bit scale for every 16
  numbers: 221 MB instead of 393 MB at 16 bits. The query vectors stay within cosine 0.999 of
  the desktop's 16-bit model, and the scores of real photos move by less than 0.004.
* tokenizer.bin: SigLIP 2's (Gemma's) tokenizer in a compact form the app reads quickly
  (src/main/java/app/tags/ai/Words.kt).
* tokens.json (in src/test/resources): words and their tokens from the reference tokenizer,
  which the app's unit tests compare with its own.
* models/cutout.ort: the editor's Remove background. Silueta (a smaller U²-Net, already 8-bit)
  from rembg, because the desktop's BiRefNet-lite needs about 7 GB of memory at its fixed
  1024 px; Silueta works at 320 px. Its masks overlap BiRefNet's by 0.94 to 0.98 on the demo
  photos.

The editor's Enhance (models/enhance.ort, both APKs) is the desktop's Real-ESRGAN General x4v3,
converted like the others.

The text model, tokenizer and Silueta are downloaded once (pinned, checked) to target/android-cache.
"""
import hashlib, json, pathlib, re, shutil, struct, sys, urllib.request

import numpy as np
import onnx
from onnx import TensorProto, helper, numpy_helper

ROOT = pathlib.Path(__file__).resolve().parents[1]
SRC = ROOT / "assets"
OUT = ROOT / "android" / "app" / "src" / "main" / "assets"
OUT_FULL = ROOT / "android" / "app" / "src" / "full" / "assets"
TESTS = ROOT / "android" / "app" / "src" / "test" / "resources"
CACHE = ROOT / "target" / "android-cache"
SIGLIP = "https://huggingface.co/onnx-community/siglip2-base-patch16-224-ONNX/resolve/dedd1e35000301332db9d8d769b3c0f9d5af72ad"
DOWNLOADS = {
    # The full-precision text model (the desktop downloads the 16-bit one, below, which serves
    # here as the reference the Android model is checked against).
    "siglip_text_model.onnx": (SIGLIP + "/onnx/text_model.onnx", "baf12d941beabafafb14f7b4adb38dc15be18681b964a84410ec53d9d65e6293"),
    "siglip_text_fp16.onnx": (SIGLIP + "/onnx/text_model_fp16.onnx", "711da56ada0a4aa11c7dd3320df741081a3cae4f0ae1b5e5c6d5b294738d0eb0"),
    "siglip_tokenizer.json": (SIGLIP + "/tokenizer.json", "cb9140fae3ac5122c972d37adf83e1248471a38147ad76f8215c8872c6fd8322"),
    # The editor's Remove background on the phone: Silueta, a smaller U²-Net (8-bit), as rembg
    # publishes it. The desktop's BiRefNet-lite needs about 7 GB of memory at its fixed 1024 px.
    "silueta.onnx": ("https://github.com/danielgatis/rembg/releases/download/v0.0.0/silueta.onnx", "75da6c8d2f8096ec743d071951be73b4a8bc7b3e51d9a6625d63644f90ffeedb"),
}
GROUP = 16  # numbers of the word table sharing one scale
SAMPLES = sorted((ROOT / "site" / "demo" / "photos").glob("*.jpg"))[:12]


def rust_strings(block):
    return re.findall(r'"((?:[^"\\]|\\.)*)"', block)


def vocab_rs():
    text = (ROOT / "src" / "vocab.rs").read_text()

    def array(name):
        m = re.search(r"pub const " + name + r": &\[&str\] = &\[(.*?)\n\];", text, re.S)
        if not m:
            sys.exit(f"vocab.rs: no {name}")
        return rust_strings(re.sub(r"//[^\n]*", "", m.group(1)))

    labels, details = array("LABELS"), array("PEOPLE_DETAILS")
    m = re.search(r"pub const PARENTS: .*? = &\[(.*?)\n\];", text, re.S)
    parents = []
    for p, kids in re.findall(r'\(\s*"([^"]+)"\s*,\s*&\[(.*?)\]\s*\)', re.sub(r"//[^\n]*", "", m.group(1)), re.S):
        parents.append([p, rust_strings(kids)])
    return labels, details, parents


def label_vectors(names):
    data = json.loads((SRC / "models" / "labels.json").read_text())["labels"]
    vecs, means = [], []
    for n in names:
        e = data.get(n) or sys.exit(f'labels.json has no "{n}"')
        v = np.asarray(e["v"], dtype=np.float32)
        vecs.append(v / max(np.linalg.norm(v), 1e-9))
        means.append(float(e.get("mean", 0.0)))
    return np.stack(vecs).astype("<f4"), means


def half_weights(src, dst, min_elems=256):
    """Store float32 weights as float16 with a Cast back to float32 (exact fp32 arithmetic)."""
    m = onnx.load(str(src), load_external_data=True)
    g = m.graph
    inputs = {i.name for i in g.input}
    casts, keep, converted = [], [], 0
    for init in g.initializer:
        a = numpy_helper.to_array(init)
        if init.data_type != TensorProto.FLOAT or a.size < min_elems or np.abs(a).max() > 60000:
            keep.append(init)
            continue
        h = numpy_helper.from_array(a.astype(np.float16), init.name + "__f16")
        keep.append(h)
        casts.append(helper.make_node("Cast", [h.name], [init.name], to=TensorProto.FLOAT, name=init.name + "__cast"))
        converted += 1
    del g.initializer[:]
    g.initializer.extend(keep)
    # Old exports list weights as graph inputs too, which stops ONNX Runtime from folding them
    # (and a Cast output can't also be an input): keep only the real inputs.
    weights = {i.name for i in keep} | {c.output[0] for c in casts}
    kept_inputs = [i for i in g.input if i.name not in weights]
    del g.input[:]
    g.input.extend(kept_inputs)
    nodes = list(g.node)
    del g.node[:]
    g.node.extend(casts + nodes)
    onnx.checker.check_model(m)
    onnx.save(m, str(dst))
    return converted, inputs


def to_ort(src, dst):
    """Save `src` in ONNX Runtime's format, with only the optimizations that keep the 16-bit
    weights as they are (no constant folding) and nothing specific to this computer's CPU."""
    import onnxruntime as ort

    o = ort.SessionOptions()
    o.log_severity_level = 3
    o.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_BASIC
    o.add_session_config_entry("optimization.disable_specified_optimizers", "ConstantFolding")
    o.add_session_config_entry("session.save_model_format", "ORT")
    o.optimized_model_filepath = str(dst)
    ort.InferenceSession(str(src), o, providers=["CPUExecutionProvider"])


def picture(path, w, h, bgr=False, norm=True):
    from PIL import Image

    im = Image.open(path).convert("RGB").resize((w, h), Image.BILINEAR)
    a = np.asarray(im, dtype=np.float32)
    if bgr:
        a = a[..., ::-1]
    if norm:
        a = a / 127.5 - 1.0
    return a.transpose(2, 0, 1)[None].copy()


def compare(a, b, feeds, check):
    import onnxruntime as ort

    o = ort.SessionOptions()
    o.log_severity_level = 3
    sa = ort.InferenceSession(str(a), o, providers=["CPUExecutionProvider"])
    sb = ort.InferenceSession(str(b), o, providers=["CPUExecutionProvider"])
    worst = 1.0
    for feed in feeds:
        ya = sa.run(None, feed)[0].ravel()
        yb = sb.run(None, feed)[0].ravel()
        worst = min(worst, check(ya, yb))
    return worst


def cosine(a, b):
    return float(np.dot(a, b) / max(np.linalg.norm(a) * np.linalg.norm(b), 1e-12))


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def fetch(name):
    url, want = DOWNLOADS[name]
    path = CACHE / name
    if path.is_file() and sha256(path) == want:
        return path
    CACHE.mkdir(parents=True, exist_ok=True)
    print(f"Downloading {name}")
    tmp = path.with_suffix(".part")
    with urllib.request.urlopen(url) as r, open(tmp, "wb") as f:
        shutil.copyfileobj(r, f, 1 << 20)
    if sha256(tmp) != want:
        tmp.unlink()
        sys.exit(f"{name}: download doesn't match its checksum")
    tmp.replace(path)
    return path


def phrase(q):
    """src/meaning.rs: short queries read like the labels the model learned from."""
    q = q.strip().lower()
    return f"a photo of {q}" if len(q.split()) <= 2 else q


# Words the tokenizer tests and the model check use, beyond the tag labels: descriptions,
# other languages and scripts, emoji, odd spacing, and the tokenizer's own markers.
EXTRA_QUERIES = [
    "kids playing in the snow", "receipt from a restaurant", "dog on a beach at sunset",
    "birthday cake with candles", "my passport", "a red car parked on the street",
    "people dancing at a wedding", "screenshot of a chat", "mountain lake with a boat",
    "cat sleeping on a sofa", "food on a plate", "chien sur la plage", "Straße in München",
    "हिंदी में खाना", "東京の夜景", "서울 야경", "кошка на диване", "القطط", "🎂 party 🎉",
    "  two  spaces  ", "tab\tand\nnewline", "<mask> token", "[@BOS@]x<unused3>", "ÆØÅ æøå",
    "x" * 300, "Ⅻ ℃ ﬁ", "\u0000nul", "a" + "\u0301", "UPPER Case MiXeD", "3 dogs, 2 cats & 1 bird!",
]


def meaning():
    from tokenizers import Tokenizer
    import onnxruntime as ort

    tok_path = fetch("siglip_tokenizer.json")
    t = json.loads(tok_path.read_text())
    assert t["normalizer"] == {"type": "Replace", "pattern": {"String": " "}, "content": "\u2581"}, t["normalizer"]
    m = t["model"]
    assert m["type"] == "BPE" and m["byte_fallback"] and m["fuse_unk"] and not m["ignore_merges"]
    assert m["continuing_subword_prefix"] is None and m["end_of_word_suffix"] is None and m["dropout"] is None
    vocab = m["vocab"]
    n = len(vocab)
    words = [None] * n
    for w, i in vocab.items():
        words[i] = w
    assert all(w is not None for w in words)
    merges = []
    for pair in m["merges"]:
        a, b = pair if isinstance(pair, list) else pair.split(" ", 1)
        merges.append((vocab[a], vocab[b], vocab[a + b]))
    added = [(a["id"], a["content"]) for a in t["added_tokens"]]
    assert all(not a["normalized"] and not a["lstrip"] and not a["rstrip"] and not a["single_word"] for a in t["added_tokens"])
    out = OUT_FULL / "meaning"
    out.mkdir(parents=True, exist_ok=True)
    with open(out / "tokenizer.bin", "wb") as f:
        f.write(b"TKN1")
        f.write(struct.pack("<i", n))
        for w in words:
            b = w.encode("utf-8")
            f.write(struct.pack("<H", len(b)) + b)
        f.write(struct.pack("<i", len(merges)))
        f.write(np.array(merges, dtype="<i4").tobytes())
        f.write(struct.pack("<i", len(added)))
        for i, c in added:
            b = c.encode("utf-8")
            f.write(struct.pack("<iH", i, len(b)) + b)
        f.write(struct.pack("<iii", vocab["<unk>"], vocab["<eos>"], vocab["<pad>"]))

    tok = Tokenizer.from_file(str(tok_path))
    plain = Tokenizer.from_file(str(tok_path))
    plain.no_padding()
    eos, pad = vocab["<eos>"], vocab["<pad>"]

    def ids(text):
        # src/meaning.rs: the tokenizer pads to 64 itself; the first 63 of that, then the end
        # marker (so it sits after the padding).
        return tok.encode(text, add_special_tokens=False).ids[:63] + [eos]

    labels, details, _ = vocab_rs()
    queries = [phrase(x) for x in labels + details] + EXTRA_QUERIES
    TESTS.mkdir(parents=True, exist_ok=True)
    (TESTS / "tokens.json").write_text(json.dumps(
        [{"text": q, "ids": plain.encode(q, add_special_tokens=False).ids} for q in queries], ensure_ascii=False))

    # The model without its word table: it takes the looked-up rows (inputs_embeds) instead.
    full = onnx.load(str(fetch("siglip_text_model.onnx")))
    g = full.graph
    table = next(i for i in g.initializer if i.name.endswith("token_embedding.weight"))
    E = numpy_helper.to_array(table).astype(np.float32)
    gather = next(x for x in g.node if x.op_type == "Gather" and x.input[0] == table.name)
    looked_up = gather.output[0]
    g.node.remove(gather)
    g.initializer.remove(table)
    for x in g.node:
        for k, name in enumerate(x.input):
            # Shape(input_ids) still gives batch and length from [batch, length, 768].
            if name in (looked_up, "input_ids"):
                x.input[k] = "inputs_embeds"
    g.input.remove(next(i for i in g.input if i.name == "input_ids"))
    g.input.insert(0, helper.make_tensor_value_info("inputs_embeds", TensorProto.FLOAT, ["batch_size", "sequence_length", E.shape[1]]))
    del g.output[:]
    g.output.append(helper.make_tensor_value_info("pooler_output", TensorProto.FLOAT, ["batch_size", E.shape[1]]))
    body32 = CACHE / "text_body32.onnx"
    onnx.save(full, str(body32))
    del full
    half = CACHE / "text_body16.onnx"
    n_half, _ = half_weights(body32, half)
    to_ort(half, out / "text.ort")
    half.unlink()
    body32.unlink()

    G = E.reshape(E.shape[0], -1, GROUP)
    S = (np.abs(G).max(2, keepdims=True) / 127).astype(np.float16)
    S[S == 0] = np.float16(1e-7)
    Q = np.clip(np.round(G / S.astype(np.float32)), -127, 127).astype(np.int8)
    with open(out / "words.bin", "wb") as f:
        f.write(b"EMB1" + struct.pack("<iii", E.shape[0], E.shape[1], GROUP))
        f.write(Q.tobytes())
        f.write(S.astype("<f2").tobytes())
    table_rows = lambda r: (Q[r].astype(np.float32) * S[r].astype(np.float32)).reshape(len(r), -1)

    # Check against the desktop's own (16-bit) model on every label and the extra queries.
    o = ort.SessionOptions()
    o.log_severity_level = 3
    ref = ort.InferenceSession(str(fetch("siglip_text_fp16.onnx")), o, providers=["CPUExecutionProvider"])
    mine = ort.InferenceSession(str(out / "text.ort"), o, providers=["CPUExecutionProvider"])
    worst, total = 1.0, 0.0
    for q in queries:
        x = np.array([ids(q)], dtype=np.int64)
        a = ref.run(["pooler_output"], {"input_ids": x})[0][0]
        b = mine.run(["pooler_output"], {"inputs_embeds": table_rows(x[0])[None]})[0][0]
        c = cosine(a, b)
        worst, total = min(worst, c), total + c
    mb = sum((out / f).stat().st_size for f in ["text.ort", "words.bin", "tokenizer.bin"]) / 1e6
    print(f"meaning/        {mb:7.1f} MB  {n_half} weights in 16 bits, word table 8-bit; "
          f"{len(queries)} queries: worst cosine {worst:.5f}, mean {total / len(queries):.6f}")
    if worst < 0.999:
        sys.exit("The text model drifted from the desktop's")


def cutout():
    """models/cutout.ort for the full APK: Silueta in ONNX Runtime's format, checked against the
    original on the sample photos (its masks, scaled 0..1 as the app does)."""
    src = fetch("silueta.onnx")
    d = OUT_FULL / "models" / "cutout.ort"
    d.parent.mkdir(parents=True, exist_ok=True)
    to_ort(src, d)
    mean, std = np.array([0.485, 0.456, 0.406], np.float32), np.array([0.229, 0.224, 0.225], np.float32)

    def feed(p):
        from PIL import Image

        a = np.asarray(Image.open(p).convert("RGB").resize((320, 320), Image.BILINEAR), np.float32)
        a = a / max(float(a.max()), 1.0)
        return {"input.1": ((a - mean) / std).transpose(2, 0, 1)[None].astype(np.float32)}

    def masks(a, b):
        a = (a - a.min()) / max(float(a.max() - a.min()), 1e-6)
        b = (b - b.min()) / max(float(b.max() - b.min()), 1e-6)
        return 1.0 - float(np.abs(a - b).mean())

    score = compare(src, d, [feed(p) for p in SAMPLES[:6]], masks)
    print(f"models/cutout.ort {d.stat().st_size / 1e6:7.1f} MB  (full APK) mask agreement {score:.4f}")
    if score < 0.98:
        d.unlink()
        sys.exit(f"cutout.ort: converted model disagrees with the original ({score:.4f} < 0.98)")


def main():
    if not SAMPLES:
        sys.exit("No sample pictures in site/demo/photos")
    (OUT / "models").mkdir(parents=True, exist_ok=True)
    for old in (OUT / "models").glob("*.onnx"):
        old.unlink()
    labels, details, parents = vocab_rs()
    vecs, means = label_vectors(labels + details)
    (OUT / "labels.bin").write_bytes(vecs.tobytes())
    (OUT / "vocab.json").write_text(json.dumps({
        "labels": labels, "details": details, "parents": parents,
        "means": [round(x, 6) for x in means], "dim": int(vecs.shape[1]),
    }, ensure_ascii=False, separators=(",", ":")))
    print(f"vocab.json      {len(labels)} labels, {len(details)} people details, {len(parents)} parent groups")
    for name in ["scene.json", "ocr_dict.json"]:
        shutil.copy2(SRC / "models" / name, OUT / name)
    shutil.copy2(SRC / "places.tsv", OUT / "places.tsv")

    rng = np.random.default_rng(7)
    jobs = [
        ("vision_model.onnx", "vision.ort",
         lambda: [{"pixel_values": picture(p, 224, 224)} for p in SAMPLES],
         cosine, 0.9999),
        ("sface.onnx", "sface.ort",
         lambda: [{"data": picture(p, 112, 112, norm=False)} for p in SAMPLES],
         cosine, 0.999),
        ("yunet.onnx", "yunet.ort",
         lambda: [{"input": picture(p, 640, 640, bgr=True, norm=False)} for p in SAMPLES[:4]],
         lambda a, b: 1.0 - float(np.abs(a - b).max()), 0.99),
        ("ocr_det.onnx", "ocr_det.ort",
         lambda: [{"x": ((picture(p, 640, 480, bgr=True, norm=False) / 255.0 - 0.45) / 0.226).astype(np.float32)} for p in SAMPLES[:4]],
         lambda a, b: 1.0 - float(np.abs(a - b).max()), 0.97),
        ("ocr_rec.onnx", "ocr_rec.ort",
         lambda: [{"x": rng.uniform(-1, 1, (2, 3, 48, 320)).astype(np.float32)}],
         lambda a, b: 1.0 - float(np.abs(a - b).max()), 0.97),
        # The editor's Enhance: every pixel within about 2 levels of 255 of the desktop's.
        ("real_esrgan_general_x4v3.onnx", "enhance.ort",
         lambda: [{"image": (picture(p, 128, 128, norm=False) / 255.0).astype(np.float32)} for p in SAMPLES[:4]],
         lambda a, b: 1.0 - float(np.abs(np.clip(a, 0, 1) - np.clip(b, 0, 1)).max()), 0.99),
    ]
    for src, dst, feeds, check, need in jobs:
        s, d = SRC / "models" / src, OUT / "models" / dst
        if not s.is_file():
            sys.exit(f"Missing {s}: run ./scripts/setup.sh first")
        half = d.with_suffix(".half.onnx")
        n, _ = half_weights(s, half)
        to_ort(half, d)
        half.unlink()
        score = compare(s, d, feeds(), check)
        mb = d.stat().st_size / 1e6
        print(f"models/{dst:14} {mb:7.1f} MB  {n} weights in 16 bits, agreement {score:.5f}")
        if score < need:
            d.unlink()
            sys.exit(f"{dst}: converted model disagrees with the original ({score:.5f} < {need})")

    if "--no-meaning" not in sys.argv:
        meaning()
        cutout()

    for out in [OUT, OUT_FULL]:
        if not out.is_dir():
            continue
        manifest = {}
        for f in sorted(out.rglob("*")):
            if f.is_file() and f.name != "manifest.json":
                manifest[f.relative_to(out).as_posix()] = {"bytes": f.stat().st_size, "sha256": sha256(f)}
        (out / "manifest.json").write_text(json.dumps(manifest, indent=1))
        total = sum(x["bytes"] for x in manifest.values()) / 1e6
        print(f"Wrote {len(manifest)} files, {total:.0f} MB, to {out.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
