#!/usr/bin/env bash
# Builds the hidden-content detector (crates/tags-stego, through android/native) for the
# Android app: android/app/src/main/jniLibs/arm64-v8a/libtags_stego.so.
#
#   ./scripts/android_native.sh
#
# Needs the Android NDK (sdkmanager "ndk;30.0.16248370"; ANDROID_NDK_HOME, or the newest
# under $ANDROID_HOME/ndk) and Rust's target: rustup target add aarch64-linux-android.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-/opt/homebrew/share/android-commandlinetools}}"
NDK="${ANDROID_NDK_HOME:-$(ls -d "$SDK"/ndk/* 2>/dev/null | sort -V | tail -1)}"
[ -d "$NDK" ] || { echo "No Android NDK found (set ANDROID_NDK_HOME)" >&2; exit 1; }
case "$(uname -s)" in Darwin) HOST=darwin-x86_64 ;; Linux) HOST=linux-x86_64 ;; *) HOST=windows-x86_64 ;; esac
BIN="$NDK/toolchains/llvm/prebuilt/$HOST/bin"
API=29  # the app's minSdk
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$BIN/aarch64-linux-android$API-clang"
export CC_aarch64_linux_android="$BIN/aarch64-linux-android$API-clang"
export AR_aarch64_linux_android="$BIN/llvm-ar"
# 16 KB pages (required on Android 15+ devices that use them).
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384"
# rustup's toolchain (it has the Android target), even when another Rust comes first on PATH.
if command -v rustup >/dev/null; then
  CARGO=("$(rustup which cargo)"); export RUSTC="$(rustup which rustc)"
else
  CARGO=(cargo)
fi
"${CARGO[@]}" build --release --manifest-path "$ROOT/android/native/Cargo.toml" --target aarch64-linux-android
OUT="$ROOT/android/app/src/main/jniLibs/arm64-v8a"
mkdir -p "$OUT"
cp "$ROOT/android/native/target/aarch64-linux-android/release/libtags_stego.so" "$OUT/"
ls -la "$OUT/libtags_stego.so"
