"""``read_rows(form="arrow")`` (round 69, PR3b): one pyarrow ``RecordBatch`` a page, every page of
one schema (fixed from the first page) so the batches make one table; a value a column's type
cannot hold is null and counted in ``cut["unfit"]``.  Needs the extra ``xlsx-agent[arrow]``
(pyarrow): skipped without it.  Made-up data."""

from __future__ import annotations

import datetime

import pytest

from ooxml_edit.tools import Toolbox

from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS, read_rows

pa = pytest.importorskip("pyarrow")


def _book(box, cells):
    session = box.session()
    made = box.dispatch(session, "new_document", {"kind": "xlsx", "name": "kinds.xlsx"})
    assert made.ok, made.error
    wrote = box.dispatch(session, "xlsx_set_cells", {"doc": "d1", "cells": cells})
    assert wrote.ok, wrote.error
    return session


def _column(letter, values):
    return [{"address": f"Sheet1!{letter}{n}", **value} for n, value in enumerate(values, 1) if value]


def test_arrow_pages_are_typed_from_the_first_page_and_make_one_table():
    rows = 12
    cells = [
        *_column("A", [{"bool": n % 2 == 0} for n in range(rows)]),
        *_column("B", [{"number": n} if n not in (8, 9) else {} for n in range(rows)]),
        *_column("C", [{"number": n} if n % 2 else {"number": n + 0.5} for n in range(rows)]),
        *_column("D", [{"date": f"2026-02-{n + 1:02d}"} for n in range(rows)]),
        *_column("E", [{"date": f"2026-02-{n + 1:02d}"} if n % 2 else {"date": f"2026-02-{n + 1:02d}T08:30:00"}
                       for n in range(rows)]),
        # an elapsed time: 36 hours, as a date and time with an elapsed time's format
        *_column("F", [{"date": "1900-01-01T12:00:00", "format": "[h]:mm"} for n in range(rows)]),
        *_column("G", [{"text": f"E-{n}"} if n % 3 else {"number": n} for n in range(rows)]),
        *_column("H", [{} for n in range(4)] + [{"number": n} for n in range(rows - 4)]),
        # later pages: a text in the whole-number column, a whole float in the int column
        {"address": "Sheet1!B9", "text": "n/a"}, {"address": "Sheet1!B10", "number": 7.0},
    ]
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = _book(box, cells)
        pages = list(read_rows(session, "d1", "Sheet1!A1:H12", form="arrow", page_rows=4, formulas=True))
        assert [p.first_row for p in pages] == [1, 5, 9] and [len(p) for p in pages] == [4, 4, 4]
        batches = [p.rows for p in pages]
        assert all(isinstance(b, pa.RecordBatch) for b in batches)
        schema = batches[0].schema
        assert all(b.schema == schema for b in batches)
        assert schema.names == ["A", "B", "C", "D", "E", "F", "G", "H"]
        assert [str(t) for t in schema.types] == [
            "bool", "int64", "double", "date32[day]", "timestamp[us]", "duration[us]", "string", "string"]
        table = pa.Table.from_batches(batches)
        assert table.num_rows == rows
        got = table.to_pydict()
        assert got["A"][:3] == [True, False, True]
        assert got["B"][:4] == [0, 1, 2, 3] and got["B"][8] is None and got["B"][9] == 7
        assert got["C"][:2] == [0.5, 1.0]
        assert got["D"][0] == datetime.date(2026, 2, 1)
        assert got["E"][:2] == [datetime.datetime(2026, 2, 1, 8, 30), datetime.datetime(2026, 2, 2)]
        assert got["F"][0] == datetime.timedelta(hours=36)
        assert got["G"][:2] == ["0", "E-1"]
        assert got["H"][:5] == [None, None, None, None, "0"]
        assert pages[0].cut is None
        assert pages[2].cut == {"unfit": {"count": 1, "first": ["B, row 9"],
                                          "way_out": "read_rows(form='values') gives each value as it is"}}
        assert pages[0].formulas is not None and pages[0].data is None


def test_arrow_of_an_empty_target_is_an_empty_batch():
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = _book(box, [{"address": "Sheet1!A1", "text": "x"}])
        page = next(read_rows(session, "d1", "Sheet1!C3:D4", form="arrow"))
        assert isinstance(page.rows, pa.RecordBatch)
        assert (page.rows.num_rows, page.rows.num_columns, len(page)) == (0, 0, 0)


def test_arrow_without_pyarrow_names_the_extra(monkeypatch):
    import sys

    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = _book(box, [{"address": "Sheet1!A1", "text": "x"}])
        monkeypatch.setitem(sys.modules, "pyarrow.ipc", None)
        with pytest.raises(ImportError, match=r"xlsx-agent\[arrow\]"):
            read_rows(session, "d1", "Sheet1!A1", form="arrow")


def test_a_calculated_value_fixes_a_columns_type_and_one_that_does_not_fit_is_counted():
    cells = [*_column("A", [{"number": n} for n in range(1, 7)]),
             *_column("B", [{"formula": '="n"&A5' if n == 5 else f"=A{n}*2"} for n in range(1, 7)]),
             *_column("C", [{"formula": "=NOPE(1)"} for n in range(1, 7)])]
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = _book(box, cells)
        pages = list(read_rows(session, "d1", "Sheet1!A1:C6", form="arrow", page_rows=3))
        assert [str(t) for t in pages[0].rows.schema.types] == ["int64", "int64", "string"]
        assert pages[0].rows.to_pydict()["B"] == [2, 4, 6]
        assert pages[1].rows.to_pydict()["B"] == [8, None, 12]
        assert pages[1].cut["unfit"]["first"] == ["B, row 5"]
        assert pages[1].calculated["count"] == 3
        assert pages[1].not_calculated[0]["count"] == 3
