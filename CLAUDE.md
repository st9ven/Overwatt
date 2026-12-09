# Overwatt

Read-only GPU efficiency analyser: Rust workspace with the core library and CLI (`agent/`) and the
Tauri desktop app (`app/`), plus a Python report generator (`report/`).
See README.md for the product, CONTRIBUTING.md and docs/architecture.md for the code.

## Commits and attribution

- Do not add `Co-Authored-By: Claude` or any co-author line to commits.
- Do not add `Claude-Session:` lines or links to sessions or conversations.
- Do not add footers like "Generated with Claude Code" to commits, pull requests or issues, and do not
  add "Built with Claude" or similar attribution to the README or docs.
- I am the author of every commit: use my configured git name and email.
- Use Conventional Commits: `feat:`, `fix:`, `docs:`, `test:`, `chore:`, `refactor:`, `ci:`.

## Working on the code

- The project is English-first. `README.es.md` is a secondary translation: keep it in sync, but shorter is fine.
- Two paths, both first-class: the installer/app for everyone, the CLI and docs for developers. The README
  speaks to developers; the easy path is added on top and never replaces the technical content.
- Before committing: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`,
  `ruff check . && ruff format --check .`, `pytest` (in `report/` and `tools/`) and `python tools/safety_audit.py`.
- Measuring must stay strictly read-only. Only `agent/src/control.rs` may change GPU state, only the power
  limit, only for eco mode (lower) and performance mode (raise, within the driver's range, with the 80 °C
  guard), and every restore layer in SAFETY.md must keep working. Never weaken `tools/safety_audit.py` to
  make a change pass.
- Reports stay single offline HTML files: Python stdlib only in `report/`, no dependencies in `app/ui/`.
