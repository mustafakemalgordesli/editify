#!/usr/bin/env bash
# Builds dist/macos/Editify.app and dist/Editify-<version>-macos-arm64.dmg.
# Run scripts/build-ffmpeg-macos.sh first (once).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

[[ -x vendor/ffmpeg/macos-arm64/ffmpeg ]] || { echo "Run scripts/build-ffmpeg-macos.sh first"; exit 1; }

VERSION="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
CFG_VERSION="$(grep -m1 '^version' packaging/macos.toml | cut -d'"' -f2)"
[[ "$VERSION" == "$CFG_VERSION" ]] || { echo "packaging/macos.toml version ($CFG_VERSION) != Cargo.toml ($VERSION)"; exit 1; }
cargo packager -c packaging/macos.toml --release -f app

APP="dist/macos/Editify.app"
# Sanity check: the bundled ffmpeg must depend on system libraries only.
if otool -L "$APP/Contents/Resources/ffmpeg" | tail -n +2 | grep -vqE '^\s+/(usr/lib|System/Library)/'; then
  echo "Bundled ffmpeg links non-system libraries:"; otool -L "$APP/Contents/Resources/ffmpeg"; exit 1
fi

STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
DMG="dist/Editify-$VERSION-macos-arm64.dmg"
rm -f "$DMG"
hdiutil create -volname "Editify" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$STAGE"
echo "Created $DMG ($(du -h "$DMG" | cut -f1))"
