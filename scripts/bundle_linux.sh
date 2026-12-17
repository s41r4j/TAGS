#!/usr/bin/env bash
# Build Tags for Linux in dist/: a folder with the app, its models and an installer, and the
# same folder as Tags-linux-<arch>.tar.gz.
#   scripts/bundle_linux.sh               release build
#   scripts/bundle_linux.sh --skip-build  reuse target/release/tags
# Needs the WebKitGTK 4.1 and GTK 3 development packages to build (see README).
set -euo pipefail
cd "$(dirname "$0")/.."
BUILD=1
for a in "$@"; do
  case "$a" in
    --skip-build) BUILD=0 ;;
    *) echo "Unknown option $a" >&2; exit 2 ;;
  esac
done
[ "$(uname -s)" = Linux ] || { echo "Linux only" >&2; exit 1; }
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
case "$(uname -m)" in x86_64|amd64) ARCH=x64 ;; aarch64|arm64) ARCH=arm64 ;; *) ARCH=$(uname -m) ;; esac
[ $BUILD = 1 ] && cargo build --release
NAME="Tags-linux-$ARCH"
OUT="dist/$NAME"
rm -rf "$OUT" "dist/$NAME.tar.gz"
mkdir -p "$OUT"
cp target/release/tags "$OUT/tags"
# Remove background's model is fetched on first use (src/tools.rs), so it isn't packaged.
rsync -a --exclude README.md --exclude '.downloads' --exclude '*.part' --exclude birefnet_lite.onnx assets/ "$OUT/assets/"
cp packaging/linux/tags.png "$OUT/tags.png"
cp README.md THIRD_PARTY.md "$OUT/"
cp -R packaging/licenses "$OUT/licenses"
# The packaged ffmpeg links OpenH264 (scripts/build_ffmpeg.sh copies its licence beside it).
if [ -f assets/bin/OpenH264-LICENSE.txt ]; then cp assets/bin/OpenH264-LICENSE.txt "$OUT/licenses/"; fi
# Names the release file this copy updates itself from (src/update.rs).
echo "$NAME.tar.gz" > "$OUT/PACKAGE"
cat > "$OUT/install.sh" <<'SH'
#!/usr/bin/env bash
# Install Tags for this user: the app goes to ~/.local/share/tags, a launcher to the
# applications menu, and `tags` to ~/.local/bin. Tags then updates itself in place.
# Run ./install.sh --remove to undo.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
DEST="${XDG_DATA_HOME:-$HOME/.local/share}/tags"
APPS="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
ICONS="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/512x512/apps"
BIN="$HOME/.local/bin"
if [ "${1:-}" = "--remove" ]; then
  rm -rf "$DEST" "$APPS/tags.desktop" "$ICONS/tags.png" "$BIN/tags"
  echo "Tags removed. Your library in ~/.tags is kept."
  exit 0
fi
mkdir -p "$DEST" "$APPS" "$ICONS" "$BIN"
cp -R "$HERE/tags" "$HERE/assets" "$HERE/licenses" "$HERE/PACKAGE" "$DEST/"
cp "$HERE/tags.png" "$ICONS/tags.png"
ln -sf "$DEST/tags" "$BIN/tags"
cat > "$APPS/tags.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Tags
Comment=A private, on-device library for your photos and videos
Exec="$DEST/tags"
Icon=tags
Terminal=false
Categories=Graphics;Photography;Viewer;
StartupWMClass=tags
DESKTOP
command -v update-desktop-database >/dev/null && update-desktop-database "$APPS" >/dev/null 2>&1 || true
echo "Tags is installed. Open it from your applications menu, or run: $DEST/tags"
SH
chmod 755 "$OUT/install.sh" "$OUT/tags"
tar -C dist -czf "dist/$NAME.tar.gz" "$NAME"
echo "Built $OUT and dist/$NAME.tar.gz (version $VERSION)"
