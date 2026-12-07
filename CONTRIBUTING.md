# Contributing

Thanks for helping! The fastest way to contribute is to **share a result**: run a
session with your GPU and open a *Share a result* issue with your `summary.json`.

## Development setup

Requirements: Rust (stable) and Python 3.10+.

```bash
# Agent
cd agent
cargo test
cargo run -- observe --demo          # works without an NVIDIA GPU

# Report
pip install -e "report[dev]"
pytest report
overwatt-report agent/sessions --open

# Safety audit (must pass before any merge)
python tools/safety_audit.py
```

## Before opening a pull request

- `cargo fmt`, `cargo clippy -- -D warnings`, `ruff check .` and `ruff format .` are clean.
- Tests pass, and new behaviour has a test.
- Anything that could change GPU or system state follows [SAFETY.md](SAFETY.md).
  The observe mode must stay read-only; the audit will fail otherwise.

## Project layout

```
agent/     Rust agent (overwatt.exe)
report/    Python report generator (overwatt-report)
tools/     Safety audit and its tests
docs/      Architecture and images
```
