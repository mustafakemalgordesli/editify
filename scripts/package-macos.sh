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

# Code signing. Without a Developer ID (MACOS_SIGNING_IDENTITY unset) the
# whole bundle is signed ad hoc: then macOS offers "Open Anyway" on the first
# launch instead of calling the download "damaged". With a Developer ID the
# app gets the hardened runtime and, if the Apple ID variables are set, is
# notarized so it opens without any warning. See docs/signing.md.
IDENTITY="${MACOS_SIGNING_IDENTITY:--}"
# Sign a clean copy outside the project: Finder info and other extended
# attributes (which synced folders like an iCloud Desktop keep adding) make
# codesign refuse the bundle. The DMG is made from this signed copy.
STAGE="$(mktemp -d)"
SIGNED="$STAGE/Editify.app"
ditto --norsrc --noextattr --noqtn "$APP" "$SIGNED"
if [[ "$IDENTITY" == "-" ]]; then
  codesign --force --deep --sign - "$SIGNED"
else
  for bin in ffmpeg ffprobe; do
    codesign --force --options runtime --timestamp --sign "$IDENTITY" "$SIGNED/Contents/Resources/$bin"
  done
  codesign --force --options runtime --timestamp \
    --entitlements packaging/entitlements.plist --sign "$IDENTITY" "$SIGNED"
fi
codesign --verify --deep --strict "$SIGNED"

ln -s /Applications "$STAGE/Applications"
DMG="dist/Editify-$VERSION-macos-arm64.dmg"
rm -f "$DMG"
hdiutil create -volname "Editify" -srcfolder "$STAGE" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$STAGE"
if [[ "$IDENTITY" != "-" ]]; then
  codesign --force --timestamp --sign "$IDENTITY" "$DMG"
  if [[ -n "${APPLE_ID:-}" && -n "${APPLE_TEAM_ID:-}" && -n "${APPLE_APP_PASSWORD:-}" ]]; then
    xcrun notarytool submit "$DMG" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" \
      --password "$APPLE_APP_PASSWORD" --wait
    xcrun stapler staple "$DMG"
    echo "Notarized $DMG"
  fi
fi
echo "Created $DMG ($(du -h "$DMG" | cut -f1))"
