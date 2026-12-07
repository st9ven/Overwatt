# Architecture

Overwatt is split in two components with a plain-file contract between them.

```mermaid
flowchart LR
    subgraph Windows
        NVML["NVIDIA driver<br/>(NVML)"]
        ETW["Windows ETW<br/>(PresentMon)"]
    end
    subgraph agent["overwatt.exe · Rust"]
        T[telemetry.rs<br/>read-only sensors]
        F[frames.rs<br/>FPS per app]
        A[analysis.rs<br/>savings model]
    end
    subgraph report["overwatt-report · Python"]
        R[session.py] --> C[charts.py<br/>SVG] --> H[render.py<br/>HTML]
    end
    NVML --> T
    ETW --> F
    T --> A
    F --> A
    A -- "samples.jsonl<br/>summary.json" --> R
    H --> OUT[(report.html)]
```

## Why two languages

| Component | Language | Reason |
|---|---|---|
| Agent | Rust | Runs while you play, so it must be tiny and fast: a single ~1 MB `.exe` with no runtime that sleeps between samples (two per second by default). Memory safety without a garbage collector, and `unsafe` is banned in our code. |
| Report | Python (stdlib only) | Analysis and charts change often and are easy to contribute to. No dependencies means nothing to install and nothing to audit. |

The two only share files (`samples.jsonl`, `summary.json`). The Python test suite
runs against a session produced by the real Rust agent, so any change to the
format breaks CI immediately (contract test).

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
