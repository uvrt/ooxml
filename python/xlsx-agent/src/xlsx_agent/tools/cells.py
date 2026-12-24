"""The application's bulk reads of a workbook's cells: :func:`read_rows` (round 69), a paged read
whose pages each hold a number of rows, every page of the one version the read started on, and
:func:`read_cells` (round 63, R3.7), every cell of a target in one answer, each cell whole as
``xlsx_read`` gives it.  Both are the Rust host's (``HostSession.read_rows``,
``HostSession.read_cells``): each page is read with the interpreter lock let go and made
Python's straight from Rust, no JSON text between."""

from __future__ import annotations

import json
from collections.abc import Iterator, Mapping, Sequence
from typing import Any

from ooxml_edit.tools import ToolError

#: The rows a page of :func:`read_rows` holds unless asked otherwise.
PAGE_ROWS = 10_000


def _open(session: Any, doc: str) -> Any:
    rust = session.rust
    if doc not in rust.documents():
        raise ToolError("not_found", f"no open document {doc!r}", field="doc",
                        valid_options=list(rust.documents()))
    return rust


def _caller(caller: Mapping[str, Any] | None) -> str | None:
    return json.dumps(dict(caller), default=str) if caller else None


def read_rows(session: Any, doc: str, target: str, *, form: str = "values",
              page_rows: int = PAGE_ROWS, formulas: bool = False,
              roles: Sequence[str] | None = None,
              caller: Mapping[str, Any] | None = None) -> Iterator[Any]:
    """The rows of ``target`` in the workbook ``doc`` of the hosted ``session``, a page of at most
    ``page_rows`` rows at a time: an iterator of ``RowsPage`` (``first_row``, ``columns``,
    ``rows``, ``formulas``, ``version``, ``warnings``, ``cut``, ``calculated``,
    ``not_calculated``, ``data``, ``next_cursor``).

    ``target`` is what ``xlsx_read`` reads (a range, whole columns or rows, a sheet, a table or
    its rows and columns), read as ``xlsx_read`` reads it, with the same cells withheld from
    the model, the same texts redacted and the same calculated values (``calculated`` counts
    them, ``not_calculated`` says why others have none); no text is cut.  Every page is of the version the
    read started on, whatever writers commit meanwhile, and calculated at the moment it started
    (``TODAY``, ``NOW``: the session's ``time_zone``).  Only the page asked for is read and
    held: memory follows ``page_rows``, not the target.

    ``form``: ``"values"`` gives each row as a list of plain values (``None``, ``bool``,
    ``int``, ``float``, ``str``, an error's code as ``str``, ``datetime.date``,
    ``datetime.datetime``, ``datetime.time``, ``datetime.timedelta`` for an elapsed time, a
    list of ``str`` where a declared column's rule split a value); a cell withheld from the
    model is ``None``, counted in ``cut["withheld"]``.  ``"cells"`` gives each cell as
    ``xlsx_read`` does (a dict) and each page's ``data`` as its page's.  ``"arrow"`` gives each
    page's values as one ``pyarrow.RecordBatch`` (``page.rows``), every page of the schema the
    first page fixed (a value a column's type cannot hold is null, counted in
    ``cut["unfit"]``); it needs the extra ``xlsx-agent[arrow]`` (an ``ImportError`` without
    it); docs/bulk-reads.md.  ``formulas`` adds each row's
    formula texts (``None`` where a cell has none, or its text is withheld:
    ``cut["formula_withheld"]``).

    Raises the read's refusal as a ``ToolError`` (when the read starts, or at the page it
    concerns), ``not_found`` for a document not open."""
    from ooxml_edit.tools.hosted import call_moment, read_rows as host_rows

    return host_rows(_open(session, doc), doc, target, {"formulas": True} if formulas else None,
                     form=form, page_rows=page_rows, roles=roles, context=_caller(caller),
                     now=call_moment(getattr(session, "session", session)))


def read_cells(session: Any, doc: str, target: str, *, max_rows: int | None = None,
               roles: Sequence[str] | None = None, caller: Mapping[str, Any] | None = None,
               **options: Any) -> dict[str, Any]:
    """Every cell of ``target`` in the workbook ``doc`` of the hosted ``session``, whole, as
    ``xlsx_read`` gives each, all of one version.  ``options`` are ``xlsx_read``'s other
    arguments (``formats``, ``formulas``, ``comments``, ``hyperlinks``, ``merges``,
    ``columns``...; those that only page its reply, ``limit``, ``max_chars``, ``text_chars``
    and ``cursor``, are not used); ``max_rows`` stops once that many rows are read, the
    answer's ``next_cursor`` (``xlsx_read``'s) going on.  A dict of ``data`` (the first page's,
    with every row; ``cleaned`` and ``extract_unmatched`` counted over the whole read),
    ``pages`` (the pages read), ``version`` and ``warnings``.  The whole answer is held at
    once: :func:`read_rows` reads a page at a time, and ``Limits.max_read_cells`` caps this
    read.  Raises the tool's refusal (a ``ToolError``): ``limit`` past ``max_read_cells``,
    ``not_found`` for a document not open."""
    from ooxml_edit.tools.hosted import call_moment, tool_error

    rust = _open(session, doc)
    answer, error = rust.read_cells(
        doc, target, json.dumps(options, default=str), max_rows=max_rows,
        roles=list(roles) if roles is not None else None, context=_caller(caller),
        now=call_moment(getattr(session, "session", session)))
    if error is not None:
        raise tool_error(error)
    return answer  # type: ignore[no-any-return]
