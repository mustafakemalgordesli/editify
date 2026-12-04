#!/usr/bin/env bash
# Downloads a static LGPL ffmpeg/ffprobe for Linux x64 (FFmpeg-Builds, formerly BtbN)
# into vendor/ffmpeg/linux-x64/. LGPL builds contain no GPL/nonfree code and
# include the OpenH264 H.264 encoder Editify uses on Linux. The binaries are
# fully static, so they run on any distribution.
set -euo pipefail

SERIES="9.1"
ASSET="ffmpeg-n$SERIES-latest-linux64-lgpl-$SERIES.tar.xz"
URL="https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest/$ASSET"

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
WORK="$ROOT/target/ffmpeg-linux"
OUT="$ROOT/vendor/ffmpeg/linux-x64"
mkdir -p "$WORK" "$OUT"

if [[ ! -f "$WORK/$ASSET" ]]; then
  echo "Downloading $URL"
  curl -fL --retry 3 -o "$WORK/$ASSET" "$URL"
fi
rm -rf "$WORK/x"
mkdir -p "$WORK/x"
tar -xf "$WORK/$ASSET" -C "$WORK/x"

BIN="$(dirname "$(find "$WORK/x" -type f -name ffmpeg -path '*/bin/*' | head -n1)")"
cp "$BIN/ffmpeg" "$BIN/ffprobe" "$OUT/"
chmod +x "$OUT/ffmpeg" "$OUT/ffprobe"
LICENSE="$(find "$WORK/x" -type f -name LICENSE.txt | head -n1)"
[[ -n "$LICENSE" ]] && cp "$LICENSE" "$OUT/FFMPEG-LICENSE.txt"
echo "FFmpeg $SERIES LGPL static build from FFmpeg-Builds/FFmpeg-Builds: $URL" > "$OUT/FFMPEG-BUILD.txt"

# Fail early if the H.264 encoder Editify needs is missing.
"$OUT/ffmpeg" -hide_banner -encoders | grep -w libopenh264
echo "Done: $OUT"
