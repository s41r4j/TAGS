# Third-party assets and licensing checklist

The repository contains no third-party model weights or native executables except the Geist font in `ui/fonts/`, the precomputed label vectors in `assets/models/labels.json` (derived from SigLIP 2) and the place table `assets/places.tsv` (GeoNames). `scripts/setup.sh` downloads the runtime assets listed below from pinned sources and verifies each one by SHA-256. The application source is provided for the requester to review and choose a license; no project-level open-source license has been selected. Model and library licenses remain their respective authors' licenses. Before redistributing a packaged release, inspect the exact downloaded versions, include all required license notices and attribution, and comply with source-offer obligations where relevant.

- Rust crates: see `Cargo.toml`. Generate `Cargo.lock` and use `cargo tree` plus `cargo-deny` or `cargo-about` to audit exact transitive dependencies.
- Native window: tao, wry, muda and rfd (Tauri and rfd projects, MIT or Apache-2.0). The page is rendered by the operating system's own web view (WKWebView on macOS).
- SQLite: public-domain core, bundled by rusqlite; see https://sqlite.org/copyright.html.
- SigLIP 2: Google, Apache-2.0 model card: https://huggingface.co/google/siglip2-base-patch16-224. ONNX export: https://huggingface.co/upshift/siglip2-base-patch16-224-onnx (Apache-2.0).
- YuNet and SFace: https://github.com/opencv/opencv_zoo ; inspect each model subdirectory's current LICENSE and notices (YuNet MIT, SFace Apache-2.0 as commonly distributed).
- ONNX Runtime 1.22.0: https://github.com/microsoft/onnxruntime (MIT). `setup.sh` takes the official shared library from the `onnxruntime-node@1.22.0` npm package.
- Real-ESRGAN General x4v3 (Xintao Wang et al., https://github.com/xinntao/Real-ESRGAN), BSD-3-Clause. ONNX export from Qualcomm AI Hub Models v0.68.0 (https://huggingface.co/qualcomm/Real-ESRGAN-General-x4v3, BSD-3-Clause). Used by the editor's Enhance, only when clicked.
- BiRefNet-lite (Peng Zheng et al., https://github.com/ZhengPeng7/BiRefNet), MIT. ONNX export: https://huggingface.co/onnx-community/BiRefNet_lite-ONNX (MIT), revision de15b22ba131738a16dff04aab8bdf8dc32e3ac1. Used by the editor's Remove background, only when clicked.
- Place names: GeoNames (https://www.geonames.org), `cities15000` with country and region names, licensed CC BY 4.0 (attribution required: "Contains data from GeoNames, geonames.org, CC BY 4.0"). Built into `assets/places.tsv` by `scripts/build_places.py`; districts and historical places are left out.
- Font: Geist (The Geist Project Authors, SIL Open Font License 1.1), via Fontsource. Licence text in `ui/fonts/OFL-Geist.txt`.
- FFmpeg and FFprobe: `setup.sh` takes static builds from the `@ffmpeg-installer` and `@ffprobe-installer` npm packages. https://ffmpeg.org/legal.html (LGPL/GPL depends on exact configuration; do not assume any particular downloaded build is redistribution-safe). Preserve attribution and comply with linkage/source terms.
- llama.cpp: https://github.com/ggml-org/llama.cpp (MIT); optional SmolVLM checkpoint https://huggingface.co/HuggingFaceTB/SmolVLM-500M-Instruct and GGUF distribution https://huggingface.co/ggml-org/SmolVLM-500M-Instruct-GGUF; review model and projector licenses.
- Florence-2: https://huggingface.co/microsoft/Florence-2-base ; local development adapter uses optional Python dependencies and upstream custom code, which must be reviewed and pinned.

Build-time download scripts create an asset manifest with calculated SHA-256 digests. They do not establish provenance or authenticity alone. Verify against trusted release hashes, pin revisions, preserve source references and distribute the license files for exact assets shipped.
