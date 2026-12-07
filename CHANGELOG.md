# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-12-07

### Added
- Rust agent `overwatt` with `info` and `observe` commands (read-only NVML telemetry).
- Per-application FPS through PresentMon (v1 and v2 CSV formats).
- Conservative savings model and findings: power headroom, high idle draw,
  temperature and VRAM pressure.
- `--demo` mode with a simulated RTX 3060 Ti session.
- Python `overwatt-report`: self-contained HTML report with light/dark themes,
  interactive charts and a raw-data table.
- Safety audit in CI that keeps observe mode read-only.
