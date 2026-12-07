# Safety

Overwatt exists to make GPUs use less power. A tool like that is only worth
installing if it **cannot hurt the hardware or the experience**. These rules are
part of the design; the ones marked *enforced* are checked automatically in CI
on every commit by [`tools/safety_audit.py`](tools/safety_audit.py).

## Measuring (default)

Recording a session, the CLI `observe` command and every report only **read**.

| Rule | How it is guaranteed |
|---|---|
| Never changes GPU state | *Enforced*: no NVML setter, reset or clear may appear outside `agent/src/control.rs`, which is used only by eco mode. |
| Never writes to the registry, drivers or BIOS | *Enforced*: registry APIs and `nvidia-smi` are banned from the code. |
| Never injects into games (no overlay, no DLL) | Frame rate comes from PresentMon, which listens to Windows' ETW events from outside the game. Safe with anti-cheat. |
| No `unsafe` code in Overwatt | *Enforced*. |
| No network access | Neither the app, the CLI nor the reports make network calls. Reports are tested to contain no remote URLs. |
| Writes only its own session files | `Documents\Overwatt\sessions` (app) or the folder you choose (CLI). The app can delete only folders named `session-<number>` inside it. |

## Eco mode (opt-in)

Eco mode lowers the GPU **power limit** while a game runs well above your target
frame rate, so the card stops spending power on frames your monitor never shows.
It changes that one setting and nothing else.

| Rule | How it is guaranteed |
|---|---|
| **Opt-in, per session** | Off by default. The app asks for confirmation each time it is turned on; the CLI needs `--eco`. |
| **One module, one setting** | *Enforced*: only `agent/src/control.rs` may change GPU state, and only through `set_power_management_limit`. Any other setter anywhere fails CI. |
| **Lower only** | *Enforced*: every value is clamped to `[driver minimum, limit active before eco]`. Eco never raises the limit, so a limit you set elsewhere (for example in MSI Afterburner) is never exceeded. |
| **Performance first** | *Enforced*: if FPS falls below the target, full power is restored on that same sample, and the limit that caused it becomes a floor for the rest of the session. Without a game presenting frames, the GPU runs at full power. |
| **Gradual** | The limit is lowered at most once per second, in steps of 3 to 20 W; restoring is immediate. |
| **Escape hatch** | **Restore full power** button, and the global hotkey <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F12</kbd>, which works from inside any game. |
| **Never touches** | Voltage, clocks, memory, fans, VBIOS, drivers, the registry or NVIDIA Control Panel profiles. |

### Nothing is permanent

The original limit comes back in every situation, through independent layers:

| What happens | What restores the original limit |
|---|---|
| You stop the session, turn eco off or close the app | The recorder restores it before the session ends. *Enforced*. |
| Overwatt hits an internal error | `Drop` on the power control restores it while the error unwinds. *Enforced*. |
| Overwatt is killed or crashes | A watchdog process waits on a pipe that the operating system closes when Overwatt dies, then restores the limit within about a second. *Enforced*. |
| Both Overwatt and the watchdog are killed | Before the first change, Overwatt writes `%LOCALAPPDATA%\Overwatt\eco-recovery.json`. The next start of the app or CLI restores the limit and deletes the file. `overwatt restore` does the same by hand. *Enforced*. |
| The PC crashes, loses power or restarts | NVIDIA power limits set this way do not survive a reboot or driver reload; the card starts with its normal limit. |

### What eco mode does not promise

- It does not add FPS. It keeps the frame rate at or above your target while using less power.
- Lowering power makes the GPU work closer to 100% of its reduced budget, which can add a little input latency. For competitive games, a frame-rate cap is the better tool; Overwatt recommends one when it finds uncapped stretches.

## Reporting a problem

If you think Overwatt changed something it should not have, run `overwatt restore`
(or restart the PC), then open an issue with the output of `overwatt info --json`.
Safety bugs are treated as the highest priority.
