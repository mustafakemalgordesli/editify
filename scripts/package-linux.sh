#!/usr/bin/env bash
# Builds, for Linux x64:
#   dist/Editify-<version>-linux-x64.AppImage   (one file: chmod +x and run)
#   dist/Editify-<version>-linux-x64.deb        (Debian / Ubuntu / Mint ...)
#   dist/Editify-<version>-linux-x64.tar.gz     (unpack and run ./editify)
# Run scripts/fetch-ffmpeg-linux.sh first (once). Build on the oldest distro
# you want to support (CI uses Ubuntu 22.04): the binary needs that glibc or newer.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

[[ -x vendor/ffmpeg/linux-x64/ffmpeg ]] || { echo "Run scripts/fetch-ffmpeg-linux.sh first" >&2; exit 1; }
VERSION="$(grep -m1 '^version' Cargo.toml | cut -d '"' -f2)"
CFG_VERSION="$(grep -m1 '^version' packaging/linux.toml | cut -d '"' -f2)"
if [[ "$VERSION" != "$CFG_VERSION" ]]; then
  echo "packaging/linux.toml version ($CFG_VERSION) != Cargo.toml ($VERSION)" >&2
  exit 1
fi

cargo build --release
rm -rf dist/linux
cargo packager -c packaging/linux.toml --release -f deb

mkdir -p dist
DEB="$(find dist/linux -name '*.deb' | head -n1)"
cp "$DEB" "dist/Editify-$VERSION-linux-x64.deb"

# AppImage: the .deb's files plus an AppRun, packed by appimagetool.
# cargo packager's own AppImage step (linuxdeploy) fails here: it tries to
# patch the static ffmpeg binaries and copies AppRun without execute rights
# for other users. Editify needs nothing bundled beyond what the .deb holds
# (ffmpeg is static, Whisper is compiled in; libasound and glibc come from
# the system, as with the .deb).
APPDIR="dist/linux/Editify.AppDir"
rm -rf "$APPDIR"
mkdir -p "$APPDIR"
dpkg-deb -x "$DEB" "$APPDIR"
cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
exec "$HERE/usr/bin/editify" "$@"
EOF
cp "$APPDIR/usr/share/applications/editify.desktop" "$APPDIR/editify.desktop"
cp packaging/icons/icon_256.png "$APPDIR/editify.png"
cp packaging/icons/icon_256.png "$APPDIR/.DirIcon"
chmod -R a+rX "$APPDIR"
chmod 755 "$APPDIR/AppRun"

ARCH="$(uname -m)"
TOOL="target/appimagetool-$ARCH.AppImage"
if [[ ! -x "$TOOL" ]]; then
  curl -fL --retry 3 -o "$TOOL" \
    "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$ARCH.AppImage"
  chmod +x "$TOOL"
fi
# --appimage-extract-and-run: works without FUSE (CI runners, containers).
ARCH="$ARCH" "$TOOL" --appimage-extract-and-run "$APPDIR" "dist/Editify-$VERSION-linux-x64.AppImage"
chmod +x "dist/Editify-$VERSION-linux-x64.AppImage"

# Portable tarball: ffmpeg and ffprobe next to the binary, where util::tool
# looks first. For systems where AppImages can't run (no FUSE).
STAGE="$(mktemp -d)"
mkdir -p "$STAGE/Editify/licenses"
cp target/release/editify vendor/ffmpeg/linux-x64/ffmpeg vendor/ffmpeg/linux-x64/ffprobe "$STAGE/Editify/"
cp vendor/ffmpeg/linux-x64/FFMPEG-*.txt LICENSES/* "$STAGE/Editify/licenses/"
cp packaging/icons/icon_256.png "$STAGE/Editify/editify.png"
tar -czf "dist/Editify-$VERSION-linux-x64.tar.gz" -C "$STAGE" Editify
rm -rf "$STAGE"

echo "Created in dist/:"
ls -lh dist/Editify-"$VERSION"-linux-x64.*
