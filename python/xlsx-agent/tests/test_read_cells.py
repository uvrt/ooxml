"""The application's whole read of a workbook's cells (round 63, R3.7): the hosted session's
``read_cells`` follows ``xlsx_read``'s pages in the Rust host and gives each cell whole, a text
longer than a page joined from its parts; a refusal raises the tool's error. Made-up data."""

from __future__ import annotations

import pytest

from ooxml_edit.tools import Toolbox
from ooxml_edit.tools.results import ToolError

from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS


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
        answer = session.read_cells("d1", "Sheet1!A1:B2", formats=True)
        assert answer["pages"] > 1
        rows = answer["data"]["rows"]
        assert [[cell["v"] for cell in row] for row in rows] == [["Ref", note], ["E-2", "short"]]
        assert all("from" not in cell for row in rows for cell in row)
        with pytest.raises(ToolError) as refused:
            session.read_cells("d1", "Nowhere!A1:B2")
        assert refused.value.code == "not_found"
