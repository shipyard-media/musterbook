# Vendored contract files

Verbatim copies of Planloop's schema 1 files (JSON Schema 2020-12). Do not edit them here;
re-copy them when Planloop changes them.

Vendored files:

| In this repo | In Planloop's `contract/` | `$id` |
| --- | --- | --- |
| `schemas/contract/common.schema.json` | `schemas/common.schema.json` | `urn:planloop:schema:1:common` |
| `schemas/contract/plan.schema.json` | `schemas/plan.schema.json` | `urn:planloop:schema:1:plan` |
| `fixtures/secrets/cases.json` | `fixtures/secrets/cases.json` | (shared secret tripwire cases) |

## Checks

`cargo test` runs two kinds of check:

- **Pinned hashes (always runs, including in CI).** `UPSTREAM.sha256` in this folder records the
  sha256 of each vendored file and the Planloop commit it was copied from. The test
  `vendored_contract_files_match_pinned_hashes` fails if a vendored file changes without the
  manifest being updated, or if the manifest does not list exactly the three files above.
- **Upstream drift (runs when Planloop's contract is available).**
  `copied_planloop_files_match_originals` compares each vendored file byte for byte with
  Planloop's copy, and `planloop_plan_fixtures_conform` runs Planloop's plan fixtures through our
  validator. They find Planloop's `contract/` directory like this:
  1. `PLANLOOP_CONTRACT_DIR`, if set. It must point at Planloop's `contract/` directory; if it is
     set to something that is not a directory, the tests fail rather than skip.
  2. Otherwise a sibling checkout: `../planloop/contract`, next to this repository.
  3. If neither exists, both tests skip and print a message saying so. CI has no Planloop
     checkout, so there the pinned-hash check is what guards the vendored files.

## Updating

1. Copy the three files from Planloop's `contract/` over the vendored copies.
2. Update the hashes in `UPSTREAM.sha256` (`shasum -a 256` on the vendored files) and the
   Planloop commit noted there.
3. If Planloop changed the common schema's `$id`, update the `$ref`s in our own schemas under
   `schemas/`. Musterbook registers the common schema under whatever `$id` the copied file
   declares.
4. Run `cargo test`, with `PLANLOOP_CONTRACT_DIR` set to Planloop's `contract/` directory.

Musterbook validates plans from extra roots with `plan.schema.json` (warnings only). Musterbook
works without Planloop installed: these copies are embedded in the binary.
