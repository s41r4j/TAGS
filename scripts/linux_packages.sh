#!/usr/bin/env bash
# The Linux downloads, made from the folder bundle_linux.sh builds (dist/Tags-linux-<arch>):
#   dist/Tags-linux-<arch>.AppImage  one file: make it executable and run it, on any distribution
#   dist/Tags-linux-<arch>.deb       for Ubuntu and Debian: installs to /opt/tags, with a menu entry
# Neither updates itself (an AppImage is read-only, a .deb belongs to the package manager):
# Tags says when a new version is out. The .tar.gz stays the self-updating install.
# Needs squashfs-tools and dpkg-dev. The AppImage runtime is pinned and SHA-256 checked.
set -euo pipefail
cd "$(dirname "$0")/.."
[ "$(uname -s)" = Linux ] || { echo "Linux only" >&2; exit 1; }
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
case "$(uname -m)" in
  x86_64|amd64) ARCH=x64; DEB_ARCH=amd64; RT=x86_64; RT_SHA=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  aarch64|arm64) ARCH=arm64; DEB_ARCH=arm64; RT=aarch64; RT_SHA=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  *) echo "Unsupported architecture $(uname -m)" >&2; exit 1 ;;
esac
# The AppImage type 2 runtime (MIT), static: needs no libfuse2 on the computer.
RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-$RT"
SRC="dist/Tags-linux-$ARCH"
[ -x "$SRC/tags" ] || { echo "Run scripts/bundle_linux.sh first" >&2; exit 1; }
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

desktop() { # $1: the Exec line
  cat <<DESKTOP
[Desktop Entry]
Type=Application
Name=Tags
GenericName=Photo library
Comment=A private, on-device library for your photos and videos
Exec=$1
Icon=tags
Terminal=false
Categories=Graphics;Photography;Viewer;
StartupWMClass=tags
DESKTOP
}

# AppImage: the runtime, then a squashfs of the app folder. AppRun is the program itself, so
# it finds assets/ beside it.
APPDIR="$WORK/AppDir"
mkdir -p "$APPDIR"
cp -R "$SRC/tags" "$SRC/assets" "$SRC/licenses" "$APPDIR/"
echo "Tags-linux-$ARCH.AppImage" > "$APPDIR/PACKAGE"
ln -s tags "$APPDIR/AppRun"
cp packaging/linux/tags.png "$APPDIR/tags.png"
ln -s tags.png "$APPDIR/.DirIcon"
desktop "tags" > "$APPDIR/tags.desktop"
curl -fsSL --retry 3 -o "$WORK/runtime" "$RUNTIME_URL"
echo "$RT_SHA  $WORK/runtime" | sha256sum -c --quiet
mksquashfs "$APPDIR" "$WORK/app.squashfs" -root-owned -noappend -comp zstd -Xcompression-level 15 -quiet
OUT="dist/Tags-linux-$ARCH.AppImage"
cat "$WORK/runtime" "$WORK/app.squashfs" > "$OUT"
chmod 755 "$OUT"
echo "Built $OUT ($(du -h "$OUT" | cut -f1))"

# .deb: /opt/tags, `tags` on the PATH, a menu entry and an icon.
PKG="$WORK/deb"
mkdir -p "$PKG/DEBIAN" "$PKG/opt/tags" "$PKG/usr/bin" "$PKG/usr/share/applications" "$PKG/usr/share/icons/hicolor/512x512/apps" "$PKG/usr/share/doc/tags-app"
cp -R "$SRC/tags" "$SRC/assets" "$SRC/licenses" "$PKG/opt/tags/"
echo "Tags-linux-$ARCH.deb" > "$PKG/opt/tags/PACKAGE"
ln -s /opt/tags/tags "$PKG/usr/bin/tags"
desktop "/opt/tags/tags" > "$PKG/usr/share/applications/tags.desktop"
cp packaging/linux/tags.png "$PKG/usr/share/icons/hicolor/512x512/apps/tags.png"
cp THIRD_PARTY.md "$PKG/usr/share/doc/tags-app/"
# The libraries the program links to, as package names (ONNX Runtime and FFmpeg are inside).
# dpkg-shlibdeps gives versioned names; if it can't, each linked library's package, unversioned.
mkdir -p "$WORK/shl/debian"
printf 'Source: tags-app\n\nPackage: tags-app\nArchitecture: any\n' > "$WORK/shl/debian/control"
DEPENDS=$( (cd "$WORK/shl" && dpkg-shlibdeps -O --ignore-missing-info -e "$PKG/opt/tags/tags") | sed -n 's/^shlibs:Depends=//p') || DEPENDS=""
if [ -z "$DEPENDS" ]; then
  echo "dpkg-shlibdeps gave nothing: naming the packages of the linked libraries instead" >&2
  DEPENDS=$(readelf -d "$PKG/opt/tags/tags" | sed -n 's/.*Shared library: \[\(.*\)\]/\1/p' |
    while read -r lib; do dpkg -S "*/$lib" 2>/dev/null | head -1 | cut -d: -f1; done |
    sort -u | paste -sd, - | sed 's/,/, /g') || true
fi
[ -n "$DEPENDS" ] || DEPENDS="libc6, libgtk-3-0, libwebkit2gtk-4.1-0"
cat > "$PKG/DEBIAN/control" <<CONTROL
Package: tags-app
Version: $VERSION
Section: graphics
Priority: optional
Architecture: $DEB_ARCH
Depends: $DEPENDS
Installed-Size: $(du -sk "$PKG" | cut -f1)
Maintainer: s41r4j <s41r4j@users.noreply.github.com>
Homepage: https://s41r4j.github.io/TAGS/
Description: Private, on-device library for your photos and videos
 Tags reads your folders where they are, tags every picture and video with
 on-device AI, finds faces, text and places, and makes it all searchable as
 you type. Nothing leaves your computer. Your library is kept in ~/.tags.
CONTROL
cat > "$PKG/DEBIAN/postinst" <<'SH'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null && update-desktop-database -q /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t /usr/share/icons/hicolor || true
SH
chmod 755 "$PKG/DEBIAN/postinst"
OUT="dist/Tags-linux-$ARCH.deb"
dpkg-deb --root-owner-group -Zzstd --build "$PKG" "$OUT" >/dev/null
echo "Built $OUT ($(du -h "$OUT" | cut -f1)), depends: $DEPENDS"
