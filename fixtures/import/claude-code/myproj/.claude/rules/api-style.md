---
paths:
  - "src/api/**/*.ts"
  - "src/routes/**/*.ts"
---
# API style

Return structured errors with a `code` and a `message`. Never throw raw strings.
Validate request bodies at the route boundary.
