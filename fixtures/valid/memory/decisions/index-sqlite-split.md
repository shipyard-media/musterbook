---
title: Split the SQLite index per project
kind: decision
tags: [index, sqlite]
agent: planloop
source: run_8fa2
created: 2026-12-11T11:58:00-08:00
updated: 2026-12-11T11:58:00-08:00
confidence: medium
links: [projects/musterbook.md]
id: mem_01JF8QDECS0000000000000000
schema: 1
---
Musterbook keeps its index in the user cache directory (`~/Library/Caches/Musterbook` on macOS); planloopd keeps its `runs`, `events` and `approvals_cache` tables in its own index file.

Reasons: one `PRAGMA user_version` per file, deleting Musterbook's index must lose nothing, and per-event WAL writes would contend with Musterbook's sync transactions.
