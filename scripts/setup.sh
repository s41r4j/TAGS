#!/usr/bin/env bash
# Tags — fetch and verify the runtime assets (AI models, ONNX Runtime, ffmpeg, ffprobe).
#
#   ./scripts/setup.sh
#
# Downloads only from the pinned sources below and refuses any file whose SHA-256 does not
# match the copy Tags was tested with. Safe to run again: verified files are skipped.
# Supported targets: macOS on Apple Silicon (arm64), Windows x64 (run it in Git Bash) and
# Linux on x86-64 or arm64.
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

# from_zip ZIP_URL ZIP_SHA256 MEMBER DEST SHA256  (extracts one file from a pinned zip)
from_zip() {
  local url="$1" zsum="$2" member="$3" dest="$4" sum="$5" name zip
  name="$(basename "$dest")"
  if ok "$dest" "$sum"; then say "$name" "already verified"; return; fi
  mkdir -p "$ASSETS/.downloads"; zip="$ASSETS/.downloads/$(basename "$url")"
  if ! ok "$zip" "$zsum"; then
    say "$(basename "$zip")" "downloading"
    curl -fL --retry 3 --retry-delay 2 --progress-bar -o "$zip" "$url"
    if ! ok "$zip" "$zsum"; then echo "Checksum mismatch for $(basename "$zip"). Nothing was installed." >&2; exit 1; fi
  fi
  if command -v unzip >/dev/null; then
    unzip -p "$zip" "$member" > "$TMP/$name"
  else
    "$(command -v python3 || command -v python)" -c 'import sys,zipfile; sys.stdout.buffer.write(zipfile.ZipFile(sys.argv[1]).read(sys.argv[2]))' "$zip" "$member" > "$TMP/$name"
  fi
  if [ "$(sha256 "$TMP/$name")" != "$sum" ]; then
    echo "Checksum mismatch for $name inside $(basename "$zip"). Nothing was installed." >&2
    exit 1
  fi
  mv "$TMP/$name" "$dest"
  say "$name" "verified"
}

OS="$(uname -s)"; ARCH="$(uname -m)"
case "$OS" in MINGW*|MSYS*|CYGWIN*) OS=Windows ;; esac
case "$ARCH" in aarch64) ARCH=arm64 ;; amd64|AMD64) ARCH=x86_64 ;; esac
# TAGS_TARGET fetches assets for another machine: darwin-arm64, windows-x86_64, linux-x86_64
# or linux-arm64.
case "${TAGS_TARGET:-}" in
  darwin-arm64) OS=Darwin; ARCH=arm64 ;;
  windows-x86_64) OS=Windows; ARCH=x86_64 ;;
  linux-x86_64) OS=Linux; ARCH=x86_64 ;;
  linux-arm64) OS=Linux; ARCH=arm64 ;;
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
# Photo editor tools, used only when you click them: Real-ESRGAN General x4v3 (BSD-3-Clause,
# ONNX export by Qualcomm AI Hub) for Enhance, BiRefNet-lite (MIT) for Remove background.
ESR="https://qaihub-public-assets.s3.us-west-2.amazonaws.com/qai-hub-models/models/real_esrgan_general_x4v3/releases/v0.68.0/real_esrgan_general_x4v3-onnx-float.zip"
ESR_ZIP=b9201fd659b77335fcd746bde63d30a989c86a6f479744127a7678df806682c5
ESR_DIR="real_esrgan_general_x4v3-onnx-float/real_esrgan_general_x4v3_onnx"
from_zip "$ESR" $ESR_ZIP "$ESR_DIR/real_esrgan_general_x4v3.onnx" "$MODELS/real_esrgan_general_x4v3.onnx" 604aa55f73e84ffc2e423289c5e3973478476a67c8bf0b6ac85d8ed1958dd35e
from_zip "$ESR" $ESR_ZIP "$ESR_DIR/real_esrgan_general_x4v3.data" "$MODELS/real_esrgan_general_x4v3.data" 512d0ec9940c2e9d85d27f2952f12a0b77b7841dc22df4ce9f3ea458bc98f37f
fetch "https://huggingface.co/onnx-community/BiRefNet_lite-ONNX/resolve/de15b22ba131738a16dff04aab8bdf8dc32e3ac1/onnx/model.onnx" "$MODELS/birefnet_lite.onnx" 5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333
# Text in pictures (search by the words in photos and screenshots): PP-OCRv6 small detection and
# recognition, Apache-2.0, official ONNX exports by PaddlePaddle.
PADDLE="https://huggingface.co/PaddlePaddle"
fetch "$PADDLE/PP-OCRv6_small_det_onnx/resolve/28fe5895c24fd108c19eb3e8479f4ab385fbfc62/inference.onnx" "$MODELS/ocr_det.onnx" d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e
fetch "$PADDLE/PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.onnx" "$MODELS/ocr_rec.onnx" 5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634
if ok "$MODELS/ocr_dict.json" a6aaf6650c339de9db6789590125d7cda1fbeeb5c7fd29897132fa99b18fe927; then
  say "ocr_dict.json" "verified (ships with the source)"
else
  echo "assets/models/ocr_dict.json is missing or was changed. Restore it from the repository," >&2
  echo "or regenerate it with scripts/precompute_ocr_dict.py." >&2
  exit 1
fi
if ok "$MODELS/labels.json" c8a906104aa49a6730a868cb216cc74b7f97c2df0ae8dc81706f55a70eea42ff; then
  say "labels.json" "verified (ships with the source)"
else
  echo "assets/models/labels.json is missing or was changed. Restore it from the repository," >&2
  echo "or regenerate it with scripts/precompute_labels.py after editing the tag vocabulary." >&2
  exit 1
fi
if ok "$MODELS/scene.json" 12315cafe8837cda9c53f50a6a1e24e7c0fd9f13e03cb1178463bf46cf7fc37b; then
  say "scene.json" "verified (ships with the source)"
else
  echo "assets/models/scene.json is missing or was changed. Restore it from the repository," >&2
  echo "or regenerate it with scripts/precompute_scene.py." >&2
  exit 1
fi

echo
echo "Runtime"
# TAGS_FFMPEG_DIR=<folder with ffmpeg and ffprobe> uses those instead of the pinned downloads.
# The Release workflow points it at the LGPL build from scripts/build_ffmpeg.sh.
npm_ff() { [ -n "${TAGS_FFMPEG_DIR:-}" ] || from_npm "$@"; }
NPM="https://registry.npmjs.org"
ORT="$NPM/onnxruntime-node/-/onnxruntime-node-1.22.0.tgz"
if [ "$OS" = "Darwin" ] && [ "$ARCH" = "arm64" ]; then
  from_npm "$ORT" package/bin/napi-v6/darwin/arm64/libonnxruntime.1.22.0.dylib "$BIN/libonnxruntime.dylib" 10b8fdb6c3541cf2c2d170264e0501f284658719e1441e0922c34e6e9b45cf7c
  npm_ff "$NPM/@ffmpeg-installer/darwin-arm64/-/darwin-arm64-4.1.5.tgz" package/ffmpeg "$BIN/ffmpeg" a2ad6f0fc42a3c8f5183ef1d53e906d6bb35478d14a6b67175c30ce6c17e9214
  npm_ff "$NPM/@ffprobe-installer/darwin-arm64/-/darwin-arm64-5.0.1.tgz" package/ffprobe "$BIN/ffprobe" c846d5db9d3b5bc33f987725e21f3ea14953931221c191575918e907ad6c18ff
elif [ "$OS" = "Linux" ] && [ "$ARCH" = "x86_64" ]; then
  from_npm "$ORT" package/bin/napi-v6/linux/x64/libonnxruntime.so.1 "$BIN/libonnxruntime.so" 08cf3bf4218f0e816c2a534e960d85221274cb319569bdf1136b29da7065b015
  npm_ff "$NPM/@ffmpeg-installer/linux-x64/-/linux-x64-4.1.0.tgz" package/ffmpeg "$BIN/ffmpeg" 6d0c625dbd3f604ed2618981ba6fee7e29678855ab741d654cfc9effb0226624
  npm_ff "$NPM/@ffprobe-installer/linux-x64/-/linux-x64-5.2.0.tgz" package/ffprobe "$BIN/ffprobe" 576c21674291ec1948d507ea8ab0d78eb6621a0be8c6f1a6db0f50c5fcb1e0f9
elif [ "$OS" = "Linux" ] && [ "$ARCH" = "arm64" ]; then
  from_npm "$ORT" package/bin/napi-v6/linux/arm64/libonnxruntime.so.1 "$BIN/libonnxruntime.so" 0afd69a0ae38c5099fd0e8604dda398ac43dee67cd9c6394b5142b19e82528de
  npm_ff "$NPM/@ffmpeg-installer/linux-arm64/-/linux-arm64-4.1.4.tgz" package/ffmpeg "$BIN/ffmpeg" 115a825e246078acf820ea2afcaf1b3ff87f1b93f7035ecad38d3223cca55297
  npm_ff "$NPM/@ffprobe-installer/linux-arm64/-/linux-arm64-5.2.0.tgz" package/ffprobe "$BIN/ffprobe" 9b63a1715f87c0c476dacf237a4adcb0bf26de29854b137dae4e79f69a98b624
elif [ "$OS" = "Windows" ] && [ "$ARCH" = "x86_64" ]; then
  # Microsoft's own CPU build of ONNX Runtime 1.22 (the npm one also needs DirectML).
  ORTW="https://github.com/microsoft/onnxruntime/releases/download/v1.22.0/onnxruntime-win-x64-1.22.0.zip"
  ORTW_ZIP=174c616efc0271194488642a72f1a514e01487da4dfe84c49296d66e40ebe0da
  from_zip "$ORTW" $ORTW_ZIP onnxruntime-win-x64-1.22.0/lib/onnxruntime.dll "$BIN/onnxruntime.dll" 579b636403983254346a5c1d80bd28f1519cd1e284cd204f8d4ff41f8d711559
  from_zip "$ORTW" $ORTW_ZIP onnxruntime-win-x64-1.22.0/lib/onnxruntime_providers_shared.dll "$BIN/onnxruntime_providers_shared.dll" ba00ea1ef846c9b909c7854bc56c51051a20f9773b3e1153dda118d4b85d0b93
  npm_ff "$NPM/@ffmpeg-installer/win32-x64/-/win32-x64-4.1.0.tgz" package/ffmpeg.exe "$BIN/ffmpeg.exe" c8abc49e7be62dde8e12972af373959e0076a7b8dc8040eb45978e0608f8781e
  npm_ff "$NPM/@ffprobe-installer/win32-x64/-/win32-x64-5.1.0.tgz" package/ffprobe.exe "$BIN/ffprobe.exe" f28c4751e7367205267025aaf0fcfc921e34d9b7edaa46bd9c8abaf367fc9051
else
  echo "No pinned runtime for $OS $ARCH yet. Supply ONNX Runtime 1.22, ffmpeg and ffprobe with" >&2
  echo "scripts/prepare_assets.py --ort-lib ... --ffmpeg ... --ffprobe ..." >&2
  exit 1
fi
if [ -n "${TAGS_FFMPEG_DIR:-}" ]; then
  for p in ffmpeg ffprobe; do
    f=$p; [ "$OS" = "Windows" ] && f=$p.exe
    cp "$TAGS_FFMPEG_DIR/$f" "$BIN/$f"; say "$f" "from $TAGS_FFMPEG_DIR"
  done
  cp "$TAGS_FFMPEG_DIR/BUILD.txt" "$BIN/BUILD.txt"
  # Linux builds link OpenH264; its licence travels with the binaries.
  if [ -f "$TAGS_FFMPEG_DIR/OpenH264-LICENSE.txt" ]; then cp "$TAGS_FFMPEG_DIR/OpenH264-LICENSE.txt" "$BIN/"; fi
fi
[ "$OS" = "Windows" ] || chmod 755 "$BIN"/ffmpeg "$BIN"/ffprobe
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
echo "  cargo run --release            # opens the Tags window"
