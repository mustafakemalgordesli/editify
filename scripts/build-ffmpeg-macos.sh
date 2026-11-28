#!/usr/bin/env bash
# Builds a self-contained LGPL ffmpeg/ffprobe for macOS (Apple Silicon) into
# vendor/ffmpeg/macos-arm64/. No external libraries: only macOS system
# frameworks (VideoToolbox, AudioToolbox, ...) and system zlib/bzip2.
# Requirements: Xcode Command Line Tools.
set -euo pipefail

VERSION="9.1"
SHA256="1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BUILD="$ROOT/target/ffmpeg-build"
OUT="$ROOT/vendor/ffmpeg/macos-arm64"
TARBALL="$BUILD/ffmpeg-$VERSION.tar.xz"

mkdir -p "$BUILD" "$OUT"
if [[ ! -f "$TARBALL" ]]; then
  curl -fL --retry 3 -o "$TARBALL" "https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz"
fi
if [[ -n "$SHA256" ]]; then
  echo "$SHA256  $TARBALL" | shasum -a 256 -c -
fi

SRC="$BUILD/ffmpeg-$VERSION"
rm -rf "$SRC"
tar -xf "$TARBALL" -C "$BUILD"
cd "$SRC"

# --disable-autodetect keeps Homebrew libraries out of the build; everything
# needed is enabled explicitly. GPL and nonfree parts stay off (LGPL result).
./configure \
  --prefix="$BUILD/install" \
  --arch=arm64 --cc=clang \
  --extra-cflags="-mmacosx-version-min=12.0" \
  --extra-ldflags="-mmacosx-version-min=12.0" \
  --enable-static --disable-shared \
  --disable-autodetect \
  --enable-videotoolbox --enable-audiotoolbox \
  --enable-zlib --enable-bzlib \
  --disable-ffplay --disable-doc --disable-debug \
  --disable-network \
  --enable-pthreads

make -j"$(sysctl -n hw.ncpu)"
cp ffmpeg ffprobe "$OUT/"
strip "$OUT/ffmpeg" "$OUT/ffprobe"
cp COPYING.LGPLv2.1 "$OUT/FFMPEG-LICENSE.txt"
echo "FFmpeg $VERSION, built with: $(./ffmpeg -hide_banner -buildconf | tr -s ' \n' ' ')" > "$OUT/FFMPEG-BUILD.txt"
echo "Source: https://ffmpeg.org/releases/ffmpeg-$VERSION.tar.xz" >> "$OUT/FFMPEG-BUILD.txt"

echo "Done: $OUT"
otool -L "$OUT/ffmpeg"
