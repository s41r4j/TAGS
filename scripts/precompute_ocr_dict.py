#!/usr/bin/env python3
"""Write assets/models/ocr_dict.json: the characters PP-OCRv6_small_rec reads, in model order.

The recogniser's output class 0 is the CTC blank, classes 1..N are these characters, and the
last class is a space. The list comes from the model's own inference.yml (pinned revision), so
Tags needs no YAML parser at run time.

Build machine only:  uv run --with pyyaml python scripts/precompute_ocr_dict.py [inference.yml]
"""
import json, pathlib, sys, urllib.request, hashlib

ROOT = pathlib.Path(__file__).resolve().parents[1]
URL = "https://huggingface.co/PaddlePaddle/PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.yml"

import yaml

raw = pathlib.Path(sys.argv[1]).read_bytes() if len(sys.argv) > 1 else urllib.request.urlopen(URL).read()
chars = yaml.safe_load(raw)["PostProcess"]["character_dict"]
assert len(chars) == 18708, len(chars)
out = ROOT / "assets/models/ocr_dict.json"
out.write_text(json.dumps({"model": "PP-OCRv6_small_rec", "chars": chars}, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
print(out, len(chars), hashlib.sha256(out.read_bytes()).hexdigest())
