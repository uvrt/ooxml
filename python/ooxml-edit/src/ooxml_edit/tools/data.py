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

:data:`PROMPT` is their system-prompt fragment, which ``Toolbox.system_prompt`` adds wherever a
data tool is offered (without a format's own tools, in place of the document lines).
:data:`LOCALES` are the locale tags whose ways are known (decimal mark, grouping mark, date
order), :data:`LANGUAGES` a bare language's tag among them.

An export's ``key`` in replies and provenance is the store's content key: the BLAKE3 hash of
how the export was read (format, header, delimiter, decimal mark, date order, the user's
locale, readings, the reading rules' version) and of its bytes as read (a zip member's
inflated, a ``.zst``'s decompressed); replies give its first 16 hex digits. It is neither the
registered name nor the file's SHA-256: that is ``registered_key`` in ``data_open``'s export
entries and a kept dataset's provenance, where ``register_data`` was given a ``key``.

Each tool's definition is the host's spec (``tool_specs("data")``); every call runs on the host.

Must not: run a data tool's work here.
"""

from __future__ import annotations

from types import MappingProxyType
from typing import Any, Mapping, NamedTuple

import ooxml_core

from .hosted import data_tool_names, tool_of, tool_specs
from .prompts import DATA as PROMPT


def _tools() -> list[Any]:
    """The data tools, in the host's order: no document's, their calls the host's."""
    return [tool_of(spec, None) for spec in tool_specs("data")]


#: The data tools, in the host's order.  An application adds them to its toolbox's tools with
#: ``Toolbox(..., data_dir=...)``.
TOOLS = _tools()

#: Their names.
NAMES = data_tool_names()


class DataLocale(NamedTuple):
    """A locale the data tools know by its tag alone: its decimal mark, grouping mark and
    date order (``dmy``, ``mdy`` or ``ymd``; an import reads ``ymd`` month first), from the
    Unicode CLDR."""

    tag: str
    decimal: str
    group: str
    date_order: str


#: The locales whose tag alone gives the data tools a user's locale
#: (``Toolbox(locale="nl-BE")``, ``register_data(..., locale=...)``), in tag order: the
#: Rust table's own (``ooxml_data::locales::KNOWN``), never a copy.
LOCALES: tuple[DataLocale, ...] = tuple(DataLocale(*known) for known in ooxml_core.data_locales())

#: A bare language's tag among :data:`LOCALES`' (``"nl"``: ``"nl-NL"``), as CLDR's default
#: region gives it.
LANGUAGES: Mapping[str, str] = MappingProxyType(dict(ooxml_core.data_languages()))

__all__ = ["LANGUAGES", "LOCALES", "NAMES", "PROMPT", "TOOLS", "DataLocale"]
