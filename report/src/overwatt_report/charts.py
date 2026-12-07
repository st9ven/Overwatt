"""Dependency-free SVG line charts.

Design rules (kept on purpose): one y-axis per chart, 2px lines, recessive grid,
legend for two or more series plus a direct label at the line end, and a hover
layer driven by the data embedded in ``data-chart``.
"""

from __future__ import annotations

import json
import math
from dataclasses import dataclass, field
from html import escape

Point = tuple[float, float | None]

WIDTH, HEIGHT = 760, 240
PAD_L, PAD_R, PAD_T, PAD_B = 48, 96, 16, 32


@dataclass
class Series:
    name: str
    points: list[Point]
    color: str  # a CSS custom property, e.g. "var(--series-1)"
    dashed: bool = False
    unit: str = ""


@dataclass
class RefLine:
    value: float
    label: str


@dataclass
class Chart:
    title: str
    unit: str
    series: list[Series]
    ref: RefLine | None = None
    y_min: float | None = 0.0
    y_max: float | None = None
    notes: list[str] = field(default_factory=list)


def nice_ticks(lo: float, hi: float, count: int = 5) -> list[float]:
    """Round tick values covering [lo, hi] (Heckbert's algorithm)."""
    if hi <= lo:
        hi = lo + 1
    raw = (hi - lo) / max(count - 1, 1)
    mag = 10 ** math.floor(math.log10(raw))
    step = next(m * mag for m in (1, 2, 2.5, 5, 10) if m * mag >= raw)
    start = math.floor(lo / step) * step
    end = math.ceil(hi / step) * step
    n = round((end - start) / step)
    ticks = [round(start + i * step, 10) for i in range(n + 1)]
    return ticks


def spread_labels(labels: list[list], gap: float, lo: float, hi: float) -> None:
    """Move labels (``[y, ...]``) apart in place so neighbours are at least ``gap`` apart."""
    labels.sort(key=lambda lb: lb[0])
    for i in range(1, len(labels)):
        labels[i][0] = max(labels[i][0], labels[i - 1][0] + gap)
    if labels and labels[-1][0] > hi:
        over = labels[-1][0] - hi
        for lb in labels:
            lb[0] -= over
    for i in range(len(labels) - 2, -1, -1):
        labels[i][0] = min(labels[i][0], labels[i + 1][0] - gap)
    if labels and labels[0][0] < lo:
        shift = lo - labels[0][0]
        for lb in labels:
            lb[0] += shift


def _fmt(v: float) -> str:
    return f"{v:.0f}" if abs(v) >= 10 or v == int(v) else f"{v:.1f}"


def _path(points: list[Point], sx, sy) -> str:
    """SVG path that breaks at missing values instead of drawing false lines."""
    parts, pen_down = [], False
    for t, v in points:
        if v is None:
            pen_down = False
            continue
        parts.append(f"{'L' if pen_down else 'M'}{sx(t):.1f},{sy(v):.1f}")
        pen_down = True
    return "".join(parts)


def render(chart: Chart, chart_id: str) -> str:
    values = [v for s in chart.series for _, v in s.points if v is not None]
    if chart.ref:
        values.append(chart.ref.value)
    times = [t for s in chart.series for t, _ in s.points]
    if not values or not times:
        return (
            f'<figure class="chart empty"><figcaption>{escape(chart.title)}</figcaption>'
            '<p class="muted">No data recorded for this metric.</p></figure>'
        )

    lo = chart.y_min if chart.y_min is not None else min(values)
    hi = chart.y_max if chart.y_max is not None else max(values) * 1.05
    ticks = nice_ticks(lo, hi)
    y0, y1 = ticks[0], ticks[-1]
    t0, t1 = min(times), max(times) or 1.0
    plot_w, plot_h = WIDTH - PAD_L - PAD_R, HEIGHT - PAD_T - PAD_B

    def sx(t: float) -> float:
        return PAD_L + (t - t0) / ((t1 - t0) or 1) * plot_w

    def sy(v: float) -> float:
        return PAD_T + plot_h - (v - y0) / ((y1 - y0) or 1) * plot_h

    out = [
        f'<svg viewBox="0 0 {WIDTH} {HEIGHT}" role="img" '
        f'aria-label="{escape(chart.title)}" preserveAspectRatio="xMidYMid meet">'
    ]
    for tv in ticks:  # recessive grid + y labels
        y = sy(tv)
        out.append(f'<line class="grid" x1="{PAD_L}" x2="{PAD_L + plot_w}" y1="{y:.1f}" y2="{y:.1f}"/>')
        out.append(f'<text class="tick" x="{PAD_L - 8}" y="{y + 4:.1f}" text-anchor="end">{_fmt(tv)}</text>')
    for tv in nice_ticks(t0, t1, 6):  # x labels in seconds
        if t0 <= tv <= t1:
            out.append(
                f'<text class="tick" x="{sx(tv):.1f}" y="{HEIGHT - 10}" '
                f'text-anchor="middle">{_fmt(tv)} s</text>'
            )

    labels: list[list] = []  # [y, css class, text]; spread apart before drawing
    if chart.ref:
        y = sy(chart.ref.value)
        out.append(f'<line class="ref" x1="{PAD_L}" x2="{PAD_L + plot_w}" y1="{y:.1f}" y2="{y:.1f}"/>')
        labels.append([y + 4, "ref-label", chart.ref.label])

    for s in chart.series:
        dash = ' stroke-dasharray="6 4"' if s.dashed else ""
        out.append(f'<path class="line" d="{_path(s.points, sx, sy)}" style="stroke:{s.color}"{dash}/>')
        last = next(((t, v) for t, v in reversed(s.points) if v is not None), None)
        if last and len(chart.series) > 1:  # direct label at the end of the line
            labels.append([sy(last[1]) + 4, "direct", s.name])

    spread_labels(labels, gap=14, lo=PAD_T + 4, hi=PAD_T + plot_h + 4)
    for y, css, text in labels:
        out.append(f'<text class="{css}" x="{PAD_L + plot_w + 6}" y="{y:.1f}">{escape(text)}</text>')

    out.append(f'<line class="crosshair" x1="0" x2="0" y1="{PAD_T}" y2="{PAD_T + plot_h}"/>')
    out.append(f'<rect class="hit" x="{PAD_L}" y="{PAD_T}" width="{plot_w}" height="{plot_h}"/>')
    out.append("</svg>")

    payload = {
        "x0": PAD_L,
        "w": plot_w,
        "t0": t0,
        "t1": t1,
        "vw": WIDTH,
        "unit": chart.unit,
        "series": [{"name": s.name, "color": s.color, "points": s.points} for s in chart.series],
    }
    legend = ""
    if len(chart.series) > 1:
        items = "".join(
            f'<li><span class="swatch{" dashed" if s.dashed else ""}" '
            f'style="--c:{s.color}"></span>{escape(s.name)}</li>'
            for s in chart.series
        )
        legend = f'<ul class="legend">{items}</ul>'
    notes = "".join(f'<p class="note">{escape(n)}</p>' for n in chart.notes)
    data = escape(json.dumps(payload, separators=(",", ":")), quote=True)
    return (
        f'<figure class="chart" id="{chart_id}" data-chart="{data}">'
        f'<figcaption>{escape(chart.title)} <span class="unit">({escape(chart.unit)})</span>'
        f'</figcaption>{legend}<div class="plot">{"".join(out)}'
        f'<div class="tooltip" hidden></div></div>{notes}</figure>'
    )
