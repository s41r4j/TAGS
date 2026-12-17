#!/usr/bin/env bash
# Builds the ffmpeg and ffprobe that ship in Tags' published packages, from the official
# FFmpeg source release, under the LGPL 2.1 (no --enable-gpl, no --enable-nonfree).
#
#   ./scripts/build_ffmpeg.sh TARGET [OUT_DIR]
#
# TARGET is macos-arm64 or linux-x64 / linux-arm64 (build on that system), or windows-x64
# (cross-built on Linux with mingw-w64). Needs a C compiler, make, meson and ninja; x86-64
# builds also need nasm (Debian/Ubuntu: apt install meson ninja-build nasm zlib1g-dev, plus
# mingw-w64 for Windows; macOS: brew install meson ninja). OUT_DIR (default
# dist/ffmpeg-TARGET) gets the two programs. FFmpeg's own decoders cover nearly everything;
# dav1d (VideoLAN, BSD-2-Clause) is linked in for AV1, which FFmpeg can't decode in software
# by itself. Network protocols are left out.
#
# The video editor saves H.264 MP4s. The LGPL build has no H.264 encoder of its own (x264 is
# GPL), so each system's is used: VideoToolbox on macOS and Media Foundation on Windows (both
# part of the OS, nothing extra shipped), and on Linux OpenH264 (Cisco, BSD-2-Clause), built
# here from source and linked in statically. FFmpeg's own MPEG-4 Part 2 encoder is always
# there as the last resort.
#
# The exact sources are the tarballs below; the Release workflow attaches them, and this
# script, to every GitHub release, as the LGPL asks.
set -euo pipefail

VERSION=9.0.3
SHA256=ca9648b3add91f598ae8fecdddc18d8e58adc210efff22fd14a3ed39664aa7da
URL="https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz"
DAV1D_VERSION=1.5.5
DAV1D_SHA256=ca96b1d0ba3f01f55de7231d775892b64994ba061aaeeaaa4f662a390b3abf9e
DAV1D_URL="https://downloads.videolan.org/pub/videolan/dav1d/$DAV1D_VERSION/dav1d-$DAV1D_VERSION.tar.xz"
OPENH264_VERSION=2.6.0
OPENH264_SHA256=558544ad358283a7ab2930d69a9ceddf913f4a51ee9bf1bfb9e377322af81a69
OPENH264_URL="https://github.com/cisco/openh264/archive/refs/tags/v$OPENH264_VERSION.tar.gz"

TARGET="${1:?usage: build_ffmpeg.sh macos-arm64|linux-x64|linux-arm64|windows-x64 [OUT_DIR]}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${2:-$ROOT/dist/ffmpeg-$TARGET}"
case "$OUT" in /*) ;; *) OUT="$(pwd)/$OUT" ;; esac

sha256() { if command -v shasum >/dev/null; then shasum -a 256 "$1" | cut -d' ' -f1; else sha256sum "$1" | cut -d' ' -f1; fi; }
jobs() { getconf _NPROCESSORS_ONLN 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 4; }

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
# get URL SHA256 [LOCAL]: download (or take LOCAL), check, unpack into $WORK.
get() {
  local file="${3:-$WORK/$(basename "$1")}"
  [ -f "$file" ] || curl -fsSL --retry 3 -o "$file" "$1"
  [ "$(sha256 "$file")" = "$2" ] || { echo "$(basename "$1"): checksum mismatch" >&2; exit 1; }
  tar -xf "$file" -C "$WORK"
}
get "$URL" "$SHA256" "${FFMPEG_TARBALL:-}"
get "$DAV1D_URL" "$DAV1D_SHA256" "${DAV1D_TARBALL:-}"
[ "$TARGET" = macos-arm64 ] && export MACOSX_DEPLOYMENT_TARGET=11.0

# dav1d, as a static library FFmpeg links in.
PREFIX="$WORK/prefix"
BASE=(--prefix="$PREFIX" --libdir=lib --default-library=static --buildtype=release)
MESON=("${BASE[@]}" -Denable_tools=false -Denable_examples=false -Denable_tests=false -Denable_docs=false)
[ "$TARGET" = windows-x64 ] && MESON+=(--cross-file="$WORK/dav1d-$DAV1D_VERSION/package/crossfiles/x86_64-w64-mingw32.meson")
(cd "$WORK/dav1d-$DAV1D_VERSION" && meson setup build "${MESON[@]}" >"$WORK/dav1d.log" 2>&1 \
  && ninja -C build install >>"$WORK/dav1d.log" 2>&1) || { tail -40 "$WORK/dav1d.log"; exit 1; }
export PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig"

# OpenH264 on Linux, the H.264 encoder there (see above).
case "$TARGET" in linux-*)
  get "$OPENH264_URL" "$OPENH264_SHA256" "${OPENH264_TARBALL:-$WORK/openh264-$OPENH264_VERSION.tar.gz}"
  (cd "$WORK/openh264-$OPENH264_VERSION" && meson setup build "${BASE[@]}" -Dtests=disabled >"$WORK/openh264.log" 2>&1 \
    && ninja -C build install >>"$WORK/openh264.log" 2>&1) || { tail -40 "$WORK/openh264.log"; exit 1; }
  # OpenH264 is C++: a static link needs the C++ runtime, which its pkg-config file leaves out
  # (FFmpeg's configure then reports it "not found").
  PC="$PREFIX/lib/pkgconfig/openh264.pc"
  if grep -q '^Libs.private:' "$PC"; then sed -i 's/^Libs.private:.*/& -lstdc++ -lm -lpthread/' "$PC"
  else echo 'Libs.private: -lstdc++ -lm -lpthread' >>"$PC"; fi ;;
esac

cd "$WORK/ffmpeg-$VERSION"

# Shared by every target. --disable-autodetect keeps out anything the build machine happens
# to have installed, so each package contains exactly what is listed here.
FLAGS=(
  --disable-shared --enable-static --disable-debug --disable-doc
  --disable-ffplay --disable-network --disable-autodetect
  --enable-libdav1d --pkg-config=pkg-config --pkg-config-flags=--static
)
EXE=""
case "$TARGET" in
  macos-arm64)
    FLAGS+=(--arch=arm64 --enable-pthreads --enable-zlib --enable-videotoolbox --enable-audiotoolbox
      --extra-cflags=-mmacosx-version-min=11.0 --extra-ldflags=-mmacosx-version-min=11.0) ;;
  linux-x64 | linux-arm64)
    FLAGS+=(--enable-pthreads --enable-zlib --enable-libopenh264) ;;
  windows-x64)
    FLAGS+=(--arch=x86_64 --target-os=mingw32 --cross-prefix=x86_64-w64-mingw32-
      --enable-w32threads --enable-mediafoundation --enable-d3d11va --extra-ldflags=-static)
    # (FFmpeg's Media Foundation encoder uses D3D11 types: it doesn't build without d3d11va.)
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
  "Source: $URL (SHA-256 $SHA256)" "Configure: ${FLAGS[*]}" \
  "With dav1d $DAV1D_VERSION (BSD-2-Clause), static: $DAV1D_URL (SHA-256 $DAV1D_SHA256)" >"$OUT/BUILD.txt"
case "$TARGET" in linux-*)
  echo "With OpenH264 $OPENH264_VERSION (BSD-2-Clause), static: $OPENH264_URL (SHA-256 $OPENH264_SHA256)" >>"$OUT/BUILD.txt"
  cp "$WORK/openh264-$OPENH264_VERSION/LICENSE" "$OUT/OpenH264-LICENSE.txt" ;;
esac
echo "Built $OUT (FFmpeg $VERSION with dav1d $DAV1D_VERSION, LGPL 2.1 or later)"
ls -la "$OUT"
