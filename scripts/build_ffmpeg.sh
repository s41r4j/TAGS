#!/usr/bin/env bash
# Builds the ffmpeg and ffprobe that ship in Tags' published packages, from the official
# FFmpeg source release, under the LGPL 2.1 (no --enable-gpl, no --enable-nonfree).
#
#   ./scripts/build_ffmpeg.sh TARGET [OUT_DIR]
#
# TARGET is macos-arm64 or linux-x64 / linux-arm64 (build on that system), or windows-x64
# (cross-built on Linux with mingw-w64: apt install mingw-w64 nasm). Needs a C compiler and
# make; x86-64 builds also need nasm. OUT_DIR (default dist/ffmpeg-TARGET) gets the two
# programs. Tags only reads videos and saves frames as JPEG, so FFmpeg's own decoders are
# all it needs: no external codec libraries are linked, and network protocols are left out.
#
# The exact source is the tarball below; the Release workflow attaches it, and this script,
# to every GitHub release, as the LGPL asks.
set -euo pipefail

VERSION=9.0.3
SHA256=ca9648b3add91f598ae8fecdddc18d8e58adc210efff22fd14a3ed39664aa7da
URL="https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz"

TARGET="${1:?usage: build_ffmpeg.sh macos-arm64|linux-x64|linux-arm64|windows-x64 [OUT_DIR]}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${2:-$ROOT/dist/ffmpeg-$TARGET}"
case "$OUT" in /*) ;; *) OUT="$(pwd)/$OUT" ;; esac

sha256() { if command -v shasum >/dev/null; then shasum -a 256 "$1" | cut -d' ' -f1; else sha256sum "$1" | cut -d' ' -f1; fi; }
jobs() { getconf _NPROCESSORS_ONLN 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 4; }

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
TARBALL="${FFMPEG_TARBALL:-$WORK/ffmpeg-$VERSION.tar.xz}"
[ -f "$TARBALL" ] || curl -fsSL --retry 3 -o "$TARBALL" "$URL"
[ "$(sha256 "$TARBALL")" = "$SHA256" ] || { echo "ffmpeg-$VERSION.tar.xz: checksum mismatch" >&2; exit 1; }
tar -xJf "$TARBALL" -C "$WORK"
cd "$WORK/ffmpeg-$VERSION"

# Shared by every target. --disable-autodetect keeps out anything the build machine happens
# to have installed, so each package contains exactly what is listed here.
FLAGS=(
  --disable-shared --enable-static --disable-debug --disable-doc
  --disable-ffplay --disable-network --disable-autodetect
)
EXE=""
case "$TARGET" in
  macos-arm64)
    FLAGS+=(--arch=arm64 --enable-pthreads --enable-zlib
      --extra-cflags=-mmacosx-version-min=11.0 --extra-ldflags=-mmacosx-version-min=11.0) ;;
  linux-x64 | linux-arm64)
    FLAGS+=(--enable-pthreads --enable-zlib) ;;
  windows-x64)
    FLAGS+=(--arch=x86_64 --target-os=mingw32 --cross-prefix=x86_64-w64-mingw32-
      --enable-w32threads --extra-ldflags=-static)
    EXE=".exe" ;;
  *) echo "Unknown target $TARGET" >&2; exit 1 ;;
esac

./configure "${FLAGS[@]}" >"$WORK/configure.log" 2>&1 || { tail -40 "$WORK/configure.log"; exit 1; }
grep -q "^License: LGPL version 2.1 or later" "$WORK/configure.log" || { grep "^License" "$WORK/configure.log"; echo "Not an LGPL build" >&2; exit 1; }
make -j"$(jobs)" "ffmpeg$EXE" "ffprobe$EXE" >"$WORK/make.log" 2>&1 || { tail -40 "$WORK/make.log"; exit 1; }

mkdir -p "$OUT"
for p in ffmpeg ffprobe; do cp "$p$EXE" "$OUT/$p$EXE"; done
case "$TARGET" in
  windows-x64) x86_64-w64-mingw32-strip "$OUT"/*.exe ;;
  macos-*) strip "$OUT"/ffmpeg "$OUT"/ffprobe ;;
  *) strip "$OUT"/ffmpeg "$OUT"/ffprobe ;;
esac
printf '%s\n' "FFmpeg $VERSION, built by scripts/build_ffmpeg.sh for $TARGET" \
  "Source: $URL (SHA-256 $SHA256)" "Configure: ${FLAGS[*]}" >"$OUT/BUILD.txt"
echo "Built $OUT (FFmpeg $VERSION, LGPL 2.1 or later)"
ls -la "$OUT"
