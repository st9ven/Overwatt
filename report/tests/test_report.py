"""Tests run against a real session produced by the Rust agent (``--demo``).

That makes them a contract test between the two languages: if the agent's
output format changes, these tests fail.
"""

from __future__ import annotations

import itertools
import json
import shutil
from pathlib import Path

import pytest

from overwatt_report import SessionError, load, render_html
from overwatt_report.charts import Chart, Series, _path, nice_ticks, render, spread_labels
from overwatt_report.cli import main

FIXTURE = Path(__file__).parent / "fixtures" / "demo-session"


@pytest.fixture
def session_dir(tmp_path: Path) -> Path:
    dst = tmp_path / "session-1"
    shutil.copytree(FIXTURE, dst)
    return dst


def test_loads_agent_output():
    s = load(FIXTURE)
    assert len(s.samples) == s.summary["samples"] == 120
    assert "3060 Ti" in s.gpu_name
    assert any(v is not None for _, v in s.series("est_cap_w"))


def test_series_keeps_gaps_as_none():
    fps = load(FIXTURE).series("fps")
    assert fps[0][1] is None  # desktop: no game running
    assert fps[30][1] is not None


def test_unknown_field_rejected():
    with pytest.raises(KeyError):
        load(FIXTURE).series("not_a_field")


def test_missing_files(tmp_path: Path):
    with pytest.raises(SessionError, match="missing"):
        load(tmp_path)


def test_tolerates_truncated_last_line(session_dir: Path):
    with (session_dir / "samples.jsonl").open("a", encoding="utf-8") as fh:
        fh.write('{"t": 120.0, "power_w": 2')
    assert len(load(session_dir).samples) == 120


def test_report_contents():
    html = render_html(load(FIXTURE))
    assert html.startswith("<!DOCTYPE html>")
    assert "Power headroom" in html and "Uncapped frame rate" in html and "High idle power" in html
    assert html.count('<figure class="chart"') == 4
    assert "http://" not in html and "https://" not in html  # fully offline


def test_report_escapes_untrusted_text(session_dir: Path):
    summary = json.loads((session_dir / "summary.json").read_text())
    summary["gpu"]["name"] = "<script>alert(1)</script>"
    summary["findings"][0]["message"] = "<img src=x onerror=alert(1)>"
    (session_dir / "summary.json").write_text(json.dumps(summary))
    html = render_html(load(session_dir))
    assert "<script>alert(1)" not in html and "<img src=x" not in html


def test_nice_ticks_cover_range():
    ticks = nice_ticks(0, 213)
    assert ticks[0] == 0 and ticks[-1] >= 213
    steps = {round(b - a, 6) for a, b in zip(ticks, ticks[1:], strict=False)}
    assert len(steps) == 1


def test_path_breaks_on_missing_values():
    d = _path([(0, 1.0), (1, None), (2, 3.0)], lambda t: t, lambda v: v)
    assert d.count("M") == 2 and "L" not in d


def test_empty_chart_renders_placeholder():
    html = render(Chart("Empty", "W", [Series("x", [(0, None)], "red")]), "c")
    assert "No data" in html


def test_cli_picks_latest_session(session_dir: Path, capsys):
    assert main([str(session_dir.parent)]) == 0
    assert (session_dir / "report.html").exists()
    assert "Report written" in capsys.readouterr().out


def test_cli_reports_missing_session(tmp_path: Path, capsys):
    assert main([str(tmp_path)]) == 2
    assert "no session" in capsys.readouterr().err


def test_overlapping_labels_are_spread_apart():
    labels = [[100.0, "a", "Needed"], [101.0, "b", "Driver min"], [180.0, "c", "Measured"]]
    spread_labels(labels, gap=14, lo=10, hi=200)
    ys = sorted(lb[0] for lb in labels)
    assert all(b - a >= 14 for a, b in itertools.pairwise(ys))
    assert ys[0] >= 10 and ys[-1] <= 200


def test_eco_session_shows_limit_line(session_dir: Path):
    lines = (session_dir / "samples.jsonl").read_text().splitlines()
    rows = [json.loads(x) for x in lines]
    for r in rows[30:60]:
        r["power_limit_w"] = 130.0
    (session_dir / "samples.jsonl").write_text("\n".join(json.dumps(r) for r in rows))
    summary = json.loads((session_dir / "summary.json").read_text())
    summary["eco"] = {"ceiling_w": 225.0, "lowest_limit_w": 130.0, "changes": 3, "performance_restores": 0}
    (session_dir / "summary.json").write_text(json.dumps(summary))
    html = render_html(load(session_dir))
    assert "Eco limit" in html
    assert "Near your target, the GPU drew" in html
    assert "The original limit was restored" in html


def test_sessions_without_eco_have_no_limit_line():
    assert "Eco limit" not in render_html(load(FIXTURE))


def test_pacing_tiles_and_low_line():
    html = render_html(load(FIXTURE))
    assert "1% low" in html and "Stutters" in html
    assert html.count("1% low") >= 2  # tile and chart legend
