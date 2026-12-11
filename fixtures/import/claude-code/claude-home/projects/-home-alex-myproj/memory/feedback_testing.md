---
name: testing feedback
description: Do not mock the database in integration tests
type: feedback
modified: 2026-11-19T16:40:00-08:00
---
Integration tests must hit a real database, not mocks. Mocked tests passed last quarter while a migration broke production.

**Why:** the incident in Q3 where mock/prod divergence hid a broken migration.
