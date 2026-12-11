"""``session.provenance(deck)`` on the Rust host (round 61 #14): a table placed from a
workbook's table keeps its source record in the frame's tags part, and the session reads it
back by the frame's address -- live, and after the deck is saved and opened in a new session.
A workbook keeps no records. All data is made up."""

from __future__ import annotations

import pytest

from ooxml_edit.tools import Toolbox

import pptx_agent.tools as deck

xlsx = pytest.importorskip("xlsx_agent.tools")


@pytest.fixture(scope="module")
def toolbox():
    # (the shared tools of both merge into one; the shared group is in both lists)
    with Toolbox([*deck.TOOLS, *xlsx.TOOLS], formats=[deck.FORMAT, xlsx.FORMAT],
                 groups=[*deck.GROUPS, *xlsx.GROUPS[1:]], workers=0) as box:
        yield box


def _ok(result):
    assert result.ok, result.error
    return result


def test_a_table_placed_from_a_workbook_is_listed_live_and_after_reopening(toolbox):
    session = toolbox.session()
    book = _ok(toolbox.dispatch(session, "new_document", {"kind": "xlsx", "name": "made-up.xlsx"})).doc
    _ok(toolbox.dispatch(session, "xlsx_write_table", {
        "doc": book, "at": "Sheet1!A1", "headers": ["Code", "Score"], "table": True, "name": "scores",
        "rows": [[{"text": "A1"}, {"number": 3}], [{"text": "B2"}, {"number": 4}]]}))
    pptx = _ok(toolbox.dispatch(session, "new_document", {"kind": "pptx"})).doc
    slide = _ok(toolbox.dispatch(session, "ppt_add_slide", {"doc": pptx, "layout": "Title Only"}))
    placed = _ok(toolbox.dispatch(session, "ppt_add_table", {
        "doc": pptx, "slide": slide.data["slide"], "from": "t:scores",
        "box": {"x": 40, "y": 120, "w": 400, "h": 120}}))

    live = session.provenance(pptx)
    assert len(live) == 1, live
    (address, record), = live.items()
    assert address == placed.data["address"] == "256.3", (address, placed.data)
    assert record["v"] == 1
    assert record["source"] == "t:scores"
    assert record["document"] == "made-up.xlsx"
    assert [c["col"] for c in record["columns"]] == [0, 1]
    assert session.provenance(book) == {}

    saved = session.save(pptx)
    again = toolbox.session()
    reopened = again.open(saved.data, saved.name)
    assert again.provenance(reopened) == live
