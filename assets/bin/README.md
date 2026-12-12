# assets/bin

Helper programs Tags runs: ONNX Runtime 1.22 (`libonnxruntime.dylib`, `onnxruntime.dll` or `libonnxruntime.so`), `ffmpeg` and `ffprobe`. They aren't in the repository: `./scripts/setup.sh` downloads them for this system and checks each SHA-256. Tags never looks them up on PATH.

On a system `setup.sh` doesn't cover, supply your own with `scripts/prepare_assets.py`. Published packages carry an LGPL FFmpeg from `scripts/build_ffmpeg.sh` instead of the developer download; see THIRD_PARTY.md.
