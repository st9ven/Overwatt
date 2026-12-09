"""Overwatt report: turn agent sessions into a self-contained HTML report."""

__version__ = "0.3.0"

from .render import render_html  # noqa: E402
from .session import Session, SessionError, load  # noqa: E402

__all__ = ["Session", "SessionError", "__version__", "load", "render_html"]
