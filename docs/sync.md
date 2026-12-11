# Sync: one set of rules for every coding agent

`musterbook sync` keeps your standing rules in one place (Musterbook) and writes a copy into the file each
coding agent already reads. You edit the rules in Musterbook; the copies are generated. See
[Multiple agents in DESIGN.md](../DESIGN.md#14-multiple-agents-dec-11) for the design.

## What each tool reads

Checked against each tool's own documentation in December 2026. Tools change; re-check before relying
on a path. Anything marked **unverified** is not assumed to be true by Musterbook: the file can be chosen
with `--path`, or `dir:<path>` can write a plain Markdown copy wherever you point it.

| Tool | Instructions in a repo | Instructions for everything (user level) | Skills folder | MCP config | Agent Skills (`SKILL.md`) |
|---|---|---|---|---|---|
| **Claude Code** | `CLAUDE.md` or `.claude/CLAUDE.md`, `CLAUDE.local.md`, `.claude/rules/*.md`. `AGENTS.md` is read only when there is no `CLAUDE.md` in the working directory or above it | `~/.claude/CLAUDE.md` | `.claude/skills/`, `~/.claude/skills/` | `claude mcp add`; `.mcp.json` (project), `~/.claude.json` (user) | yes |
| **Codex** | `AGENTS.override.md` or `AGENTS.md` in each folder from the repo root down (32 KiB total by default, `project_doc_max_bytes`) | `~/.codex/AGENTS.override.md` or `~/.codex/AGENTS.md` (`CODEX_HOME`) | `.agents/skills/` (from the working folder up to the repo root), `~/.agents/skills/` | `codex mcp add`; `[mcp_servers.*]` in `~/.codex/config.toml` or `.codex/config.toml` | yes |
| **Cursor** | `.cursor/rules/**/*.mdc` (front matter `description`, `globs`, `alwaysApply`; a plain `.md` there is ignored), and `AGENTS.md` | User Rules live in settings, not a file. So the repo `.mdc` also carries your global rules | `.cursor/skills/`, `.agents/skills/`, `~/.cursor/skills/`, `~/.agents/skills/` | `.cursor/mcp.json` | yes |
| **Grok Build** (Terminal UI) | In each folder from the repo root down: `AGENTS.md`, `Agents.md`, `AGENT.md`, `CLAUDE.md`, `Claude.md`, `CLAUDE.local.md`, every `*.md` in `.grok/rules/`. For compatibility it also reads `.claude/rules/` and `.cursor/rules/`, but only plain `*.md` directly inside them: it does **not** load `.mdc` files, and strips `globs` / `alwaysApply`. Files ignored by `.gitignore` are skipped | `$GROK_HOME/rules/*.md` (default `~/.grok/rules/*.md`), plus `~/.claude/rules/` and `~/.cursor/rules/` unless compatibility is off, plus `[paths] extra_rule_dirs` | `.grok/skills/`, `~/.grok/skills/`; also scans `.agents/skills/`, `.claude/skills/`, `.cursor/skills/` and their `~` versions | `grok mcp add`; `[mcp_servers.*]` in `~/.grok/config.toml`, or `.grok/config.toml` with `--scope project` | yes |
| **T3 Code** | A GUI with no agent of its own. It runs Claude Code, Codex, Cursor, Grok Build and others, and each one loads its own files | same | same | same | same |

Consequences for the defaults:

- One repo `AGENTS.md` reaches Codex, Grok Build, Cursor and T3 Code (when it drives Codex). Claude Code
  gets `CLAUDE.md`, because it skips `AGENTS.md` once a `CLAUDE.md` exists.
- Cursor's `.cursor/rules/musterbook.mdc` is not read by Grok Build's Terminal UI, so Grok Build relies on
  `AGENTS.md` (or a plain `.md` in `.grok/rules/`, which you can choose with `--path grok-build=.grok/rules/musterbook.md`).
- T3 Code needs no target of its own. `--target t3-code` means `claude-code` and `codex`.
- When both `CLAUDE.md` and `AGENTS.md` are synced, Grok Build reads both and sees the repo rules twice.
  Cursor sees them twice too when `AGENTS.md` exists. It is harmless, only longer context; `sync` prints a note.

### Grok Build: verified versus assumed

**Verified** (xAI's own docs and the open-source Grok Build repository):

- The instruction file names and the rules folders listed in the table, including that `.mdc` files are
  not loaded by the Terminal UI. Sources: [AGENTS.md (Terminal UI)](https://docs.grok.com/build/features/project-rules)
  and [`12-project-rules.md` in xai-org/grok-build](https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/docs/user-guide/12-project-rules.md).
- Skills locations and the `SKILL.md` format: [`08-skills.md` in xai-org/grok-build](https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/docs/user-guide/08-skills.md).
- MCP: `grok mcp add`, with `--scope project` writing `.grok/config.toml`, from the
  [CLI source](https://github.com/xai-org/grok-build/blob/main/crates/codegen/xai-grok-pager/src/mcp_cmd.rs).
  The `[mcp_servers.<name>]` table with `command` / `args` / `url` appears in third-party guides that quote
  the official docs ([example](https://metagrok.io/how-to/add-mcp-servers-in-grok-build)); the official MCP
  page itself was not fetched (404 at the URL tried), so treat the exact table format as second-hand.

**Assumed, not verified:**

- The exact name of a global instruction *file* directly in `~/.grok/` (for example `~/.grok/AGENTS.md`).
  The docs say "global rules in `~/.grok/`" and document `~/.grok/rules/*.md`. Musterbook therefore writes the
  user-level copy to `~/.grok/rules/musterbook.md`, which is documented as always scanned.
- Grok Build has two surfaces. The Terminal UI behaves as above. The Agents Window (desktop) uses
  `.cursor/rules/*.mdc`, `AGENTS.md` and `.cursor/mcp.json` ([Rules in the Agents Window](https://cursor.com/docs/context/rules)
  is the page it renders). Sync writes both `.cursor/rules/musterbook.mdc` (cursor target) and `AGENTS.md`,
  so both surfaces are covered.
- Whether Grok Build loads project rules before folder trust is granted: the repository docs say startup
  loading requires folder trust (`--trust` or an interactive grant).

### Other sources

- Claude Code: [How Claude remembers your project](https://code.claude.com/docs/en/memory), [Skills](https://code.claude.com/docs/en/skills).
- Codex: [AGENTS.md](https://developers.openai.com/codex/guides/agents-md), [Skills](https://developers.openai.com/codex/skills), [MCP](https://developers.openai.com/codex/mcp).
- Cursor: [Rules](https://cursor.com/docs/context/rules), [Skills](https://cursor.com/docs/context/skills), [MCP](https://cursor.com/docs/context/mcp). These pages currently render under Grok Build / "SpaceXSI Docs" branding.
- T3 Code: [Supported agents](https://t3code.org/agents), [Claude Code in T3 Code](https://t3code.org/agents/claude-code), [Outside agents](https://t3.codes/docs/outside-agents).

## Rules

A rule is a memory note with `kind: rule`, or with the tag `rule`. Add one with:

```sh
musterbook add memory "Run tests before committing" --kind rule --body "Run the tests before every commit."
musterbook add memory "Use the repo's test runner" --kind rule --repo . --body "Use make test here."
```

- No `repo` key: the rule is **global** and goes to every tool's user-level file (and to Cursor's repo `.mdc`,
  because Cursor has no user-level rules file).
- `repo: <id>`: the rule applies only in that repository. The id is the normalised git remote
  (`git@example.org:team/widgets.git` becomes `example.org/team/widgets`), or the folder path when there is
  no remote. `--repo .` fills it in from the current repository.
- `repo` is an optional flat front matter key, written after `agent`. Readers that do not know it ignore it.

## Targets

| Target | Repo file | User-level file | Repo skills | User skills |
|---|---|---|---|---|
| `claude-code` | `CLAUDE.md` | `~/.claude/CLAUDE.md` | `.claude/skills/` | `~/.claude/skills/` |
| `codex` | `AGENTS.md` | `~/.codex/AGENTS.md` | `.agents/skills/` | `~/.agents/skills/` |
| `cursor` | `.cursor/rules/musterbook.mdc` (`alwaysApply: true`) | none: the repo file carries global rules | `.cursor/skills/` | `~/.cursor/skills/` |
| `grok-build` | `AGENTS.md` (shared with `codex`) | `~/.grok/rules/musterbook.md` | `.grok/skills/` | `~/.grok/skills/` |
| `t3-code` | same as `claude-code` and `codex` | same | same | same |
| `dir:<path>` | `<path>/musterbook.md` (global and repo rules) | | | |

`CODEX_HOME` and `GROK_HOME` move the Codex and Grok Build folders. Each target is one row in
`src/sync/targets.rs`; `--path <target>=<file>` picks another repo-relative file for one run.

Selection: `--target` (repeatable) or `--all`. With neither, sync uses every tool **detected** here: its
file or folder exists in the repository (`CLAUDE.md`, `.claude`, `AGENTS.md`, `.codex`, `.cursor`,
`.cursorrules`, `.grok`), or, for user-level files, its folder exists in your home folder (a tool found
in the repo also gets its user-level file). `--scope repo|global|both` limits which files are touched.
`--repo <dir>` chooses the repository (default: the current folder).

## The managed block

```markdown
<!-- musterbook:begin v1 hash=0123456789abcdef -->
<!-- Generated by `musterbook sync` ... -->

## Run tests before committing

Run the tests before every commit.
<!-- musterbook:end -->
```

- Sync writes only between the two markers. Text outside them is copied byte for byte, and a block is
  added at the end of a file that has none.
- `hash` is a short SHA-256 of the text between the markers. If the text no longer matches, somebody
  edited it by hand: that is **drift**.
- Markers inside fenced code blocks are ignored. A broken block (no end marker, two blocks, or a newer
  version) is reported and never modified.
- The file Musterbook owns entirely, `.cursor/rules/musterbook.mdc`, gets Cursor's front matter once when it is
  created and then a managed block like the others, so hand edits anywhere in it are caught as drift.
- Symlinked files are never written through.

## Commands

```sh
musterbook sync --status          # each target, its file, and in sync / out of date / drifted / missing
musterbook sync --dry-run         # show the diff; write nothing
musterbook sync                   # write the blocks for detected tools
musterbook sync --target cursor --target grok-build
musterbook sync --all --scope global
musterbook sync --import-drift    # keep hand edits: stage them as an import plan
musterbook sync --force           # replace hand-edited blocks (the edits are lost)
```

Sync exits 1 when a file was left alone because of drift, or a file could not be managed.
All writes are atomic (temp file, fsync, rename). Before anything is written, the rules are checked by the
same secret tripwire as every other write; if one looks like a key, nothing is written and the key is not
printed. `op://` references are allowed.

## Drift

When a block was edited by hand, sync leaves it alone and tells you. Two ways forward:

- `--import-drift` stages the edited text as an import plan. Each `##` section becomes a candidate with
  `kind: rule`, and the importer compares it with your notes: new, duplicate, near duplicate or conflict.
  Review with `musterbook import show`, then apply with `musterbook import apply` (new sections) or
  `musterbook import apply --only <id> --resolve replace` (a changed rule updates its note). Then run
  `musterbook sync` to rewrite the block from the store.
- `--force` overwrites the block with what the store says.

If the store changed *and* the block was edited, the block still counts as drifted and is left alone.

## Skills everywhere

```sh
musterbook skill install --all                 # every skill in the store, into each tool found on this machine
musterbook skill install --all --target grok-build --target cursor
musterbook skill install --all --link          # symlink each skill folder back to the store instead of copying
musterbook skill install --all --scope project # the repo's skills folders
```

`--all` installs every skill under `skills/` plus the bundled Musterbook skill (unless the store has its own
`musterbook`). Copies are create-only unless `--force`, keep other files in the folder, and never follow
symlinks. `--link` points the tool's `<skills>/<name>` at the store folder, so an edit shows up
everywhere; it refuses to replace a real folder. The bundled skill has no folder in the store, so it is copied.

## Repo scoping in search

`musterbook.memory.search` accepts `repo`: a git remote URL, a path, `.` for the server's working folder, or
`all`. Without it, the repository around the server's working folder is used (a client usually starts the
server in the project folder), and results are that repository's notes plus global notes. With no working
folder known, nothing is filtered. Skills, routines and plans are never filtered. `musterbook search --repo .`
does the same on the command line.

## Limits

- Sync copies rules; it does not read the agents' files back except for drift.
- Only the repository's top-level instruction files are managed, not nested ones.
- Nothing is deleted: removing a rule from the store refreshes the block on the next sync, but sync does
  not remove a block or a file.
- Sync does not edit MCP configuration files; it only lists where each tool keeps them.
