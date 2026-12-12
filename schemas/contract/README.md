Verbatim copies of Planloop's schema 1 files (source: /workspace/planloop/contract/schemas/, JSON Schema 2020-12).
Do not edit here; re-copy when Planloop changes them. `cargo test` checks they still match the originals
when /workspace/planloop is present.

Copied files (keep this list in sync with `PLANLOOP_COPIES` in tests/schemas.rs):
  common.schema.json   $id urn:planloop:schema:1:common
  plan.schema.json     $id urn:planloop:schema:1:plan

Musterbook registers the common schema under whatever `$id` the copied file declares, so a future id
rename only needs a re-copy plus updating the `$ref`s in our own schemas. Musterbook validates plans
from extra roots with plan.schema.json (warnings only). Musterbook works without Planloop installed:
these copies are embedded in the binary.
