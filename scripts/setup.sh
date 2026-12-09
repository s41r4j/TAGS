#!/usr/bin/env bash
# Tags — fetch and verify the runtime assets (AI models, ONNX Runtime, ffmpeg, ffprobe).
#
#   ./scripts/setup.sh
#
# Downloads only from the pinned sources below and refuses any file whose SHA-256 does not
# match the copy Tags was tested with. Safe to run again: verified files are skipped.
# Supported targets: macOS on Apple Silicon (arm64) and Linux x86-64.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ASSETS="$ROOT/assets"
MODELS="$ASSETS/models"
BIN="$ASSETS/bin"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$MODELS" "$BIN"

sha256() { if command -v shasum >/dev/null; then shasum -a 256 "$1" | cut -d' ' -f1; else sha256sum "$1" | cut -d' ' -f1; fi; }
ok() { [ -f "$1" ] && [ "$(sha256 "$1")" = "$2" ]; }
say() { printf '  %-28s %s\n' "$1" "$2"; }

# fetch URL DEST SHA256
fetch() {
  local url="$1" dest="$2" sum="$3" name
  name="$(basename "$dest")"
  if ok "$dest" "$sum"; then say "$name" "already verified"; return; fi
  say "$name" "downloading"
  curl -fL --retry 3 --retry-delay 2 -C - --progress-bar -o "$dest.part" "$url"
  if [ "$(sha256 "$dest.part")" != "$sum" ]; then
    mv "$dest.part" "$TMP/rejected-$name"
    echo "Checksum mismatch for $name. The download was set aside and nothing was installed." >&2
    exit 1
  fi
  mv "$dest.part" "$dest"
  say "$name" "verified"
}

# from_npm TARBALL_URL MEMBER DEST SHA256  (extracts one file from an npm package)
from_npm() {
  local url="$1" member="$2" dest="$3" sum="$4" name tgz
  name="$(basename "$dest")"
  if ok "$dest" "$sum"; then say "$name" "already verified"; return; fi
  say "$name" "downloading"
  mkdir -p "$ASSETS/.downloads"; tgz="$ASSETS/.downloads/$(basename "$url")"
  curl -fL --retry 3 --retry-delay 2 -C - --progress-bar -o "$tgz" "$url" || [ -s "$tgz" ]
  tar -xzf "$tgz" -C "$TMP" "$member"
  if [ "$(sha256 "$TMP/$member")" != "$sum" ]; then
    echo "Checksum mismatch for $name inside $(basename "$url"). Nothing was installed." >&2
    exit 1
  fi
  mv "$TMP/$member" "$dest"
  say "$name" "verified"
}

OS="$(uname -s)"; ARCH="$(uname -m)"
# TAGS_TARGET=darwin-arm64 or linux-x86_64 fetches assets for another machine.
case "${TAGS_TARGET:-}" in
  darwin-arm64) OS=Darwin; ARCH=arm64 ;;
  linux-x86_64) OS=Linux; ARCH=x86_64 ;;
  "") ;;
  *) echo "Unknown TAGS_TARGET: $TAGS_TARGET" >&2; exit 1 ;;
esac
echo "Tags setup for $OS $ARCH"
echo
echo "AI models"
HF="https://huggingface.co/upshift/siglip2-base-patch16-224-onnx/resolve/c7a76f6f6e1244641930efa9116fb0bf563c55b9"
ZOO="https://media.githubusercontent.com/media/opencv/opencv_zoo/main/models"
fetch "$HF/vision_model.onnx"      "$MODELS/vision_model.onnx"      8517ae360bc546c43559d552ae5894ec576138755f313d26157d9271fc68b485
fetch "$HF/vision_model.onnx_data" "$MODELS/vision_model.onnx_data" c97378996ce898160a3f93b6a65cbf3c9bfa112a5926fc11c718e6f43548f54a
fetch "$ZOO/face_detection_yunet/face_detection_yunet_2023mar.onnx" "$MODELS/yunet.onnx" 8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4
fetch "$ZOO/face_recognition_sface/face_recognition_sface_2021dec.onnx" "$MODELS/sface.onnx" 0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79
if ok "$MODELS/labels.json" 3a93048ac8a501981a8742c366ad2d6d8442095bb811c4eded83f7a4fb71f568; then
  say "labels.json" "verified (ships with the source)"
else
  echo "assets/models/labels.json is missing or was changed. Restore it from the repository," >&2
  echo "or regenerate it with scripts/precompute_labels.py after editing the tag vocabulary." >&2
  exit 1
fi

echo
echo "Runtime"
NPM="https://registry.npmjs.org"
ORT="$NPM/onnxruntime-node/-/onnxruntime-node-1.22.0.tgz"
if [ "$OS" = "Darwin" ] && [ "$ARCH" = "arm64" ]; then
  from_npm "$ORT" package/bin/napi-v6/darwin/arm64/libonnxruntime.1.22.0.dylib "$BIN/libonnxruntime.dylib" 10b8fdb6c3541cf2c2d170264e0501f284658719e1441e0922c34e6e9b45cf7c
  from_npm "$NPM/@ffmpeg-installer/darwin-arm64/-/darwin-arm64-4.1.5.tgz" package/ffmpeg "$BIN/ffmpeg" a2ad6f0fc42a3c8f5183ef1d53e906d6bb35478d14a6b67175c30ce6c17e9214
  from_npm "$NPM/@ffprobe-installer/darwin-arm64/-/darwin-arm64-5.0.1.tgz" package/ffprobe "$BIN/ffprobe" c846d5db9d3b5bc33f987725e21f3ea14953931221c191575918e907ad6c18ff
elif [ "$OS" = "Linux" ] && [ "$ARCH" = "x86_64" ]; then
  from_npm "$ORT" package/bin/napi-v6/linux/x64/libonnxruntime.so.1 "$BIN/libonnxruntime.so" 08cf3bf4218f0e816c2a534e960d85221274cb319569bdf1136b29da7065b015
  from_npm "$NPM/@ffmpeg-installer/linux-x64/-/linux-x64-4.1.0.tgz" package/ffmpeg "$BIN/ffmpeg" 6d0c625dbd3f604ed2618981ba6fee7e29678855ab741d654cfc9effb0226624
  from_npm "$NPM/@ffprobe-installer/linux-x64/-/linux-x64-5.2.0.tgz" package/ffprobe "$BIN/ffprobe" 576c21674291ec1948d507ea8ab0d78eb6621a0be8c6f1a6db0f50c5fcb1e0f9
else
  echo "No pinned runtime for $OS $ARCH yet. Supply ONNX Runtime 1.22, ffmpeg and ffprobe with" >&2
  echo "scripts/prepare_assets.py --ort-lib ... --ffmpeg ... --ffprobe ..." >&2
  exit 1
fi
chmod 755 "$BIN"/ffmpeg "$BIN"/ffprobe
if [ "$(uname -s)" = "Darwin" ]; then
  # Files fetched by curl are not quarantined, but clear the flag in case they were copied
  # in from a browser download, and make sure each binary carries a valid signature.
  xattr -dr com.apple.quarantine "$BIN" 2>/dev/null || true
  for f in "$BIN"/ffmpeg "$BIN"/ffprobe "$BIN"/libonnxruntime.dylib; do
    codesign --verify "$f" 2>/dev/null || codesign --force --sign - "$f" >/dev/null 2>&1 || true
  done
fi

rm -rf "$ASSETS/.downloads" 2>/dev/null || true
echo
echo "All assets verified. Next:"
echo "  cargo run --release            # opens Tags in your browser"
