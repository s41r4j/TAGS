# assets/models

The AI models Tags runs: SigLIP 2 (tags and scenes), YuNet and SFace (faces), PP-OCRv6 (text in pictures), Real-ESRGAN and BiRefNet-lite (the editor). The ONNX files aren't in the repository: `./scripts/setup.sh` downloads them from pinned sources and checks each SHA-256 (about 760 MB with the runtime).

Kept in the repository, because they are made once from models that don't ship:

- `labels.json`: SigLIP 2 text vectors for the 567 tag labels (`scripts/precompute_labels.py`).
- `scene.json`: the vectors for scene tags (`scripts/precompute_scene.py`).
- `ocr_dict.json`: the 18,708-character dictionary of the text recogniser (`scripts/precompute_ocr_dict.py`).

Keep each model's `.onnx_data` or `.data` file beside its `.onnx` graph.
