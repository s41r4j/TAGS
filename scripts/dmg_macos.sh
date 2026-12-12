#!/usr/bin/env bash
# The Mac download: a disk image holding Tags.app and a shortcut to Applications, so
# installing is one drag. Run after bundle_macos.sh; writes dist/Tags-macos-arm64.dmg.
# The app inside updates itself from the release's Tags-macos-arm64.zip (src/update.rs).
set -euo pipefail
cd "$(dirname "$0")/.."
[ -d dist/Tags.app ] || { echo "Run scripts/bundle_macos.sh first" >&2; exit 1; }
OUT="dist/Tags-macos-arm64.dmg"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
ditto dist/Tags.app "$STAGE/Tags.app"
ln -s /Applications "$STAGE/Applications"
rm -f "$OUT"
# ULFO (lzfse) opens on macOS 10.11 and later, and is smaller and faster than zlib.
hdiutil create -quiet -volname "Tags" -srcfolder "$STAGE" -fs HFS+ -format ULFO -ov "$OUT"
hdiutil verify -quiet "$OUT"
echo "Built $OUT ($(du -h "$OUT" | cut -f1))"
