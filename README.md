<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
    <img src="assets/logo.svg" alt="overwatt" width="380">
  </picture>
</p>

<p align="center">
  <b>English</b> · <a href="README.es.md">Español</a>
</p>

<h3 align="center">Find the watts your GPU wastes on frames you never see.</h3>

<p align="center">
  Overwatt watches your graphics card while you play and tells you how many watts you could save<br>
  <b>without losing a single visible frame</b>. Read-only, offline, open source.
</p>

<p align="center">
  <a href="https://github.com/st9ven/Overwatt/releases/latest"><img src="https://img.shields.io/github/v/release/st9ven/Overwatt?style=flat-square&color=22C55E&label=download" alt="Download"></a>
  <a href="https://github.com/st9ven/Overwatt/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/st9ven/Overwatt/ci.yml?style=flat-square&label=CI" alt="CI"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20·%20NVIDIA-16241B?style=flat-square" alt="Windows · NVIDIA">
  <img src="https://img.shields.io/badge/mode-read--only-22C55E?style=flat-square" alt="Read-only">
  <img src="https://img.shields.io/badge/license-MIT-16241B?style=flat-square" alt="MIT">
  <a href="https://github.com/st9ven/Overwatt/stargazers"><img src="https://img.shields.io/github/stars/st9ven/Overwatt?style=flat-square&color=16241B" alt="Stars"></a>
</p>

<p align="center">
  <img src="assets/demo.gif" alt="Overwatt recording a session in the terminal, then opening its HTML report" width="860">
  <br>
  <sub>A simulated RTX 3060 Ti session (<code>--demo</code>): 35% of the power while gaming was spent on frames above the target.</sub>
</p>

<p align="center">
  <a href="#-why">Why</a> ·
  <a href="#-features">Features</a> ·
  <a href="#-quick-start">Quick start</a> ·
  <a href="#-the-report">The report</a> ·
  <a href="#-how-it-compares">Compare</a> ·
  <a href="#%EF%B8%8F-safe-by-design">Safety</a> ·
  <a href="#-faq">FAQ</a> ·
  <a href="#%EF%B8%8F-roadmap">Roadmap</a>
</p>

---

## 💡 Why

Modern GPUs run flat out whenever they can. If your monitor shows 60 frames per second and the game renders 140, **more than half of those frames are never displayed**, yet you still pay for them in power, heat and fan noise.

Nothing on your PC tells you how big that waste is. **Overwatt does.** It records a play session, compares the frame rate you get with the one you actually need, and turns the gap into a number: *watts you could save, at the same smoothness*.

It also catches the waste nobody looks for, like a card drawing 70 W while you are just on the desktop.

> [!TIP]
> No NVIDIA GPU at hand? `overwatt observe --demo` runs the whole pipeline with simulated data on any machine.

## ✨ Features

### ⚡ Power headroom, in watts
A conservative model estimates the lowest power limit that still holds your target FPS, bounded by your card's real driver limits. You get watts, percent and a yearly kWh estimate.

### 🎮 Per-game frame rate
FPS for the game in the foreground through Intel PresentMon. Nothing is injected into the game, so it is safe with anti-cheat.

### 💤 Idle-draw detective
Flags a GPU that burns 40 W or more on the desktop and lists the usual suspects: mixed refresh-rate monitors, "maximum performance" mode, an app keeping the card awake.

### 📊 A report worth sharing
One offline HTML file with interactive charts, light and dark themes and the raw data. Easy to attach to an issue, a forum post or a tweet.

### 🛡️ Read-only, and proven
Version 0.1 never changes your GPU, drivers or system. A safety audit in CI fails the build if any state-changing call appears in the code.

### 🪶 Tiny and dependency-free
A ~1 MB Rust executable that sleeps between samples, plus a report generator that uses only Python's standard library.

## 🚀 Quick start

> [!NOTE]
> Requires Windows 10/11 and an NVIDIA GPU. FPS measurement needs the terminal to run **as administrator**.

**1. Download** the latest release and unzip it. PresentMon is already included.

| File | What it is |
|---|---|
| [`overwatt-vX.Y.Z-windows-x64.zip`](https://github.com/st9ven/Overwatt/releases/latest) | `overwatt.exe` + PresentMon, ready to run |
| [`overwatt_report-X.Y.Z-py3-none-any.whl`](https://github.com/st9ven/Overwatt/releases/latest) | The report generator (Python 3.10+) |
| [`SHA256SUMS.txt`](https://github.com/st9ven/Overwatt/releases/latest) | Checksums to verify your download |

**2. Record** a session. Play for a while, then press <kbd>Ctrl</kbd>+<kbd>C</kbd>:

```powershell
.\overwatt.exe info                       # your GPU and its power limits
.\overwatt.exe observe --target-fps 60    # use your monitor's refresh rate
```

**3. See** the report:

```powershell
pip install overwatt_report-0.1.0-py3-none-any.whl
overwatt-report sessions --open
```

<details>
<summary><b>All commands</b></summary>

```text
overwatt info [--json]                 GPU model, driver and power limits
overwatt observe                       Record a session (Ctrl+C to stop)
    --target-fps <n>                   Frame rate you consider smooth (default 60)
    --duration <s>                     Stop automatically after s seconds
    --interval-ms <ms>                 Sampling interval (default 500)
    --presentmon <path>                PresentMon location (auto-detected)
    --out <dir>                        Where sessions are saved (default ./sessions)
    --demo                             Simulated session, no GPU needed
overwatt-report [session] [--open]     Build the HTML report (latest session by default)
```

</details>

## 📊 The report

<table>
  <tr>
    <td width="50%"><img src="assets/report-dark.png" alt="Overwatt report, dark theme"></td>
    <td width="50%"><img src="assets/report-light.png" alt="Overwatt report, light theme"></td>
  </tr>
  <tr>
    <td align="center"><b>Dark theme</b>: the headline saving, key numbers and findings first</td>
    <td align="center"><b>Light theme</b>: follows your system automatically</td>
  </tr>
</table>

Each chart has hover tooltips, and the gap between **measured** and **needed** power is exactly what you could save.

## 🆚 How it compares

| | **Overwatt** | MSI Afterburner | nvidia-smi |
|---|:---:|:---:|:---:|
| Live power draw | ✅ | ✅ | ✅ |
| FPS per game | ✅ | ✅ (via RTSS overlay) | ❌ |
| Watts you could save at your target FPS | ✅ | ❌ | ❌ |
| Detects high idle power and explains it | ✅ | ❌ | ❌ |
| Shareable offline report | ✅ | ❌ | ❌ |
| Nothing injected into games | ✅ | ❌ | ✅ |
| Guaranteed read-only | ✅ | ❌ (it's a tuning tool) | ❌ (can set limits) |
| Open source | ✅ | ❌ | ❌ |

Afterburner and nvidia-smi are great at what they do. Overwatt answers a different question: *how much of my power is wasted, and how much could I save?*

## ⚙️ How it works

```
your computer
├── overwatt.exe (Rust)        reads the GPU twice per second, writes plain JSON
│     ├── NVIDIA driver        power, clocks, temperature, VRAM (NVML, read-only)
│     └── PresentMon           frames per second per game (Windows ETW)
└── overwatt-report (Python)   turns a session into report.html, works offline
```

1. **Measure.** Every 500 ms the agent reads power, utilisation, clocks, temperature and VRAM, plus the foreground game's FPS.
2. **Model.** For each moment under load it estimates the power that would still hold your target FPS. The model is deliberately conservative: it adds a 10% margin and never goes below your card's minimum power limit.
3. **Report.** Findings and charts land in `sessions/`, as JSON you can inspect and an HTML report you can share.

The full formula and the file format are in [docs/architecture.md](docs/architecture.md).

## 🛡️ Safe by design

> [!IMPORTANT]
> Overwatt 0.1 **only reads**. It never changes power limits, clocks, voltage, fans, drivers, the registry or the BIOS, and it never connects to the internet.

- **Enforced, not promised:** `tools/safety_audit.py` runs on every commit and fails the build on any NVML setter, `nvidia-smi` call, registry access or `unsafe` code.
- **Anti-cheat friendly:** frame data comes from Windows event tracing, outside the game process.
- **Your data stays yours:** sessions are plain files in a folder you choose.

The rules any future adaptive mode will have to follow (lower-only limits, instant restore, panic hotkey) are written down in [SAFETY.md](SAFETY.md).

## ❓ FAQ

<details>
<summary><b>Can Overwatt damage my GPU or make my games slower?</b></summary>

No. Version 0.1 only reads sensors. It does not change any setting, so your GPU behaves exactly as before.
</details>

<details>
<summary><b>Will it get me banned by anti-cheat?</b></summary>

Overwatt does not inject code, overlays or DLLs into games. Frame rate comes from PresentMon, which reads Windows' own event tracing from outside the game.
</details>

<details>
<summary><b>Why does it need administrator rights?</b></summary>

Only for frame-rate measurement: Windows requires it to read graphics events. Power and temperature work without it.
</details>

<details>
<summary><b>How accurate is the savings estimate?</b></summary>

It is conservative on purpose. Real GPUs also lower their voltage when clocks drop, so power usually falls faster than the model assumes. Treat the number as "at least this much".
</details>

<details>
<summary><b>What about AMD, Intel or Linux?</b></summary>

Not yet. The agent is built around a small `GpuSource` trait, so new backends are a well-scoped contribution. See the roadmap.
</details>

## 🗺️ Roadmap

**Works today**
- [x] Read-only telemetry, per-game FPS, savings model and findings
- [x] Offline HTML report with light and dark themes
- [x] Windows releases with PresentMon bundled and checksums

**Next**
- [ ] **Adaptive mode**: lower the power limit automatically to hold your target FPS, under the rules in [SAFETY.md](SAFETY.md)
- [ ] **Hybrid advisor**: move light apps (browser, Discord) to the CPU's integrated graphics to free the dedicated card
- [ ] Per-game profiles learned over time
- [ ] AMD and Linux backends
- [ ] Community table of FPS per watt by GPU and game

## 🤝 Contributing

The single most valuable contribution is **a real result**: record a session with your GPU and open a [*Share a result*](https://github.com/st9ven/Overwatt/issues/new?template=gpu_result.yml) issue. Every result helps build the first open table of gaming efficiency per GPU.

For code, read [CONTRIBUTING.md](CONTRIBUTING.md). Getting started takes a minute:

```bash
git clone https://github.com/st9ven/Overwatt && cd Overwatt
cargo run --manifest-path agent/Cargo.toml -- observe --demo
pip install -e report && overwatt-report sessions --open
```

## ⭐ Star history

<a href="https://star-history.com/#st9ven/Overwatt&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=st9ven/Overwatt&type=Date&theme=dark">
    <img alt="Star history chart" src="https://api.star-history.com/svg?repos=st9ven/Overwatt&type=Date" width="600">
  </picture>
</a>

## 📄 License

MIT. Built with [Claude Code](https://claude.com/claude-code). PresentMon is © Intel Corporation, MIT licensed; its license ships with every release.

<p align="center">
  <br>
  <b>If Overwatt showed you some wasted watts, a ⭐ helps other people find it.</b>
</p>
