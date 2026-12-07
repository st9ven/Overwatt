# Overwatt

Read-only GPU efficiency analyser: Rust agent (`agent/`) + Python report (`report/`).
See README.md for the product, CONTRIBUTING.md and docs/architecture.md for the code.

## Commits and attribution

- Do not add `Co-Authored-By: Claude` or any co-author line to commits.
- Do not add `Claude-Session:` lines or links to sessions or conversations.
- Do not add footers like "Generated with Claude Code" to commits, pull requests or issues.
- I am the author of every commit: use my configured git name and email.
- Use Conventional Commits: `feat:`, `fix:`, `docs:`, `test:`, `chore:`, `refactor:`, `ci:`.

## Working on the code

- The project is English-first. `README.es.md` is a secondary translation: keep it in sync, but shorter is fine.
- Before committing: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (in `agent/`),
  `ruff check . && ruff format --check .`, `pytest` (in `report/` and `tools/`) and `python tools/safety_audit.py`.
- Observe mode must stay strictly read-only. Never add code that changes GPU, driver, registry or system state
  without following every rule in SAFETY.md.
- The report must stay a single offline HTML file built with the Python standard library only.
