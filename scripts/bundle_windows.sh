#!/usr/bin/env bash
# Build Tags for Windows in dist/ (run in Git Bash): a folder with Tags.exe and its models, and
# the same folder as Tags-windows-x64.zip. Unzip anywhere and open Tags.exe.
#   scripts/bundle_windows.sh               release build
#   scripts/bundle_windows.sh --skip-build  reuse target/release/tags.exe
set -euo pipefail
cd "$(dirname "$0")/.."
BUILD=1
for a in "$@"; do
  case "$a" in
    --skip-build) BUILD=0 ;;
    *) echo "Unknown option $a" >&2; exit 2 ;;
  esac
done
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) ;; *) echo "Windows (Git Bash) only" >&2; exit 1 ;; esac
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ $BUILD = 1 ] && cargo build --release
NAME="Tags-windows-x64"
OUT="dist/$NAME"
rm -rf "$OUT" "dist/$NAME.zip"
mkdir -p "$OUT/assets"
cp target/release/tags.exe "$OUT/Tags.exe"
# Everything in assets/ except notes, partial downloads and Remove background's model, which is
# fetched on first use (src/tools.rs).
(cd assets && find . -type f ! -name README.md ! -name '*.part' ! -name birefnet_lite.onnx ! -path './.downloads/*' -print0 | while IFS= read -r -d '' f; do
  mkdir -p "../$OUT/assets/$(dirname "$f")"; cp "$f" "../$OUT/assets/$f"; done)
cp README.md THIRD_PARTY.md "$OUT/"
cp -R packaging/licenses "$OUT/licenses"
# Names the release file this copy updates itself from (src/update.rs).
echo "$NAME.zip" > "$OUT/PACKAGE"
if command -v 7z >/dev/null; then
  (cd dist && 7z a -tzip -mx=5 "$NAME.zip" "$NAME" >/dev/null)
else
  powershell -NoProfile -Command "Compress-Archive -Path 'dist/$NAME' -DestinationPath 'dist/$NAME.zip'"
fi
echo "Built $OUT and dist/$NAME.zip (version $VERSION)"
