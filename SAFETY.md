# Safety principles

Overwatt exists to make GPUs use less power. A tool like that is only worth
installing if it **cannot hurt the hardware or the experience**. These rules are
part of the design, and the ones marked *enforced* are checked automatically
in CI on every commit.

## Version 0.1: observe mode (current)

| Rule | How it is guaranteed |
|---|---|
| Never changes GPU state (power limit, clocks, voltage, fans) | *Enforced*: `tools/safety_audit.py` fails the build if any NVML setter, `nvidia-smi` call or registry access appears in the agent. A Rust unit test checks the same thing. |
| Never writes to the registry, drivers or BIOS | *Enforced* by the same audit. |
| Never injects into games (no overlay, no DLL) | Frame rate comes from PresentMon, which listens to Windows' ETW events from outside the game. Safe with anti-cheat. |
| No `unsafe` code in the agent | *Enforced* by the audit. |
| No network access | Neither component makes network calls; the HTML report is fully offline. *Tested* in `report/tests`. |
| Writes only its own session files | `Documents\Overwatt\sessions` for the app, the folder you choose for the CLI. The app can delete only folders named `session-<number>` inside it. |
| Administrator rights are used for reading only | The app requests them so PresentMon can read graphics events. The audit covers `app/` as well as `agent/`. |

## Planned active mode (v0.2+): rules it will have to follow

The active mode, which will apply power limits automatically, is not shipped yet.
It will not be merged unless it follows every rule below:

1. **Lower only.** The power limit can only go *down* from the factory default,
   never above it. No overclocking, ever.
2. **Driver-bounded.** Values outside the range the driver reports are rejected
   before they are sent, and the driver rejects them again.
3. **Performance first.** If FPS falls below the target, full power is restored
   within one sampling interval.
4. **Always restore.** Defaults are restored on exit, on Ctrl+C, on crash (panic
   hook + watchdog) and when the game closes. Power limits set through NVML do
   not survive a reboot, so a restart is always a full reset.
5. **Panic hotkey.** One key combination restores everything immediately.
6. **Opt-in.** Nothing is applied until the user enables it explicitly, per game.
7. **Never touches** voltage, fan curves, VBIOS, registry or drivers.

## Reporting a problem

If you think Overwatt changed something it should not have, please open an
issue with the output of `overwatt info --json`. Safety bugs are treated as the
highest priority.
