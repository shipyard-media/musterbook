# Contributing

Thanks for helping. Musterbook is early; open an issue before starting larger changes.

## Build and test

```sh
cargo build
cargo test
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
```

CI runs these on Linux only (GitHub's Mac runners were a bottleneck), so run them on a Mac too before merging.

Rust 1.91 or newer. SQLite is bundled, so no system libraries are needed.

## Guidelines

- The Markdown files are the source of truth. The index must always be rebuildable from them.
- Writes go through `atomic::write_atomic`, and never overwrite unless the caller asks.
- Never commit secrets, real keys or personal details. Fixtures use made-up people and places.
- Keep front matter flat and follow the canonical key order in `DESIGN.md`.
- Update `CHANGELOG.md` under "Unreleased" for user-visible changes.
