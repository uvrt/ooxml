"""A declared table whose key column holds formulas: what the application is told as its workbook
opens.  Made-up data."""

from __future__ import annotations

import pytest

from ooxml_edit.tools import Toolbox, ToolError

from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS, declare


@pytest.fixture(scope="module")
def box():
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as toolbox:
        yield toolbox


def _file(box, *keys):
    """A workbook of one table, its keys formulas."""
    session = box.session()
    assert box.dispatch(session, "new_document", {"kind": "xlsx", "name": "made.xlsx"}).ok
    cells = [{"address": "Sheet1!A1", "text": "Code"}, {"address": "Sheet1!B1", "text": "Qty"}]
    for row, key in enumerate(keys, 2):
        cells += [{"address": f"Sheet1!A{row}", "formula": key}, {"address": f"Sheet1!B{row}", "number": row}]
    wrote = box.dispatch(session, "xlsx_set_cells", {"doc": "d1", "cells": cells})
    assert wrote.ok, wrote.error
    return session.save("d1").data


def _declaring(box):
    session = box.session()
    declare(session, {"name": "lines", "sheets": "Sheet1", "header_row": 1, "key": "Code"})
    return session


def test_calculated_keys_are_checked_and_an_opening_says_which_were_not(box):
    session = _declaring(box)
    good = session.open(_file(box, '="k"&B2', '="k"&B3'), "good.xlsx")
    assert session.opening_warnings(good) == []

    unknown = _file(box, '="k"&B2', "=TODAY()")
    said = ["t:lines: 1 of 2 keys in column 'Code' were not checked for blanks and doubles: "
            "resting on TODAY or NOW, so another day may give others: Sheet1!A3"]
    doc = session.open(unknown, "unknown.xlsx")
    assert session.opening_warnings(doc) == said
    opened = box.dispatch(session, "open_document", {"blob": session.add_blob(unknown, "unknown.xlsx")})
    assert opened.ok and opened.warnings == said
    session.close(doc)
    with pytest.raises(ToolError) as closed:
        session.opening_warnings(doc)
    assert closed.value.code == "not_found"

    with pytest.raises(ToolError) as refused:
        session.open(_file(box, '="k"&1', '="k"&1'), "double.xlsx")
    assert refused.value.details["code"] == "duplicate_key"
    assert "calculated values" in str(refused.value)
