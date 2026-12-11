#!/bin/sh
# Seed a throwaway Musterbook store with generic sample content for screenshots and manual testing.
# Usage: scripts/seed-demo.sh [MUSTERBOOK_BIN]   (store: $MUSTERBOOK_HOME, default /tmp/musterbook-demo)
set -eu
A="${1:-musterbook}"
export MUSTERBOOK_HOME="${MUSTERBOOK_HOME:-/tmp/musterbook-demo}"
DEMO_REPO="${DEMO_REPO:-/tmp/musterbook-demo-repo}"
IN="/tmp/musterbook-demo-inputs"
rm -rf "$MUSTERBOOK_HOME" "$DEMO_REPO" "$IN"
"$A" init >/dev/null
"$A" import clean >/dev/null 2>&1 || true
"$A" reindex >/dev/null 2>&1 || true
M="$MUSTERBOOK_HOME/memory"
mkdir -p "$M/projects" "$M/decisions" "$M/preferences" "$M/rules" "$M/handoffs" "$M/facts"

note() { # path title kind tags agent source created updated id [extra] -- body
  f="$M/$1"; shift
  {
    echo "---"
    echo "title: $1"
    echo "kind: $2"
    echo "tags: [$3]"
    echo "agent: $4"
    echo "source: $5"
    [ -n "$9" ] && echo "$9"
    echo "created: $6"
    echo "updated: $7"
    echo "id: $8"
    echo "schema: 1"
    echo "---"
    cat
  } > "$f"
}

note projects/orbit-api.md "Orbit API service" project "orbit, api, go" claude-code user 2026-11-02T09:10:00-08:00 2026-12-09T16:42:00-08:00 mem_01JF8R0000000000000000000A "repo: github.com/example/orbit" <<'B'
Orbit is the HTTP API behind the sample todo app. It is written in Go 1.25 and talks to Postgres 17.

## Layout

- `cmd/orbit` is the server entry point.
- `internal/store` owns every SQL query; handlers never build SQL.
- Migrations live in `db/migrations` and run with `make migrate`.

## Running locally

Run `make dev`. It starts Postgres in a container and the server on port 8080.
B

note projects/lantern-web.md "Lantern web client" project "lantern, web, typescript" cursor user 2026-10-21T11:00:00-07:00 2026-12-10T10:05:00-08:00 mem_01JF8R0000000000000000000B "repo: github.com/example/lantern" <<'B'
Lantern is the web client for Orbit. It uses TypeScript, Vite and plain CSS modules.

Component tests run with `pnpm test`; end-to-end tests run against a local Orbit with `pnpm e2e`.
B

note decisions/postgres-over-sqlite.md "Use Postgres for Orbit, not SQLite" decision "orbit, database" codex conv_01JF8R00000000000000000001 2026-11-14T15:20:00-08:00 2026-11-14T15:20:00-08:00 mem_01JF8R0000000000000000000C "repo: github.com/example/orbit" <<'B'
We chose Postgres because Orbit needs concurrent writers and row-level locks for the sync endpoint.

**Why:** SQLite's single writer blocked the background job runner during load tests.

**Revisit if:** the app becomes single-user and offline-first.
B

note decisions/release-train.md "Ship on a two-week release train" decision "release, process" claude-code user 2026-10-30T10:00:00-07:00 2026-12-01T09:00:00-08:00 mem_01JF8R0000000000000000000D "" <<'B'
Releases go out every second Thursday. Anything not merged by Tuesday noon waits for the next train.
B

note preferences/short-answers.md "Prefers short answers" preference "style" grok-build user 2026-09-12T08:00:00-07:00 2026-12-11T08:30:00-08:00 mem_01JF8R0000000000000000000E "" <<'B'
Lead with the answer. One short paragraph, then details only if asked.
B

note preferences/commit-style.md "Commit message style" preference "git, style" codex user 2026-09-12T08:05:00-07:00 2026-11-28T12:00:00-08:00 mem_01JF8R0000000000000000000F "" <<'B'
Imperative mood, under 72 characters in the subject line, and a body that explains why rather than what.
B

note rules/run-tests.md "Run the test suite before every commit" rule "rule, testing" claude-code user 2026-11-01T09:00:00-07:00 2026-12-08T14:00:00-08:00 mem_01JF8R0000000000000000000G "" <<'B'
Run the full test suite before committing. If a test is flaky, say so in the commit body instead of skipping it.
B

note rules/no-secrets.md "Never paste keys into code or notes" rule "rule, security" cursor user 2026-11-01T09:05:00-07:00 2026-11-01T09:05:00-08:00 mem_01JF8R0000000000000000000H "" <<'B'
Read credentials from the keychain or environment at runtime. Never write a key, token or password into a file.
B

note rules/orbit-sql.md "\"Orbit: all SQL goes through internal/store\"" rule "rule, orbit" codex user 2026-11-20T10:00:00-08:00 2026-12-02T10:00:00-08:00 mem_01JF8R0000000000000000000J "repo: github.com/example/orbit" <<'B'
Handlers must call `internal/store`. Do not build SQL strings anywhere else in Orbit.
B

note handoffs/orbit-pagination.md "\"Handoff: cursor pagination for /tasks\"" handoff "handoff, orbit" claude-code run_01JF8R00000000000000000002 2026-12-10T17:45:00-08:00 2026-12-10T17:45:00-08:00 mem_01JF8R0000000000000000000K "repo: github.com/example/orbit" <<'B'
## Done

- Added `?cursor=` and `?limit=` to `GET /tasks`, with an opaque base64 cursor.
- Store query uses `(created_at, id)` as the sort key.

## Decided

Cursors are opaque so the sort key can change later without breaking clients.

## Left

- Lantern still uses page numbers; switch it to cursors.
- Add a test for an empty last page.
B

note facts/ci-cache.md "CI build cache key" fact "ci, build" cursor user 2026-11-05T13:00:00-08:00 2026-12-04T09:15:00-08:00 mem_01JF8R0000000000000000000P "" <<'B'
The CI cache key is the hash of `go.sum` plus `pnpm-lock.yaml`. Bump `CACHE_VERSION` in the workflow to force a cold build.
B

note facts/staging-url.md "Staging environment" fact "staging, deploy" grok-build user 2026-11-07T10:00:00-08:00 2026-12-06T11:20:00-08:00 mem_01JF8R0000000000000000000M "" <<'B'
Staging deploys from `main` after every merge. Database snapshots refresh nightly at 02:00 local time.
B

# skills
mkdir -p "$MUSTERBOOK_HOME/skills/release-notes" "$MUSTERBOOK_HOME/skills/code-review" "$MUSTERBOOK_HOME/skills/triage-issues"
cat > "$MUSTERBOOK_HOME/skills/release-notes/SKILL.md" <<'B'
---
name: release-notes
description: Draft release notes from merged pull requests since the last tag, grouped by area.
version: 1.2.0
tools: [git.log, github.pulls.list, musterbook.memory.search]
approvals: [github.release.create=ask]
schema: 1
---
# Release notes

1. Find the last tag with `git describe --tags --abbrev=0`.
2. List merged pull requests since that tag.
3. Group them by area: API, Web, Infrastructure.
4. Flag anything that needs a human decision at the top.
B
cat > "$MUSTERBOOK_HOME/skills/code-review/SKILL.md" <<'B'
---
name: code-review
description: Review a pull request for correctness, tests and readability, and leave inline suggestions.
version: 0.4.0
tools: [github.pulls.get, github.pulls.review, musterbook.memory.search]
approvals: [github.pulls.review=ask]
schema: 1
---
# Code review

Read the diff end to end before commenting. Check that new behavior has tests, then look for naming and readability issues.
B
cat > "$MUSTERBOOK_HOME/skills/triage-issues/SKILL.md" <<'B'
---
name: triage-issues
description: Label new issues, ask for missing repro steps, and close duplicates with a link.
version: 0.2.0
tools: [github.issues.list, github.issues.update]
approvals: [github.issues.update=ask]
schema: 1
---
# Triage issues

For each new issue: add an area label, ask for repro steps if missing, and close obvious duplicates.
B

# routines
cat > "$MUSTERBOOK_HOME/routines/release-notes-thursday.md" <<'B'
---
name: release-notes-thursday
schedule: "0 15 * * 4"
enabled: true
skill: release-notes
agent: default
approval: ask
schema: 1
---
Draft the release notes for this train and post them for review.
B
cat > "$MUSTERBOOK_HOME/routines/morning-triage.md" <<'B'
---
name: morning-triage
schedule: "30 8 * * 1-5"
enabled: true
skill: triage-issues
agent: default
approval: ask
schema: 1
---
Triage issues opened since yesterday morning.
B

"$A" reindex >/dev/null

# staged import plans: a Claude Code project memory and a Mem0-style export
mkdir -p "$IN/claude/memory"
cat > "$IN/claude/memory/MEMORY.md" <<'B'
- [Commit style](commit_style.md)
- [Testing](testing.md)
B
cat > "$IN/claude/memory/commit_style.md" <<'B'
---
name: Commit message style
description: how commits should read
type: feedback
---
Imperative mood, under 50 characters in the subject line, and a body that explains why.
B
cat > "$IN/claude/memory/testing.md" <<'B'
---
name: Integration tests use a real database
description: testing rule
type: feedback
---
Integration tests must run against a real Postgres, not mocks.
B
cat > "$IN/claude/memory/editor.md" <<'B'
---
name: Editor setup
description: editor
type: user
---
Uses a light theme during the day and dark after sunset. Font size 14.
B
cat > "$IN/export.json" <<'B'
{"results": [
 {"id": "a1", "memory": "Lead with the answer. One short paragraph, then details only if asked.", "categories": ["preferences"], "created_at": "2026-10-01T10:00:00Z", "updated_at": "2026-10-01T10:00:00Z"},
 {"id": "a2", "memory": "Releases go out every second Thursday. Anything not merged by Tuesday noon waits for the next train, except hotfixes.", "categories": ["process"], "created_at": "2026-10-02T10:00:00Z", "updated_at": "2026-10-02T10:00:00Z"},
 {"id": "a3", "memory": "Prefers pnpm over npm for JavaScript projects", "categories": ["preferences"], "created_at": "2026-10-03T10:00:00Z", "updated_at": "2026-10-03T10:00:00Z"},
 {"id": "a4", "memory": "Deploy token is ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef0123", "categories": ["deploy"], "created_at": "2026-10-04T10:00:00Z", "updated_at": "2026-10-04T10:00:00Z"},
 {"id": "a5", "memory": "Wants weekly summaries of merged pull requests on Friday", "categories": ["process"], "created_at": "2026-10-05T10:00:00Z", "updated_at": "2026-10-05T10:00:00Z"}
]}
B
"$A" import mem0 "$IN/export.json" >/dev/null || true
"$A" import claude-code "$IN/claude/memory" >/dev/null || true

# a sample repository with each tool's instruction file
mkdir -p "$DEMO_REPO/.cursor/rules" "$DEMO_REPO/.git"
printf '[remote "origin"]\n\turl = git@github.com:example/orbit.git\n' > "$DEMO_REPO/.git/config"
printf '# Orbit\n\nProject notes for Claude Code.\n' > "$DEMO_REPO/CLAUDE.md"
printf '# Orbit\n\nProject notes for Codex.\n' > "$DEMO_REPO/AGENTS.md"
(cd "$DEMO_REPO" && "$A" sync --scope repo --target claude-code --target codex --target cursor >/dev/null 2>&1 || true)
# a hand edit inside the Claude block, so one target shows as drifted
sed -i '' 's/anywhere else in Orbit./anywhere else in Orbit. Use sqlc for new queries./' "$DEMO_REPO/CLAUDE.md" 2>/dev/null || sed -i 's/anywhere else in Orbit./anywhere else in Orbit. Use sqlc for new queries./' "$DEMO_REPO/CLAUDE.md"
# a new rule after the sync, so the others are out of date
note rules/small-prs.md "Keep pull requests under 400 lines" rule "rule, review" grok-build user 2026-12-11T09:00:00-08:00 2026-12-11T09:00:00-08:00 mem_01JF8R0000000000000000000N "" <<'B'
Split larger changes into a stack of reviewable pull requests.
B
note rules/orbit-migrations.md "Orbit migrations are forward-only" rule "rule, orbit" codex user 2026-12-11T09:30:00-08:00 2026-12-11T09:30:00-08:00 mem_01JF8R0000000000000000000Q "repo: github.com/example/orbit" <<'B'
Never edit a migration that has shipped. Add a new one instead.
B
"$A" reindex >/dev/null
echo "seeded $MUSTERBOOK_HOME (repo: $DEMO_REPO)"
