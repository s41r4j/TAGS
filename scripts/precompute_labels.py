#!/usr/bin/env python3
"""Precompute SigLIP 2 text vectors for the tag vocabulary (LABELS in src/ai.rs).

Writes assets/models/labels.json so the 1.1 GB text model never ships with Tags. Uses the
single prompt "a photo of <label>", which matches SigLIP's calibration; averaging several
phrasings (--ensemble) scored about 1 point lower on Tags' 522-image benchmark.

Build machine only:  python3 -m pip install onnxruntime numpy tokenizers
Needs text_model.onnx, text_model.onnx_data and tokenizer.json in assets/models.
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
    src = (ROOT / "src/ai.rs").read_text()
    block = re.search(r"const LABELS:.*?=\s*&\[(.*?)\];", src, re.S).group(1)
    return re.findall(r'"([^"\n]+)"', block)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--ensemble", action="store_true", help="Average several phrasings per label")
    ap.add_argument("--out", default=str(MODELS / "labels.json"))
    ap.add_argument("--omit-text-tower", action="store_true", help="Delete the text model afterwards")
    a = ap.parse_args()
    import numpy as np, onnxruntime as ort
    from tokenizers import Tokenizer

    tok = Tokenizer.from_file(str(MODELS / "tokenizer.json"))
    eos, pad = tok.token_to_id("<eos>"), tok.token_to_id("<pad>")
    opts = ort.SessionOptions()
    opts.log_severity_level = 3
    sess = ort.InferenceSession(str(MODELS / "text_model.onnx"), opts, providers=["CPUExecutionProvider"])
    templates = TEMPLATES if a.ensemble else ["a photo of {}"]

    def encode(texts):
        ids = []
        for t in texts:
            # SigLIP 2 text: lower-case, no BOS, EOS appended, right-padded to 64 tokens.
            v = tok.encode(t.lower(), add_special_tokens=False).ids[:63] + [eos]
            ids.append(v + [pad] * (64 - len(v)))
        out = sess.run(None, {sess.get_inputs()[0].name: np.asarray(ids, dtype=np.int64)})[0]
        return out / np.linalg.norm(out, axis=1, keepdims=True)

    result = {}
    for label in labels():
        v = encode([t.format(label) for t in templates]).mean(axis=0)
        result[label] = (v / np.linalg.norm(v)).round(6).tolist()
    pathlib.Path(a.out).write_text(json.dumps(result, separators=(",", ":")))
    print(f"Cached {len(result)} labels x {len(templates)} prompts -> {a.out}")
    if a.omit_text_tower:
        for n in ["text_model.onnx", "text_model.onnx_data", "tokenizer.json"]:
            (MODELS / n).unlink(missing_ok=True)


if __name__ == "__main__":
    main()
