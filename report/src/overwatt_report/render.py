"""Builds a single, self-contained HTML report (no network, no external assets)."""

from __future__ import annotations

from datetime import datetime, timezone
from html import escape
from typing import Any

from . import __version__
from .charts import Chart, RefLine, Series, render
from .session import Session

TITLES = {
    "eco-applied": "Eco mode",
    "power-headroom": "Power headroom",
    "frame-cap": "Frame cap",
    "performance-applied": "Performance mode",
    "cpu-bound": "Limited by the processor",
    "power-limited": "Held back by the power limit",
    "thermal-throttle": "Slowing down from heat",
    "pcie-link": "PCIe link",
    "gpu-bound": "GPU at its limit",
    "uncapped-fps": "Uncapped frame rate",
    "stutter": "Stutters",
    "high-idle-power": "High idle power",
    "no-headroom": "Already efficient",
    "at-power-floor": "Power limit at its floor",
    "no-fps-data": "No frame-rate data",
    "hot": "High temperature",
    "vram-pressure": "VRAM pressure",
}

STATUS = {
    "opportunity": ("good", "↓", "Saving opportunity"),
    "warning": ("warning", "!", "Worth checking"),
    "info": ("info", "i", "Note"),
}

CSS = """
.viz-root{color-scheme:light;--page:#f9f9f9;--surface-1:#fff;--text-primary:#191919;
--text-secondary:#666;--grid:#e7e7e7;--axis:#c2c2c2;--border:rgba(11,11,11,.10);
--series-1:#257de0;--series-2:#f47230;--good:#0aac23;--good-text:#006c10;--warning:#fbb315;
--info:#666}
@media (prefers-color-scheme:dark){:root:where(:not([data-theme="light"])) .viz-root{
color-scheme:dark;--page:#0b0b0b;--surface-1:#191919;--text-primary:#efefef;--text-secondary:#9c9c9c;
--grid:#303030;--axis:#474747;--border:rgba(255,255,255,.10);--series-1:#338ced;--series-2:#e76624;
--good-text:#53c556;--info:#9c9c9c}}
*{box-sizing:border-box}
body{margin:0}
.viz-root{background:var(--page);color:var(--text-primary);min-height:100vh;
font:15px/1.5 system-ui,-apple-system,"Segoe UI",sans-serif;padding:40px 20px}
main{max-width:880px;margin:0 auto}
header{display:flex;justify-content:space-between;align-items:flex-end;gap:16px;flex-wrap:wrap;
margin-bottom:28px}
h1{font-size:28px;margin:0;letter-spacing:-.01em}
h2{font-size:17px;margin:36px 0 12px}
.muted,.sub{color:var(--text-secondary)}
.sub{margin:4px 0 0}
.badge{font-size:12px;border:1px solid var(--border);border-radius:999px;padding:4px 10px;
color:var(--text-secondary);background:var(--surface-1)}
.hero{background:var(--surface-1);border:1px solid var(--border);border-radius:14px;padding:24px;
display:grid;grid-template-columns:auto 1fr;gap:24px;align-items:center}
.hero .big{font-size:56px;font-weight:650;line-height:1;color:var(--good-text)}
.hero p{margin:0}
.tiles{display:grid;grid-template-columns:repeat(4,1fr);gap:12px;margin-top:12px}
.tile{background:var(--surface-1);border:1px solid var(--border);border-radius:12px;padding:14px 16px}
.tile .k{font-size:12px;color:var(--text-secondary);text-transform:uppercase;letter-spacing:.04em}
.tile .v{font-size:24px;font-weight:600;margin-top:2px}
.tile .v small{font-size:13px;font-weight:400;color:var(--text-secondary)}
.findings{list-style:none;padding:0;margin:0;display:grid;gap:10px}
.finding{background:var(--surface-1);border:1px solid var(--border);border-radius:12px;padding:14px 16px;
display:grid;grid-template-columns:28px 1fr;gap:12px}
.icon{width:28px;height:28px;border-radius:50%;display:grid;place-items:center;font-weight:700;
color:#fff;background:var(--c)}
.icon.warning{color:#0b0b0b}
.finding b{display:block;font-size:13px}
.chart{background:var(--surface-1);border:1px solid var(--border);border-radius:12px;
padding:16px 16px 8px;margin:0 0 12px}
figcaption{font-weight:600}
figcaption .unit{font-weight:400;color:var(--text-secondary)}
.legend{list-style:none;display:flex;gap:16px;padding:0;margin:6px 0 0;font-size:13px;
color:var(--text-secondary)}
.swatch{display:inline-block;width:16px;height:0;border-top:2px solid var(--c);vertical-align:middle;
margin-right:6px}
.swatch.dashed{border-top-style:dashed}
.plot{position:relative}
svg{width:100%;height:auto;display:block;overflow:visible}
.grid{stroke:var(--grid);stroke-width:1}
.tick{fill:var(--text-secondary);font-size:11px;font-variant-numeric:tabular-nums}
.line{fill:none;stroke-width:2;stroke-linejoin:round;stroke-linecap:round}
.direct,.ref-label{fill:var(--text-secondary);font-size:12px}
.ref{stroke:var(--axis);stroke-width:1.5;stroke-dasharray:2 4}
.crosshair{stroke:var(--axis);stroke-width:1;opacity:0;pointer-events:none}
.hit{fill:transparent;cursor:crosshair}
.tooltip{position:absolute;top:8px;pointer-events:none;background:var(--surface-1);
border:1px solid var(--border);border-radius:8px;padding:6px 10px;font-size:12px;
box-shadow:0 4px 16px rgba(0,0,0,.12);white-space:nowrap;font-variant-numeric:tabular-nums}
.tooltip .row{display:flex;gap:8px;align-items:center}
.tooltip .dot{width:8px;height:8px;border-radius:50%;background:var(--c)}
.note{font-size:12px;color:var(--text-secondary);margin:4px 0 6px}
details{background:var(--surface-1);border:1px solid var(--border);border-radius:12px;padding:12px 16px}
summary{cursor:pointer;font-weight:600}
table{border-collapse:collapse;width:100%;font-size:12px;margin-top:10px;font-variant-numeric:tabular-nums}
th,td{text-align:right;padding:4px 8px;border-bottom:1px solid var(--grid)}
th:last-child,td:last-child{text-align:left}
.demo{border:1px dashed var(--axis);border-radius:12px;padding:10px 14px;margin-bottom:16px;font-size:14px;color:var(--text-secondary)}
.safe{margin-top:36px;font-size:13px;color:var(--text-secondary);border-top:1px solid var(--border);
padding-top:16px}
@media (max-width:560px){.tiles{grid-template-columns:repeat(2,1fr)}.hero{grid-template-columns:1fr}.hero .big{font-size:44px}}
"""

JS = """
document.querySelectorAll('.chart[data-chart]').forEach(fig => {
  const d = JSON.parse(fig.dataset.chart), svg = fig.querySelector('svg');
  const hit = svg.querySelector('.hit'), cross = svg.querySelector('.crosshair');
  const tip = fig.querySelector('.tooltip');
  const fmt = v => v == null ? '–' : (Math.abs(v) >= 10 ? v.toFixed(0) : v.toFixed(1));
  hit.addEventListener('mousemove', e => {
    const box = svg.getBoundingClientRect(), k = d.vw / box.width;
    const x = (e.clientX - box.left) * k;
    const t = d.t0 + (x - d.x0) / d.w * (d.t1 - d.t0);
    let best = null;
    d.series[0].points.forEach((p, i) => {
      if (best === null || Math.abs(p[0] - t) < Math.abs(d.series[0].points[best][0] - t)) best = i;
    });
    const tt = d.series[0].points[best][0];
    const px = d.x0 + (tt - d.t0) / ((d.t1 - d.t0) || 1) * d.w;
    cross.setAttribute('x1', px); cross.setAttribute('x2', px); cross.style.opacity = 1;
    tip.innerHTML = `<div><b>${tt.toFixed(0)} s</b></div>` + d.series.map(s =>
      `<div class="row"><span class="dot" style="--c:${s.color}"></span>${s.name}: ` +
      `<b>${fmt(s.points[best] && s.points[best][1])}</b> ${d.unit}</div>`).join('');
    tip.hidden = false;
    const left = px / k + 12, room = box.width - tip.offsetWidth - 4;
    tip.style.left = Math.min(left, room) + 'px';
  });
  hit.addEventListener('mouseleave', () => { tip.hidden = true; cross.style.opacity = 0; });
});
"""


def _f(v: float | None, dec: int = 0) -> str:
    return "–" if v is None else f"{v:,.{dec}f}"


def _tile(label: str, value: str, unit: str = "") -> str:
    u = f" <small>{escape(unit)}</small>" if unit and value != "–" else ""
    return f'<div class="tile"><div class="k">{escape(label)}</div><div class="v">{value}{u}</div></div>'


def _avg(rows: list[dict[str, Any]], key: str) -> float:
    return sum(r[key] for r in rows) / len(rows)


def _lows(s: dict[str, Any]) -> dict[str, Any] | None:
    pacing = s.get("pacing") or {}
    return pacing.get("near_target") or pacing.get("all")


def _eco_hero(s: dict[str, Any], samples: list[dict[str, Any]]) -> str | None:
    """Headline for eco sessions: measured draw with eco on, no guessed counterfactual.

    The session is split by what was measured, never by guessing what the game showed:
    below twice the target FPS ("near") and at or above it.
    """
    eco = s.get("eco")
    target = s.get("target_fps", 60)
    threshold = target * 2
    rows = [r for r in samples if r.get("fps") is not None and r.get("power_w") is not None]
    eco_rows = [r for r in rows if r.get("power_limit_w") is not None]
    if not eco or not eco_rows:
        return None
    near = [r for r in rows if r["fps"] < threshold]
    above = [r for r in eco_rows if r["fps"] >= threshold]
    ceiling = eco.get("ceiling_w", 0)
    closing = "<b>The original limit was restored when the session ended.</b>"
    if not near:
        return (
            f'<section class="hero"><div class="big">{_avg(eco_rows, "power_w"):.0f} W</div><p><b>Average draw '
            f"while eco mode was limiting power</b>, with a {_avg(eco_rows, 'power_limit_w'):.0f} W limit instead of "
            f"{ceiling:.0f} W. {closing}</p></section>"
        )
    lows = _lows(s)
    low = f" (1% low {lows['low1_fps']:.0f} FPS)" if lows else ""
    above_txt = (
        f"When the frame rate ran above {threshold:.0f} FPS (often menus or loading screens), eco mode held the "
        f"card at {_avg(above, 'power_w'):.0f} W with a {_avg(above, 'power_limit_w'):.0f} W limit, instead of up "
        f"to {ceiling:.0f} W. "
        if above
        else ""
    )
    return (
        f'<section class="hero"><div class="big">{_avg(near, "power_w"):.0f} W</div><p><b>Near your target, the '
        f"GPU drew {_avg(near, 'power_w'):.0f} W</b> at {_avg(near, 'fps'):.0f} FPS{low}. {above_txt}{closing}"
        "</p></section>"
    )


def _hero(s: dict[str, Any]) -> str:
    pct, watts = s.get("est_savings_pct"), s.get("est_savings_w")
    target = s.get("target_fps", 60)
    if pct is None:
        return (
            '<section class="hero"><div class="big">–</div><p>No frame-rate data was recorded, '
            "so savings could not be estimated. Run the agent with PresentMon to measure FPS.</p></section>"
        )
    yearly = (watts or 0) * 2 * 365 / 1000  # 2 h of gaming per day, in kWh
    return (
        f'<section class="hero"><div class="big">−{pct:.0f}%</div><p><b>About {watts:.0f} W less while '
        f"gaming</b>, keeping {target:.0f} FPS. At two hours of play a day that is roughly "
        f"<b>{yearly:.0f} kWh per year</b>, plus a cooler, quieter GPU.</p></section>"
    )


def _demo_banner(s: dict[str, Any]) -> str:
    if s.get("gpu", {}).get("driver") != "demo":
        return ""
    return (
        '<p class="demo"><b>Simulated data.</b> This report was produced with '
        "<code>overwatt observe --demo</code> and does not describe a real GPU.</p>"
    )


def _findings(items: list[dict[str, Any]]) -> str:
    if not items:
        return '<p class="muted">Nothing unusual was detected.</p>'
    rows = []
    for f in items:
        css, icon, fallback = STATUS.get(f.get("severity", "info"), STATUS["info"])
        label = TITLES.get(str(f.get("code", "")), fallback)
        rows.append(
            f'<li class="finding"><span class="icon {css}" style="--c:var(--{css})" aria-hidden="true">'
            f"{icon}</span><div><b>{label}</b>{escape(str(f.get('message', '')))}</div></li>"
        )
    return f'<ul class="findings">{"".join(rows)}</ul>'


def _table(session: Session) -> str:
    cols = [
        ("t", "Time (s)"),
        ("power_w", "Power (W)"),
        ("est_cap_w", "Needed (W)"),
        ("fps", "FPS"),
        ("gpu_util_pct", "GPU %"),
        ("temp_c", "°C"),
        ("app", "App"),
    ]
    head = "".join(f"<th>{escape(c[1])}</th>" for c in cols)
    body = []
    for row in session.samples:
        cells = []
        for key, _ in cols:
            v = row.get(key)
            cells.append(escape(str(v)) if isinstance(v, str) else _f(v, 1 if key == "t" else 0))
        body.append("<tr>" + "".join(f"<td>{c}</td>" for c in cells) + "</tr>")
    return (
        f"<details><summary>Raw data ({len(session.samples)} samples)</summary>"
        f"<table><thead><tr>{head}</tr></thead><tbody>{''.join(body)}</tbody></table></details>"
    )


def build_charts(session: Session) -> list[Chart]:
    target = float(session.summary.get("target_fps", 60))
    gpu = session.summary.get("gpu", {})
    p99 = session.series("frame_p99_ms")
    lows_series = (
        [Series("1% low", [(t, 1000 / v if v else None) for t, v in p99], "var(--series-2)", dashed=True)]
        if any(v for _, v in p99)
        else []
    )
    limit = session.series("power_limit_w")
    eco_series = (
        [Series("Eco limit", limit, "var(--good)", dashed=True)]
        if any(v is not None for _, v in limit)
        else []
    )
    charts = [
        Chart(
            "Power draw",
            "W",
            [
                Series("Measured", session.series("power_w"), "var(--series-1)"),
                Series("Needed for target", session.series("est_cap_w"), "var(--series-2)", dashed=True),
            ]
            + eco_series,
            ref=RefLine(float(gpu["min_power_limit_w"]), "Driver min")
            if gpu.get("min_power_limit_w")
            else None,
            notes=["The gap between the two lines is power spent on frames above your target."],
        ),
        Chart(
            "Frame rate",
            "FPS",
            [Series("FPS", session.series("fps"), "var(--series-1)")] + lows_series,
            ref=RefLine(target, f"Target {target:.0f}"),
        ),
        Chart(
            "GPU utilisation",
            "%",
            [Series("Utilisation", session.series("gpu_util_pct"), "var(--series-1)")],
            y_max=100,
        ),
        Chart(
            "Temperature",
            "°C",
            [Series("Temperature", session.series("temp_c"), "var(--series-1)")],
            y_min=None,
        ),
    ]
    return charts


def render_html(session: Session) -> str:
    s = session.summary
    hours = (s.get("duration_s") or 0) / 60
    created = datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
    tiles = "".join(
        [
            _tile("Average power", _f(s.get("avg_power_w"), 0), "W"),
            _tile("Peak power", _f(s.get("max_power_w"), 0), "W"),
            _tile("Energy used", _f(s.get("energy_wh"), 2), "Wh"),
            _tile("Efficiency", _f(s.get("fps_per_watt"), 2), "FPS/W"),
            _tile("Average FPS", _f(s.get("avg_fps"), 0)),
            _tile("1% low", _f((_lows(s) or {}).get("low1_fps"), 0), "FPS"),
            _tile("Stutters", _f((_lows(s) or {}).get("stutters_per_min"), 1), "/min"),
            _tile("Idle draw", _f(s.get("idle_median_power_w"), 0), "W"),
        ]
    )
    charts = "".join(render(c, f"chart-{i}") for i, c in enumerate(build_charts(session)))
    return f"""<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Overwatt report · {escape(session.gpu_name)}</title>
<style>{CSS}</style></head>
<body><div class="viz-root"><main>
<header><div><h1>GPU efficiency report</h1>
<p class="sub">{escape(session.gpu_name)} · {hours:.1f} min session · target {s.get("target_fps", 60):.0f} FPS</p>
</div><span class="badge">Observe-only · nothing was changed</span></header>
{_demo_banner(s)}{_eco_hero(s, session.samples) or _hero(s)}
<div class="tiles">{tiles}</div>
<h2>Findings</h2>{_findings(s.get("findings", []))}
<h2>Session timeline</h2>{charts}
{_table(session)}
<p class="safe">Generated by Overwatt v{__version__} on {created}. Savings are a conservative
estimate: they assume power scales linearly with frame rate, include a 10% margin and never go
below the driver's minimum power limit.</p>
</main></div><script>{JS}</script></body></html>"""
