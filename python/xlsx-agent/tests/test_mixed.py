"""A toolbox of workbooks and Word documents holds both on the Rust host (Phase 4, S3): one
session, one id counter; a Word call that reads a workbook's table -- as its rows (``from``), as
one of its values (``{{t:...}}``) or in a check of numbers -- is refused as not supported until
X1 serves workbook sources (workbook-sources-wait-for-x1-2026-12-02), never answered without it.
"""

from __future__ import annotations

import zipfile
from pathlib import Path

import pytest

from ooxml_edit.tools import Toolbox

import xlsx_agent.tools as book

docx = pytest.importorskip("docx_agent.tools")

INPUTS = Path(__file__).resolve().parents[3] / "crates" / "ooxml-oracle" / "frozen" / "xlsx-agent" / "streams" / "inputs"


def _with_a_table() -> Path:
    """A frozen workbook holding the Excel table ``Products``."""
    for path in sorted(INPUTS.iterdir()):
        if path.suffix == ".xlsx" and zipfile.is_zipfile(path):
            with zipfile.ZipFile(path) as archive:
                tables = [archive.read(n) for n in archive.namelist() if n.startswith("xl/tables/")]
                if any(b'displayName="Products"' in table for table in tables):
                    return path
    raise AssertionError("no frozen workbook holds the table Products")


@pytest.fixture(scope="module")
def toolbox():
    # (the shared tools of both merge into one; the shared group is in both lists)
    with Toolbox([*book.TOOLS, *docx.TOOLS], formats=[book.FORMAT, docx.FORMAT],
                 groups=[*book.GROUPS, *docx.GROUPS[1:]], workers=0) as box:
        yield box


def _both(toolbox):
    session = toolbox.session()
    word = toolbox.dispatch(session, "new_document", {"kind": "docx"})
    assert word.ok, word.error
    path = _with_a_table()
    workbook = session.open(path.read_bytes(), path.name)
    return session, word.doc, workbook


def _waits(result) -> None:
    assert not result.ok
    assert result.error.code == "refused", result.error
    assert result.error.details["not_supported"].endswith(" from a workbook"), result.error


def test_a_workbook_and_a_document_share_one_host(toolbox):
    session, doc, workbook = _both(toolbox)
    assert (doc, workbook) == ("d1", "d2")
    assert [session.documents[d].kind for d in session.documents] == ["docx", "xlsx"]
    refused = toolbox.dispatch(session, "describe", {"doc": workbook})
    assert refused.error.details["not_supported"] == "describe on a workbook"


def test_a_words_rows_from_a_workbooks_table_wait_for_x1(toolbox):
    session, doc, _ = _both(toolbox)
    _waits(toolbox.dispatch(session, "word_insert_markdown", {"doc": doc, "at": "end", "from": "t:Products"}))


def test_a_reference_to_a_workbooks_value_waits_for_x1(toolbox):
    session, doc, _ = _both(toolbox)
    _waits(toolbox.dispatch(session, "word_insert_markdown",
                            {"doc": doc, "at": "end", "markdown": "Price {{t:Products/#1/Price}}"}))


def test_a_check_of_numbers_waits_for_the_workbooks_tables(toolbox):
    session, doc, _ = _both(toolbox)
    _waits(toolbox.dispatch(session, "check", {"doc": doc, "include": ["numbers"]}))


def test_a_table_the_workbook_does_not_have_is_not_found_naming_its_tables(toolbox):
    # (as 0.1 said it: only a table the workbook has waits for X1)
    session, doc, _ = _both(toolbox)
    result = toolbox.dispatch(session, "word_insert_markdown", {"doc": doc, "at": "end", "from": "t:Nope"})
    assert result.error.code == "not_found", result.error
    assert result.error.message.startswith("no table, name or region t:Nope; there are ['t:Products']")
