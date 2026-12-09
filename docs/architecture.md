# Architecture

Overwatt is a Rust workspace (core library, CLI, desktop app) plus a Python report generator,
with a plain-file contract between them.

```mermaid
flowchart LR
    subgraph Windows
        NVML["NVIDIA driver<br/>(NVML)"]
        ETW["Windows ETW<br/>(PresentMon)"]
    end
    subgraph core["overwatt-core · Rust library"]
        T[telemetry.rs<br/>read-only sensors]
        F[frames.rs<br/>FPS per app]
        A[analysis.rs<br/>savings model]
        R[recorder.rs<br/>sampling loop]
    end
    CLI["overwatt.exe<br/>CLI"]
    APP["Overwatt desktop app<br/>Tauri 2 + HTML/JS"]
    PY["overwatt-report<br/>Python"]
    NVML --> T
    ETW --> F
    T --> R
    F --> R
    A --> R
    R --> CLI
    R --> APP
    CLI -- "samples.jsonl<br/>summary.json" --> PY
    APP --> OUT1[(in-app report<br/>+ exported HTML)]
    PY --> OUT2[(report.html)]
```

## Components

| Component | Technology | Role |
|---|---|---|
| `agent/` (`overwatt-core` + CLI) | Rust | Telemetry, frame capture, savings model and the recording loop. A single ~1 MB executable with no runtime; `unsafe` is banned. |
| `app/` | Tauri 2, HTML/CSS/JS | Desktop app for everyone: thin Rust commands over `overwatt-core` and a dependency-free UI. Ships as a Windows installer with PresentMon bundled as a resource. |
| `report/` | Python (stdlib only) | HTML reports for CLI sessions; easy to script and extend. |

The desktop app renders reports with `app/ui/report.js`, which also powers its exported
standalone HTML. The Python test suite runs against a session produced by the real Rust
agent, so any change to the session format breaks CI immediately (contract test).

### Privileges

The app's Windows manifest requests administrator rights (`requireAdministrator`), because
PresentMon needs them to read graphics ETW events. The CLI inherits the rights of the terminal
it runs in. Neither component uses those rights to change anything; see [SAFETY.md](../SAFETY.md).

## Savings model

For each loaded sample with a known frame rate:

```
P_static = 15% of the default power limit        (memory, VRM, fans)
P_needed = P_static + (P_measured − P_static) × target_fps / fps × 1.10
cap      = clamp(P_needed, driver_min, P_measured)
saving   = P_measured − cap
```

This is deliberately conservative: real GPUs also lower voltage when clocks
drop, so power falls faster than linearly. The estimate never goes below the
driver's minimum limit, because a power limit is the only control Overwatt
will ever use.

## Eco mode

`eco.rs` decides and `control.rs` acts; nothing else may change GPU state (enforced by the
safety audit). Per sample, with `target` the user's FPS target:

| Condition | Action |
|---|---|
| No game presenting frames | Restore the original limit |
| `fps < 1.03 × target` | Restore at once; that limit + 10 W becomes a floor |
| `fps > 1.25 × target` | Lower toward `min(power, limit) − step`, `step ∈ [3, 20] W`, at most once per second |
| `1.03 × target ≤ fps < 1.10 × target` | Raise by 5 W |
| otherwise | Hold |

Every value is clamped to `[driver minimum, limit active before eco]`. Restore layers: end of
session, `Drop` (also during panic unwinding), a watchdog process waiting on a pipe that the OS
closes if Overwatt dies, a recovery file read on next launch (`%LOCALAPPDATA%\Overwatt`), and the
driver itself on reboot. Samples record the applied limit as `power_limit_w`; summaries carry
`eco` statistics.


## Performance mode

`perf.rs` decides and `control.rs` acts, with `Direction::Raise` fixed when the control is
created (eco uses `Direction::Lower`; the recorder picks the controller from the direction, so the
two can never be mixed). Per sample:

| Condition | Action |
|---|---|
| Temperature unreadable | Normal limit |
| `temp ≥ 80 °C` | Normal limit at once; no raise for 60 s and until `temp ≤ 74 °C` |
| No game presenting frames | Normal limit |
| Otherwise | Driver maximum (`power_management_limit_constraints().max_limit`) |

Recovery, the watchdog, the lock and "step aside" are shared with eco mode: the recovery record
stores the original limit, and a raised limit is undone exactly like a lowered one.

## PC checkup

`analysis::checkup` reads only what the driver reports with every sample: GPU load, throttle
reasons (`SW_POWER_CAP`, thermal and hardware slowdown) and the current PCIe link, compared with
`max_pcie_link_gen/width` (the fastest link the card and the system support together).

## Uncapped stretches

Samples with a known frame rate are split at `2 × target FPS`. If at least 10% of them
(and at least 10 samples) are above that line, the summary reports their share, average
FPS and average power against the rest of the session, as `summary.uncapped` and an
`uncapped-fps` finding. The rule uses only measured FPS, power and the user's target, so
it behaves the same for every game; menus and loading screens are named only as the
usual cause, never asserted.

## Where things live

| What | Where (Windows) |
|---|---|
| App sessions | `%LOCALAPPDATA%\io.github.st9ven.overwatt\sessions` (migrated from `Documents\Overwatt\sessions` used up to 0.4.0) |
| Eco lock and recovery record | `%LOCALAPPDATA%\Overwatt\eco.lock`, `eco-recovery.json` (shared by the app and the CLI) |
| CLI sessions | `./sessions` or `--out` |
| Exported reports | Wherever the user saves them |

## Session format

`samples.jsonl`: one JSON object per line.

| Field | Unit | Notes |
|---|---|---|
| `t` | s | Seconds since session start |
| `power_w` | W | Board power |
| `gpu_util_pct`, `mem_util_pct` | % | |
| `temp_c` | °C | |
| `core_clock_mhz`, `mem_clock_mhz` | MHz | |
| `vram_used_mb`, `vram_total_mb` | MiB | |
| `fps`, `app` | FPS, name | `null` without PresentMon |
| `est_cap_w` | W | Estimated power needed for the target, `null` when idle |

Missing sensors are written as `null`, never guessed.
