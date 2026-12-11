---
name: release-notes
description: Draft release notes from merged pull requests since the last tag, grouped by area, and list anything that needs a human decision.
version: 1.2.0
tools: [musterbook.memory.search, musterbook.memory.read, hashmark.outline, git.*]
approvals: [git.push=ask, mail.send=ask]
policy: claude
tags: [release, writing]
updated: 2026-12-11T12:05:00-08:00
source: user
schema: 1
---
# Release notes

1. Find the last tag with `git describe --tags --abbrev=0`.
2. List merged pull requests since that tag.
3. Group them under Added, Changed, Fixed and Removed.
4. Search memory for decisions tagged `release` and mention any that apply.
5. Write `RELEASE_NOTES.draft.md` and stop. Pushing or sending needs approval.
