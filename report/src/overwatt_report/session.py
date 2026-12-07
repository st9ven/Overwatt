"""Load and validate a session folder written by the Overwatt agent."""

from __future__ import annotations

import json
from dataclasses import dataclass
from pathlib import Path
from typing import Any

SAMPLE_FIELDS = (
    "t",
    "power_w",
    "gpu_util_pct",
    "mem_util_pct",
    "temp_c",
    "core_clock_mhz",
    "mem_clock_mhz",
    "vram_used_mb",
    "vram_total_mb",
    "fps",
    "app",
    "est_cap_w",
    "power_limit_w",
    "frames",
    "frame_p99_ms",
    "stutters",
)


class SessionError(ValueError):
    """Raised when a session folder is missing files or contains bad data."""


@dataclass(frozen=True)
class Session:
    path: Path
    summary: dict[str, Any]
    samples: list[dict[str, Any]]

    @property
    def gpu_name(self) -> str:
        return str(self.summary.get("gpu", {}).get("name", "Unknown GPU"))

    def series(self, field: str) -> list[tuple[float, float | None]]:
        """(time, value) pairs for one numeric field; missing values stay ``None``."""
        if field not in SAMPLE_FIELDS:
            raise KeyError(field)
        return [(float(s["t"]), _num(s.get(field))) for s in self.samples]


def _num(v: Any) -> float | None:
    if isinstance(v, bool) or v is None:
        return None
    return float(v) if isinstance(v, (int, float)) else None


def load(path: str | Path) -> Session:
    """Read ``summary.json`` and ``samples.jsonl`` from a session folder."""
    root = Path(path)
    summary_file, samples_file = root / "summary.json", root / "samples.jsonl"
    for f in (summary_file, samples_file):
        if not f.is_file():
            raise SessionError(f"missing {f.name} in {root}")

    try:
        summary = json.loads(summary_file.read_text(encoding="utf-8"))
    except json.JSONDecodeError as e:
        raise SessionError(f"summary.json is not valid JSON: {e}") from e

    samples: list[dict[str, Any]] = []
    with samples_file.open(encoding="utf-8") as fh:
        for n, line in enumerate(fh, 1):
            if not line.strip():
                continue
            try:
                row = json.loads(line)
            except json.JSONDecodeError:
                # A session interrupted by a crash can leave a half-written last line.
                continue
            if not isinstance(row, dict) or "t" not in row:
                raise SessionError(f"samples.jsonl line {n} has no timestamp")
            samples.append(row)

    if not samples:
        raise SessionError("session contains no samples")
    return Session(root, summary, samples)
