#!/bin/sh
# Builds Almanac.app with xcodebuild. Usage: apps/macos/scripts/build.sh [Debug|Release]
# Output: apps/macos/build/Build/Products/<Config>/Almanac.app (ad-hoc signed, not notarized).
# Regenerates Almanac.xcodeproj from project.yml when XcodeGen is installed; the generated project is committed.
set -eu
cd "$(dirname "$0")/.."
CONFIG="${1:-Release}"
if command -v xcodegen >/dev/null 2>&1; then xcodegen generate --quiet; fi
xcodebuild -project Almanac.xcodeproj -scheme Almanac -configuration "$CONFIG" \
  -derivedDataPath build -destination 'platform=macOS' -quiet build
echo "built $(pwd)/build/Build/Products/$CONFIG/Almanac.app"
