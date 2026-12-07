# Contributing

Thanks for helping! The fastest way to contribute is to **share a result**: record a
session with your GPU and open a *Share a result* issue with your `summary.json`.

## Development setup

Requirements: Rust stable, Python 3.10+, and Node 18+ (only to run the Tauri CLI).
On Linux the desktop app also needs `libwebkit2gtk-4.1-dev` and `librsvg2-dev`.

```bash
# Rust workspace: core library, CLI and desktop app
cargo test --workspace
cargo run -p overwatt-agent -- observe --demo     # works without an NVIDIA GPU

# Desktop app
cd app
npx @tauri-apps/cli@2 dev                          # live-reloading dev build
npx @tauri-apps/cli@2 build                        # Windows installer (needs app/resources/PresentMon.exe)

# Report generator for CLI sessions
pip install -e "report[dev]"
pytest report
overwatt-report sessions --open

# Safety audit (must pass before any merge)
python tools/safety_audit.py
```

To bundle PresentMon locally on Windows, run `tools/fetch-presentmon.ps1` (requires the GitHub CLI).
The app's UI (`app/ui`) is plain HTML, CSS and JavaScript with no build step.

## Before opening a pull request

- `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `ruff check .` and `ruff format .` are clean.
- Tests pass, and new behaviour has a test.
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org): `feat:`, `fix:`, `docs:`, `test:`, `chore:`, `refactor:`, `ci:`.
- Anything that could change GPU or system state follows [SAFETY.md](SAFETY.md).
  Observe mode must stay read-only; the audit will fail otherwise.

## Project layout

```
agent/     overwatt-core library + the `overwatt` CLI (Rust)
app/       Tauri desktop app: Rust commands in src/, UI in ui/
report/    Python report generator for CLI sessions (stdlib only)
tools/     Safety audit, PresentMon fetch script
docs/      Architecture
assets/    Logo, screenshots and demo GIFs used by the README
```
