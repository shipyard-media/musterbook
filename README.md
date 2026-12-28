<h1 align="center">Musterbook</h1>

<p align="center"><strong>Durable memory, skills and routines as plain Markdown under <code>~/Musterbook</code>, with a rebuildable SQLite FTS5 index and an MCP server any agent can use.</strong></p>

<p align="center">
  <a href="https://github.com/shipyard-media/musterbook/actions/workflows/ci.yml"><img src="https://github.com/shipyard-media/musterbook/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License: Apache-2.0"></a>
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#works-with">Works with</a> ·
  <a href="#use-it-from-your-agent">Use it from your agent</a> ·
  <a href="#folder-layout">Layout</a> ·
  <a href="#front-matter">Front matter</a> ·
  <a href="#cli-reference">CLI</a> ·
  <a href="#mcp-tools">MCP</a> ·
  <a href="#how-safety-works">Safety</a> ·
  <a href="#configuration">Configuration</a> ·
  <a href="#import-from-other-tools">Import</a> ·
  <a href="#agent-skill">Agent skill</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <img src="docs/images/search.png" alt="musterbook search &quot;release notes&quot; --scope all returns ranked hits from memory, skills and routines" width="100%">
</p>

Musterbook keeps what your agents remember, the skills they follow and the routines they run as ordinary Markdown files with flat front matter, by default in `~/Musterbook`. A SQLite FTS5 index makes it fast to search, and a stdio [MCP](https://modelcontextprotocol.io) server lets Claude Code, Claude Desktop, Codex, Cursor, Grok Build or any other MCP client search and read it, and write memory notes.

Each agent tool keeps its own notes in its own format, so what one learns is hard to share with the others. Musterbook gives them one shared memory that you can read. The Markdown files are the only source of truth: open the folder in any Markdown editor, read or fix anything by hand, and delete the index whenever you like. Nothing is lost, because the next command rebuilds it from the files.

Musterbook works on its own, with nothing else installed. It also works alongside [planloop](https://github.com/shipyard-media/planloop), [exeat](https://github.com/shipyard-media/exeat) and [Hashmark](https://github.com/shipyard-media/hashmark); see [Works with](#works-with).

## Why

- **Files you own.** Every memory, skill and routine is a Markdown file with flat front matter. No database lock-in, no export step, and Git, Finder and any editor work on it as they do on any folder.
- **Any agent.** One MCP server over stdio, so every client you use sees the same memory and the same skills. Each note records where it came from (`source`) and which agent last wrote it (`agent`).
- **The index is disposable.** `index.sqlite` lives in your cache folder, never next to your notes. Delete it, and Musterbook rebuilds it from the Markdown with identical results.
- **Safe writes.** Writes are atomic and never overwrite by default. An edit that would clobber a change made since the file was read fails with a conflict instead. Content that looks like a key or token is refused.

## Quick start

From source (Rust 1.91 or newer):

```sh
git clone https://github.com/shipyard-media/musterbook && cd musterbook
cargo install --path .   # builds in release mode and installs musterbook into ~/.cargo/bin
```

`cargo install` puts `musterbook` in `~/.cargo/bin`; make sure that folder is on your `PATH`.

With Homebrew:

```sh
brew install shipyard-media/tap/musterbook   # builds from source with Rust
```

From crates.io:

```sh
cargo install musterbook
```

Musterbook is written in Rust (edition 2021, Rust 1.91 or newer) and builds SQLite with FTS5 in, so there is nothing else to install. Prebuilt archives for macOS (Apple silicon and Intel) and Linux (x86_64 and arm64) will be attached to releases later.

```sh
musterbook init                   # create ~/Musterbook/{memory,skills,routines} and an empty index
musterbook add memory "Prefers short answers" --body "Lead with the answer." --kind preference
musterbook add skill release-notes --description "Draft release notes from merged pull requests."
musterbook add routine release-notes-friday --schedule "0 16 * * 5" --skill release-notes
musterbook search "short answers" # full-text search over memory/
musterbook show prefers-short-answers.md
musterbook doctor                 # check schemas, duplicates, orphans and secrets
```

<p align="center">
  <img src="docs/images/init-paths.png" alt="musterbook init creates ~/Musterbook and musterbook paths shows the root and cache folder" width="70%">
</p>

`search` looks in `memory/` by default. Use `--scope all` to search skills and routines too, as in the screenshot at the top. `show` prints the file as it is on disk and writes the path and content hash to stderr; pass that hash as `expected_hash` when an agent writes back.

<p align="center">
  <img src="docs/images/show.png" alt="musterbook show prints a memory note with its flat front matter, body and content hash" width="100%">
</p>

## Use it from your agent

Each client starts `musterbook mcp` itself over stdio, so there is no daemon to keep running. Musterbook uses `~/Musterbook` unless you set `MUSTERBOOK_HOME` or pass `--root`.

**Claude Code** ([examples/claude_code.sh](examples/claude_code.sh))

```sh
claude mcp add --scope user musterbook -- musterbook mcp
```

**Codex** ([examples/codex_config.toml](examples/codex_config.toml)), in `~/.codex/config.toml`:

```toml
[mcp_servers.musterbook]
command = "/opt/homebrew/bin/musterbook"
args = ["mcp"]
```

**Claude Desktop** ([examples/claude_desktop_config.json](examples/claude_desktop_config.json)), in `claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "musterbook": {
      "command": "/opt/homebrew/bin/musterbook",
      "args": ["mcp"]
    }
  }
}
```

Use the full path to the binary, because desktop apps do not always inherit your shell `PATH` (`which musterbook` shows it). Clients that reject dots in tool names can start the server with `musterbook mcp --underscore-names`, which advertises `memory_search` instead of `memory.search`; both spellings are always accepted. A planloop config excerpt is in [examples/planloop_config.yaml](examples/planloop_config.yaml).

<p align="center">
  <img src="docs/images/mcp-session.png" alt="An MCP session over stdio: initialize, then tools/call memory.search with ranked results" width="100%">
</p>

The session above is a real `initialize` and `tools/call memory.search` exchange, pretty-printed. The response's `structuredContent` repeats `content[0].text`, so it is folded to one line.

## Works with

Musterbook stands alone. These tools are optional neighbours:

- **[planloop](https://github.com/shipyard-media/planloop)**, an agent loop that plans each task and works through it step by step. It can call Musterbook's MCP tools for memory, with memory writes waiting for your approval. A plan folder under `~/Planloop/plans` can be indexed read-only as an extra root (see [Configuration](#configuration)), and a config excerpt is in [examples/planloop_config.yaml](examples/planloop_config.yaml).
- **[exeat](https://github.com/shipyard-media/exeat)**, a sandbox for AI coding agents. Musterbook's secret tripwire lets exeat's placeholder tokens through, so a sandboxed agent can refer to a key it never sees without the write being refused (see [How safety works](#how-safety-works)).
- **[Hashmark](https://github.com/shipyard-media/hashmark)**, a Markdown editor for Mac. `~/Musterbook` is a normal folder of Markdown, so you can open, read and edit any note, skill or routine in Hashmark.

## Folder layout

```
~/Musterbook/                          content root: Markdown, visible in Finder
  memory/                           notes at any depth
    preferences.md
    projects/musterbook.md
  skills/
    release-notes/
      SKILL.md                      + optional scripts/ and resources/
  routines/
    release-notes-friday.md
  .musterbook.toml                     optional: extra read-only folders to index

~/Library/Caches/Musterbook/<root hash>/   macOS: index.sqlite, musterbook.lock
~/.cache/Musterbook/<root hash>/           Linux ($XDG_CACHE_HOME/Musterbook when set)
```

Each root gets its own cache subfolder, named by a hash of the root path, so several roots never share an index. Hidden files and folders are never indexed, and inside `skills/` only `SKILL.md` is.

<p align="center">
  <img src="docs/images/skill-file.png" alt="A skill's SKILL.md on disk next to the output of musterbook show release-notes" width="100%">
</p>

## Front matter

Every file starts with YAML front matter and carries `schema: 1`. Keys are flat (scalars or lists of scalars), so a front matter viewer can show them as a table. Readers accept `---` or `...` as the closing line; Musterbook writes `---`. Unknown keys are kept.

**Memory** (`memory/**/*.md`)

```markdown
---
title: Hashmark shows front matter as a table
kind: project
tags: [hashmark, front-matter, design]
agent: claude-desktop
source: conv_01JF8Q
last_source: run_8fa3
created: 2026-12-09T14:02:00-08:00
updated: 2026-12-11T12:05:00-08:00
confidence: high
links: [projects/musterbook.md]
supersedes: mem_01JF8Q01D10000000000000000
id: mem_01JF8QFV110000000000000000
schema: 1
---
Keep front matter keys flat so a front matter view can render every key as a table row.
```

Required: `schema`, `id`, `kind`, `title`, `created`, `updated`, `source`. `kind` is one of `fact`, `preference`, `project`, `person`, `decision`, plus `rule` and `handoff`. Optional `repo` scopes a note to one repository; absent means global. `source` is the original author and is kept on append; `last_source` is the latest appender.

**Skill** (`skills/<name>/SKILL.md`)

```markdown
---
name: release-notes
description: Draft release notes from merged pull requests since the last tag, grouped by area, and list anything that needs a human decision.
version: 1.2.0
tools: [musterbook.memory.search, musterbook.memory.read, git.*]
approvals: [git.push=ask, mail.send=ask]
tags: [release, writing]
schema: 1
---
# Release notes

1. Find the last tag with `git describe --tags --abbrev=0`.
2. List merged pull requests since that tag.
```

Required: `schema`, `name`, `description`. `tools` is an allow-list in `server.tool` form, and `approvals` is a flat list of `server.tool=allow|ask|deny` entries.

**Routine** (`routines/<name>.md`)

```markdown
---
name: release-notes-friday
schedule: "0 16 * * 5"
enabled: true
skill: release-notes
agent: default
approval: ask
description: Draft the week's release notes every Friday afternoon.
schema: 1
---
Draft release notes for everything merged this week and leave them for review. Do not push.
```

Required: `schema`, `name`, `schedule` (5-field cron, local time). Musterbook stores routines; it does not run them.

The JSON Schemas are in [schemas/](schemas/), and `musterbook schema memory|skill|routine|plan|common` prints them. More samples are in [fixtures/valid/](fixtures/valid/).

## CLI reference

Global option: `--root <DIR>` sets the Musterbook root for any command.

| Command | What it does |
|---|---|
| `musterbook init` | Create the folder layout and an empty index (safe to run again) |
| `musterbook add memory <TITLE> [--body TEXT \| --stdin] [--kind KIND] [--tags a,b] [--path REL] [--source SRC] [--repo REPO] [--overwrite]` | Write a memory note. `--repo` scopes it to one repository (`--kind rule` makes it a rule for `sync`) |
| `musterbook add skill <NAME> --description TEXT [--body TEXT] [--overwrite]` | Scaffold `skills/<name>/SKILL.md` |
| `musterbook add routine <NAME> --schedule CRON [--skill NAME] [--body TEXT] [--overwrite]` | Scaffold `routines/<name>.md` |
| `musterbook search [QUERY]... [--scope memory\|skills\|routines\|plans\|all] [--kind KIND] [--tag TAG] [--repo REPO] [--limit N] [--json]` | Full-text search, ranked by BM25 (default scope `memory`, limit 10). `--repo` returns that repository's notes plus global ones |
| `musterbook show <KEY> [--json]` | Print a note, skill or routine by path, `mem_` id or skill name |
| `musterbook reindex` | Delete this root's cached index and rebuild it from the files |
| `musterbook paths [--json]` | Print the resolved root, cache folder and extra roots |
| `musterbook doctor [--json] [--fix]` | Validate front matter; find duplicates, orphans, broken links and secrets. `--fix` removes leftover temp files. Exits 1 on errors |
| `musterbook watch [--poll]` | Keep the index in sync with file changes (FSEvents on macOS) until interrupted |
| `musterbook mcp [--no-watch] [--underscore-names]` | Run the MCP server on stdio |
| `musterbook schema <memory\|skill\|routine\|plan\|common>` | Print a front matter JSON Schema |
| `musterbook import <ADAPTER> <PATH> [--split auto\|file\|bullets\|headings\|paragraphs] [--full] [--json]` | Preview an import from another tool and stage a plan; writes nothing to your memory (see [Import from other tools](#import-from-other-tools)) |
| `musterbook import apply [PLAN] [--only ID,ID] [--resolve new-file\|replace] [--yes] [--dry-run] [--json]` | Write items from a staged plan. Shows what it will write and asks you to confirm; `--yes` skips the prompt |
| `musterbook import show [PLAN] [--id ID] [--json]` | Review a staged plan again, or one item in full |
| `musterbook import list` / `clean` / `adapters` | List staged plans, delete them, or list the adapters and the inputs they take |
| `musterbook skill install --target claude-code\|codex\|cursor\|grok-build\|store\|dir:<PATH> [--scope user\|project] [--force] [--dry-run]` | Copy the bundled Musterbook agent skill into a tool's skills folder (see [Agent skill](#agent-skill)) |
| `musterbook skill install --all [--target T]... [--link] [--scope user\|project] [--force] [--dry-run]` | Install every skill in the store into each tool's skills folder, by copy or symlink (`--link`) |
| `musterbook sync [--target T]... [--all] [--scope repo\|global\|both] [--repo DIR] [--path T=FILE] [--dry-run] [--force]` | Write your rules into each agent's own instruction file, inside a managed block (see [Sync](#sync-one-set-of-rules-for-every-agent)) |
| `musterbook sync --status [--json]` | List each target, its file and whether it is in sync, out of date, drifted or missing |
| `musterbook sync --import-drift` | Stage hand edits found in drifted blocks as an import plan, for review and apply |
| `musterbook skill show` | Print the bundled Musterbook agent skill |

## MCP tools

| Tool | Arguments | What it does |
|---|---|---|
| `memory.search` | `query`, `scope?`, `kind?`, `tag?`, `repo?`, `limit?` (≤ 50) | Ranked full-text search with snippets; returns the best matching section per file. Scoped to the repository around the server's working folder (or `repo`) plus global notes; `repo: "all"` searches everything |
| `memory.read` | `id` or `path` | Front matter, body and content `hash` of one note (also reads `routines/` and `plans/` paths) |
| `memory.write` | `title`, `body`, `path?`, `kind?`, `tags?`, `links?`, `confidence?`, `repo?`, `source?`, `overwrite?`, `expected_hash?`, `id?` | Create a note, or replace one with `overwrite: true`. With `id` too, change that note in place and keep every front matter key you do not set |
| `memory.append` | `text`, `id` or `path`, `source?`, `expected_hash?` | Add text to the end of a note without changing its original `source` |
| `memory.list` | `limit?` (≤ 5000) | Every note under `memory/`, newest first: title, kind, agent, source, dates and how it begins |
| `memory.delete` | `id` or `path`, `expected_hash?` | Delete one note under `memory/` |
| `skills.list` | none | List skills with name, description and optional `tools`, `approvals` and `policy` |
| `skills.read` | `name` | Read a skill's `SKILL.md` and list its resource files |
| `skills.write` | `name?`, `description?`, `body`, `version?`, `tags?`, `tools?`, `approvals?`, `policy?`, `source?`, `overwrite?`, `expected_hash?` | Create a skill at `skills/<name>/SKILL.md`, or replace one with `overwrite: true` (pass `expected_hash` from `skills.read`). `body` may be a whole `SKILL.md`; its front matter is merged, not nested; `name` and `description` may come from it. On overwrite, keys you do not set (tools, approvals, policy, unknown keys) are kept |
| `skills.delete` | `name`, `expected_hash?` | Delete a skill's `SKILL.md`; resource files are kept |
| `memory.import_preview` | `plan?`, `include_diffs?`, `limit?` (≤ 200) | Read-only. Show a staged import plan: each candidate from another tool marked new, duplicate, near duplicate, conflict or refused, with diffs. It cannot create or apply a plan |

The server speaks MCP protocol `2025-06-18` (and answers `2025-03-26` and `2024-11-05`). Skills can be created, updated and deleted over MCP; routines are read-only over MCP, so use the CLI or an editor for those.

## How safety works

<p align="center">
  <img src="docs/images/doctor.png" alt="musterbook doctor reports a pasted secret, a bad kind and a bad approval, and a write containing a token is refused" width="100%">
</p>

- **Atomic writes.** Each write goes to a hidden temp file in the target's own folder, is flushed to disk, then renamed (or linked, for create-only writes) into place. A crash never leaves half a file, and readers never see a partial write.
- **No silent overwrites.** Creating a note fails if the file already exists unless `overwrite` is set. Every read returns a content hash; a write or append that passes `expected_hash` only goes ahead if the file still has that hash. If you edited the file in the meantime, the agent gets a `conflict` and re-reads instead of clobbering your change. An advisory lock serialises Musterbook writers across processes.
- **Secret tripwire.** Before anything is written, Musterbook scans the title, body, tags, links and source for private keys, common API key and token formats, JWTs, bearer tokens, URLs with passwords, and `password=`/`token=` style assignments. A hit is refused, and the error names the kind, field and line but never the value. `doctor` rescans every file on disk, so a key pasted in by hand is caught too. It is a tripwire, not a vault.
- **`op://` references are allowed.** A 1Password reference such as `op://Work/GitHub/token` names a secret without containing one, so it passes. A real key on the same line is still refused.
- **Exeat placeholders are allowed.** `exeat-placeholder-*` passes, as do the exact tokens `exeat-egress-anthropic-placeholder`, `exeat-egress-openai-placeholder` and `exeat-egress-xai-placeholder`. A longer token, or a real key on the same line, is still refused.
- **Human edits are respected.** Editing a file in your editor never triggers a rewrite by Musterbook, and `updated` only changes on Musterbook's own writes.

## Configuration

| Setting | Meaning |
|---|---|
| `--root <DIR>` | Musterbook root for one command (wins over `MUSTERBOOK_HOME`) |
| `MUSTERBOOK_HOME` | Musterbook root (default `~/Musterbook`); a leading `~/` is expanded |
| `MUSTERBOOK_CACHE` | Cache base folder (default `~/Library/Caches/Musterbook` on macOS, `~/.cache/Musterbook` on Linux) |
| `MUSTERBOOK_EXTRA_ROOTS` | Extra read-only folders to index, separated by `:` |
| `<root>/.musterbook.toml` | Extra read-only folders to index (see below) |

To index a plan folder owned by another tool, list it in `~/Musterbook/.musterbook.toml` ([examples/musterbook.toml](examples/musterbook.toml)):

```toml
[[extra_roots]]
path = "~/Planloop/plans"
kind = "plan"
readonly = true
```

Plans then appear as `plans/<file>.md` in `search --scope plans`, `show` and `memory.search`. Musterbook never writes to an extra root, and `doctor` reports plan problems as warnings. Only `kind = "plan"` is supported.

## Import from other tools

`musterbook import` brings memories in from other tools. It first shows you what is new, what you already have and what disagrees, and writes only what you approve. Reviewing never changes your memory folder.

```sh
musterbook import claude-code ~/.claude                  # preview: stage a plan and print the review
musterbook import mem0 ~/Downloads/mem0-export.json
musterbook import apply                                  # write the NEW items of the latest plan (asks you to confirm)
musterbook import apply --only c-1a2b3c4d --resolve replace
```

| Adapter (aliases) | Reads |
|---|---|
| `claude-code` (`claude`) | `CLAUDE.md`, `CLAUDE.local.md`, `.claude/rules/*.md`, and auto memory in `~/.claude/projects/*/memory/` |
| `agents-md` (`codex`) | `AGENTS.md` and `AGENTS.override.md` |
| `cursor` | `.cursor/rules/**/*.mdc` and the legacy `.cursorrules` |
| `mem0` (`json`, `jsonl`) | A Mem0 JSON export, or any JSON / JSONL list of memories |
| `markdown` (`basic-memory`, `obsidian`, `text`) | A folder of Markdown notes, or one file such as a pasted memory list from ChatGPT or Claude |

Each candidate is checked for secrets and then sorted:

| Class | Meaning | Written by `apply` |
|---|---|---|
| `new` | Nothing like it in your memory | Yes, by default |
| `duplicate` | Same text after ignoring case, punctuation and spacing | Never |
| `near-dup` | Mostly the same text as an existing note; shown with a diff | Only if you name it with `--only` |
| `conflict` | Same title, or imported from the same place before, but different text; shown with a diff | Only if you name it with `--only` |
| `refused` | Looks like a key or credential | Never, and the text is not kept |

Applying is a human step: it asks `proceed? [y/N]`, and there is no MCP tool that applies an import. New notes go under `memory/imports/<adapter>/` with `source: import:<adapter>` and the original timestamps when the source has them. Plans are staged in the cache folder, so deleting the cache loses nothing. Full details are in [docs/import.md](docs/import.md).

## Agent skill

Musterbook bundles a skill, `skills/musterbook/SKILL.md`, that teaches an agent to search and read memory and skills through the MCP server at the start of a task and whenever context is missing, and to write or append only when you explicitly ask or approve. Its `approvals` ask before `musterbook.memory.write`, `musterbook.memory.append`, `musterbook.memory.delete`, `musterbook.skills.write` and `musterbook.skills.delete`. The MCP server's `initialize` response carries a short version of the same rules in `instructions`.

```sh
musterbook skill install --target claude-code
musterbook skill install --target codex --scope project
```

| Target | User (`--scope user`, default) | Project (`--scope project`) |
|---|---|---|
| `claude-code` | `~/.claude/skills/musterbook/SKILL.md` | `.claude/skills/musterbook/SKILL.md` |
| `codex` | `~/.agents/skills/musterbook/SKILL.md` | `.agents/skills/musterbook/SKILL.md` |
| `cursor` | `~/.cursor/skills/musterbook/SKILL.md` | `.cursor/skills/musterbook/SKILL.md` |
| `grok-build` | `~/.grok/skills/musterbook/SKILL.md` | `.grok/skills/musterbook/SKILL.md` |
| `store` | `<your Musterbook folder>/skills/musterbook/SKILL.md` | same |
| `dir:<path>` | `<path>/musterbook/SKILL.md` | same |

Installing never replaces a copy you edited unless you pass `--force`. The tool also needs the MCP config from [Use it from your agent](#use-it-from-your-agent). Full details are in [docs/agent-skill.md](docs/agent-skill.md).

## Sync: one set of rules for every agent

If you use several coding agents, each has its own instruction file. `musterbook sync` keeps your rules in Musterbook and writes a copy into each of those files, so they all follow the same rules. A rule is a memory note with `kind: rule` (or the tag `rule`). Without `repo` it is global; with `repo` it applies only in that repository.

```sh
musterbook add memory "Run tests before committing" --kind rule --body "Run the tests before every commit."
musterbook sync --status      # what each tool's file looks like now
musterbook sync --dry-run     # the diff, nothing written
musterbook sync               # write the copies
```

| Target | Repo file | User-level file (global rules) |
|---|---|---|
| `claude-code` | `CLAUDE.md` | `~/.claude/CLAUDE.md` |
| `codex` (and T3 Code driving Codex) | `AGENTS.md` | `~/.codex/AGENTS.md` |
| `cursor` | `.cursor/rules/musterbook.mdc` (`alwaysApply: true`) | none: the repo file carries global rules too |
| `grok-build` | `AGENTS.md` (shared with `codex`) | `~/.grok/rules/musterbook.md` |
| `t3-code` | the `claude-code` and `codex` files | same |
| `dir:<path>` | `<path>/musterbook.md` | |

Sync writes only inside a managed block, `<!-- musterbook:begin v1 hash=... -->` ... `<!-- musterbook:end -->`, and never changes text outside it. If someone edits the block by hand, sync notices (the hash no longer matches), leaves the file alone and tells you: `musterbook sync --import-drift` stages the edit through the import review so you can keep it, and `--force` replaces it. All writes are atomic, and text that looks like a key is refused. By default it syncs the tools it finds in the repository; `--target` (repeatable) or `--all` choose explicitly. `musterbook skill install --all` puts every skill in your store into each tool's skills folder.

Details, and the sources checked for each tool, are in [docs/sync.md](docs/sync.md).

## Roadmap

- Hashmark Quick Look front matter table for `.md` files.
- A native macOS browser with search.

## Development

```sh
cargo test                                        # schemas and fixtures, atomic and concurrent writes, index rebuild, paths, extra roots, watcher, MCP over stdio, import, skill install, sync
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
```

CI runs the same checks on Linux; run them on a Mac too before merging. Release binaries are built by `.github/workflows/release.yml` when a `v*` tag is pushed. The README screenshots are regenerated from the real binary by `python3 scripts/readme-shots.py` (needs Google Chrome and ImageMagick). See [CONTRIBUTING.md](CONTRIBUTING.md) and [CHANGELOG.md](CHANGELOG.md).

Design notes and contract details are in [DESIGN.md](DESIGN.md).

## License

Apache-2.0.
