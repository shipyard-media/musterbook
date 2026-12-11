#!/bin/sh
# Renders AppIcon.appiconset from the Musterbook A4 "Ledger" SVG sources with rsvg-convert (brew install librsvg).
# Slots that are 16 px use the 16 px drawing, 32 px slots use the 32 px drawing, everything larger uses the main one.
# Usage: apps/macos/Icon/render-icons.sh
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
OUT="$HERE/../Musterbook/Resources/Assets.xcassets/AppIcon.appiconset"
for slot in 16x16:16 16x16@2x:32 32x32:32 32x32@2x:64 128x128:128 128x128@2x:256 256x256:256 256x256@2x:512 512x512:512 512x512@2x:1024; do
  name=$(echo "$slot" | cut -d: -f1)
  px=$(echo "$slot" | cut -d: -f2)
  case $px in
    16) src=musterbook-a4-ledger-16.svg ;;
    32) src=musterbook-a4-ledger-32.svg ;;
    *)  src=musterbook-a4-ledger.svg ;;
  esac
  rsvg-convert -w "$px" -h "$px" "$HERE/$src" -o "$OUT/icon_$name.png"
done
rsvg-convert -w 1024 -h 1024 "$HERE/musterbook-a4-ledger.svg" -o "$HERE/musterbook-icon-1024.png"
echo "rendered icons into $OUT"
