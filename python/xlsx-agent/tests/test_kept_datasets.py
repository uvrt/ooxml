"""A dataset the application makes from a workbook the Rust host holds (round 61 #15): kept
with ``DatasetEntry(doc=...)`` and no ``source``, it takes the workbook's kind, name and
version from the host -- ``describe`` lists it as current, not closed -- and turns stale when
the workbook changes. All data is made up."""

from __future__ import annotations

import pytest

from ooxml_edit.errors import ArgumentError
from ooxml_edit.tools import Dataset, DatasetEntry, Toolbox

from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS


@pytest.fixture(scope="module")
def toolbox():
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        yield box


def _listed(toolbox, session, doc):
    described = toolbox.dispatch(session, "describe", {"doc": doc})
    assert described.ok, described.error
    return {d["id"]: d for d in described.data["datasets"]}


def test_a_dataset_kept_by_its_workbooks_handle_turns_stale_when_the_workbook_changes(toolbox):
    session = toolbox.session()
    made = toolbox.dispatch(session, "new_document", {"kind": "xlsx", "name": "a.xlsx"})
    assert made.ok, made.error
    doc = made.doc
    session.keep_datasets([DatasetEntry("codes", Dataset.from_records([{"code": "G1"}]), doc=doc)])

    kept = session.datasets["codes"]
    assert (kept.kind, kept.name, kept.closed, kept.stale) == ("xlsx", "a.xlsx", False, False)
    assert kept.version == kept.source_version
    listed = _listed(toolbox, session, doc)["d:codes"]
    assert "closed" not in listed and "stale" not in listed, listed

    changed = toolbox.dispatch(session, "xlsx_write_table", {
        "doc": doc, "at": "Sheet1!A1", "headers": ["code"], "rows": [[{"text": "G2"}]]})
    assert changed.ok, changed.error
    assert session.datasets["codes"].stale
    assert _listed(toolbox, session, doc)["d:codes"].get("stale") is True

    session.close(doc)
    assert session.datasets["codes"].closed


def test_a_handle_that_names_no_open_workbook_is_kept_closed(toolbox):
    session = toolbox.session()
    session.keep_datasets([DatasetEntry("codes", Dataset.from_records([{"code": "G1"}]), doc="d9")])
    kept = session.datasets["codes"]
    assert kept.closed and not kept.stale


def test_entry_of_a_hosted_workbook_says_how_to_keep_a_dataset_of_it(toolbox):
    session = toolbox.session()
    doc = toolbox.dispatch(session, "new_document", {"kind": "xlsx"}).doc
    with pytest.raises(ArgumentError, match=r"DatasetEntry\(id, dataset, doc='d1'\)"):
        session.entry(doc)
