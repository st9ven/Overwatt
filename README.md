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
  Overwatt measures an NVIDIA GPU during real gameplay, shows how much power goes into frames above your<br>
  target, and can trim it automatically with eco mode. Desktop app and CLI, Rust core, safety-audited.
</p>

<p align="center">
  <a href="https://github.com/st9ven/Overwatt/releases/latest"><img src="https://img.shields.io/github/v/release/st9ven/Overwatt?style=flat-square&color=22C55E&label=release" alt="Release"></a>
  <a href="https://github.com/st9ven/Overwatt/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/st9ven/Overwatt/ci.yml?style=flat-square&label=CI" alt="CI"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20·%20NVIDIA-16241B?style=flat-square" alt="Windows · NVIDIA">
  <img src="https://img.shields.io/badge/safety-audited%20in%20CI-22C55E?style=flat-square" alt="Safety audited in CI">
  <img src="https://img.shields.io/badge/license-MIT-16241B?style=flat-square" alt="MIT">
  <a href="https://github.com/st9ven/Overwatt/stargazers"><img src="https://img.shields.io/github/stars/st9ven/Overwatt?style=flat-square&color=16241B" alt="Stars"></a>
</p>

<p align="center">
  <img src="assets/app-demo.gif" alt="The Overwatt desktop app: pick a target frame rate, record a session, read the results" width="860">
  <br>
  <sub>The desktop app running its built-in demo (simulated RTX 3060 Ti data).</sub>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#why">Why</a> ·
  <a href="#features">Features</a> ·
  <a href="#command-line">CLI</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#safety">Safety</a> ·
  <a href="#build-from-source">Build</a> ·
  <a href="#faq">FAQ</a>
</p>

---

## Install

**Desktop app (recommended).** Download `Overwatt-X.Y.Z-Setup.exe` from the [latest release](https://github.com/st9ven/Overwatt/releases/latest), run it, and open Overwatt from the Start menu. PresentMon is bundled; nothing else to install.

**Command line.** Download `overwatt-cli-vX.Y.Z-windows-x64.zip` from the same release, or [build from source](#build-from-source).

> [!NOTE]
> Requires Windows 10/11 and an NVIDIA GPU. Overwatt asks for administrator rights on launch because Windows only exposes per-game frame events to elevated processes. Until releases are code-signed, SmartScreen may show *"Windows protected your PC"*: choose **More info → Run anyway**, and verify the download against `SHA256SUMS.txt` if you prefer.

## Why

GPUs boost as high as their power limit allows. If the monitor shows 60 frames per second and the game renders 140, more than half of the frames are never displayed, yet they are paid for in power, heat and fan noise.

Nothing in the driver quantifies that waste. Overwatt does: it samples the board during a real session, compares the frame rate you get with the one you need, and models the lowest power limit that would still hold it. The output is a number, *watts you could save at the same smoothness*, plus diagnostics such as abnormal idle draw.

With **eco mode** on, Overwatt acts on it: it lowers the power limit while the game runs well above your target, gives full power back the moment FPS drops, and restores the original limit when the session ends, even if it crashes.

## Features

- **Three modes per session.** *Measure only* (default) reads sensors. *Eco* holds your target FPS on less power by trimming the power limit in real time. *Performance* (beta) gives the card the most power its driver allows while you play and goes back to normal at 80 °C. Both modes are opt-in, restored on exit, crash or reboot, and have a global escape hotkey. See [Safety](#safety).
- **PC checkup.** Every session reports what limited your frame rate: the processor, the power limit, heat, or a PCIe link running slower than it should. Read-only: it tells you what to look at.
- **Savings model.** Per-sample estimate of the power needed for a target FPS, bounded by the driver's real limits. Reported as watts, percent and kWh per year.
- **Per-game frame rate.** Captured with Intel PresentMon through Windows ETW. Nothing is injected into the game: no overlay, no DLL, no access to the game process.
- **Frame pacing.** 1% low frame rate and stutters per minute for every session, so you can check that saving power did not cost smoothness.
- **Frame cap advice.** When a game renders frames your monitor never shows, Overwatt suggests two caps with numbers: one for the most saving, and one that feels the same as no cap.
- **Compare sessions.** Put two sessions side by side, for example the same game with and without eco mode, with the difference in power, FPS, 1% low and stutters.
- **Uncapped stretches.** Finds the parts of a session where the frame rate ran far above your target (often menus and loading screens) and what they cost in watts. Game-agnostic: it uses only measured FPS, power and your target.
- **Diagnostics.** High idle draw (with likely causes), thermals and VRAM pressure.
- **Desktop app.** Live power, FPS, load and temperature while you play; results, history and a one-click shareable report.
- **CLI.** Scriptable sessions with JSON output, for benchmarking and automation.
- **Self-contained reports.** One offline HTML file with interactive charts, light and dark themes.
- **Safety you can audit.** Measuring never changes anything; eco and performance mode change only the power limit, from a single module, within the driver's range, and CI fails if that ever stops being true.

<table>
  <tr>
    <td width="50%"><img src="assets/screens/home.png" alt="Home: GPU status and target frame rate"></td>
    <td width="50%"><img src="assets/screens/live.png" alt="Live session: power, FPS, load and temperature"></td>
  </tr>
  <tr>
    <td align="center"><sub>Home: GPU status, target frame rate, eco mode</sub></td>
    <td align="center"><sub>Live session with eco mode (demo data)</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="assets/screens/results.png" alt="Results: estimated saving, key numbers and findings"></td>
    <td width="50%"><img src="assets/screens/history.png" alt="History of past sessions"></td>
  </tr>
  <tr>
    <td align="center"><sub>Results (demo data)</sub></td>
    <td align="center"><sub>Session history</sub></td>
  </tr>
</table>

### How it compares

| | Overwatt | MSI Afterburner | nvidia-smi |
|---|:---:|:---:|:---:|
| Live power draw | ✓ | ✓ | ✓ |
| FPS per game | ✓ | ✓ (RTSS overlay) | – |
| Estimated savings at a target FPS | ✓ | – | – |
| Idle-draw diagnostics | ✓ | – | – |
| Shareable offline report | ✓ | – | – |
| No code injected into games | ✓ | – | ✓ |
| Changes settings only on request, with automatic restore | ✓ | – (tuning tool) | – (manual) |
| Open source | ✓ | – | – |

Afterburner and nvidia-smi are excellent at what they do. Overwatt answers a different question: *how much of my power is wasted, and how much could I save?*

## Command line

The CLI shares the same core as the app and writes the same session format.

```powershell
overwatt info                              # GPU, driver and power limits
overwatt info --json                       # machine-readable
overwatt observe --target-fps 144          # record until Ctrl+C
overwatt observe --duration 600 --out runs # 10-minute run into ./runs
overwatt observe --demo                    # simulated session, no GPU needed
overwatt observe --target-fps 60 --eco     # eco mode (administrator terminal)
overwatt observe --performance             # performance mode (administrator terminal)
overwatt restore                           # undo a limit left by an interrupted session
overwatt-report runs --open                # HTML report for the latest session
```

<details>
<summary><b>All options</b></summary>

```text
overwatt                                Guided mode (also what a double-click runs)
overwatt info [--gpu N] [--json]        GPU model, driver and power limits
overwatt observe                        Record a session
    --target-fps <n>                    Frame rate you consider smooth (default 60)
    --duration <s>                      Stop after s seconds (default: until Ctrl+C)
    --interval-ms <ms>                  Sampling interval, 100–10000 (default 500)
    --presentmon <path>                 PresentMon executable (auto-detected)
    --out <dir>                         Session folder (default ./sessions)
    --gpu <n>                           GPU index (default 0)
    --demo                              Simulated session
    --eco                               Eco mode: lower the power limit above target, restore at the end
    --performance                       Performance mode: driver-maximum limit while gaming, normal at 80 °C
overwatt restore                        Restore a power limit left by an interrupted session
overwatt-report [session] [-o file] [--open]
```

</details>

<details>
<summary><b>Terminal demo</b></summary>
<br>
<img src="assets/cli-demo.gif" alt="overwatt observe in a terminal, followed by the HTML report" width="760">
</details>

## How it works

```
overwatt/
├── agent/    overwatt-core (Rust library) + the `overwatt` CLI
│     ├── telemetry   NVML sensors: power, clocks, temperature, VRAM (getters only)
│     ├── frames      PresentMon CSV stream → FPS of the busiest foreground app
│     ├── analysis    savings model and findings
│     ├── eco         eco-mode decisions (pure, unit-tested)
│     ├── perf        performance-mode decisions and the 80 °C guard (pure, unit-tested)
│     ├── control     the only code that changes GPU state: power limit + restore layers
│     └── recorder    sampling loop, crash-safe JSONL logging
├── app/      Tauri 2 desktop app: Rust commands + a dependency-free HTML/JS UI
├── report/   overwatt-report: Python (stdlib only) HTML report for CLI sessions
└── tools/    safety audit, release helpers
```

1. **Measure.** Every 500 ms the recorder reads the GPU through NVML and the foreground game's frame times from PresentMon.
2. **Model.** For each loaded sample it estimates the power that would still hold the target FPS: `P_static + (P − P_static) · target/fps · 1.10`, clamped to the driver's minimum limit. Real GPUs also drop voltage with clocks, so actual savings tend to be higher.
3. **Act (eco mode).** If FPS stays above `1.25 × target`, the limit steps down toward what the card draws; below `1.03 × target` it snaps back to the original at once, and that limit becomes a floor.
4. **Report.** Each session is a folder with `samples.jsonl` and `summary.json`, rendered by the app or by `overwatt-report`.

Details, constants and the file format: [docs/architecture.md](docs/architecture.md).

## Safety

> [!IMPORTANT]
> Measuring only reads. Eco mode, when you turn it on, changes one setting: the GPU power limit, never above what you had, and it is restored when the session ends, when Overwatt closes or crashes, and on reboot. Nothing touches clocks, voltage, fans, drivers, the registry or the BIOS, and nothing goes over the network.

- **Enforced in CI.** [`tools/safety_audit.py`](tools/safety_audit.py) fails the build if any code other than `agent/src/control.rs` changes GPU state, if that module uses anything but the power-limit setter, or if any restore safeguard disappears. It also bans `nvidia-smi`, registry access and `unsafe`.
- **Defense in depth.** Restore on stop, on error unwinding, from a watchdog process if Overwatt is killed, from a recovery file on next launch, and by the driver on reboot.
- **No injection.** Frame data comes from Windows event tracing, outside the game.
- **Private by default.** No telemetry, analytics or update checks. Sessions never leave your machine; they are plain JSON files you can inspect, share or delete.
- **Report security issues privately** as described in [SECURITY.md](SECURITY.md).

The full rule set is in [SAFETY.md](SAFETY.md).

## Build from source

Requirements: Rust stable, Python 3.10+, Node 18+ (only for the Tauri CLI).

```bash
git clone https://github.com/st9ven/Overwatt && cd Overwatt

cargo test --workspace                                # all Rust tests
cargo run -p overwatt-agent -- observe --demo         # CLI, no GPU needed
cd app && npx @tauri-apps/cli@2 dev                   # desktop app in dev mode
npx @tauri-apps/cli@2 build                           # installer → target/release/bundle

pip install -e report && pytest report                # report generator
python tools/safety_audit.py                          # state-change and restore checks
```

Linux builds of the app need `libwebkit2gtk-4.1-dev` and `librsvg2-dev`; NVML telemetry itself works wherever the NVIDIA driver is installed.

## FAQ

<details>
<summary><b>Can Overwatt damage my GPU or slow down my games?</b></summary>

Measuring only reads sensors. Eco mode lowers the power limit, which is the opposite of overclocking: the card runs cooler and within its factory range. It gives full power back as soon as FPS drops below your target, and the original limit is restored when the session ends or on reboot.

Performance mode raises the power limit, but only up to the maximum the driver itself allows for your card, never touches voltage, clocks or fans, and goes back to the normal limit at 80 °C. It is not overclocking: the card stays within what it is rated for, with its own protections in charge.
</details>

<details>
<summary><b>Why does it need administrator rights?</b></summary>

Windows only delivers the graphics events PresentMon uses for frame rate to elevated processes. Power and temperature readings do not need them. MSI Afterburner and HWiNFO ask for the same rights.
</details>

<details>
<summary><b>What about anti-cheat?</b></summary>

Overwatt never touches the game process: no code injection, overlay or DLL. Frame data comes from Windows' own event tracing through Intel PresentMon, the same mechanism used by benchmarking tools, and eco mode only changes a driver-level power limit. We cannot speak for every anti-cheat system or game's terms of service; if in doubt, check them for your game.
</details>

<details>
<summary><b>How accurate is the savings estimate?</b></summary>

Conservative by design: linear in frame rate, with a 10% margin, never below the driver's minimum limit. Treat it as a lower bound.
</details>

<details>
<summary><b>Where are sessions stored?</b></summary>

The desktop app keeps them in its local app-data folder (`%LOCALAPPDATA%\io.github.st9ven.overwatt\sessions`); **History → Open folder** takes you there, and the uninstaller removes them if you choose to delete app data. Reports you export are saved wherever you pick. The CLI writes to `./sessions`, or to the folder given with `--out`.
</details>

<details>
<summary><b>AMD, Intel or Linux?</b></summary>

Not yet. Telemetry sits behind the `GpuSource` trait, so a new backend is a well-scoped contribution.
</details>

## Roadmap

- [x] Read-only telemetry, per-game FPS, savings model, diagnostics
- [x] Desktop app with installer, history and shareable reports
- [x] CLI with JSON sessions and an offline HTML report
- [x] Uncapped-stretch detection (menus, loading screens) for any game
- [x] **Eco mode**: hold the target FPS on less power, under the rules in [SAFETY.md](SAFETY.md)
- [x] **Frame pacing**: 1% low and stutters per minute in every session
- [x] **Compare sessions**: the same game with and without eco mode, side by side
- [x] **Frame cap advice**: two suggested caps per session, most saving and same feel
- [x] **Performance mode** (beta) and a read-only **PC checkup** of what limits your FPS
- [ ] **Session frame cap** (opt-in): apply the suggested cap during a session and restore it afterwards
- [ ] **Hybrid advisor**: move light apps to the CPU's integrated graphics
- [ ] AMD and Linux backends
- [ ] Community dataset of FPS per watt by GPU and game

## Contributing

Real-world data is the most valuable contribution: record a session and open a [*Share a result*](https://github.com/st9ven/Overwatt/issues/new?template=gpu_result.yml) issue with your `summary.json`. For code, see [CONTRIBUTING.md](CONTRIBUTING.md).

## Star history

<a href="https://star-history.com/#st9ven/Overwatt&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=st9ven/Overwatt&type=Date&theme=dark">
    <img alt="Star history chart" src="https://api.star-history.com/svg?repos=st9ven/Overwatt&type=Date" width="600">
  </picture>
</a>

## License and credits

Overwatt is licensed under the [MIT License](LICENSE). Copyright (c) 2026 st9ven and the Overwatt contributors.

Overwatt is provided "as is", without warranty of any kind. NVIDIA, GeForce and RTX are trademarks of NVIDIA Corporation; Intel is a trademark of Intel Corporation. Overwatt is an independent project, not affiliated with or endorsed by either.

Releases bundle [PresentMon](https://github.com/GameTechDev/PresentMon) by Intel, used under its MIT license, which ships alongside it. Third-party components and their licenses are listed in [ATTRIBUTION.md](ATTRIBUTION.md).

The demo GIF and screenshots show simulated data from Overwatt's built-in demo mode.

<p align="center">
  <br>
  <img src="assets/app-icon.svg" alt="" width="36">
  <br>
  <sub>Made by <a href="https://github.com/st9ven">st9ven</a> and contributors.</sub>
</p>
