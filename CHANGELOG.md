# Changelog

All notable changes to Musterbook are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed

- README screenshots regenerated from the current `musterbook` binary, replacing images that still
  showed the old name. `scripts/readme-shots.py` regenerates them.
- README rewritten: badges, source-only install steps, and a "Works with" section.

- Timestamps now use the `time` crate instead of `chrono`. The on-disk format is unchanged:
  RFC 3339 with whole seconds, local time with a numeric offset.

### Added

- Secret scanning in CI (gitleaks, over full history), dependency license and advisory checks
  (cargo-deny), and a pre-commit config.

## [0.1.0] - Unreleased

First release (not yet tagged or published).

### Added

- Secret tripwire allows the exact tokens `exeat-egress-anthropic-placeholder`,
  `exeat-egress-openai-placeholder` and `exeat-egress-xai-placeholder`. A longer
  token, or a real key on the same line, is still refused. `exeat-placeholder-*`
  stays allowed.

- Markdown store for memory, skills and routines under `~/Musterbook` (`MUSTERBOOK_HOME` or `--root`
  override it), with flat front matter and JSON Schema validation.
- Atomic writes (temp file, fsync, rename, directory fsync), create-only by default, with
  hash compare-and-swap so a concurrent edit fails with a conflict instead of being overwritten.
- Rebuildable SQLite FTS5 index in the user cache folder (`~/Library/Caches/Musterbook` on macOS,
  `~/.cache/Musterbook` on Linux), kept fresh by a file watcher (FSEvents on macOS, inotify on
  Linux, 1 s polling as a fallback).
- Read-only extra roots for plan folders, from `<root>/.musterbook.toml` or `MUSTERBOOK_EXTRA_ROOTS`.
- Secret tripwire that refuses writes that look like keys or tokens; `op://` references are allowed.
- `musterbook doctor` to check schemas, duplicates, orphans and secrets.
- stdio MCP server with memory search, read, write, append, skills, routines and import preview.
- Import with preview and apply for Claude Code, AGENTS.md (Codex), Cursor, mem0 and plain
  Markdown exports.
- Bundled agent skill and `musterbook skill install` for Claude Code, Codex, Cursor and Grok Build.
- `musterbook sync`, which keeps one set of rules in sync across Claude Code, Codex, Cursor and
  Grok Build and detects edits made by hand in the managed block.

[Unreleased]: https://github.com/shipyard-media/musterbook/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/shipyard-media/musterbook/releases/tag/v0.1.0
