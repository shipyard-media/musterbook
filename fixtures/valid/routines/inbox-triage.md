---
name: inbox-triage
schedule: "0 * * * *"
enabled: false
agent: default
approval: ask
description: Hourly pass over the inbox; disabled until the owner turns it on.
schema: 1
---
Group new mail into needs reply, waiting, and ignore. Draft replies but never send them.
