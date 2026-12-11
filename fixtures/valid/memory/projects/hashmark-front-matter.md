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
links: [projects/musterbook.md, mem_01JF8Q2K000000000000000000, decisions/index-sqlite-split.md]
supersedes: mem_01JF8Q01D10000000000000000
id: mem_01JF8QFV110000000000000000
schema: 1
---
Keep front matter keys flat so Hashmark's Show Front Matter view can render every key as a table row. Scalars and lists of scalars are fine; nested maps are not.

This note replaces an earlier one that recommended nested `approvals` maps.
