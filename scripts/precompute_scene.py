#!/usr/bin/env python3
"""Precompute the SigLIP 2 text vectors behind Tags' scene tags (assets/models/scene.json).

Three questions, each answered by comparing an image with averaged prompt vectors:
  * photo or graphic      ("a photograph" vs "a digital graphic, logo, screenshot…"); scene tags
                          are only given to photographs
  * indoors or outdoors   ("a photo taken indoors" vs "a photo taken outdoors")
  * what the photo is of  (people, place, object, animal)

Measured on 2026-12-11 (scripts' numbers, see CHANGELOG 0.0.2):
  indoor/outdoor  97.2% on 285 SUN397 test photos from 57 scene types (labels from Places365's
                  IO_places365.txt); 98.2% when the closest 1.8% (|margin| < 0.005) are left
                  untagged. The vocabulary's own "indoor room" vs "outdoors" scored 64.9%.
  subject         93.7% on 1,216 photos: Flickr30k people (96.8%) and animals (98.3%) from
                  their captions, SUN397 places (81.4%), Food-101 dishes as objects (100%).
  photo/graphic   0.25% of those 1,216 photos called graphics.

Build machine only:  uv run --with onnxruntime --with numpy --with tokenizers \
    python scripts/precompute_scene.py --models <folder with text_model.onnx and tokenizer.json>
"""
import argparse, json, pathlib

ROOT = pathlib.Path(__file__).resolve().parents[1]
PROMPTS = {
    "photo": ["a photograph", "a photo taken with a camera", "a real photo"],
    "graphic": ["a digital graphic", "a logo or banner design", "a screenshot", "a digital illustration", "a poster or flyer design"],
    "indoors": ["a photo taken indoors", "an indoor scene", "a photo of the inside of a room", "an interior"],
    "outdoors": ["a photo taken outdoors", "an outdoor scene", "a photo taken outside", "an exterior view"],
    "people": ["a photo of a person", "a photo of people", "a portrait of someone", "a photo of a group of people"],
    "place": ["a photo of a place", "a landscape", "a photo of a room", "a photo of a building", "a scenic view", "a photo of a street"],
    "object": ["a photo of an object", "a close-up photo of a thing", "a product photo", "a photo of food on a plate", "a photo of an item on a table"],
    "animal": ["a photo of an animal", "a photo of a pet", "a photo of a dog", "a photo of wildlife"],
}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--models", required=True)
    ap.add_argument("--out", default=str(ROOT / "assets/models/scene.json"))
    a = ap.parse_args()
    import numpy as np, onnxruntime as ort
    from tokenizers import Tokenizer

    src = pathlib.Path(a.models)
    tok = Tokenizer.from_file(str(src / "tokenizer.json"))
    eos, pad = tok.token_to_id("<eos>"), tok.token_to_id("<pad>")
    opts = ort.SessionOptions()
    opts.log_severity_level = 3
    sess = ort.InferenceSession(str(src / "text_model.onnx"), opts, providers=["CPUExecutionProvider"])

    def encode(texts):
        ids = []
        for t in texts:
            # Same as precompute_labels.py: lower-case, no BOS, EOS appended, padded to 64.
            v = tok.encode(t.lower(), add_special_tokens=False).ids[:63] + [eos]
            ids.append(v + [pad] * (64 - len(v)))
        out = sess.run(None, {sess.get_inputs()[0].name: np.asarray(ids, dtype=np.int64)})[0]
        out = out / np.linalg.norm(out, axis=1, keepdims=True)
        v = out.mean(axis=0)
        return v / np.linalg.norm(v)

    result = {"format": 1, "prompts": PROMPTS, "vectors": {k: encode(p).round(6).tolist() for k, p in PROMPTS.items()}}
    pathlib.Path(a.out).write_text(json.dumps(result, separators=(",", ":")))
    print(f"Wrote {len(PROMPTS)} scene vectors -> {a.out}")


if __name__ == "__main__":
    main()
