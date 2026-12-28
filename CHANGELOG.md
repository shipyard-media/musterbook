# Changelog

All notable changes to Musterbook are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- MCP tool `memory.list`: every note under `memory/`, newest first, with its title, kind, agent, source,
  dates and how it begins, so an app can show what is kept.
- `memory.write` takes `id` with `overwrite`, to change a note where it is. Its place, tags, `source` and
  every other key the request doesn't set stay, and a person's own change leaves `agent` as it was.
- MCP tool `memory.delete`, so an agent can forget a note when the user asks, by id or path, with
  `expected_hash`. Only notes under `memory/`.
- MCP tools `skills.write` and `skills.delete`, so an agent can save, update and delete skills
  (`skills/<name>/SKILL.md`) instead of falling back to a memory note. Same safety rules as
  `memory.write`: atomic, never overwrites unless asked, `expected_hash`, secret refusal, schema
  validation. A body that already has front matter is merged, not nested. The server
  instructions and the bundled agent skill now say to use them for "save this as a skill".

## [0.1.0] - 2026-12-12

First release.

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
- Secret scanning in CI (gitleaks, over full history), dependency license and advisory checks
  (cargo-deny), and a pre-commit config.
- `scripts/readme-shots.py`, which regenerates the README screenshots from the real binary.

### Security

- Bundled SQLite comes from `rusqlite` 0.44 (`libsqlite3-sys` 0.41, SQLite 3.54 or newer), which
  fixes RUSTSEC-2026-0459 (CVE-2026-119375). cargo-deny runs with no ignored advisories.

[Unreleased]: https://github.com/shipyard-media/musterbook/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/shipyard-media/musterbook/releases/tag/v0.1.0
