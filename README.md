<div align="center">

# Overwatt

**Find out how much power your GPU wastes on frames you never see.**

[![CI](https://github.com/st9ven/Overwatt/actions/workflows/ci.yml/badge.svg)](https://github.com/st9ven/Overwatt/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/agent-Rust-orange)
![Python](https://img.shields.io/badge/report-Python%203.10%2B-3776ab)
![Read-only](https://img.shields.io/badge/observe%20mode-read--only-success)

[Español](README.es.md) · [Safety](SAFETY.md) · [Architecture](docs/architecture.md)

<img src="docs/img/report-dark.png" width="720" alt="Overwatt report showing a 35% power saving opportunity">

</div>

---

Most GPUs run at full power even when the game is already well above your
monitor's refresh rate. A 3060 Ti rendering 140 FPS on a 60 Hz screen can burn
**60-70 W more than it needs**: more heat, more noise, a bigger power bill.

Overwatt measures it. It records power, FPS, clocks and temperature while you
play, then tells you exactly how many watts you could save **without losing a
single visible frame**.

## Features

- **Real measurements**: board power, utilisation, clocks, temperature and VRAM
  from the NVIDIA driver (NVML), plus per-game FPS from Intel PresentMon.
- **Savings estimate**: a conservative model of the lowest power limit that
  still holds your target frame rate, bounded by your card's real limits.
- **Diagnostics**: flags high idle draw (a very common, invisible waste),
  overheating and VRAM pressure, with likely causes.
- **Beautiful offline report**: one HTML file with interactive charts, light and
  dark themes, and the raw data. No internet, no tracking.
- **Safe by design**: version 0.1 is strictly read-only and CI enforces it.
  See [SAFETY.md](SAFETY.md).
- **Anti-cheat friendly**: nothing is injected into games.

## Quick start

1. Download `overwatt-vX.Y.Z-windows-x64.zip` from
   [Releases](https://github.com/st9ven/Overwatt/releases) and unzip it.
2. *(Optional, for FPS)* Download the console build of
   [PresentMon](https://github.com/GameTechDev/PresentMon/releases)
   (`PresentMon-2.x.x-x64.exe`) into the same folder.
3. Open a terminal **as administrator** in that folder and run:

```powershell
.\overwatt.exe info                       # your GPU and its power limits
.\overwatt.exe observe --target-fps 60    # play for a while, then press Ctrl+C
```

4. Build the report:

```powershell
pip install overwatt_report-0.1.0-py3-none-any.whl   # from the same release
overwatt-report sessions --open
```

No NVIDIA GPU? Try the full pipeline with simulated data:

```bash
overwatt observe --demo && overwatt-report sessions --open
```

### Example output

```text
── Summary ─────────────────────────────────────────
  Average power      156.7 W
  Average FPS        118.6
  Efficiency         0.620 FPS/W
  Possible savings   67.4 W (35%)

── Findings ────────────────────────────────────────
  [SAVE] While gaming, your GPU averaged 119 FPS against a 60 FPS target.
         A power limit could save about 67 W (35%) with the same smoothness.
  [WARN] At idle the GPU draws 66 W; around 15-25 W is typical. ...
```

*(From `--demo`, simulated data.)*

## How it works

```mermaid
flowchart LR
    A[NVIDIA driver · NVML] --> B[overwatt.exe · Rust]
    P[PresentMon · ETW] --> B
    B -- samples.jsonl + summary.json --> C[overwatt-report · Python]
    C --> D[(report.html)]
```

A small Rust agent samples the GPU twice per second and writes plain JSON files.
A dependency-free Python package turns them into the report. Details, the savings
formula and the file format are in [docs/architecture.md](docs/architecture.md).

## Roadmap

- [x] **v0.1 Observe**: measure, estimate, report (read-only)
- [ ] **v0.2 Adaptive mode**: automatically lower the power limit to hold the
      target FPS, under the rules in [SAFETY.md](SAFETY.md)
- [ ] **Hybrid advisor**: suggest moving light apps (browser, Discord) to the
      CPU's integrated GPU to free the dedicated card
- [ ] Per-game profiles that are learned over time
- [ ] AMD (ADLX) and Linux backends
- [ ] Community efficiency table (FPS per watt by GPU and game)

## Contributing

Results from real GPUs are the most valuable contribution: run a session and
open a *Share a result* issue. For code, see [CONTRIBUTING.md](CONTRIBUTING.md).

## Credits

Created and maintained by **[st9ven](https://github.com/st9ven)**, with Claude (Anthropic) as a contributor.

## License

[MIT](LICENSE) © st9ven. PresentMon is a separate project by Intel under its own license
and is not bundled.
