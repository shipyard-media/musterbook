---
title: Agent stack field notes
kind: project
tags: [architecture, notes]
agent: claude-desktop
source: user
last_source: run_8fa3
created: 2026-12-05T09:10:00-08:00
updated: 2026-12-11T12:05:00-08:00
confidence: medium
links: [projects/musterbook.md, projects/exeat.md, decisions/index-sqlite-split.md]
id: mem_01JF8QB1G10000000000000000
schema: 1
---
# Agent stack field notes

Working notes on the Mac-first, open-source agent stack. They collect what each block does, how the blocks talk to each other, and the small decisions that are easy to forget a week later. Nothing here is a specification. When these notes and the contract disagree, the contract wins and the note gets fixed.

## Why the stack exists

The goal is a personal agent that lives on a Mac mini or a Mac Studio and keeps everything it knows in plain files. A person should be able to open the folder, read what the agent remembers, fix a mistake by editing a line, and delete any database without losing anything. That single idea drives most of the choices below.

The second goal is that every piece works alone. Someone who only wants a Markdown app should be able to use Hashmark. Someone who only wants a sandbox should be able to use exeat. The pieces become more useful together, but none of them should require the others to be installed.

The third goal is that nothing risky happens without leave. Sending mail, pushing to a remote, driving an app, or calling a frontier model with a real key all go through one approver, and that approver keeps one audit log.

### Design principles in one list

1. Files are the source of truth. Markdown, YAML and JSONL are for people; SQLite is only an index.
2. One local daemon per job, each on a Unix socket with mode 0600.
3. Models are reached through one OpenAI-compatible address. Tools are reached through MCP.
4. Real keys live in exactly one place, and nothing else reads that place.
5. Every surface has a version and ignores fields it does not know.

## The blocks

| Block | Job | Status in December 2026 | Language |
|---|---|---|---|
| exeat | Sandboxes, policy, approvals, audit, key handling | Exists | Rust |
| Hashmark | Markdown app with live reload | Exists | Swift |
| planloop | Agent loop and daemon | In progress | Rust |
| Musterbook | Memory, skills and routines | In progress | Rust |
| Tide | Model gateway with aliases | Planned | Rust |
| Wake | Traces for every run | Planned, with planloop | Rust |
| Watch | Scheduled routines | Planned | Rust |
| Berth | Menu bar app | Concept | Swift |

The table is a snapshot. Names are working names until a collision check is done, and the status column changes quickly.

## The folder

Each product keeps its own files, so each one works alone. Musterbook's memory, skills and routines live under `~/Musterbook`, which can be moved with the `MUSTERBOOK_HOME` environment variable or `--root`. The folder is visible on purpose, so Finder, Spotlight and Hashmark can open it. Derived state such as the search index lives in the user cache directory, and secrets stay outside, in exeat's own directory.

```text
~/Musterbook/
  memory/
  skills/<name>/SKILL.md
  routines/<name>.md
  .musterbook.toml          optional: extra read-only roots, e.g. ~/Planloop/plans
```

A few conventions keep the folder pleasant to browse:

- One topic per memory file. A file that grows past a few screens is usually two topics.
- Subfolders under `memory/` are for grouping, for example `projects/` and `people/`. They carry no meaning for search.
- Dot-files are ignored by the index, so editor swap files and temporary files never show up in results.
- Plans are named with the date first, so they sort by time in any file listing.

### Memory front matter

A memory note starts with a small block of YAML. The keys are flat so a reader can show them as a table. A typical note looks like this:

```markdown
---
title: Prefers short plain answers
kind: preference
tags: [style]
source: conv_01JF8Q
created: 2026-12-11T10:02:00-08:00
updated: 2026-12-11T10:02:00-08:00
id: mem_01JF8Q2K000000000000000000
schema: 1
---
Keep answers short and plain. Lead with the answer.
```

The `source` key says where a fact came from. It can be a conversation or run id, which lets a trace link back to the note, or a plain word such as `user` or `cli`. When a note is extended later, the original `source` stays and the latest appender is recorded in `last_source`.

## Musterbook

Musterbook is the memory and skills store. It offers a command line and an MCP server, and both use the same library. The command line has `init`, `add`, `search`, `show`, `reindex`, `doctor` and `mcp`. The MCP server speaks protocol 2025-06-18 over stdio and offers six tools:

- `musterbook.memory.search` finds notes by words, with optional filters for kind and tag.
- `musterbook.memory.read` returns one note with its front matter, body and a content hash.
- `musterbook.memory.write` creates a note and refuses to overwrite unless asked.
- `musterbook.memory.append` adds text to an existing note.
- `musterbook.skills.list` lists skills with their descriptions.
- `musterbook.skills.read` returns one skill and the files that come with it.

### Writes

Every write goes to a temporary file, is flushed to disk, and is then renamed into place. A reader, including Hashmark's live reload, sees either the old file or the new one, never half of each. Creating a file uses a link so that two agents racing to create the same note cannot silently replace each other. Replacing a file needs an explicit flag, and a caller can pass the hash it saw when it read the file, so a change made in the meantime is reported as a conflict instead of being lost.

Writers take an advisory lock while they work. The lock only covers Musterbook's own writers, because an editor does not know about it. That is why the hash check exists.

### The index

The index is a SQLite database with full-text search. It stores one row per file and one row per chunk, where a chunk is a section under a heading. Search ranks by how well the words match, giving extra weight to titles and headings. Before every search the index is brought up to date by checking each file's modification time and size, and re-reading only what changed. A file watcher notices edits made outside Musterbook within about a second, and a periodic check covers the cases where a watcher cannot start.

Deleting the index loses nothing. The next command rebuilds it from the Markdown files, and a test proves that the same searches return the same results before and after.

### Doctor

`musterbook doctor` checks the folder and reports problems without changing anything, apart from an optional cleanup of leftover temporary files. It looks for:

- front matter that does not parse or does not match the schema for its kind;
- two files that share an id or a name;
- two notes with the same body, which usually means a duplicate;
- links that point at notes that do not exist;
- routines that name a skill that does not exist;
- skill folders without a `SKILL.md`;
- anything that looks like a key or a token.

Problems in plans are reported as warnings, because planloop owns plans.

## planloop

planloop is the agent loop. It receives a message, writes or updates a plan, calls a model, runs tools, and repeats until the task is done or cancelled. Each plan is a Markdown file with a task list, and each step can carry a marker such as `<!-- step:s1 -->` so planloop can find it again after a person edits the file. A person may tick a box, add a step or reword one, and planloop reads those edits as instructions.

planloop writes a trace of every step to `sessions/<conv_id>/trace.jsonl`. Each line is one JSON object with a shared envelope: a version, a timestamp, the conversation, the run, a sequence number and a type. The sequence number counts up by one within a conversation file, so a missing number is easy to spot.

### Plans and people

The plan file is the shared surface between the agent and the person. That is why it has to survive being edited by hand. Rules that follow from this:

- planloop owns the front matter and the step ids.
- A step added by hand may have no id until planloop sees it.
- planloop re-reads the file before it writes, and merges rather than overwrites.
- Writes are atomic, so Hashmark can reload the file while it changes.

## exeat

exeat is the execution authority. It runs tools in sandboxes, applies network and command rules from a policy file, asks for approvals, and writes the audit log. It injects real keys only on requests to the hosts that the policy binds them to, so code inside a sandbox only ever holds a placeholder.

The daemon listens on a socket in `~/.exeat` and answers a small HTTP API. Errors come back as a JSON object with an `error` field. Events stream over server-sent events. planloop reuses these conventions for its own socket so that clients only need one style of connection.

### Approvals

An approval is a pending record with an id, a label, a detail and a state. The states are pending, approved, denied and expired. An expired ask counts as a deny. The default wait is ten minutes. planloop never approves anything itself; it asks exeat and waits.

## Hashmark

Hashmark is the Markdown app that shows the files. Its live reload updates the editor and preview on any external write, whether the file was changed in place, appended to, replaced by a rename, or deleted and created again. If a person has unsaved edits when the file changes on disk, Hashmark asks whether to keep them or reload.

Two details matter for anyone writing files that Hashmark shows:

- Front matter may be closed with `---` or `...`, and the closing line must be within the first thousand lines.
- The front matter view shows flat keys as a table, so nested maps are harder to read.

## Models

Local models are served by Ollama, the MLX server or LM Studio, all of which speak an OpenAI-compatible API. Tide, when it exists, puts one address in front of them with aliases such as `local/coder` and `local/fast`. Frontier models are reached only through exeat's egress path, so the key never reaches planloop or Tide. Until that path exists, only local aliases work, which is fine: a local-only agent is already a useful product.

Local models differ in how well they support tool calls. planloop has to detect that for each alias and fall back to a plain-text tool format when needed.

## Security notes

The rules are short, and they are meant to stay short.

1. Keys live in one file owned by exeat.
2. Sandboxes never get the whole Musterbook root. They get tools, or a read-only view of `memory/` and `skills/`.
3. Memory must never contain a secret. Musterbook refuses writes that look like keys and `doctor` rescans existing files.
4. A reference such as a 1Password link is allowed in a note, because it names a secret without containing it.

A tripwire is not a vault. It catches the common accidents, such as pasting a token into a note, but it cannot catch every way a secret can be written. The habit of not putting secrets in notes matters more than the check.

## Decisions so far

| Date | Decision | Reason |
|---|---|---|
| 2026-12-10 | Root folder is `~/Musterbook` | Visible to Finder and Hashmark |
| 2026-12-11 | Daemons and libraries in Rust | Shares types with exeat, one static binary |
| 2026-12-11 | Apache-2.0 for libraries | Matches exeat core |
| 2026-12-11 | Search is full text first | Simple, fast, and the index stays rebuildable |
| 2026-12-11 | Skills follow the SKILL.md convention | Existing skills import by adding one line |
| 2026-12-11 | Index split per project | Separate schema versions and no write contention |
| 2026-12-11 | The memory store is called Musterbook | Chosen by the owner |

## Open threads

- Confirm the shape of the skill `approvals` list with planloop.
- Decide where the shared schemas live once a contract repository exists.
- Run a name check on the working names before anything is public.
- Try the live-edit case in Hashmark while a run is reading the same note.

## Useful links

- [Model Context Protocol specification](https://modelcontextprotocol.io/specification/2025-06-18)
- [SQLite FTS5 documentation](https://www.sqlite.org/fts5.html)

## Glossary

**Musterbook.** The memory and skills store described above.

**Atomic write.** A write that becomes visible all at once, done with a temporary file and a rename.

**Chunk.** A section of a Markdown file under one heading, the unit that full-text search returns.

**Front matter.** The YAML block at the top of a Markdown file.

**Placeholder.** A stand-in for a real key that a sandbox may hold.

**Root.** The `~/Musterbook` folder, or wherever `MUSTERBOOK_HOME` or `--root` points.

**Trace.** The append-only record of the steps in a run.

## Appendix: a small example session

The following is an illustration of how the pieces fit, written as a short dialogue.

> Person: Fix the failing billing test.
>
> planloop: Writes a plan with three steps and starts reading the test.
>
> planloop: Runs the tests in a sandbox. One test fails.
>
> planloop: Edits the invoice module and runs the tests again. All pass.
>
> planloop: Asks to push the branch. The request waits for the person.
>
> Person: Approves in the menu bar app.

After the run, planloop may save a durable fact through Musterbook, for example that the project rounds half-cent amounts before totaling. The fact lands as a Markdown file, shows up in Hashmark, and can be found later by any agent that searches memory.

### What to check after a session like this

1. The plan file shows the finished steps ticked.
2. The trace has a start and an end for the run, with no gaps in the sequence.
3. The audit log has the approval decision.
4. Any memory written names the run in its `source`.

```sh
musterbook search "half-cent"
musterbook doctor
```

Those two commands are usually enough to see whether memory is in good shape.
