#!/usr/bin/env python3
"""Precompute SigLIP 2 text vectors for the tag vocabulary (LABELS in src/vocab.rs).

Writes assets/models/labels.json so the 1.1 GB text model never ships with Tags. Uses the
single prompt "a photo of <label>", which matches SigLIP's calibration; averaging several
phrasings (--ensemble) scored about 1 point lower on Tags' 522-image benchmark.

Each label also stores "mean": its average score over a reference set of everyday photos
(--reference). Labels such as "person" or "outdoors" score fairly high on almost any picture;
Tags subtracts half of that mean when ranking, so specific matches ("gift box", "bus stop")
beat generic ones. The shipped set used the 1,000 Flickr30k test photos
(huggingface.co/datasets/nlphuji/flickr_1k_test_image_text_retrieval).

Build machine only:  uv run --with onnxruntime --with numpy --with tokenizers --with pillow \
    python scripts/precompute_labels.py --models <text model folder> --reference <photos>
Needs text_model.onnx, text_model.onnx_data and tokenizer.json (from the --models folder) and
vision_model.onnx in assets/models.
"""
import argparse, json, pathlib, re

ROOT = pathlib.Path(__file__).resolve().parents[1]
MODELS = ROOT / "assets/models"
TEMPLATES = [
    "a photo of {}.",
    "a photo of the {}.",
    "a picture of {}.",
    "an image showing {}.",
    "{}",
]


def labels():
    """LABELS, then PEOPLE_DETAILS (both in src/vocab.rs)."""
    src = (ROOT / "src/vocab.rs").read_text()
    out = []
    for name in ("LABELS", "PEOPLE_DETAILS"):
        block = re.search(r"const " + name + r":.*?=\s*&\[(.*?)\];", src, re.S).group(1)
        block = re.sub(r"//[^\n]*", "", block)
        out += re.findall(r'"([^"\n]+)"', block)
    assert len(out) == len(set(out)), "duplicate labels"
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--ensemble", action="store_true", help="Average several phrasings per label")
    ap.add_argument("--out", default=str(MODELS / "labels.json"))
    ap.add_argument("--models", default=str(MODELS), help="Folder holding the text model and tokenizer")
    ap.add_argument("--reference", help="Folder of everyday .jpg photos, or an .npz of their embeddings")
    ap.add_argument("--omit-text-tower", action="store_true", help="Delete the text model afterwards")
    a = ap.parse_args()
    import numpy as np, onnxruntime as ort
    from tokenizers import Tokenizer

    src = pathlib.Path(a.models)
    tok = Tokenizer.from_file(str(src / "tokenizer.json"))
    eos, pad = tok.token_to_id("<eos>"), tok.token_to_id("<pad>")
    opts = ort.SessionOptions()
    opts.log_severity_level = 3
    sess = ort.InferenceSession(str(src / "text_model.onnx"), opts, providers=["CPUExecutionProvider"])
    templates = TEMPLATES if a.ensemble else ["a photo of {}"]

    def encode(texts):
        ids = []
        for t in texts:
            # SigLIP 2 text: lower-case, no BOS, EOS appended, right-padded to 64 tokens.
            v = tok.encode(t.lower(), add_special_tokens=False).ids[:63] + [eos]
            ids.append(v + [pad] * (64 - len(v)))
        out = sess.run(None, {sess.get_inputs()[0].name: np.asarray(ids, dtype=np.int64)})[0]
        return out / np.linalg.norm(out, axis=1, keepdims=True)

    names = labels()
    vectors = []
    for label in names:
        v = encode([t.format(label) for t in templates]).mean(axis=0)
        vectors.append(v / np.linalg.norm(v))
    vectors = np.asarray(vectors)
    means = reference_means(a.reference, vectors, opts) if a.reference else np.zeros(len(names))
    result = {
        "format": 2,
        "prompt": templates[0],
        "reference": pathlib.Path(a.reference).name if a.reference else "",
        "labels": {n: {"v": v.round(6).tolist(), "mean": round(float(m), 6)} for n, v, m in zip(names, vectors, means)},
    }
    pathlib.Path(a.out).write_text(json.dumps(result, separators=(",", ":")))
    print(f"Cached {len(names)} labels x {len(templates)} prompts -> {a.out}")
    if a.omit_text_tower:
        for n in ["text_model.onnx", "text_model.onnx_data", "tokenizer.json"]:
            (src / n).unlink(missing_ok=True)


def reference_means(ref, vectors, opts):
    """Average cosine of each label over the reference photos' SigLIP image embeddings."""
    import numpy as np, onnxruntime as ort

    ref = pathlib.Path(ref)
    if ref.suffix == ".npz":
        images = np.load(ref)["vecs"]
    else:
        from PIL import Image

        sess = ort.InferenceSession(str(MODELS / "vision_model.onnx"), opts, providers=["CPUExecutionProvider"])
        files = sorted(f for f in ref.rglob("*.jpg") if "__MACOSX" not in f.parts)
        out = []
        for i in range(0, len(files), 16):
            # Same preprocessing as Tags: 224x224 bilinear, scaled to [-1, 1].
            x = np.stack([np.asarray(Image.open(f).convert("RGB").resize((224, 224), Image.BILINEAR), dtype=np.float32) / 127.5 - 1 for f in files[i:i + 16]])
            v = sess.run(None, {sess.get_inputs()[0].name: x.transpose(0, 3, 1, 2)})[0]
            out.append(v / np.linalg.norm(v, axis=1, keepdims=True))
        images = np.concatenate(out)
    print(f"Reference: {len(images)} photos")
    return (images @ vectors.T).mean(axis=0)


if __name__ == "__main__":
    main()
