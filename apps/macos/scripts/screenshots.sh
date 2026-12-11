#!/bin/zsh
# Seeds the demo store and captures every screen in light and dark mode.
# Usage: apps/macos/scripts/screenshots.sh [OUT_DIR]   (default: apps/macos/screenshots)
# Needs a Debug build (scripts/build.sh Debug), the almanac CLI, and Screen Recording permission for the terminal.
set -u
HERE=${0:A:h}
OUT=${1:-$HERE/../screenshots}; mkdir -p "$OUT"
APP=$HERE/../build/Build/Products/Debug/Almanac.app/Contents/MacOS/Almanac
A=${ALMANAC_BIN:-$(command -v almanac || echo $HERE/../../../target/release/almanac)}
WINID=${TMPDIR:-/tmp}/almanac-winid
[[ -x $WINID ]] || swiftc -O "$HERE/winid.swift" -o "$WINID"
defaults write com.toddw.Almanac cliPath "$A"

shoot() { # look name [VAR=value ...]
  local look=$1 name=$2; shift 2
  local wait=3.5 pick=""
  for kv in "$@"; do [[ $kv == WAIT=* ]] && wait=${kv#WAIT=}; [[ $kv == PICK=* ]] && pick=${kv#PICK=}; done
  pkill -x Almanac 2>/dev/null; sleep 0.5
  env ALMANAC_HOME=/tmp/almanac-demo ALMANAC_SYNC_REPO=/tmp/almanac-demo-repo ALMANAC_APPEARANCE=$look "$@" "$APP" >/dev/null 2>&1 &
  sleep $wait
  local id=""
  [[ -n $pick ]] && id=$($WINID | grep -i "$pick" | head -1 | cut -d' ' -f1)
  [[ -z $id ]] && id=$($WINID | sort -t' ' -k2 -r | head -1 | cut -d' ' -f1)
  screencapture -x -l "$id" "$OUT/$name-$look.png" && echo "saved $OUT/$name-$look.png"
}

for look in light dark; do
  (cd /tmp && ALMANAC_HOME=/tmp/almanac-demo sh "$HERE/seed-demo.sh" "$A" >/dev/null)
  shoot $look memory ALMANAC_SHOT_NOTE=memory/handoffs/orbit-pagination.md
  shoot $look skills ALMANAC_SHOT=skills ALMANAC_SHOT_NOTE=skills/release-notes/SKILL.md
  shoot $look search ALMANAC_SHOT=search:orbit
  shoot $look imports ALMANAC_SHOT=imports ALMANAC_SHOT_PLAN=claude-code
  shoot $look imports-mem0 ALMANAC_SHOT=imports ALMANAC_SHOT_PLAN=mem0
  shoot $look import-confirm WAIT=5 ALMANAC_SHOT=imports ALMANAC_SHOT_PLAN=mem0 ALMANAC_SHOT_SHEET=apply
  shoot $look sync ALMANAC_SHOT=sync ALMANAC_SHOT_TOOL=claude-code
  shoot $look sync-confirm WAIT=5 ALMANAC_SHOT=sync ALMANAC_SHOT_TOOL=cursor ALMANAC_SHOT_SHEET=sync
  shoot $look settings PICK=General ALMANAC_SHOT=settings
done
pkill -x Almanac
