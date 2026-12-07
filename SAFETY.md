# Safety

Overwatt exists to make GPUs use less power. A tool like that is only worth
installing if it is designed, from the ground up, **not to hurt the hardware or the experience**.
These rules are part of the design; the ones marked *enforced* are checked automatically in CI
on every commit by [`tools/safety_audit.py`](tools/safety_audit.py).

## Measuring (default)

Recording a session, the CLI `observe` command and every report only **read**.

| Rule | How it is guaranteed |
|---|---|
| Never changes GPU state | *Enforced*: no NVML setter, reset or clear may appear outside `agent/src/control.rs`, which is used only by eco mode. |
| Never writes to the registry, drivers or BIOS | *Enforced*: registry APIs and `nvidia-smi` are banned from the code. |
| Never touches games (no injection, overlay or DLL) | Frame rate comes from PresentMon, which listens to Windows' ETW events from outside the game process. |
| No `unsafe` code in Overwatt | *Enforced*. |
| No network access | Neither the app, the CLI nor the reports make network calls. Reports are tested to contain no remote URLs. |
| Writes only its own files | Sessions in the app's data folder (app) or the folder you choose (CLI); exported reports only where you save them. The app can delete only folders named `session-<number>` inside its own folder. |

## Eco mode (opt-in)

Eco mode lowers the GPU **power limit** while a game runs well above your target
frame rate, so the card stops spending power on frames your monitor never shows.
It changes that one setting and nothing else.

| Rule | How it is guaranteed |
|---|---|
| **Opt-in, per session** | Off by default. The app asks for confirmation each time it is turned on and switches it off again when the session ends; the CLI needs `--eco`. |
| **One module, one setting** | *Enforced*: only `agent/src/control.rs` may change GPU state, and only through `set_power_management_limit`. Any other setter anywhere fails CI. |
| **Lower only** | *Enforced*: every value is clamped to `[driver minimum, limit active before eco]`. Eco never raises the limit, so a limit you set elsewhere (for example in MSI Afterburner) is never exceeded. |
| **Performance first** | *Enforced*: if FPS falls below the target, full power is restored on that same sample, and the limit that caused it becomes a floor for the rest of the session. Without a game presenting frames, the GPU runs at full power. |
| **Gradual** | The limit is lowered at most once per second, in steps of 3 to 20 W; restoring is immediate. |
| **One owner at a time** | *Enforced*: an operating-system lock lets only one eco session run, across the app and the CLI. A second one is refused instead of fighting over the limit. |
| **Respects other tools** | *Enforced*: before every change and before restoring, eco checks that the limit is still the one it set. If another program, a driver reset or the user changed it, eco steps aside and leaves that value alone. |
| **Escape hatch** | **Restore full power** button, and the global hotkeys <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>E</kbd> and <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F12</kbd>, which work from inside any game. |
| **Never touches** | Voltage, clocks, memory, fans, VBIOS, drivers, the registry or NVIDIA Control Panel profiles. |

### Nothing is permanent

The original limit comes back in every situation, through independent layers:

| What happens | What restores the original limit |
|---|---|
| You stop the session, turn eco off or close the app | The recorder restores it before the session ends. *Enforced*. |
| Overwatt hits an internal error | `Drop` on the power control restores it while the error unwinds. *Enforced*. |
| Overwatt is killed or crashes | A watchdog process waits on a pipe that the operating system closes when Overwatt dies, then restores the limit within about a second. *Enforced*. |
| Both Overwatt and the watchdog are killed | Before every change, Overwatt writes `%LOCALAPPDATA%\Overwatt\eco-recovery.json`. The next start of the app or CLI restores the limit and deletes the file. `overwatt restore` does the same by hand. *Enforced*. |
| The PC crashes, loses power or restarts | NVIDIA power limits set this way do not survive a reboot or driver reload; the card starts with its normal limit. Note that with Windows Fast Startup, *Shut down* hibernates the driver instead of reloading it: use *Restart* when you want this guarantee. Windows also asks running apps to close on shutdown, and Overwatt restores the limit when it does. |

Recovery is careful not to cause problems of its own. *Enforced and unit-tested*:

- It acts only on the same physical GPU (matched by UUID, not by slot number).
- It acts only if that GPU still has exactly the limit Overwatt last applied. After a reboot, a driver
  reset or a change made in another tool, the record is discarded and nothing is touched.
- It never sets a value above the card's factory default, even if the record file was altered.
- It never interferes with an eco session that is still running in another window.

### What eco mode does not promise

- It does not add FPS. It keeps the frame rate at or above your target while using less power.
- Lowering power makes the GPU work closer to 100% of its reduced budget, which can add a little input latency. For competitive games, a frame-rate cap is the better tool; Overwatt recommends one when it finds uncapped stretches.

## Privileges and files

- **Administrator rights.** The app asks for them on launch because Windows only delivers per-game
  frame events to elevated processes, and NVIDIA requires them to change a power limit. They are not
  used for anything else.
- **No stray executables.** Overwatt only starts two programs: the PresentMon copy installed next to
  it, and itself as the eco watchdog. The CLI never runs a PresentMon found in the current folder.
- **Verified third-party binary.** Releases check PresentMon's SHA-256 against the digest GitHub
  publishes (when available) and the value pinned in [`tools/presentmon.sha256`](tools/presentmon.sha256).
- **Minimal UI permissions.** The app's web view can only call Overwatt's own commands; it cannot
  open links, files or dialogs by itself. Content is rendered as text, never as HTML.
- **Own files only.** Sessions live in the app's data folder (removed by the uninstaller if you
  choose) or the folder you give the CLI. The app deletes only folders named `session-<number>`
  inside it, and only when you ask.

## Privacy

Nothing leaves your computer: no telemetry, no analytics, no update checks. Sessions contain the GPU
model and driver version, sensor readings, and the executable name of the game that was running.
That is also everything an exported report contains, so review it before sharing.

## Disclaimer

Overwatt is provided "as is", without warranty of any kind (see [LICENSE](LICENSE)). Changing power
limits is a standard, driver-supported operation, but every system is different and you use eco mode
at your own discretion. Overwatt is not affiliated with or endorsed by NVIDIA or Intel.

## Reporting a problem

If you think Overwatt changed something it should not have, run `overwatt restore`
(or restart the PC), then open an issue with the output of `overwatt info --json`.
Safety bugs are treated as the highest priority. For security vulnerabilities, please
report privately as described in [SECURITY.md](SECURITY.md).
