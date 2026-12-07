<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
    <img src="assets/logo.svg" alt="overwatt" width="360">
  </picture>
</p>

<p align="center">
  <b>Find out how much power your GPU wastes on frames you never see.</b><br>
  It measures your graphics card while you play and tells you how many watts you could save without losing smoothness.<br>
  Read-only, offline, and safe by design.
</p>

<p align="center">
  <a href="https://github.com/st9ven/Overwatt/actions/workflows/ci.yml"><img src="https://github.com/st9ven/Overwatt/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/st9ven/Overwatt/releases/latest"><img src="https://img.shields.io/github/v/release/st9ven/Overwatt?color=16241B" alt="Release"></a>
  <img src="https://img.shields.io/badge/license-MIT-16241B" alt="MIT">
  <img src="https://img.shields.io/badge/observe%20mode-read--only-22C55E" alt="Read-only">
  <img src="https://img.shields.io/badge/agent-Rust-16241B" alt="Rust">
  <img src="https://img.shields.io/badge/report-Python%203.10%2B-16241B" alt="Python 3.10+">
  <a href="README.es.md"><img src="https://img.shields.io/badge/lee%20en-español-22C55E" alt="Español"></a>
</p>

<p align="center">
  <img src="assets/report-dark.png" alt="Overwatt report: a 35% power saving opportunity while gaming, plus a high idle power warning" width="760">
  <br>
  <sub>Report generated from <code>overwatt observe --demo</code> (simulated RTX 3060 Ti session).</sub>
</p>

---

Your GPU runs at full power even when the game is already far above your monitor's refresh rate. A card rendering 140 FPS on a 60 Hz screen can burn **60 to 70 W more than it needs**: more heat, more fan noise and a bigger power bill, for frames your screen never shows.

**Overwatt measures that waste.** Leave it running while you play. It records power, frame rate, clocks and temperature, then tells you how many watts a lower power limit would save at your target FPS. It never changes anything on your PC.

```powershell
.\overwatt.exe observe --target-fps 60
```

## What it finds

| | Finding | What it means |
|---|---|---|
| ⚡ | **Power headroom** | Your GPU produces more FPS than your target. Overwatt estimates the watts a power limit would save while keeping the same smoothness. |
| 💤 | **High idle draw** | The card burns 40+ W on the desktop instead of 15 to 25 W. Usually multiple monitors, a "maximum performance" driver setting or an app keeping the GPU awake. |
| 🌡️ | **Heat** | The GPU reaches 83 °C or more. Worth checking airflow and dust. |
| 🧠 | **VRAM pressure** | Video memory goes above 90%, a common cause of stutter. |

Every session ends with a summary in the terminal and a full **HTML report**: interactive charts, light and dark themes and the raw data, in one file that works offline.

## Safe by design

Version 0.1 is strictly **read-only**, and that is checked automatically on every commit:

- It never changes power limits, clocks, voltage, fans, drivers, the registry or the BIOS.
- It never injects anything into games: frame rate comes from Windows event tracing, so it is safe with anti-cheat.
- It never connects to the internet.

A safety audit in CI fails the build if any state-changing call appears in the code. The rules the future adaptive mode must follow are in [SAFETY.md](SAFETY.md).

## Get started

Requires Windows and an NVIDIA GPU.

1. Download `overwatt-vX.Y.Z-windows-x64.zip` from [Releases](https://github.com/st9ven/Overwatt/releases/latest) and unzip it. It includes [PresentMon](https://github.com/GameTechDev/PresentMon) for frame-rate measurement.
2. In that folder, right-click an empty space and choose **Open in Terminal**. Run it **as administrator** to measure FPS.
3. Start a session, play for a while and press **Ctrl+C**:

```powershell
.\overwatt.exe info                       # your GPU and its power limits
.\overwatt.exe observe --target-fps 60    # record a session
```

4. Build the report with the Python wheel from the same release:

```powershell
pip install overwatt_report-0.1.0-py3-none-any.whl
overwatt-report sessions --open
```

**No NVIDIA GPU?** Try the whole pipeline with simulated data: `overwatt observe --demo`.

### Commands

```text
overwatt info [--json]                 GPU model, driver and power limits
overwatt observe                       Record a session (Ctrl+C to stop)
    --target-fps <n>                   Frame rate you consider smooth (default 60)
    --duration <s>                     Stop automatically after s seconds
    --interval-ms <ms>                 Sampling interval (default 500)
    --presentmon <path>                PresentMon location (auto-detected)
    --demo                             Simulated session, no GPU needed
overwatt-report [session] [--open]     Build the HTML report (latest session by default)
```

## How it works

```
your computer
├── overwatt.exe (Rust)        reads the GPU twice per second, writes plain JSON
│     ├── NVIDIA driver        power, clocks, temperature, VRAM (NVML, read-only)
│     └── PresentMon           frames per second per game (Windows ETW)
└── overwatt-report (Python)   turns a session into report.html, works offline
```

The agent is a single ~1 MB executable with no runtime. The report generator uses only Python's standard library. The savings formula and the file format are documented in [docs/architecture.md](docs/architecture.md).

## Roadmap

- [x] **Observe mode**: measure, estimate and report (read-only)
- [ ] **Adaptive mode**: lower the power limit automatically to hold your target FPS, under the rules in [SAFETY.md](SAFETY.md)
- [ ] **Hybrid advisor**: move light apps (browser, Discord) to the CPU's integrated graphics to free the dedicated card
- [ ] Per-game profiles learned over time
- [ ] AMD and Linux support
- [ ] Community table of FPS per watt by GPU and game

Want one of these? Open an issue or pick one up.

## Contributing

The most valuable contribution is a real result: record a session with your GPU and open a *Share a result* issue. For code, read [CONTRIBUTING.md](CONTRIBUTING.md).

```bash
git clone https://github.com/st9ven/Overwatt && cd Overwatt
cargo run --manifest-path agent/Cargo.toml -- observe --demo
pip install -e report && overwatt-report sessions --open
```

## License

MIT. Built with [Claude Code](https://claude.com/claude-code). PresentMon is © Intel Corporation, MIT licensed; its license is included in each release.
