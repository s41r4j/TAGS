# Third-party assets and licensing checklist

The repository contains no third-party model weights or native executables except the two fonts in `ui/fonts/` and the precomputed label vectors in `assets/models/labels.json` (derived from SigLIP 2). `scripts/setup.sh` downloads the runtime assets listed below from pinned sources and verifies each one by SHA-256. The application source is provided for the requester to review and choose a license; no project-level open-source license has been selected. Model and library licenses remain their respective authors' licenses. Before redistributing a packaged release, inspect the exact downloaded versions, include all required license notices and attribution, and comply with source-offer obligations where relevant.

- Rust crates: see `Cargo.toml`. Generate `Cargo.lock` and use `cargo tree` plus `cargo-deny` or `cargo-about` to audit exact transitive dependencies.
- SQLite: public-domain core, bundled by rusqlite; see https://sqlite.org/copyright.html.
- SigLIP 2: Google, Apache-2.0 model card: https://huggingface.co/google/siglip2-base-patch16-224. ONNX export: https://huggingface.co/upshift/siglip2-base-patch16-224-onnx (Apache-2.0).
- YuNet and SFace: https://github.com/opencv/opencv_zoo ; inspect each model subdirectory's current LICENSE and notices (YuNet MIT, SFace Apache-2.0 as commonly distributed).
- ONNX Runtime 1.22.0: https://github.com/microsoft/onnxruntime (MIT). `setup.sh` takes the official shared library from the `onnxruntime-node@1.22.0` npm package.
- Fonts: Bodoni Moda (Indestructible Type, SIL Open Font License 1.1) and Hanken Grotesk (Hanken Design Co., SIL OFL 1.1), via Fontsource. Licence texts are in `ui/fonts/`.
- FFmpeg and FFprobe: `setup.sh` takes static builds from the `@ffmpeg-installer` and `@ffprobe-installer` npm packages. https://ffmpeg.org/legal.html (LGPL/GPL depends on exact configuration; do not assume any particular downloaded build is redistribution-safe). Preserve attribution and comply with linkage/source terms.
- llama.cpp: https://github.com/ggml-org/llama.cpp (MIT); optional SmolVLM checkpoint https://huggingface.co/HuggingFaceTB/SmolVLM-500M-Instruct and GGUF distribution https://huggingface.co/ggml-org/SmolVLM-500M-Instruct-GGUF; review model and projector licenses.
- Florence-2: https://huggingface.co/microsoft/Florence-2-base ; local development adapter uses optional Python dependencies and upstream custom code, which must be reviewed and pinned.

Build-time download scripts create an asset manifest with calculated SHA-256 digests. They do not establish provenance or authenticity alone. Verify against trusted release hashes, pin revisions, preserve source references and distribute the license files for exact assets shipped.
