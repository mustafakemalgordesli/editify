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
cargo packager -c packaging/linux.toml --release -f deb,appimage

mkdir -p dist
cp "$(find dist/linux -name '*.AppImage' | head -n1)" "dist/Editify-$VERSION-linux-x64.AppImage"
chmod +x "dist/Editify-$VERSION-linux-x64.AppImage"
cp "$(find dist/linux -name '*.deb' | head -n1)" "dist/Editify-$VERSION-linux-x64.deb"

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
