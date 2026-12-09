# Native runtime staging directory

Provide target-compatible ffmpeg, ffprobe, ONNX Runtime native library and optional llama-mtmd-cli (plus required native dependencies). No tools are looked up via PATH at runtime for inference or media decoding. Use `scripts/prepare_assets.py` to copy the appropriate platform assets. Review licenses and test loader behavior on a clean machine.
