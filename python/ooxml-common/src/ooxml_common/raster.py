"""The error a renderer raises when no SVG-to-PNG rasteriser is available.

docx2svg rasterises with the Rust core's resvg (its ``png.py``) and re-exports this
exception as its own public name.
"""

from __future__ import annotations

__all__ = ["RasterizerNotAvailable"]


class RasterizerNotAvailable(RuntimeError):
    """No SVG-to-PNG backend is installed (or not the one asked for)."""
