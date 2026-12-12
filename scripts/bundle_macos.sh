#!/usr/bin/env bash
# Build Tags.app, a native macOS application bundle, in dist/.
#   scripts/bundle_macos.sh               release build, models copied into the app
#   scripts/bundle_macos.sh --link-assets symlink ./assets instead (fast, for development)
#   scripts/bundle_macos.sh --skip-build  reuse target/release/tags
set -euo pipefail
cd "$(dirname "$0")/.."
LINK=0; BUILD=1
for a in "$@"; do
  case "$a" in
    --link-assets) LINK=1 ;;
    --skip-build) BUILD=0 ;;
    *) echo "Unknown option $a" >&2; exit 2 ;;
  esac
done
[ "$(uname)" = Darwin ] || { echo "macOS only" >&2; exit 1; }
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ $BUILD = 1 ] && cargo build --release
APP=dist/Tags.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/tags "$APP/Contents/MacOS/tags"

# Icon: render the SVG once, then every size macOS asks for.
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
qlmanage -t -s 1024 -o "$WORK" packaging/macos/icon.svg >/dev/null 2>&1
SRC="$WORK/icon.svg.png"
[ -f "$SRC" ] || { echo "Could not render the icon" >&2; exit 1; }
SET="$WORK/AppIcon.iconset"; mkdir -p "$SET"
for s in 16 32 128 256 512; do
  sips -z $s $s "$SRC" --out "$SET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) "$SRC" --out "$SET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$SET" -o "$APP/Contents/Resources/AppIcon.icns"

if [ $LINK = 1 ]; then
  ln -s "$(pwd)/assets" "$APP/Contents/Resources/assets"
else
  # Remove background's model is fetched on first use (src/tools.rs), so it isn't packaged.
  rsync -a --exclude README.md --exclude '.downloads' --exclude '*.part' --exclude birefnet_lite.onnx assets/ "$APP/Contents/Resources/assets/"
  # Names the release file this app updates itself from (src/update.rs). Not in --link-assets
  # builds, which are for development.
  echo "Tags-macos-arm64.zip" > "$APP/Contents/Resources/PACKAGE"
fi
# Licence texts and notices for everything inside the app.
rm -rf "$APP/Contents/Resources/licenses"
cp -R packaging/licenses "$APP/Contents/Resources/licenses"
cp THIRD_PARTY.md "$APP/Contents/Resources/licenses/"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Tags</string>
  <key>CFBundleDisplayName</key><string>Tags</string>
  <key>CFBundleIdentifier</key><string>app.tags.Tags</string>
  <key>CFBundleExecutable</key><string>tags</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.photography</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSHumanReadableCopyright</key><string>Private, on-device photo and video library.</string>
</dict></plist>
PLIST
codesign --force --deep -s - "$APP" >/dev/null 2>&1 || true
echo "Built $APP (version $VERSION)"
