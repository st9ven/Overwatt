# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- **Mode picker**: choose *Measure only*, *Eco* or *Performance* for each session. Modes that change the
  power limit ask for confirmation and go back to *Measure only* when the session ends.
- **Performance mode** (beta, opt-in): raises the power limit to the highest value the driver allows for the
  card while a game is running, only during the session. At 80 °C the normal limit comes back at once and
  stays until the GPU has cooled to 74 °C (at least 60 s). No temperature reading or no game: normal limit.
  Uses the same single setting and restore layers as eco mode. CLI: `overwatt observe --performance`.
- **PC checkup** (read-only, every session): reports when the processor limits the game (low GPU load with a
  free-moving frame rate), when the power limit held the card back, when it slowed down because of heat,
  and when the PCIe link ran slower than the card and the PC support.
- Safety audit: 7 more safeguards, including the performance clamp to the driver maximum and the pinned
  80 °C limit.

## [0.5.0] - 2026-12-08

### Added
- **Frame pacing**: every session now reports the 1% low frame rate and stutters per minute (a frame
  that takes more than twice the recent median, at least 4 ms longer, and drops below the target frame rate). Shown in the app, the CLI
  summary and the HTML report, with a "1% low" line on the FPS chart and a finding when stutters are frequent.
- **Compare sessions**: tick two sessions in History to see them side by side (power, energy per minute,
  FPS, 1% low, stutters, efficiency, temperature) with the difference between them.
- The target frame rate starts at your monitor's refresh rate, measured from the app window's own animation
  frames (nothing is queried or changed on the system). A target you pick yourself is remembered.
- **Frame cap advice**: when a game runs well above the target, the results suggest two frame caps with
  numbers: one just below the target for the most saving, and one that adds at most 1 ms per frame and feels
  the same as no cap. Overwatt only recommends them; you set the cap yourself.
- A note when the GPU runs at its limit while gaming, where frames queue up and the game can respond later.
- Second escape hotkey without function keys: Ctrl+Shift+Alt+E (Ctrl+Shift+F12 still works).
- HTML report (`overwatt-report` 0.3.0): 1% low and stutter tiles, a "1% low" line on the FPS chart, and
  titles for the new findings.

### Changed
- Efficiency now counts frames only up to the target (useful FPS per watt), so a capped session is no
  longer shown as less efficient than one rendering frames the monitor never shows.
- Eco mode explains its trade-off: with less power the GPU works at full load, so the game can respond
  slightly later. A frame cap is usually the better choice for fast-paced games.
- When the GPU already runs at the driver's minimum power limit, the report no longer says "nothing to save".
- The eco mode switch turns itself off when a session ends, so every eco session is a fresh, confirmed choice.
- With eco mode, the headline separates time near your target from time far above it (twice the target or
  more), using only measured frame rate.

## [0.4.0] - 2026-12-07

### Added
- **Eco mode** (opt-in): lowers the GPU power limit while a game runs well above the target frame rate,
  restores full power the moment FPS drops below it, and restores the original limit when the session ends.
  Available in the app (switch with confirmation, live status, "Restore full power" button, global
  Ctrl+Shift+F12 hotkey) and the CLI (`observe --eco`).
- Restore layers for eco mode: end of session, drop on error, a watchdog process if Overwatt is killed,
  a recovery file applied on next launch, and `overwatt restore`.
- Reports show the applied eco limit and an eco summary; eco sessions lead with measured draw.
- The demo GPU reacts to eco mode, so the feature can be tried without NVIDIA hardware.
- SECURITY.md for private vulnerability reports; disclaimer and trademark notices.

### Changed
- App sessions move to the app's local data folder, which the uninstaller removes on request; sessions
  from earlier versions are migrated automatically. Reports are saved through a Save dialog.
- The app header and footer always state whether Overwatt is only measuring or eco mode is active.
- The live view says when the escape hotkey could not be registered.
- Wording about anti-cheat no longer implies guarantees Overwatt cannot make.

### Security
- Only one module may change GPU state, only the power limit; the desktop app may not use NVML at all.
  The safety audit enforces this and checks 11 restore safeguards.
- Recovery only undoes Overwatt's own change: it matches the GPU by UUID, acts only if the limit is still
  the one Overwatt applied, never exceeds the factory default, and skips sessions that are still running.
- Eco mode steps aside if another program, a driver reset or the user changes the power limit.
- Only one eco session can run at a time (operating-system lock shared by the app and the CLI).
- The CLI no longer runs a PresentMon found in the current directory; only the one next to `overwatt.exe`.
- PresentMon is verified against a pinned SHA-256 (and GitHub's published digest when available) before it is bundled.
- The app's web view has only the minimal core permissions; files, dialogs, links and hotkeys go through Rust.

## [0.3.0] - 2026-12-07

### Added
- **Uncapped stretches**: sessions now report the time spent above twice the target frame rate
  (typically menus and loading screens that render without a frame limit), its average FPS and
  power against the rest of the session, and how to remove that waste with a frame-rate cap.
  Game-agnostic, available in the app, the CLI and `overwatt-report`. New `summary.uncapped` field;
  older sessions still load.

## [0.2.2] - 2026-12-07

### Fixed
- Loading screens and menus inside a game were counted as idle time, which could raise a false
  "high idle power" warning. Idle now means low load with no game presenting frames.
- Chart labels on the right edge ("Needed", "Driver min", "Measured") could overlap; they are now
  spread apart automatically in the app, exported reports and `overwatt-report`.

## [0.2.1] - 2026-12-07

### Fixed
- Recording crashed when a light game drew less power than the card's minimum power limit
  (for example 19 W on a GPU whose minimum is 100 W). Such sessions now report no savings.
- Frame rate could be attributed to Overwatt's own window, browsers, chat apps or launchers.
  These are now ignored, so FPS always belongs to the game.
- Clearer message if a recording ever stops unexpectedly; samples recorded so far are kept.


## [0.2.0] - 2026-12-07

### Added
- **Desktop app** (Tauri 2) with a Windows installer: GPU status, target FPS picker, live session view,
  results with charts, session history and one-click shareable HTML reports. Includes a 12-second demo.
- PresentMon 2.6.0 (MIT, Intel) bundled in the installer and the CLI zip, with its license.
- `overwatt-core` library shared by the CLI and the app, with a reusable crash-safe recorder.
- Guided mode: running `overwatt` without arguments (or double-clicking it) asks for a target FPS
  and keeps the window open at the end.
- CI builds the installer on every push; the safety audit now covers the app as well.


### Changed
- Windows release now bundles PresentMon 2.6.0 (MIT, Intel) with its license, so FPS works out of the box.
- New logo and README layout; Spanish README is a secondary translation.

### Fixed
- Release packaging failed while writing SHA256SUMS.txt.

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
