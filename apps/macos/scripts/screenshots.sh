#!/bin/zsh
# Seeds the demo store and captures every screen in light and dark mode.
# Usage: apps/macos/scripts/screenshots.sh [OUT_DIR]   (default: apps/macos/screenshots)
# Needs a Debug build (scripts/build.sh Debug), the musterbook CLI, and Screen Recording permission for the terminal.
set -u
HERE=${0:A:h}
OUT=${1:-$HERE/../screenshots}; mkdir -p "$OUT"
APP=$HERE/../build/Build/Products/Debug/Musterbook.app/Contents/MacOS/Musterbook
A=${MUSTERBOOK_BIN:-$(command -v musterbook || echo $HERE/../../../target/release/musterbook)}
WINID=${TMPDIR:-/tmp}/musterbook-winid
[[ -x $WINID ]] || swiftc -O "$HERE/winid.swift" -o "$WINID"
defaults write com.toddw.Musterbook cliPath "$A"

shoot() { # look name [VAR=value ...]
  local look=$1 name=$2; shift 2
  local wait=3.5 pick=""
  for kv in "$@"; do [[ $kv == WAIT=* ]] && wait=${kv#WAIT=}; [[ $kv == PICK=* ]] && pick=${kv#PICK=}; done
  pkill -x Musterbook 2>/dev/null; sleep 0.5
  env MUSTERBOOK_HOME=/tmp/musterbook-demo MUSTERBOOK_SYNC_REPO=/tmp/musterbook-demo-repo MUSTERBOOK_APPEARANCE=$look "$@" "$APP" >/dev/null 2>&1 &
  sleep $wait
  local id=""
  [[ -n $pick ]] && id=$($WINID | grep -i "$pick" | head -1 | cut -d' ' -f1)
  [[ -z $id ]] && id=$($WINID | sort -t' ' -k2 -r | head -1 | cut -d' ' -f1)
  screencapture -x -l "$id" "$OUT/$name-$look.png" && echo "saved $OUT/$name-$look.png"
}

for look in light dark; do
  (cd /tmp && MUSTERBOOK_HOME=/tmp/musterbook-demo sh "$HERE/seed-demo.sh" "$A" >/dev/null)
  shoot $look memory MUSTERBOOK_SHOT_NOTE=memory/handoffs/orbit-pagination.md
  shoot $look skills MUSTERBOOK_SHOT=skills MUSTERBOOK_SHOT_NOTE=skills/release-notes/SKILL.md
  shoot $look search MUSTERBOOK_SHOT=search:orbit
  shoot $look imports MUSTERBOOK_SHOT=imports MUSTERBOOK_SHOT_PLAN=claude-code
  shoot $look imports-mem0 MUSTERBOOK_SHOT=imports MUSTERBOOK_SHOT_PLAN=mem0
  shoot $look import-confirm WAIT=5 MUSTERBOOK_SHOT=imports MUSTERBOOK_SHOT_PLAN=mem0 MUSTERBOOK_SHOT_SHEET=apply
  shoot $look sync MUSTERBOOK_SHOT=sync MUSTERBOOK_SHOT_TOOL=claude-code
  shoot $look sync-confirm WAIT=5 MUSTERBOOK_SHOT=sync MUSTERBOOK_SHOT_TOOL=cursor MUSTERBOOK_SHOT_SHEET=sync
  shoot $look settings PICK=General MUSTERBOOK_SHOT=settings
done
pkill -x Musterbook
