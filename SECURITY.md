# Security

## Reporting a vulnerability

Please do not open a public issue for a security problem. Use GitHub's private vulnerability
reporting on this repository ("Security" tab, "Report a vulnerability"). Include the version,
your OS, and steps to reproduce. We aim to reply within a few days.

## Scope and limits

- Musterbook stores plain Markdown on your machine. It makes no network connections.
- The secret check (`musterbook doctor`, and every write) is a tripwire for key- and token-shaped
  text, not a vault or a data-loss-prevention system. Do not rely on it to catch every secret.
- The MCP server runs over stdio and is started by your agent client. It has no authentication
  of its own; access is whatever can run the binary as your user.
- Agents may read memory freely. Writes through MCP follow the approvals your client enforces.

## Dependencies

- Musterbook bundles SQLite through `rusqlite` (`bundled` feature) and only opens its own index in
  your cache folder. The bundled copy is SQLite 3.54 or newer, which fixes RUSTSEC-2026-0459.
- CI runs `cargo deny check` (licenses and RustSec advisories) with no ignored advisories, and
  gitleaks over the full history.
