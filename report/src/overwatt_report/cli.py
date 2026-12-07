"""Command line entry point: ``overwatt-report <session-folder>``."""

from __future__ import annotations

import argparse
import sys
import webbrowser
from pathlib import Path

from . import __version__
from .render import render_html
from .session import SessionError, load


def latest_session(root: Path) -> Path | None:
    sessions = sorted(p for p in root.glob("session-*") if p.is_dir())
    return sessions[-1] if sessions else None


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(prog="overwatt-report", description=__doc__)
    ap.add_argument(
        "session",
        nargs="?",
        default="sessions",
        help="session folder, or a folder of sessions (latest is used)",
    )
    ap.add_argument("-o", "--output", help="where to write the HTML (default: <session>/report.html)")
    ap.add_argument("--open", action="store_true", help="open the report in your browser")
    ap.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
    args = ap.parse_args(argv)

    path = Path(args.session)
    if not (path / "summary.json").exists():
        found = latest_session(path)
        if found is None:
            print(f"error: no session found in {path}", file=sys.stderr)
            return 2
        path = found

    try:
        session = load(path)
    except SessionError as e:
        print(f"error: {e}", file=sys.stderr)
        return 2

    out = Path(args.output) if args.output else path / "report.html"
    out.write_text(render_html(session), encoding="utf-8")
    print(f"Report written to {out}")
    if args.open:
        webbrowser.open(out.resolve().as_uri())
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
