"""The Word tools' definitions: each a :class:`~ooxml_edit.tools.Tool` made from the Rust
host's spec of it (``tool_specs``' exports, :func:`tool_of`).  Every call of a Word tool runs on
the Rust host (:mod:`ooxml_edit.tools.hosted`); the tool layer holds only its definition, which
the provider adapters (:mod:`ooxml_edit.tools.adapters`) send.
"""
from __future__ import annotations

from collections.abc import Mapping
from typing import Any

from ooxml_edit.tools import Tool
from ooxml_edit.tools.hosted import on_host, tool_of as _tool_of

KIND = "docx"

__all__ = ["KIND", "on_host", "tool_of"]


def tool_of(export: Mapping[str, Any], kind: str = KIND) -> Tool:
    """A :class:`Tool` from one of the host's tool specs (``tool_specs(kind)``' exports): its
    definition only (its calls run on the Rust host), a place said in another placing tool's
    words read as :func:`.positions.alias` reads it."""
    from .positions import alias

    return _tool_of(export, kind, place=alias)
