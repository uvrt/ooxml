"""The data tools (data toolset step 5): CSV, TSV, JSON and NDJSON exports -- alone, or many in
a zip among other documents -- queried by name on the Rust host, without loading them into a
document first.

An application offers them beside a format library's tools, with the folder their stores are
built in, and registers each export under a name the tools take::

    from ooxml_edit.tools import Toolbox
    from ooxml_edit.tools.data import TOOLS as DATA_TOOLS

    toolbox = Toolbox([*TOOLS, *DATA_TOOLS], formats=[FORMAT], data_dir="/var/cache/exports")
    session = toolbox.session()
    session.register_data("orders.csv", "/srv/exports/orders.csv")

The model never sees a path or bytes: it names what is registered (``orders.csv``), or a zip's
member (``q3.zip/exports/orders.csv``); ``describe`` lists the session's exports, with or without
a ``doc``.  ``data_dir`` is the application's, never a tool argument; without it a toolbox
refuses these tools.  The
user's locale decides a column that reads both ways only when the application gave one
(``Toolbox(locale=...)`` or ``session(locale=...)``), never by default.

Each tool's definition is the host's spec (``tool_specs("data")``); every call runs on the host.

Must not: run a data tool's work here.
"""

from __future__ import annotations

from typing import Any

from .hosted import data_tool_names, tool_of, tool_specs


def _tools() -> list[Any]:
    """The data tools, in the host's order: no document's, their calls the host's."""
    return [tool_of(spec, None) for spec in tool_specs("data")]


#: The data tools, in the host's order.  An application adds them to its toolbox's tools with
#: ``Toolbox(..., data_dir=...)``.
TOOLS = _tools()

#: Their names.
NAMES = data_tool_names()

__all__ = ["NAMES", "TOOLS"]
