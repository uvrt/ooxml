"""The application's bulk reads of a workbook's cells: ``read_cells`` (round 63, R3.7) gives each
cell whole, a text longer than an ``xlsx_read`` page too; ``read_rows`` (round 69) a page of
rows at a time, typed, every page of one version; a refusal raises the tool's error. Made-up
data."""

from __future__ import annotations

import datetime

import pytest

from ooxml_edit.tools import Toolbox
from ooxml_edit.tools.results import ToolError

from ooxml_edit.tools import Limits

from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS, read_cells, read_rows


def test_read_cells_joins_a_text_longer_than_a_page():
    note = "".join(f"line {n:05d}; " for n in range(2_400))  # about 29,000 characters
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = box.session()
        made = box.dispatch(session, "new_document", {"kind": "xlsx", "name": "log.xlsx"})
        assert made.ok, made.error
        cells = [{"address": "Sheet1!A1", "text": "Ref"}, {"address": "Sheet1!B1", "text": note},
                 {"address": "Sheet1!A2", "text": "E-2"}, {"address": "Sheet1!B2", "text": "short"}]
        wrote = box.dispatch(session, "xlsx_set_cells", {"doc": "d1", "cells": cells})
        assert wrote.ok, wrote.error
        answer = read_cells(session, "d1", "Sheet1!A1:B2", formats=True)
        assert answer["pages"] == 1
        rows = answer["data"]["rows"]
        assert [[cell["v"] for cell in row] for row in rows] == [["Ref", note], ["E-2", "short"]]
        assert all("from" not in cell for row in rows for cell in row)
        with pytest.raises(ToolError) as refused:
            read_cells(session, "d1", "Nowhere!A1:B2")
        assert refused.value.code == "not_found"


def _book(box, rows=25):
    session = box.session()
    made = box.dispatch(session, "new_document", {"kind": "xlsx", "name": "log.xlsx"})
    assert made.ok, made.error
    cells = [{"address": "Sheet1!A1", "text": "Ref"}, {"address": "Sheet1!B1", "text": "Amount"},
             {"address": "Sheet1!C1", "text": "When"}, {"address": "Sheet1!D1", "text": "Calc"}]
    for r in range(2, rows + 1):
        cells += [{"address": f"Sheet1!A{r}", "text": f"E-{r}"},
                  {"address": f"Sheet1!B{r}", "number": r * 1.5},
                  {"address": f"Sheet1!C{r}", "date": f"2026-01-{r:02d}"},
                  {"address": f"Sheet1!D{r}", "formula": f"=B{r}*2"}]
    wrote = box.dispatch(session, "xlsx_set_cells", {"doc": "d1", "cells": cells})
    assert wrote.ok, wrote.error
    return session


def test_read_rows_gives_typed_values_a_page_at_a_time_of_one_version():
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = _book(box)
        pages = read_rows(session, "d1", "Sheet1!A1:D25", page_rows=10, formulas=True)
        first = next(pages)
        # a writer commits after the read started: every page reads the version it began on
        wrote = box.dispatch(session, "xlsx_set_cells",
                             {"doc": "d1", "cells": [{"address": "Sheet1!B20", "number": 0}]})
        assert wrote.ok, wrote.error
        rest = list(pages)
        assert [p.first_row for p in [first, *rest]] == [1, 11, 21]
        assert {p.version for p in rest} == {first.version}
        assert first.columns == ["A", "B", "C", "D"]
        rows = [row for page in [first, *rest] for row in page.rows]
        assert len(rows) == 25 and rows[0] == ["Ref", "Amount", "When", "Calc"]
        assert rows[1][:3] == ["E-2", 3, datetime.date(2026, 1, 2)]
        assert rows[18][1] == 28.5  # B20 as the read began
        assert first.formulas[1] == [None, None, None, "B2*2"]
        assert first.next_cursor and rest[-1].next_cursor is None
        assert first.cut is None and first.data is None
        cells = next(read_rows(session, "d1", "Sheet1!A1:D3", form="cells"))
        assert cells.rows[1][0] == {"a": "Sheet1!A2", "v": "E-2", "t": "text"}
        assert cells.data["target"] == "Sheet1!A1:D3" and cells.data["rows"] is None


def test_read_rows_refusals_and_read_cells_capped():
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = _book(box)
        with pytest.raises(ToolError) as refused:
            list(read_rows(session, "d1", "Nowhere!A1:B2"))
        assert refused.value.code == "not_found"
        with pytest.raises(ValueError, match="form must be"):
            read_rows(session, "d1", "Sheet1!A1:B2", form="table")
        with pytest.raises(ToolError) as refused:
            read_rows(session, "d9", "Sheet1!A1:B2")
        assert refused.value.code == "not_found"
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0,
                 limits=Limits(max_read_cells=40)) as box:
        session = _book(box)
        assert len(read_cells(session, "d1", "Sheet1!A1:D10")["data"]["rows"]) == 10
        with pytest.raises(ToolError) as refused:
            read_cells(session, "d1", "Sheet1!A1:D25")
        assert refused.value.code == "limit"
        assert refused.value.details["setting"] == "max_read_cells"


def test_xlsx_read_calculates_what_an_edit_left_without_a_value():
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = _book(box)
        wrote = box.dispatch(session, "xlsx_set_cells", {"doc": "d1", "cells": [
            {"address": "Sheet1!E2", "formula": "=NOPE(B2)"}]})
        assert wrote.ok, wrote.error
        read = box.dispatch(session, "xlsx_read", {"doc": "d1", "target": "Sheet1!D2:E2", "cells_only": True})
        assert read.data["rows"][0][0] == {"a": "Sheet1!D2", "v": 6, "t": "number", "formula": True,
                                           "cache": "calculated"}
        assert read.data["not_calculated"] == [
            {"reason": "unknown_function", "name": "NOPE", "at": "Sheet1!E2", "count": 1}]
        page = next(read_rows(session, "d1", "Sheet1!D2:D2"))
        assert page.rows == [[6]]


def _formulas(box, rows=12):
    """Codes, amounts, twice each (a text in row 9), and a formula that is not calculated."""
    session = box.session()
    assert box.dispatch(session, "new_document", {"kind": "xlsx", "name": "sums.xlsx"}).ok
    cells = []
    for r in range(1, rows + 1):
        cells += [{"address": f"Sheet1!A{r}", "number": r},
                  {"address": f"Sheet1!B{r}", "formula": '="n"&A9' if r == 9 else f"=A{r}*2"},
                  {"address": f"Sheet1!C{r}", "formula": "=NOPE(1)"}]
    wrote = box.dispatch(session, "xlsx_set_cells", {"doc": "d1", "cells": cells})
    assert wrote.ok, wrote.error
    return session


def test_a_bulk_read_gives_calculated_values_and_says_what_is_not_calculated():
    why = {"reason": "unknown_function", "name": "NOPE"}
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = _formulas(box)
        pages = list(read_rows(session, "d1", "Sheet1!A1:C12", page_rows=8))
        assert [row for p in pages for row in p.rows][7:10] == [[8, 16, None], [9, "n9", None], [10, 20, None]]
        assert pages[0].calculated == {"count": 8, "first": ["Sheet1!B1", "Sheet1!B2", "Sheet1!B3"]}
        assert pages[0].not_calculated == [{**why, "at": "Sheet1!C1", "count": 8}]
        assert pages[1].not_calculated == [{**why, "at": "Sheet1!C9", "count": 4}]
        assert pages[0].cut is None
        plain = next(read_rows(session, "d1", "Sheet1!A1:A12"))
        assert (plain.calculated, plain.not_calculated) == (None, None)
        answer = read_cells(session, "d1", "Sheet1!A1:C12")
        assert answer["data"]["rows"][0][1]["cache"] == "calculated"
        assert answer["data"]["not_calculated"] == [{**why, "at": "Sheet1!C1", "count": 12}]
        stopped = read_rows(session, "d1", "Sheet1!A1:C12", page_rows=8)
        next(stopped)
        stopped.close()
        assert list(stopped) == []


def test_read_cells_counts_a_reason_over_every_page():
    rows = 1_002  # two pages
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        answer = read_cells(_formulas(box, rows), "d1", f"Sheet1!A1:C{rows}")
        assert answer["pages"] == 2
        assert answer["data"]["not_calculated"][0]["count"] == rows
