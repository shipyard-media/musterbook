#!/bin/sh
# Renders the Musterbook macOS app icon from the "Ledger" outline SVG sources (stack icon style)
# with rsvg-convert (brew install librsvg). Use rsvg-convert: macOS's own SVG renderer drops the
# grain and shadow filters.
# The 16 px slot uses the 16 px drawing, the 32 px slots (32x32 and 16x16@2x) use the 32 px drawing,
# and every larger slot uses the main drawing.
# Writes:
#   ../Musterbook/Resources/Assets.xcassets/AppIcon.appiconset  (the AppIcon the Xcode project builds)
#   musterbook-icon-1024.png
#   Musterbook.iconset and Musterbook.icns                     (via iconutil)
# Usage: apps/macos/Icon/render-icons.sh
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
OUT="$HERE/../Musterbook/Resources/Assets.xcassets/AppIcon.appiconset"
ICONSET="$HERE/Musterbook.iconset"
command -v rsvg-convert >/dev/null 2>&1 || { echo "rsvg-convert not found (brew install librsvg)" >&2; exit 1; }
command -v iconutil >/dev/null 2>&1 || { echo "iconutil not found (macOS only)" >&2; exit 1; }
mkdir -p "$ICONSET"
for slot in 16x16:16 16x16@2x:32 32x32:32 32x32@2x:64 128x128:128 128x128@2x:256 256x256:256 256x256@2x:512 512x512:512 512x512@2x:1024; do
  name=$(echo "$slot" | cut -d: -f1)
  px=$(echo "$slot" | cut -d: -f2)
  case $px in
    16) src=musterbook-ledger-16.svg ;;
    32) src=musterbook-ledger-32.svg ;;
    *)  src=musterbook-ledger.svg ;;
  esac
  rsvg-convert -w "$px" -h "$px" "$HERE/$src" -o "$OUT/icon_$name.png"
  cp "$OUT/icon_$name.png" "$ICONSET/icon_$name.png"
done
rsvg-convert -w 1024 -h 1024 "$HERE/musterbook-ledger.svg" -o "$HERE/musterbook-icon-1024.png"
iconutil -c icns "$ICONSET" -o "$HERE/Musterbook.icns"
echo "rendered AppIcon.appiconset, musterbook-icon-1024.png, Musterbook.iconset and Musterbook.icns"
