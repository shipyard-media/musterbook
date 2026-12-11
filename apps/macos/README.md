# Almanac for Mac

A native SwiftUI browser for an Almanac store: memory, skills, routines, staged imports and agent sync, in a
three-pane window that looks and behaves like the rest of macOS (and like Hashmark, its sibling).

It reads the Markdown files directly for display and runs the `almanac` command line tool for everything else
(search, import apply, sync, new notes), so every write stays atomic and passes the same secret checks as the CLI
and the MCP server. Edit notes in Hashmark: the app watches the store with FSEvents and refreshes as files change.

## Build

Requires Xcode 16 or later (built and tested with Xcode 27.2 on macOS 27.2). Deployment target: macOS 15.

```sh
apps/macos/scripts/build.sh            # Release: apps/macos/build/Build/Products/Release/Almanac.app
apps/macos/scripts/build.sh Debug
open apps/macos/build/Build/Products/Release/Almanac.app
```

`project.yml` is the source of truth ([XcodeGen](https://github.com/yonaskolb/XcodeGen)); the generated
`Almanac.xcodeproj` is committed, and `build.sh` regenerates it when XcodeGen is installed. The app is ad-hoc
signed and not sandboxed, since it runs `almanac` and reads `~/Almanac`.

## Finding the store and the CLI

- Store: `ALMANAC_HOME` if set, else Settings > Store Folder, else `~/Almanac`.
- CLI: Settings > Command Line Tool, else `PATH`, `/opt/homebrew/bin`, `/usr/local/bin`, `~/.cargo/bin`, then
  `~/Developer/almanac/target/release/almanac`.

## What's in v1

- **Browse:** Memory, Skills, Routines with counts; facets for kinds, tags, agents and repos. Notes render as
  native text with a compact front matter table (kind, tags, agent, repo, source, updated) and a disclosure for
  the rest. Open in Hashmark (⌘O, falls back to the default app), Reveal in Finder (⇧⌘R), Share.
- **Search:** the toolbar search field runs `almanac search --scope all --json` as you type, with matches
  highlighted in the snippets.
- **Imports:** staged plans grouped as New, Duplicates, Near Duplicates, Conflicts and Refused. Conflicts show a
  side-by-side comparison. Tick items and apply through `almanac import apply` after a confirmation sheet; near
  duplicates and conflicts become new notes, or replace the matching note if you choose.
- **Sync:** one row per tool (Claude Code, Codex and T3 Code, Cursor, Grok Build) with each file and its state
  from `almanac sync --status --json`. Sync Now previews the diff (`--dry-run`) before writing; Import Changes runs
  `almanac sync --import-drift` and opens the staged plan.
- **New Memory** (⌘N) through `almanac add memory`.
- Go menu: ⌘1–⌘5 for Memory, Skills, Routines, Imports, Sync. ⌘R reloads.

## Demo store and screenshots

```sh
ALMANAC_HOME=/tmp/almanac-demo apps/macos/scripts/seed-demo.sh target/release/almanac   # generic sample content
apps/macos/scripts/screenshots.sh                                                      # light and dark, every screen
```

The seed also creates `/tmp/almanac-demo-repo` with drifted and out-of-date instruction files. Launch-time hooks
for screenshots (`ALMANAC_SHOT`, `ALMANAC_APPEARANCE`, ...) are documented in `Almanac/Support/ScreenshotHooks.swift`.
