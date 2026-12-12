#!/bin/sh
# Renders docs/images/app-icon-preview.png from the committed Ledger SVG sources with rsvg-convert
# (brew install librsvg) and ImageMagick (brew install imagemagick).
# Shows the 1024 master, the 32 px slot at 1x and 6x (nearest neighbour), and the 16 px slot at 1x and 6x.
# The 32 px slot uses the 32 px drawing and the 16 px slot uses the 16 px drawing, as in render-icons.sh.
# Usage: apps/macos/Icon/render-preview.sh
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../.." && pwd)
OUT="${1:-$ROOT/docs/images/app-icon-preview.png}"
command -v rsvg-convert >/dev/null 2>&1 || { echo "rsvg-convert not found (brew install librsvg)" >&2; exit 1; }
command -v magick >/dev/null 2>&1 || { echo "magick not found (brew install imagemagick)" >&2; exit 1; }
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
rsvg-convert -w 1024 -h 1024 "$HERE/musterbook-ledger.svg" -o "$TMP/1024.png"
# The master is shown at half size (512 px) so it fits beside the small slots.
magick "$TMP/1024.png" -resize 512x512 "$TMP/512.png"
rsvg-convert -w 32 -h 32 "$HERE/musterbook-ledger-32.svg" -o "$TMP/32.png"
rsvg-convert -w 16 -h 16 "$HERE/musterbook-ledger-16.svg" -o "$TMP/16.png"
magick "$TMP/32.png" -filter point -resize 600% "$TMP/32x6.png"
magick "$TMP/16.png" -filter point -resize 600% "$TMP/16x6.png"
FONT=""
for f in /System/Library/Fonts/SFNS.ttf /System/Library/Fonts/Helvetica.ttc; do
  [ -f "$f" ] && FONT="-font $f" && break
done
BG='#eceef2'
INK='#12203a'
# Canvas 1100x600. Master (512 px) at left, small slots at right.
magick -size 1100x600 "xc:$BG" $FONT -fill "$INK" \
  "$TMP/512.png" -geometry +40+56 -composite \
  -pointsize 26 -annotate +40+38 '1024 px master, shown at 512 px' \
  "$TMP/32x6.png" -geometry +640+110 -composite \
  "$TMP/32.png" -geometry +880+190 -composite \
  -pointsize 26 -annotate +640+86 '32 px slot, 6x' \
  -pointsize 22 -annotate +872+168 '1x' \
  "$TMP/16x6.png" -geometry +640+410 -composite \
  "$TMP/16.png" -geometry +790+450 -composite \
  -pointsize 26 -annotate +640+386 '16 px slot, 6x' \
  -pointsize 22 -annotate +782+430 '1x' \
  -strip "$OUT"
echo "wrote $OUT"
