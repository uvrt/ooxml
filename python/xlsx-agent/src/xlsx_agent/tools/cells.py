"""The application's whole read of a workbook's cells (round 63): :func:`read_cells` binds the
Rust host's ``read_cells``, which follows ``xlsx_read``'s pages and joins each cell whole -- a
row a page split joined again, a text given in parts joined into one value -- so each
application does not rebuild the join."""

from __future__ import annotations

import json
from collections.abc import Mapping, Sequence
from typing import Any

from ooxml_edit.tools import ToolError


def read_cells(session: Any, doc: str, target: str, *, max_rows: int | None = None,
               roles: Sequence[str] | None = None, caller: Mapping[str, Any] | None = None,
               **options: Any) -> dict[str, Any]:
    """Every cell of ``target`` in the workbook ``doc`` of the hosted ``session``, whole.
    ``options`` are ``xlsx_read``'s other arguments (``formats``, ``formulas``, ``comments``,
    ``hyperlinks``, ``merges``, ``columns``...); ``max_rows`` stops after that many rows, the
    answer's ``next_cursor`` going on.  A dict of ``data`` (the first page's, with every row),
    ``pages``, ``version`` (the one version every page read: the read starts again, at most 3
    times, where a writer commits between pages) and ``warnings``.  Raises the tool's refusal
    (a ``ToolError``), ``refused`` (``changed_while_read``) where writers kept changing the
    workbook, ``not_found`` for a document not open."""
    from ooxml_edit.tools.hosted import tool_error

    rust = session.rust
    if doc not in rust.documents():
        raise ToolError("not_found", f"no open document {doc!r}", field="doc",
                        valid_options=list(rust.documents()))
    answer, error = rust.read_cells(
        doc, target, json.dumps(options, default=str), max_rows=max_rows,
        roles=list(roles) if roles is not None else None,
        context=json.dumps(dict(caller), default=str) if caller else None)
    if error is not None:
        raise tool_error(error)
    return json.loads(answer)
