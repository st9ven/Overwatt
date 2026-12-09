#!/usr/bin/env python3
"""Static safety audit for the Overwatt agent and desktop app.

Overwatt makes two promises:

1. Measuring never changes anything on the user's machine.
2. Eco mode and performance mode change exactly one setting, the GPU power limit,
   from exactly one module (agent/src/control.rs), stay inside the range the driver
   allows, and always put it back. Performance mode also yields to temperature.

This script turns both into a CI gate. It scans the Rust sources (excluding
unit tests and comments) and fails if any state-changing API appears outside
the single allowed place, or if one of the restore safeguards disappears.

Run: python tools/safety_audit.py
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "agent" / "src"
APP_SRC = ROOT / "app" / "src"
SOURCES = (SRC, APP_SRC)

# The one module allowed to change GPU state, and the one call it may use.
CONTROL_FILE = "control.rs"
ALLOWED_SETTER = "set_power_management_limit"

# Anything that can change GPU, driver or OS state, checked everywhere.
FORBIDDEN = {
    r"nvmlDevice(Set|Reset|Clear)": "raw NVML mutating call",
    r"nvidia-smi": "nvidia-smi can change clocks and limits",
    r"\bwinreg\b|RegSetValue|HKEY_": "Windows registry access",
    r"\bunsafe\b": "unsafe code",
}
# GPU access lives in the core library (agent/src). There, setter-shaped calls are
# checked strictly. The desktop app may not use NVML at all, so builder methods such
# as a file dialog's `set_title` cannot reach the GPU.
CORE_FORBIDDEN = {
    r"\.set_(?!power_management_limit\()\w+\(": "NVML setter other than the power limit",
    r"\.reset_\w+\(": "NVML reset (changes GPU state)",
    r"\.clear_\w+\(": "NVML clear (changes GPU state)",
}
APP_FORBIDDEN = {
    r"\bnvml_wrapper\b|\bNvml\b": "the desktop app must reach the GPU only through overwatt-core",
}

# Processes that may be started, and where: PresentMon (read-only ETW tracing)
# and the eco watchdog (a copy of Overwatt that restores the power limit).
ALLOWED_SPAWN = {"frames.rs", CONTROL_FILE}

# Safeguards that must stay in place, as (file, pattern, why).
REQUIRED = [
    (CONTROL_FILE, r"impl Drop for NvmlPowerControl", "restore on drop and on panic unwinding"),
    (
        CONTROL_FILE,
        r"Direction::Lower => \(self\.min_mw\.min\(self\.original_mw\), self\.original_mw\)",
        "eco mode clamp to [driver minimum, original limit]",
    ),
    (
        CONTROL_FILE,
        r"Direction::Raise => \(self\.original_mw, self\.max_mw\.max\(self\.original_mw\)\)",
        "performance mode clamp to [original limit, driver maximum]",
    ),
    (CONTROL_FILE, r"max_mw: constraints\.max_limit", "the upper bound comes from the driver itself"),
    (CONTROL_FILE, r"\.clamp\(low, high\)", "every applied value goes through the clamp"),
    (CONTROL_FILE, r"write_record\(", "recovery file written before the first change"),
    (CONTROL_FILE, r"pub fn run_watchdog", "watchdog that restores if Overwatt dies"),
    (CONTROL_FILE, r"fn changed_by_someone_else", "step aside when another program changed the limit"),
    (CONTROL_FILE, r"try_lock\(&state_dir\)", "only one eco session at a time"),
    (CONTROL_FILE, r"gpu\.current_mw != rec\.last_applied_mw", "recovery only undoes Overwatt's own limit"),
    (
        CONTROL_FILE,
        r"\.clamp\(gpu\.min_mw\.min\(gpu\.default_mw\), gpu\.default_mw\)",
        "recovery never exceeds the default",
    ),
    (CONTROL_FILE, r"device_by_uuid", "recovery targets the same physical GPU"),
    ("recorder.rs", r"restore_or_warn\(", "restore when a session ends"),
    ("eco.rs", r"fps < target \* RESTORE_BELOW", "performance-first restore below target"),
    ("perf.rs", r"pub const PERF_TEMP_LIMIT_C: f64 = 80\.0;", "temperature limit stays at 80 °C"),
    ("perf.rs", r"if temp >= PERF_TEMP_LIMIT_C", "normal limit back at the temperature limit"),
    ("perf.rs", r"temp_c\.filter\(", "no temperature reading, no raise"),
    ("perf.rs", r"t < until \|\| temp > RESUME_C", "cooldown before raising again"),
]


def code_lines(path: Path):
    """Yield (line_number, text) skipping comments and the #[cfg(test)] module."""
    for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        stripped = line.strip()
        if stripped.startswith("#[cfg(test)]"):
            return
        if stripped.startswith(("//", "*")):
            continue
        yield n, line.split("//")[0]


def audit(*srcs: Path, required: bool | None = None) -> list[str]:
    """Return a list of problems; empty means the audit passed.

    `required` checks the safeguards in REQUIRED; it defaults to on for the real
    sources and off when explicit folders are given (as in the unit tests).
    """
    check_required = (not srcs) if required is None else required
    srcs = srcs or SOURCES
    problems = []
    files = sorted(f for src in srcs for f in src.rglob("*.rs"))
    if not files:
        return [f"no Rust sources found in {', '.join(map(str, srcs))}"]
    for f in files:
        rel = f.relative_to(f.parents[1])
        in_app = APP_SRC in f.parents
        rules = {**FORBIDDEN, **(APP_FORBIDDEN if in_app else CORE_FORBIDDEN)}
        for n, line in code_lines(f):
            for pattern, why in rules.items():
                if re.search(pattern, line):
                    problems.append(f"{rel}:{n}: {why}\n    {line.strip()}")
            if ALLOWED_SETTER in line and f.name != CONTROL_FILE:
                problems.append(f"{rel}:{n}: power limit changed outside {CONTROL_FILE}\n    {line.strip()}")
            if "Command::new" in line and f.name not in ALLOWED_SPAWN:
                problems.append(f"{rel}:{n}: process spawn outside {sorted(ALLOWED_SPAWN)}")
    if check_required:
        by_name = {f.name: "\n".join(t for _, t in code_lines(f)) for f in files}
        for name, pattern, why in REQUIRED:
            if not re.search(pattern, by_name.get(name, "")):
                problems.append(f"{name}: missing safeguard: {why}")
    return problems


def main() -> int:
    problems = audit()
    if problems:
        print("Safety audit FAILED:\n")
        print("\n".join(problems))
        return 1
    count = sum(len(list(src.rglob("*.rs"))) for src in SOURCES)
    print(
        f"Safety audit passed: {count} files in agent/ and app/. Only {CONTROL_FILE} changes GPU state "
        f"(power limit only), and all {len(REQUIRED)} restore safeguards are in place."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
