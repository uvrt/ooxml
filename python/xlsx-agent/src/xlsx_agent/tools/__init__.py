"""Excel tools for an agent tool layer (``ooxml_edit.tools``): definitions.

An application puts these in a :class:`ooxml_edit.tools.Toolbox` with the xlsx :data:`FORMAT`
(and, beside them, another library's tools for its documents)::

    from ooxml_edit.tools import Toolbox
    from xlsx_agent.tools import FORMAT, GROUPS, TOOLS

    toolbox = Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS)
    session = toolbox.session(clock=fixed_clock)
    d1 = session.open(workbook_bytes, name="inventory.xlsx")
    tools = toolbox.definitions("anthropic", groups="core")
    result = toolbox.dispatch(session, "describe", {"doc": "d1"})

Every workbook is held by the Rust host (:mod:`ooxml_edit.tools.hosted`, the format's
:attr:`~ooxml_edit.tools.DocumentFormat.host`): it opens, holds, undoes and saves it, and runs
every call of a workbook tool.  A workbook tool's definition is the host's spec
(``tool_specs("xlsx")``).  The shared tools (``open_document``, ``describe``, ``find_text``,
``save_document``...) are one definition for every format (``ooxml_edit.tools.shared``, the
host's specs byte for byte); this package offers them for workbooks.

A tool the host has not been given yet for workbooks is refused as not supported: the error's
``details.not_supported`` names the tool and action, ``valid_options`` the tools a workbook is
served by, and nothing changes.  ``SUPPORTED.md`` beside this module lists what is served.

The application's configuration -- never a model's, so it costs no definition tokens -- goes
to the host, which checks its form as 0.1 did: the reader's settings and the tables declared on
every workbook (:func:`format`), a session's own declared tables (:func:`declare`) and its
write policy (:func:`policy`, :func:`narrow`).  A refusal is a :class:`ConfigurationError`
naming its ``code`` and ``path``: a declaration's a :class:`DeclarationError` and a write
policy's a :class:`PolicyError`, as 0.1 raised them.  Until their ports a workbook is not opened while declared
tables or a write policy apply to it (refused as not supported).
"""

from __future__ import annotations

import dataclasses
import json
import weakref
from collections.abc import Mapping, Sequence
from typing import Any

from ooxml_edit.tools import CORE, ToolGroup, offered_by, shared

from .format import FORMAT, KIND, PROMPT, STRICT_FIRST, TOOL_HINTS, detect
from .cells import read_cells, read_rows
from .hosting import WorkbookHosting

GROUPS = [*shared.GROUPS,
          ToolGroup("xlsx_edit", "Excel: write cells (text, numbers, dates, formulas, blanks); "
                    "add, rename, clear, delete, hide sheets; insert and delete rows and columns."),
          ToolGroup("xlsx_format", "Excel: format cells (font, fill, border, alignment, number "
                    "format), column widths and AutoFit, row heights, freeze panes, gridlines."),
          ToolGroup("xlsx_trace", "Excel: trace rows to the rows they rest on (sources, keys "
                    "their text names, rows listing them)."),
          ToolGroup("xlsx_record", "Excel: keep values you judged from a column's text, one "
                    "per row by key, as a dataset traced to the cells judged.")]

#: The workbook tools and the shared tools offered for workbooks, in the order they are
#: offered (xlsx-agent 0.1's; ``set_properties`` since round 61).
ORDER = (
    "open_document", "close_document", "undo", "batch", "read_blob", "read_batch", "describe",
    "find_text", "save_document", "set_properties", "xlsx_read", "xlsx_profile", "xlsx_query", "xlsx_derive",
    "xlsx_compare", "xlsx_validate_data", "xlsx_set_cells", "xlsx_write_table", "xlsx_manage_sheets",
    "xlsx_rows_columns", "xlsx_format", "xlsx_trace", "xlsx_record_values",
)

#: The shared tools a workbook's calls of run on the host (``open_document``,
#: ``close_document``, ``undo``, ``batch``, ``read_blob`` and ``read_batch`` are the session's
#: own).
SHARED = ("describe", "find_text", "save_document", "set_properties")


def _tools() -> list[Any]:
    """Every tool offered for workbooks, in :data:`ORDER`."""
    from ooxml_edit.tools.hosted import on_host, tool_of, tool_specs

    specs = {spec["name"]: spec for spec in tool_specs(KIND)}
    session = {tool.name: tool for tool in [*shared.SESSION_TOOLS, shared.READ_BATCH]}
    own = [name for name in ORDER if name.startswith("xlsx_")]
    missing = [name for name in own if name not in specs]
    if missing:
        raise RuntimeError(f"the Rust host has no spec of {', '.join(missing)}: install the ooxml-core this "
                           "xlsx-agent was built with")
    out = []
    for name in ORDER:
        if name in session:
            out.append(session[name])
        elif name in SHARED:
            out.append(shared.handler(name, kind=KIND)(on_host))
        else:
            out.append(tool_of(specs[name], KIND))
    return offered_by(KIND, out)


#: Every tool offered for workbooks, the shared ones included, in the order they are offered.
TOOLS = _tools()

#: The core tools: those sent whatever groups are asked for.
CORE_TOOLS = [t.name for t in TOOLS if t.group == CORE]


def _new_document() -> Any:
    from ooxml_edit.tools.hosted import on_host

    return offered_by(KIND, [shared.handler("new_document", kind=KIND)(on_host)])[0]


#: The shared ``new_document`` with its workbook handler, run on the host: a new workbook as
#: Excel makes one, or from a template blob.  Not in :data:`TOOLS` (0.1's: the Excel core is at
#: its token budget), so an application that offers new workbooks adds it:
#: ``Toolbox([*TOOLS, NEW_DOCUMENT], ...)``.
NEW_DOCUMENT = _new_document()


def _data_tools() -> list[Any]:
    from ooxml_edit.tools.data import TOOLS as DATA

    return list(DATA)


#: The data tools (:mod:`ooxml_edit.tools.data`): CSV, TSV, JSON and NDJSON exports, alone or
#: in a zip, queried by name without loading them into a workbook.  Not in :data:`TOOLS` (the
#: Excel core is at its token budget), so an application that offers them adds them with the
#: folder their stores are built in, and registers each export on a session::
#:
#:     toolbox = Toolbox([*TOOLS, *DATA_TOOLS], formats=[FORMAT], groups=GROUPS, data_dir=folder)
#:     session = toolbox.session()
#:     session.register_data("orders.csv", path)
DATA_TOOLS = _data_tools()


class ConfigurationError(ValueError):
    """The application's configuration of workbooks refused by the host: ``code``
    (``bad_declaration``, ``bad_rows``, ``bad_policy``...), ``path`` where in it
    (``tables[0].fields[2].header``, ``cells[2]``), ``valid_options`` what would do instead.
    The message names paths and what the configuration gave, never a cell's content."""

    def __init__(self, message: str, code: str, path: str, valid_options: "list[str]") -> None:
        super().__init__(message)
        self.message = message
        self.code = code
        self.path = path
        self.valid_options = list(valid_options)


class DeclarationError(ConfigurationError):
    """A declaration of tables refused (0.1's ``xlsx_agent.DeclarationError``, its class and
    signature): ``code`` says why (``bad_declaration``, ``bad_rows``, ``unknown_sheet``...),
    ``path`` where in the declarations (``tables[0].fields[2].header``), ``valid_options``
    what would do instead; the message is ``declaration <path>: <why>``."""

    def __init__(self, code: str, path: str, message: str, *,
                 valid_options: "Sequence[str]" = ()) -> None:
        text = f"declaration {path}: {message}" if path else f"declaration: {message}"
        super().__init__(text, code, path, list(valid_options))


class PolicyError(ConfigurationError):
    """A write policy refused (0.1's ``xlsx_agent.edit.policy.PolicyError``, its class and
    signature): ``code`` ``bad_policy``, ``path`` the entry (``cells[2]``,
    ``tables[0].columns[1]``), ``valid_options`` what would do; the message is
    ``write policy <path>: <why>``."""

    def __init__(self, path: str, message: str, *, valid_options: "Sequence[str]" = ()) -> None:
        text = f"write policy {path}: {message}" if path else f"write policy: {message}"
        super().__init__(text, "bad_policy", path, list(valid_options)[:50])


def _refusal(message: str, code: str, path: str, valid_options: "list[str]") -> ConfigurationError:
    """The host's refusal of the configuration as 0.1 raised it: a declaration's as a
    :class:`DeclarationError`, a write policy's as a :class:`PolicyError` (each known by its
    message's opening words), any other as a :class:`ConfigurationError`."""
    for words in ("declaration", "write policy"):
        head = f"{words} {path}: " if path else f"{words}: "
        if not message.startswith(head):
            continue
        why = message[len(head):]
        if words == "declaration":
            return DeclarationError(code, path, why, valid_options=valid_options)
        if code == "bad_policy":
            return PolicyError(path, why, valid_options=valid_options)
    return ConfigurationError(message, code, path, valid_options)


def _checked(settings: Mapping[str, Any], *, session: bool = False) -> None:
    """``settings`` checked for their form by the host; :class:`ConfigurationError` otherwise."""
    from ooxml_edit.tools.hosted import check_settings

    try:
        check_settings("check_workbook_settings", settings, session=session)
    except ValueError as error:
        if len(error.args) == 4:
            raise _refusal(*error.args) from None
        raise


def format(*, grouping: bool = True, local_dates: bool = False,  # noqa: A001
           tables: Any = None) -> Any:
    """:data:`FORMAT` with the application's settings: the reader's (``grouping``: text with the
    locale's grouping read as a number, on; ``local_dates``: text dates in the locale's date
    order read as dates, off) and the ``tables`` declared on every workbook it opens (a
    declaration, a list of them, or ``{"tables": [...]}``), checked for their form now
    (:class:`ConfigurationError`).  :data:`FORMAT` is ``format()``."""
    settings: dict[str, Any] = {"grouping": grouping, "local_dates": local_dates}
    if tables:
        settings["tables"] = tables
    _checked(settings)
    return dataclasses.replace(FORMAT, host=WorkbookHosting(settings))


#: Each session's own configuration of workbooks: its declared tables (``None``: the format's)
#: and its write policies, in the order given.
_SESSIONS: "weakref.WeakKeyDictionary[Any, dict[str, Any]]" = weakref.WeakKeyDictionary()


def _own(session: Any) -> Any:
    """The session itself, for a view of it (:class:`ooxml_edit.tools.SessionView`)."""
    return getattr(session, "session", session)


def _configure(session: Any, settings: dict[str, Any]) -> None:
    """``session``'s configuration of workbooks is ``settings`` from now on, on its host."""
    own = _own(session)
    try:
        own.rust.set_workbook_settings(json.dumps(settings))
    except ValueError as error:
        if len(error.args) == 4:
            raise _refusal(*error.args) from None
        raise
    _SESSIONS[own] = settings


def _settings(session: Any) -> dict[str, Any]:
    return dict(_SESSIONS.get(_own(session), {"tables": None, "policies": []}))


def _workbooks_open(session: Any) -> bool:
    return any(getattr(entry, "kind", None) == KIND for entry in _own(session).documents.values())


def declare(session: Any, tables: Any) -> None:
    """Declare ``tables`` (a declaration, a list of them, or ``{"tables": [...]}``) on every
    workbook ``session`` opens from then on, in place of the format's; ``None`` or ``[]``
    declares none.  Checked for their form now (:class:`ConfigurationError`).  The
    application's configuration, never a model's."""
    settings = _settings(session)
    settings["tables"] = tables if tables else []
    _configure(session, settings)


def policy(session: Any, config: Any) -> None:
    """Give every workbook ``session`` opens from then on the write policy ``config`` (a
    mapping of ``cells``, ``tables``, ``formulas`` and ``replace_formulas``, or a list of cell
    addresses; ``{"cells": []}`` lets nothing be written), fixed for the session: set once,
    before a workbook is opened (a second call, or one after a workbook joined, is a
    ``ValueError``: :func:`narrow` narrows).  Checked for its form now
    (:class:`ConfigurationError`)."""
    settings = _settings(session)
    if settings["policies"]:
        raise ValueError("the session has its write policy; narrow it with narrow()")
    if _workbooks_open(session):
        raise ValueError("a workbook is open in the session already: give the policy first")
    settings["policies"] = [config]
    _configure(session, settings)


def narrow(session: Any, config: Any) -> None:
    """Narrow what ``session`` writes: the policy ``config`` is added to the session's, so a
    write must pass it too -- never widening.  Checked for its form now
    (:class:`ConfigurationError`)."""
    settings = _settings(session)
    settings["policies"] = [*settings["policies"], config]
    _configure(session, settings)


__all__ = ["CORE_TOOLS", "DATA_TOOLS", "FORMAT", "GROUPS", "KIND", "NEW_DOCUMENT", "PROMPT", "STRICT_FIRST", "TOOLS", "TOOL_HINTS",
           "ConfigurationError", "DeclarationError", "PolicyError", "declare", "detect", "format", "narrow", "policy", "read_cells", "read_rows"]
