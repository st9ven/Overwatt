#!/usr/bin/env python3
"""Static safety audit for the Overwatt agent and desktop app.

Overwatt promises that the observe mode never changes anything on the user's
machine. This script turns that promise into a CI gate: it scans the Rust
sources (excluding unit tests and comments) and fails if any state-changing
API appears.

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

# Anything that can change GPU, driver or OS state.
FORBIDDEN = {
    r"\.set_\w+\(": "NVML setter (changes GPU state)",
    r"\.reset_\w+\(": "NVML reset (changes GPU state)",
    r"\.clear_\w+\(": "NVML clear (changes GPU state)",
    r"nvmlDevice(Set|Reset|Clear)": "raw NVML mutating call",
    r"nvidia-smi": "nvidia-smi can change clocks and limits",
    r"\bwinreg\b|RegSetValue|HKEY_": "Windows registry access",
    r"\bunsafe\b": "unsafe code in the agent",
}
# Processes the agent is allowed to start, and where.
ALLOWED_SPAWN = {"frames.rs"}  # PresentMon only (read-only ETW tracing)


def code_lines(path: Path):
    """Yield (line_number, text) skipping comments and the #[cfg(test)] module."""
    for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        stripped = line.strip()
        if stripped.startswith("#[cfg(test)]"):
            return
        if stripped.startswith(("//", "*")):
            continue
        yield n, line.split("//")[0]


def audit(*srcs: Path) -> list[str]:
    srcs = srcs or SOURCES
    problems = []
    files = sorted(f for src in srcs for f in src.rglob("*.rs"))
    if not files:
        return [f"no Rust sources found in {', '.join(map(str, srcs))}"]
    for f in files:
        for n, line in code_lines(f):
            for pattern, why in FORBIDDEN.items():
                if re.search(pattern, line):
                    problems.append(f"{f.relative_to(f.parents[1])}:{n}: {why}\n    {line.strip()}")
            if "Command::new" in line and f.name not in ALLOWED_SPAWN:
                problems.append(f"{f.relative_to(f.parents[1])}:{n}: process spawn outside {ALLOWED_SPAWN}")
    return problems


def main() -> int:
    problems = audit()
    if problems:
        print("Safety audit FAILED - observe mode must stay read-only:\n")
        print("\n".join(problems))
        return 1
    count = sum(len(list(src.rglob("*.rs"))) for src in SOURCES)
    print(f"Safety audit passed: {count} files in agent/ and app/, no state-changing calls.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
