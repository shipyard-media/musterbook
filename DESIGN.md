# Musterbook v0.1: design

Status: milestones 1-3 built and tested on Linux (Dec 11, 2026). Released as v0.1.0. The name is Musterbook.

## 1. Contract: where it comes from

There is no CONTRACT.md or `stack-contract` repo yet. The contract is the Grok Bot page *Mac-first open-source agent stack: architecture and interop contract* (Draft v0.1, canvas `af14bce9-5d2d-48bd-af48-35fd274c69aa`, Dec 11 2026) plus its Musterbook brief, as corrected by the parent (Hashmark ships live file watching and `hashmark file.md` only: **no URL scheme, no `hashmark mcp`**). Planloop's schemas at `/workspace/planloop/contract/schemas/` (JSON Schema 2020-12, `urn:planloop:schema:1:*`) and `SPEC.md` §11 are the machine-readable half. Musterbook depends only on plain Markdown, atomic writes and file watching. `doctor` uses our own schema validation.

Tags used below: **[contract]** stated by the page/brief/planloop schemas; **[proposed]** ours, needs a yes from planloop or the maintainer.

## 2. Language

Rust, edition 2021, single crate `musterbook` (lib + bin), Apache-2.0. [contract] The page recommends Rust for planloopd/tided and Apache-2.0 for libraries/daemons; planloop's workspace is Rust and uses `rusqlite` (bundled) and `jsonschema`. Same crates here, so a later shared contract crate costs nothing. Also `dirs` (platform cache directory) and `toml` (`.musterbook.toml`). Deps: rusqlite (bundled SQLite with FTS5), serde/serde_json/serde_yaml_ng, jsonschema (no default features, no network), notify (FSEvents on macOS, inotify on Linux), sha2, regex, ulid, time, clap, libc (flock).

## 3. Layout: content root and cache

**Standalone rule (maintainer, Dec 11):** each product works alone. No product name from the stack appears in Musterbook's paths, file formats, schema ids or binary. planloop, exeat and Hashmark are optional integrations.

```
~/Musterbook/                    content root, visible, Markdown only
  memory/**/*.md              notes, any depth (Musterbook writes)
  skills/<name>/SKILL.md      + optional scripts/ resources/ (Musterbook reads; `add skill` scaffolds)
  routines/<name>.md          (Musterbook reads; `add routine` scaffolds)
  .musterbook.toml               optional: [[extra_roots]] path=..., kind="plan", readonly=true

~/Library/Caches/Musterbook/<root hash>/    macOS derived state
$XDG_CACHE_HOME/Musterbook/<root hash>/     Linux (default ~/.cache/Musterbook/<root hash>/)
  index.sqlite (+ -wal, -shm) derived; delete any time
  musterbook.lock                advisory flock serialising Musterbook writers
  root                        text marker naming the root this cache belongs to
```
- Root: `--root`, else `$MUSTERBOOK_HOME`, else `~/Musterbook`. A leading `~/` is expanded.
- Cache base: `$MUSTERBOOK_CACHE`, else `<dirs::cache_dir()>/Musterbook`. `<root hash>` is the first 16 hex chars of sha256 of the canonical root path (absolute and lexically normalised when the root does not exist yet), so different roots never share an index.
- **plans/ is not built in.** Extra read-only roots come from `<root>/.musterbook.toml` and/or `MUSTERBOOK_EXTRA_ROOTS` (`:`-separated; relative paths resolve against the root; duplicates removed). Only `kind = "plan"` is supported, and `readonly = false` is rejected. planloop's plans default to `~/Planloop/plans` (`$PLANLOOP_HOME/plans`); Musterbook does not auto-detect it, the person opts in. Plans are indexed as `plans/<rel>.md` (or `plans/<folder>/<rel>.md` when several plan roots are configured), validated with planloop's plan schema as warnings, and never written. A config error is a `doctor` error; a missing extra root is a warning.
- **Write temps** are hidden siblings of the target, `.<name>.musterbook-<pid>-<nanos>-<n>.tmp`, in the target's own directory. Chosen over a hidden `.musterbook/` in the root because a sibling is guaranteed to be on the same filesystem even if a subfolder is a separate mount or symlink to another volume, needs no extra visible-folder state, and is removed on failure. Dot-prefixed names are skipped by the scanner, and `doctor` reports stale ones (>10 min) and removes them with `--fix`.
- The lock lives in the cache. If someone deletes the cache while a writer holds the lock, a new writer creates a new lock file; correctness does not depend on the lock alone, because create-only writes use `link()` and updates use compare-and-swap on the content hash.
- Dot-files and dot-dirs are never indexed. Only `SKILL.md` is indexed inside skills. `musterbook paths [--json]` prints the resolved root, cache and extra roots.
- Deleting the cache loses nothing: the next command recreates and rebuilds it from the Markdown files (tested, including extra-root plans).

## 4. Front matter (all carry `schema: 1`) [contract]

Shared JSON Schemas live in `schemas/`. Unknown keys are allowed and preserved everywhere (readers ignore unknown fields).

| Type | File | Required | Optional |
|---|---|---|---|
| memory | `memory.frontmatter.schema.json` | `schema id kind title created updated source` | `last_source agent repo confidence tags links supersedes` |
| skill | `skill.frontmatter.schema.json` | `schema name description` | `tools approvals policy version tags updated last_source source` |
| routine | `routine.frontmatter.schema.json` | `schema name schedule` | `agent skill approval enabled description updated last_source source` |
| plan | `contract/plan.frontmatter.schema.json` (planloop's, verbatim copy) | `schema id status conv owner` | `run title created updated` |

- `kind`: `fact | preference | project | person | decision` [contract], plus `rule` and `handoff` [proposed, §14].
- `repo`: optional, flat. Scopes a note to one repository (normalised git remote, else a path); absent means global [proposed, §14]. `confidence`: `high|medium|low` [contract].
- `id`: `mem_` + 26-char ULID, generated by Musterbook, stable across rename [contract prefix; ULID body proposed]. Skills and routines are identified by `name` (= directory / file stem), not an id.
- Timestamps: RFC 3339 with offset, local time by default (`2026-12-11T10:02:00-08:00`), unquoted.
- `source`: `conv_… | run_… | tc_… | user | cli | mcp:<client> | import:<what>` [proposed, see §10, item 4]. It is the **original** provenance and `append` never changes it (maintainer, Dec 11). `last_source`: flat, same allowed values, the latest appender; set on every append. A note that has no `source` gets one from its first append. `agent`: MCP client name of the last writer [proposed].
- `updated`: time of the last Musterbook write (agent, MCP or CLI). A human edit in Hashmark does **not** bump it (maintainer, Dec 11); the file mtime, stored in the index, is the human-edit time.
- **Terminators** (agreed with planloop): readers accept `---` or `...` as the closing line, which must be within the first 1,000 lines of the file (line 1 is the opening `---`; Hashmark's rule). If none is found the block is an error. Writers only ever emit `---`.
- **Flat keys**: every key in our schemas is a scalar or a list of scalars, so Hashmark's Show Front Matter table renders all of them. Skill `policy` is a plain string. Skill `approvals` is a flat list of `server.tool=allow|ask|deny` entries, e.g. `approvals: [mail.send=ask, git.push=deny]`; `doctor` flags a tool listed twice. Nothing nested remains.
- Skill `tools: [server.tool]` allow-list uses the dotted `server.tool` form with `*` wildcards [contract]. `approvals: [server.tool=allow|ask|deny]` (flat list, see above) [proposed; may only tighten exeat policy]. `policy` = exeat profile name [contract].
- Readers accept `schema` ≤ 1 and refuse higher with no writes [contract]. `write`/`append` return `future_schema`; `doctor` reports "newer than this reader" and skips validation.
- Hand-written notes without front matter are indexed and searchable; `doctor` warns; the first `memory.append` adds front matter (id, title from H1, created from mtime).

### Canonical key order

Writers emit front matter keys in this order. Readers accept any order, and unknown keys are kept where the person put them (Musterbook never reorders an existing file, so an `append` only touches the keys it changes). Optional keys that are absent are simply skipped. `schema` comes last so the version marker sits at the bottom of the block, next to the body.

| Type | Order |
|---|---|
| memory | `title, kind, tags, agent, repo, source, last_source, created, updated, confidence, links, supersedes, id, schema` |
| skill | `name, description, version, tools, approvals, policy, schema` |
| routine | `name, schedule, enabled, skill, agent, approval, schema` |

Skill and routine keys that are not in the list (`tags`, `updated`, `source`, `description` on routines) go after the listed ones and before `schema`. Plans keep planloop's order; Musterbook never writes plans.

The valid fixtures in `fixtures/valid/` are laid out as a Musterbook root (`memory/`, `skills/`, `routines/`), so `musterbook --root fixtures/valid doctor` works directly. Plan fixtures are a separate extra root in `fixtures/extra-roots/plans/`. A test copies them to a temporary root, runs `doctor`, checks the order, and checks that every memory kind is present.

Slugs and paths: `memory.write` slugifies each path component (lowercase, `[a-z0-9-]`, ≤64), appends `.md`, and defaults to `slug(title)`. Rejected: absolute paths, `..`, empty or dot-prefixed components, control chars, symlinked components, >200 chars. Reads accept existing hand-named files verbatim.

## 5. Writes, atomicity, concurrency

- `write_atomic`: hidden temp file next to the target (same directory, same filesystem), `write_all`, `fsync`, then `rename` (or `link` for create-only), then `fsync` of the directory. Temps are dot-prefixed and removed on failure, so they are never indexed. Replaced files keep their mode.
- **Never overwrite by default**: create uses `link()`, which fails if the target exists; `overwrite: true` is an explicit flag.
- **Compare-and-swap**: `expected_hash` (sha256 of the whole file, returned by every read/write) is re-checked immediately before the rename, so a Hashmark edit between an agent's read and write yields `conflict`, not a lost update. `append` re-reads and retries up to 6 times if a human edit lands mid-write. The remaining window is microseconds and can only be closed by cooperative locking, which Hashmark does not do.
- **Multi-agent**: one advisory `flock` on `<cache>/musterbook.lock` serialises Musterbook writers across threads and processes (tests: 12 racing creates, 24 racing thread appends, 8 racing process appends).
- Every write sets `updated` and `source` (and `agent` over MCP). `append` edits those keys textually in place, so front matter comments, key order and unknown keys are untouched. On `overwrite`, `id` and `created` are kept.
- Size cap 256 KiB per write.

## 6. Index (`index.sqlite`) [contract]

WAL, `busy_timeout` 10 s, `PRAGMA user_version = 1`. A version mismatch drops and rebuilds all Musterbook tables in one `BEGIN IMMEDIATE`.

```
docs(id, path UNIQUE, corpus, doc_id, kind, title, tags, front JSON, updated, mtime_ns, size, hash, indexed_ns, parse_error)
chunks(id, doc → docs ON DELETE CASCADE, ord, heading, text)
chunks_fts USING fts5(text, heading, title, tags, tokenize='porter unicode61 remove_diacritics 2')   -- rowid = chunks.id
```
- Chunks: split on Markdown headings (fence-aware), packed to ≤1200 chars; a skill's `description` is its first chunk. Single-line HTML comments (plan `<!-- step:sN -->` markers) are stripped from indexed text.
- Ranking: `bm25(text 1, heading 2, title 3, tags 2)`; best chunk per file; snippet with `[hit]` marks. Query text is tokenised to quoted terms (AND, last term prefix; falls back to OR), so FTS syntax in a query is harmless.
- **Sync** (`sync_index`, run before every search and by `reindex`): stat every indexable file; unchanged `(mtime_ns, size)` → skip; otherwise hash, re-chunk only if the hash changed; delete rows for vanished files. Files modified within 2 s of indexing are always re-hashed (racy-timestamp guard). Cost is one `stat` per file, fine to thousands of notes.
- **Watch** (`musterbook watch`, and inside `musterbook mcp` unless `--no-watch`): `notify` recommended watcher, i.e. FSEvents on macOS, inotify on Linux, on `memory skills routines`, on each extra root, and (non-recursively) on the root so `.musterbook.toml` edits resync; 100 ms debounce, then indexes the touched paths (or a full sync on renames/removes). If no native watcher starts, or `--poll`, a 1 s poll runs instead. Linux measured: create 125 ms, atomic replace 105 ms, delete 105 ms. **FSEvents is untested** (no Mac here); sync-before-search means a missed event cannot return stale results.
- `reindex` deletes the root's cached `index.sqlite*` and rebuilds. Every operation opens the DB fresh, so deleting it under a running server is safe. Tested: delete → rebuild → identical search results and doc list; wrong `user_version` self-heals.

## 7. MCP server: `musterbook mcp`

stdio, newline-delimited JSON-RPC 2.0, protocol **2025-06-18** (also answers 2025-03-26 and 2024-11-05; unknown requested version → 2025-06-18). `structuredContent` only on 2025-06-18; text content always. Logs go to stderr only; stdout is protocol only. Tool errors are `isError: true` with `{"error": code, "message": …}`; protocol errors use JSON-RPC codes. Tool annotations set (`readOnlyHint` etc.). Batching rejected per the 2025-06-18 spec.

| Tool | Input | Output |
|---|---|---|
| `memory.search` | `query`, `scope` (memory\|skills\|routines\|plans\|all, default memory), `kind?`, `tag?`, `limit?` (≤50) | `{count, results:[{path,id,kind,title,heading,snippet,score,updated,corpus}]}` |
| `memory.read` | `id` or `path` (memory/, routines/, plans/) | `{path, front_matter, body, hash, parse_error}` |
| `memory.write` | `title`, `body`, `path?`, `kind?`, `tags?`, `links?`, `confidence?`, `source?`, `overwrite?`, `expected_hash?`, `id?` | `{path, id, hash, created}`. `id` (with `overwrite`) changes that note where it is: `source`, `created` and every key not set stay, `last_source` says who changed it, and `source: user` leaves `agent` alone |
| `memory.list` | `limit?` (≤5000, default 100) | `{count, notes:[{id,path,title,kind,agent,source,repo,created,updated,preview}]}`, newest first, read from the files. `id` is null for a note without front matter |
| `memory.append` | `id` or `path`, `text`, `source?`, `expected_hash?` | `{path, hash, front_matter_added}` |
| `skills.list` | none | `{count, skills:[{name,description,path,tools?,approvals?,policy?}]}` |
| `skills.read` | `name` | `{path, front_matter, body, hash, resources:[…]}` |
| `skills.write` | `name?` (kebab-case; may come from `body`'s front matter), `description?`, `body` (instructions, or a whole SKILL.md whose front matter is merged), `version?`, `tags?`, `tools?`, `approvals?`, `policy?`, `source?`, `overwrite?`, `expected_hash?` | `{path, name, hash, created}`. Same rules as `memory.write`: atomic, create-only unless `overwrite`, `expected_hash` compare-and-swap, secret refusal; front matter is validated against the skill schema. On overwrite `source` is kept and the editor goes to `last_source`. Other files in the skill folder are untouched. |
| `memory.delete` | `id` \| `path`, `expected_hash?` | `{path, deleted}`. One note under `memory/`. Marked destructive. |
| `skills.delete` | `name`, `expected_hash?` | `{path, name, deleted, removed_dir, kept_resources}`. Deletes `SKILL.md` only; the folder goes only if empty. Marked destructive. |
| `memory.import_preview` | `plan?` (imp_ id, default latest), `include_diffs?`, `limit?` (≤200) | `{plan, adapter, counts, total, items:[{id,class,title,origin,target,matches?,diff?,preview?,findings?}]}`. Read-only view of a plan staged by the CLI (§13). It cannot create a plan, read other files or apply one. |

Error codes: `exists conflict secret_refused invalid invalid_path not_found future_schema too_large io index parse`. `source` defaults to `mcp:<clientInfo.name>`; `agent` is always the client name. `--underscore-names` advertises `memory_search` etc. for clients that reject dots in tool names (the Claude API does); both spellings are always accepted. Skills can be written and deleted over MCP (`skills.write`, `skills.delete`; overwrite keeps existing front matter keys the request does not set, unknown keys included); routines and plans are read-only over MCP.

Client configs: `examples/claude_desktop_config.json`, `examples/codex_config.toml`, `examples/claude_code.sh`, `examples/planloop_config.yaml`. The stdio test launches the binary using the `args` from the Claude Desktop snippet. `memory.search` scope `plans` and `plans/` paths only return results when a plan extra root is configured.

The `initialize` result carries `instructions`, a short version of the agent skill's rules: read freely at task start and when context is missing, write only when the user asks or approves, set `source`, never store secrets, imports are applied by a person. The full text is the bundled skill (`skills/musterbook/SKILL.md`, §13).

## 8. Secret guard [contract: refuse key-like writes]

`redact::scan` runs on title, body, tags, links, source and append text before any file is touched; a hit returns `secret_refused` with kind, field and line, never the value. Rules: private key blocks; AWS, Anthropic, OpenAI-style, GitHub (classic + fine-grained), Slack, Google, Stripe, xAI keys; JWTs; `Bearer` tokens ≥24 chars; `scheme://user:pass@` URLs; `api_key|secret|token|password…[:=]value` assignments where the value is ≥10 chars, has letters and digits, entropy ≥3.0 and is not a placeholder. `exeat-placeholder-*` tokens are blanked (token only, not the line) before scanning, so a real key on the same line is still refused. The exact tokens `exeat-egress-anthropic-placeholder`, `exeat-egress-openai-placeholder` and `exeat-egress-xai-placeholder` are blanked as whole whitespace-delimited tokens before scanning, so a longer token or a real key on the same line is still refused. **1Password references are allowed** (maintainer, Dec 11): `op://vault/item/field` (and `?attribute=…`) is blanked out of a line before scanning, because it names a secret without containing it; a real key-like value on the same line is still refused. Five cases for this are in `fixtures/secrets/cases.json`, for planloop to mirror. `doctor` rescans every existing file (front matter + body), so a human paste in Hashmark is caught too. It is a tripwire, not a vault (a prose "my password is hunter2" passes). Shared cases: `fixtures/secrets/cases.json` (28 cases; parts concatenated at test time so no key-like literal is stored).

## 9. CLI

`musterbook init | add memory|skill|routine | search | show | reindex | paths [--json] | doctor [--json] [--fix] | watch | mcp | schema <type> | import … | skill install|show` (the last two are §13); global `--root`. `doctor` exits 1 on errors. It checks: front matter parse and schema (plans: warnings only), name/dir mismatch, duplicate ids/names (error) and identical bodies/titles (warn/info), orphan skill dirs, stray files in `skills/`, links to missing notes, routines naming missing skills, duplicate plan step ids, stale index rows, leftover temp files, secrets.

## 10. Reply to planloop (SPEC.md §11)

1. **common.schema.json.** Ours: only `mem_` (ULID, 26 chars, fits your `{4,32}`) and `plan_` (yours). Skills and routines are identified by `name`, which is also their path and what `tools:`/`skill:` reference, so **no `skl_`/`rtn_`**. Timestamps: your RFC 3339-with-offset pattern verbatim. `schema: N`: integer, accept ≤ N, refuse higher with no writes: same rule, same wording. We embed your `common.schema.json` byte-for-byte (test fails on drift). Suggested additions to common (currently in our `musterbook-common.schema.json`): `source`, `toolRef`, `kebabName`, `tags`. Optional hardening: `relPath` could also forbid `\` and NUL.
2. **Plans.** Musterbook indexes plan folders read-only when configured as extra roots (no built-in `plans/`) and validates with your plan schema as *warnings*. `<!-- step:sN -->` markers and unknown keys are tolerated (stripped from indexed text; tested; your plan fixtures run through our validator in CI). We add a `duplicate-step-id` warning. Required `conv` is yours; we do not require more.
3. **memory.read / memory.write trace events.** **planloopd emits them**; Musterbook never touches `sessions/` (it has no conv/run/tc/seq, and a second writer would break your gap-free `seq`). Every Musterbook result returns `path` (root-relative, `memory/…`), `id` (mem_…) and `hash` (sha256 hex, 64 chars), so planloopd fills `{type:"memory.read", path, mem}` and `{type:"memory.write", path, mem, hash}` straight from the tool result. Ask: map `memory.append` to `memory.write`, and allow optional `hash` on `memory.read`.
4. **`source`.** Same key, values: `conv_…` | `run_…` | `tc_…` | `user` | `cli` | `mcp:<client>` | `import:<x>`. planloopd should pass `source: run_<id>` on every write/append (finer than conv; your runs table maps run → conv) and fall back to conv. Musterbook validates the pattern and refuses free text. Agent identity goes in the separate `agent` key. **Decided (maintainer, Dec 11):** `append` keeps the original `source` and records the latest appender in the flat key `last_source` (same value set). Please confirm `last_source`.
5. **index.sqlite: split.** Musterbook's index stays Musterbook-only, now in the user cache (`~/Library/Caches/Musterbook/<root hash>/index.sqlite`); planloopd keeps `runs/events/approvals_cache` in its own file. Reasons: (a) `PRAGMA user_version` is one integer per file and Musterbook drops/rebuilds its tables on mismatch; (b) our promise "delete `index.sqlite`, lose nothing" would break if it held `approvals_cache` (comes from exeat, not files) or an events mirror that is slow to replay; (c) WAL writer contention: per-event trace mirroring vs. our `BEGIN IMMEDIATE` sync transactions; (d) independent migrations and backup/exclusion rules. No cross-file joins are needed; match on ids in code.
6. **Secret tripwire.** Agree on one pattern set tested by one fixture file: `fixtures/secrets/cases.json` (28 cases). I ran your current `find_secret` against it: all prefix/key/bearer/private-key cases agree, and neither flags placeholders or hashes. Two gaps in yours: `NAME=value` credential assignments and `scheme://user:pass@host` URLs (our rules catch both). Suggest adopting these cases in your conformance suite and either adding those two rules or moving `find_secret` into the shared crate with Musterbook's rules as the superset.
7. **Names.** Server name = config key (`musterbook`); tool = MCP tool name; qualified = `musterbook.memory.search`. Same in skill `tools:`, exeat `tools:` rules and `tool.call.tool`. Your `tool.call` regex `^[a-z][a-z0-9_-]*\.[A-Za-z0-9_.-]+$` accepts it; `*` wildcards belong only in policy/skill allow-lists, not in events. Dotted MCP names are valid in 2025-06-18; Claude API clients reject dots, hence `--underscore-names`.
8. **Validator home.** Rust on both sides, so: shared JSON Schemas are the source of truth (yours in `contract/`, ours added beside them); each project validates against them. Longer term, one shared contract crate (schemas embedded, front matter split, `find_secret`, RFC 3339), depended on by git by both. Not now: Musterbook should not depend on `planloop-contract` by path (release coupling; it pulls the deprecated `serde_yaml`; its `parse_front_matter` errors on missing front matter while Musterbook must tolerate hand-written notes). Until then: verbatim copies + drift test + running your fixtures, as built.
- **seq**: per conversation file (single appender, gap-free, one `conv` per file) is right; Musterbook has no stake.

Fields planloop must confirm: (a) `source` value set; (b) `mem_` id body (ULID 26) inside `{4,32}`; (c) skill `approvals` map shape and "can only tighten" rule; (d) `tools:` entries are `server.tool` with `*` wildcards; (e) memory `agent`, `links`, `supersedes` optional keys; (f) root-relative `path` in trace events; (g) resolved: readers accept `---` or `...`, within the first 1,000 lines; writers emit `---`. (h) new flat key `last_source`. (i) skill `approvals` as a flat list of `tool=action` strings.

## 11. Not done / risks

- macOS FSEvents path and APFS behaviour untested (Linux inotify only). `flock`, `link()`, `rename` are POSIX; no iCloud/Dropbox folder support (a sync client can break atomic-rename assumptions).
- Skills and routines are not writable over MCP in v0.1 (CLI scaffolds only). No embeddings, sync or UI [out of scope].
- `updated` means the last Musterbook write; human edits are not reflected there by decision (see §4).
- Live-edit milestone 4 is covered at the library level (stale-hash conflict + retry tests), not yet against a real Hashmark session.
- One global lock: fine for personal scale.

## 12. Decisions and open questions

Decided by the maintainer (Dec 11): the name is **Musterbook**; keep verbatim schema copies for v0.1 with no `stack-contract` repo; `append` keeps the original `source` and records the appender in `last_source`; human edits do not bump `updated`; the secret guard allows `op://` references.
4. **Standalone (maintainer, Dec 11):** root `~/Musterbook`, cache in the user cache directory, plans only as opt-in extra roots, own schema ids `urn:musterbook:schema:1:*`. There is no automatic migration from the earlier shared-root layout: move `memory/`, `skills/` and `routines/` into `~/Musterbook`; its old index and lock files can be deleted.

Still open:
1. **Secrets**: should masked values (e.g. `sk-ant-…`, `****`) or other vault references (`env:NAME`, `keychain:…`) also be allowed? Today `op://`, `exeat-placeholder-*`, and the exact tokens `exeat-egress-anthropic-placeholder`, `exeat-egress-openai-placeholder` and `exeat-egress-xai-placeholder` pass.
2. **Old nested `approvals`**: skill files written with the earlier nested map are now schema errors in `doctor`. Do any exist outside fixtures? (None expected.)

## 13. Importing from other tools, and the agent skill (Dec 11)

User docs: `docs/import.md`, `docs/agent-skill.md`. Code: `src/import/` (adapters, classify, diff, plan and apply, CLI), `src/skillinstall.rs`, `skills/musterbook/SKILL.md`. Fixtures: `fixtures/import/`. Tests: `tests/import_adapters.rs`, `import_flow.rs`, `import_cli.rs`.

**Adapters and what was verified (web, Dec 11 2026).**
- `claude-code`: Claude Code docs "How Claude remembers your project": `CLAUDE.md`, `CLAUDE.local.md`, `.claude/CLAUDE.md`, `~/.claude/CLAUDE.md`, `.claude/rules/*.md` (only `paths` front matter is read by Claude Code), and auto memory at `~/.claude/projects/<project>/memory/` (`MEMORY.md` index plus topic files; `type: user|feedback|project|reference`; Claude Code writes a `modified` ISO 8601 field). Not verified in the docs: any other topic-file key (`name`, `description` are read if present).
- `agents-md`: Codex docs: `~/.codex/AGENTS.override.md` or `AGENTS.md`, then one of `AGENTS.override.md` / `AGENTS.md` per directory from the repo root down.
- `cursor`: Cursor docs "Rules": `.cursor/rules/**/*.mdc` with `description`, `globs`, `alwaysApply`; plain `.md` there is ignored by Cursor; `.cursorrules` is legacy; User Rules are not files.
- `mem0`: Mem0 docs (Get Memories, Export Stored Memories): `{count, next, previous, results:[{id, memory, metadata, categories, created_at, updated_at, expiration_date?}]}`; dashboard export is JSON. `create_memory_export` returns user-defined schemas with no memory text, so it is rejected. Also reads generic JSON/JSONL (`memory|text|content|fact`).
- `markdown`: Basic Memory `NOTE-FORMAT.md` (front matter `title type tags permalink`, `- [category]` observations, `[[relations]]`, all kept verbatim), Obsidian folders, and pasted lists.
- Considered and not built: a ChatGPT data-export adapter. OpenAI documents `conversations.json` (transcripts) and says its transfer flow does not carry memories; third-party posts disagree on whether a memory file exists, and none is documented. Claude.ai exports memory as text via "write out your memories" and has no memory file in its export documentation. Both go through `markdown` on a pasted text file. Re-check if OpenAI documents a memory file.

**Pipeline.** `preview` = parse, secret scan (title, body, tags, import key), classify, stage `imp_<ULID>.json` under `<cache>/<root hash>/import/` (0700 dir). Refused items keep only kind/field/line, never text. `apply` = separate human step (interactive `[y/N]` or `--yes`; no TTY and no `--yes` is an error). It re-scans, re-classifies against the current store, takes the store lock once, and writes with `Expect::Absent` (new files; a taken path gets `-2`...) or `Expect::Hash(hash at preview)` (`--resolve replace`). Applied ids are recorded in the plan so re-running is a no-op.

**Classification (thresholds in `import/classify.rs`).** exact = sha256 of lowercased alphanumeric words (a leading H1 equal to the title is dropped); near duplicate = Jaccard of word 3-shingles >= 0.70, or containment of the shorter in the other >= 0.90 with >= 4 shingles each; conflict = same title slug or same `imported_from`, different text; otherwise new. Candidates in one import are also compared with each other. Existing notes are read from the files, not the index. Cost is linear in the number of notes per candidate (fine to many thousands of notes; FTS is not needed).

**Written notes.** `source: import:<adapter>`, `imported_from: <adapter>:<stable key>` (new flat optional key; unknown keys are allowed by the memory schema), tag `imported`, original `created`/`updated` when known (front matter, Mem0 timestamps, Claude Code `modified`; else file mtime; `updated` is clamped to be >= `created`). `replace` keeps `id`, `created`, `source` and title, sets `last_source`, merges tags.

**MCP.** Added the seventh tool `memory.import_preview` (read-only, annotations `readOnlyHint`). **Interface change for planloop:** the tool list is now 7 entries; apply is deliberately not exposed. Tool-name mapping between dotted and underscore spellings now uses the tool table (the old blanket `_` to `.` replace would break `memory.import_preview`).

**Skill install.** `musterbook skill install --target claude-code|codex|cursor|store|dir:<path> [--scope user|project] [--force] [--dry-run]`: `~/.claude/skills/musterbook/`, `~/.agents/skills/musterbook/` (Codex; Cursor also scans it), `~/.cursor/skills/musterbook/`, `<root>/skills/musterbook/`, `<path>/musterbook/`. Atomic, create-only unless `--force`, refuses symlinks. The skill sets no `allowed-tools`, so installing it never pre-approves a tool.

**Limits.** Adapters read files only (no live API calls to Mem0 or others). Other front matter keys of the source are not carried over. Imported notes land under `memory/imports/<adapter>/` as `fact`/`preference`/`project` guesses from simple rules; the user can move them. Instruction files are split at `##` only. Plans in the cache are never pruned automatically (`import clean`). `imported_from` and a re-import of changed text yields a conflict, not an in-place update, unless `--resolve replace` is chosen. Interactive confirmation was tested with a pty by hand, not in CI. Not tested on macOS.

## 14. Multiple agents (Dec 11)

Goal: several coding agents on one machine (Claude Code, Codex, Cursor, Grok Build, and T3 Code, which drives others) read the same rules and skills, and memory can be scoped to the repository they are working in. User docs: `docs/sync.md` (with the sources checked for each tool). Code: `src/sync/`, `src/repo.rs`, `src/skillinstall.rs`. Tests: `tests/sync.rs`, fixture `fixtures/sync/`.

**1. Musterbook is the source; each tool's own file is a generated copy.** Rules are memory notes with `kind: rule` (or tag `rule`). `musterbook sync` writes them into the file each tool already reads: `CLAUDE.md` and `~/.claude/CLAUDE.md`, `AGENTS.md` and `~/.codex/AGENTS.md`, `.cursor/rules/musterbook.mdc` (`alwaysApply: true`), `AGENTS.md` and `~/.grok/rules/musterbook.md`, or `dir:<path>/musterbook.md`. Targets are rows in a table (`src/sync/targets.rs`), so adding a tool is adding a row. The copy lives only between `<!-- musterbook:begin v1 hash=... -->` and `<!-- musterbook:end -->`; everything outside is preserved byte for byte. `hash` is a short SHA-256 of the text between the markers. Writes are atomic, symlinks are never followed, and the secret tripwire runs on the rules before any file is written. A file Musterbook owns entirely (`musterbook.mdc`) still uses a block, so edits to its front matter or body are noticed too.

**2. Skills are installed everywhere.** `musterbook skill install --all` puts every skill in the store (plus the bundled Musterbook skill) into each tool's skills folder: `.claude/skills`, `.agents/skills`, `.cursor/skills`, `.grok/skills` (repo or `~`). By copy (create-only unless `--force`) or, with `--link`, as a symlink back to the store, so one edit reaches every tool. All four tools read the Agent Skills `SKILL.md` format.

**3. Memory is scoped to a repository, plus global.** New optional flat key `repo`, written after `agent` in the canonical order (`title, kind, tags, agent, repo, source, ...`). Its value is the normalised git remote (`host/owner/name`, lowercase, no scheme, credentials or `.git`), or the folder path when there is no remote. No `repo` means global. The remote is read from `.git/config` directly (worktrees and `commondir` followed); no `git` process is started. `memory.search` (MCP) takes `repo`; without it the repository around the server's working folder is used, and results are that repository's notes plus global notes. `all` turns the filter off. The CLI has `add memory --repo` and `search --repo`. Unknown keys are ignored by other readers, so planloop compatibility holds. Kinds gain two proposed values, `rule` and `handoff`; a reader that only knows the contract's five kinds can treat them as `fact`.

**4. Handoff notes (planned).** `kind: handoff` is accepted by the schema and by writes, but nothing creates or consumes them yet. Plan: an agent finishing a session writes a short note of where it stopped, what is next and what it learned, **only with the user's OK** (the same rule as any write), with `agent` set to the tool that wrote it and `repo` set to the repository. The next agent, possibly a different tool, finds it by searching with the repo scope. Open: whether a handoff should expire or be superseded automatically, and whether `musterbook sync` should put the latest handoff into the managed block.

**5. Conflicts are flagged by the importer's classifier.** If a person edits a generated block by hand, its text no longer matches the recorded hash: the block is *drifted*. Sync does not overwrite it. `musterbook sync --import-drift` stages the edited text as an import plan, where each `##` section is classified against the store as new, duplicate, near duplicate or conflict, with diffs. A person reviews it (`musterbook import show`) and applies it (`musterbook import apply`, with `--resolve replace` to update the existing rule). The same classifier therefore judges conflicts between a tool's file and the store, and between imports from different tools. `--force` discards the hand edits instead. Drift is only checked inside the block; edits outside it are kept and are not drift.

**Not done.** Sync does not remove blocks or files, manage nested instruction files, or edit MCP configuration. Drift in a whole-file-owned `.mdc` is detected, but its front matter is not regenerated if a person changes it. Not tested on macOS.
