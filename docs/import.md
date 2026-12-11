# Importing memories from other tools

`musterbook import` reads another tool's memory or rules, shows you what is new, what you already have and what disagrees, and writes only what you approve. Reviewing never changes your memory folder.

```
musterbook import <adapter> <path>      stage a plan and print the review (nothing is written)
musterbook import apply [PLAN]          write the NEW items of a plan (asks you to confirm)
musterbook import apply --only c-1a2b3c4d,c-9f8e7d6c [--resolve new-file|replace]
musterbook import show [PLAN] [--id c-1a2b3c4d]    review again, or one item in full
musterbook import list | clean | adapters
```

`--dry-run` on `import <adapter>` is the default and only mode. `apply --dry-run` lists what it would write.

## Adapters

| Adapter (aliases) | Reads | Becomes |
|---|---|---|
| `claude-code` (`claude`) | `CLAUDE.md`, `CLAUDE.local.md`, `.claude/CLAUDE.md`, `.claude/rules/**/*.md` in a project folder; `~/.claude` (user `CLAUDE.md`, `rules/`, and every `projects/*/memory/` auto memory folder); or any single file | `CLAUDE.md` and rules are split at `##` headings, one memory per section. Auto memory topic files are one memory each: `type: user\|feedback` becomes `preference`, `project` becomes `project`, `reference` becomes `fact`, and `modified` becomes `updated`. `MEMORY.md` is an index and is skipped. A rule's `paths:` becomes an "Applies to" line. |
| `agents-md` (`codex`) | `AGENTS.md` and `AGENTS.override.md`: a file, a repository folder (4 levels deep), or `~/.codex` | One memory per `##` section. |
| `cursor` | `.cursor/rules/**/*.mdc` and the legacy `.cursorrules` in a project folder, or one rule file | One memory per `.mdc` rule, with its `description`, `globs` and `alwaysApply` kept as text. Cursor's `globs: **/*.ts` is not valid YAML, so front matter is read line by line. User Rules live in Cursor's settings, not on disk, and cannot be imported. |
| `mem0` (`json`, `jsonl`) | A Mem0 `get_all` / dashboard JSON export (`{"results": [...]}`) or a bare array, or JSON Lines. Any record with `memory`, `text`, `content` or `fact` is read. | One memory per record. `id` becomes the import key, `created_at`/`updated_at` are kept, `categories` and `metadata.type` choose tags and kind. Records that are expired or marked deleted are skipped. Schema-shaped exports from `create_memory_export` hold no memory text and are rejected. |
| `markdown` (`md`, `basic-memory`, `obsidian`, `text`) | A folder of notes (Basic Memory, Obsidian, anything), or one `.md` / `.txt` file | A folder gives one memory per file: `title`, `tags`, `type`, `created`/`modified` come from front matter, Basic Memory's `permalink` is the import key, and the body (including observations and `[[links]]`) is kept as written. `.obsidian` and other dot folders are skipped. A single file is split by `--split auto\|bullets\|headings\|paragraphs\|file`; auto picks bullets for a pasted list, headings for a document with two or more `##`, else the whole file. |

ChatGPT and Claude.ai: neither gives you a memory file. OpenAI documents no saved-memory file in its data export (the `conversations.json` in it holds chat transcripts), and Anthropic's own guidance for Claude is to have it write out its memories as text. Ask the assistant to list what it remembers, save the answer as a `.md` or `.txt` file and import it with `musterbook import markdown`.

## How each candidate is classified

Every candidate goes through the secret check first, then is compared with every note in `memory/` (read from the files, so the index can be stale or missing) and with earlier candidates in the same import.

| Class | Rule | Applied by default |
|---|---|---|
| `new` | none of the below | yes |
| `duplicate` | same text after lowercasing and dropping punctuation and spacing (a leading `# Title` that repeats the title is ignored) | never |
| `near-dup` | word 3-shingle Jaccard similarity of **0.70** or more, or at least **90%** of the shorter text is contained in the other (both need 4 or more shingles) | only with `--only` |
| `conflict` | same title (slug), or imported from the same place before (`imported_from`), but different text | only with `--only` |
| `refused` | looks like a key, token, password or credential (the same check as `memory.write`; `op://` references pass) | never |
| `invalid` | body over 256 KiB | never |

Near duplicates and conflicts show a line diff of the stored note against the import, plus a word diff when one line changed:

```
  c-18e0343e  CONFLICT  0%  Prefers tabs over spaces in every editor
      != memory/prefs/indent.md (same title, different text)
      --- memory/prefs/indent.md (store)
      +++ import export.json:7f1c2a9e-0b1d-4c55-9a1e-333333333333
      @@ -1,1 +1,1 @@
      - Alex prefers spaces over tabs in all files
      + Prefers tabs over spaces in every editor
      ~ [-Alex prefers spaces over-] {+Prefers+} tabs {+over spaces+} in [-all files-] {+every editor+}
```

Refused items show only the kind of finding, the field and the line. The text is never printed and never saved in the plan.

## Applying

`musterbook import apply` is a human step. It prints what it will write and asks `proceed? [y/N]`. Without a terminal it refuses unless you pass `--yes`. There is no MCP tool that applies an import.

- New files go under `memory/imports/<adapter>/...` and never overwrite anything: a taken path gets `-2`, `-3`.
- Each note gets `source: import:<adapter>`, `imported_from: <stable key>` (so a re-import of changed text shows up as a conflict, not a duplicate), a tag `imported`, and the original `created` / `updated` when the source knew them. File-based sources fall back to the file's modified time. You can move or rename the files freely; the `mem_` id stays.
- `--resolve new-file` (default) writes a conflicting or near-duplicate item as a separate note and leaves yours alone. `--resolve replace` replaces the body of the matched note, keeps its id, `created`, `source` and title, sets `last_source: import:<adapter>`, and merges tags. It only goes through if the note still has the exact hash it had at preview time, so an edit you made in Hashmark in between is never lost.
- The store is checked again at apply time. An item that became a duplicate is skipped.
- A plan can be applied more than once; items already written are skipped.

Plans are staged in the cache folder (`<cache>/Musterbook/<root hash>/import/imp_*.json`, readable only by you), not in your memory folder. They are disposable: delete the cache and nothing in your notes changes. `musterbook import clean` removes them.

## For agents

`memory.import_preview` (MCP, read-only) returns the staged plan: counts, each item's class, title, target path, match and diff. It cannot create a plan, read other files or apply anything.
