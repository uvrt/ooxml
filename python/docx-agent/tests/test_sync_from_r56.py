"""Round 56 (R120): ``word_edit_table`` given the document's own table as ``from``.

A sync (or set_cells, or a new table from data) whose ``from`` names a table of the document
being edited -- bare (``t:60D6847F``) or with its handle (``d1/t:60D6847F``) -- is refused
saying so: ``from`` takes the rows to place, a dataset (``d:...``) or a workbook table
(``t:...``); the datasets and workbook tables there are are listed, with the call shape, and
the call itself when there is one source alone.  Every address a refusal offers resolves:
``from``'s, ``key``'s and ``table``'s.

The workbooks are a frozen one (``Stock``, as xlsx-agent's stream checks keep it), opened
once or twice; a refusal that reads a workbook's rows waits for X1 to serve workbook sources,
its test marked to fail strictly until then (workbook-sources-wait-for-x1-2026-12-02).  The
report and its datasets are made up.
"""

from __future__ import annotations

import functools
import zipfile

import pytest

pytest.importorskip("ooxml_edit.tools.sources", reason="needs ooxml-edit 0.114 (own_source)")

from ooxml_edit.tools import Dataset, DocumentFormat, Result, string, tool  # noqa: E402

from docx_agent.tools import TOOLS  # noqa: E402

import word_docs  # noqa: E402
from test_tables_from_data import INPUTS, WAITS_FOR_X1, workbook_toolbox  # noqa: E402

if "own_source" not in DocumentFormat.__dataclass_fields__:
    pytest.skip("needs ooxml-edit 0.114 (own_source)", allow_module_level=True)

#: The report's table and the datasets: the columns and first rows of the workbook's Stock.
COLUMNS = ("SKU", "Item", "Qty")
ROWS = [("SKU-0001", "Hex bolt M6", 120), ("SKU-0002", "Wood screw 4x40", 800),
        ("SKU-0003", "Wall plug 6 mm", 450)]


@functools.lru_cache(maxsize=1)
def stock_workbook() -> bytes:
    """A frozen workbook whose one sheet holds the table ``Stock`` (``A1:E9``): SKU, Item,
    Category, Qty, Price, its first rows those of :data:`ROWS`."""
    for path in sorted(INPUTS.glob("*.xlsx")):
        if not zipfile.is_zipfile(path):              # (a frozen input may be a broken file)
            continue
        with zipfile.ZipFile(path) as archive:
            names = archive.namelist()
            if names.count("xl/tables/table1.xml") and not any(n.startswith("xl/tables/table2") for n in names):
                table = archive.read("xl/tables/table1.xml").decode("utf-8")
                strings = archive.read("xl/sharedStrings.xml").decode("utf-8") if "xl/sharedStrings.xml" in names else ""
                if ('displayName="Stock"' in table and 'ref="A1:E9"' in table
                        and all(f">{text}<" in strings for row in ROWS for text in row[:2])
                        and '<c r="D3"><v>800</v>' in archive.read("xl/worksheets/sheet1.xml").decode("utf-8")):
                    return path.read_bytes()
    raise AssertionError("no frozen workbook holds the table Stock")


@tool("rows_put", "Keep a made-up dataset.", {"id": string("Its id.")}, documents=())
def rows_put(call, id):
    call.define_dataset(id, Dataset(COLUMNS, list(ROWS)), source=None)
    return Result(summary=f"Kept d:{id}")


@pytest.fixture(scope="module")
def toolbox():
    with workbook_toolbox(rows_put) as box:
        yield box


def _report(toolbox, *, workbooks: int = 1, datasets: tuple = ()):
    """A made-up report d1 with one table (the first row, by hand), workbooks d2..., datasets."""
    session = toolbox.session()
    session.open(word_docs.blank(), "report.docx")
    first = word_docs.paragraphs(session, "d1")[0][0]
    markdown = "| SKU | Item | Qty |\n|---|---|---|\n| SKU-0001 | Hex bolt M6 | 120 |"
    made = toolbox.dispatch(session, "word_insert_markdown", {"doc": "d1", "at": f"after:{first}", "markdown": markdown})
    assert made.ok, made.to_json()
    for n in range(workbooks):
        session.open(stock_workbook(), f"stock{n}.xlsx")
    for name in datasets:
        assert toolbox.dispatch(session, "rows_put", {"id": name}).ok
    return session, [block for block in made.data["blocks"] if block.startswith("t:")][-1]


def _sync(toolbox, session, table, **more):
    return toolbox.dispatch(session, "word_edit_table", {"doc": "d1", "table": table, "action": "sync", **more})


def _fresh(toolbox, workbooks, datasets):
    return _report(toolbox, workbooks=workbooks, datasets=datasets)


# -- the report's own table as from (the reported refusals) --------------------------------------


@pytest.mark.parametrize("prefix", ["", "d1/"])
def test_the_own_table_is_named_as_the_documents_and_the_rows_are_listed(toolbox, prefix):
    session, table = _report(toolbox, datasets=("counts",))
    result = _sync(toolbox, session, table, **{"from": prefix + table})
    assert not result.ok and result.error.code == "invalid_arguments", result.to_json()
    error = result.error
    assert error.message.startswith(
        f"{table} is a table of d1, the document this call edits, not rows to take: from takes a dataset "
        "(d:<id>) or rows of an open xlsx document (t:<name>); there are datasets d:counts and tables t:Stock")
    assert 'e.g. from: "d:counts"' in error.message
    assert error.field == "from" and error.valid_options == ["d:counts", "t:Stock"]
    assert error.details["names"] == {"doc": "d1", "address": table, "is": "a table"}
    assert "d2/" + table not in error.valid_options


@pytest.mark.parametrize("prefix", ["", "d1/"])
def test_one_source_alone_gives_the_call_that_works(toolbox, prefix):
    session, table = _report(toolbox, workbooks=0, datasets=("counts",))
    error = _sync(toolbox, session, table, **{"from": prefix + table}).error
    assert error.valid_options == ["d:counts"]
    meant = error.details["call"]
    assert meant == {"tool": "word_edit_table",
                     "arguments": {"doc": "d1", "table": table, "action": "sync", "from": "d:counts"}}
    done = toolbox.dispatch(session, meant["tool"], meant["arguments"])
    assert done.ok, done.to_json()
    assert [row[0] for row in word_docs.table_texts(session, "d1", table)] == ["SKU", "SKU-0001", "SKU-0002",
                                                                              "SKU-0003"]


def test_with_two_workbooks_each_table_is_named_with_its_document(toolbox):
    session, table = _report(toolbox, workbooks=2, datasets=("counts",))
    error = _sync(toolbox, session, table, **{"from": table}).error
    assert error.code == "invalid_arguments"
    assert error.valid_options == ["d:counts", "d2/t:Stock", "d3/t:Stock"]
    assert "call" not in error.details


def test_nothing_to_take_rows_from_says_how_to_get_some(toolbox):
    session, table = _report(toolbox, workbooks=0)
    error = _sync(toolbox, session, table, **{"from": table}).error
    assert error.code == "invalid_arguments" and error.valid_options == []
    assert error.message.endswith("there is none: define a dataset or open a document with tables first")


@pytest.mark.parametrize("tool, arguments", [
    ("word_insert_markdown", {"at": "end"}),
    ("word_edit_table", {"action": "set_cells"}),
])
def test_other_froms_of_the_document_say_the_same(toolbox, tool, arguments):
    session, table = _report(toolbox, datasets=("counts",))
    arguments = {"doc": "d1", **arguments, "from": table}
    if tool == "word_edit_table":
        arguments["table"] = table
    error = toolbox.dispatch(session, tool, arguments).error
    assert error.code == "invalid_arguments", error.details      # (not refused as not supported)
    assert error.message.startswith(f"{table} is a table of d1")
    assert error.valid_options == ["d:counts", "t:Stock"]


def test_a_paragraph_is_named_as_one(toolbox):
    session, table = _report(toolbox)
    paragraph = word_docs.paragraphs(session, "d1")[0][0]
    error = _sync(toolbox, session, table, **{"from": paragraph}).error
    assert error.message.startswith(f"{paragraph} is a paragraph of d1, the document this call edits")


def test_a_reference_to_the_own_table_is_told_what_a_reference_names(toolbox):
    session, table = _report(toolbox)
    error = toolbox.dispatch(session, "word_edit_table", {
        "doc": "d1", "table": table, "action": "set_cells",
        "cells": [{"row": 1, "col": 0, "text": "{{" + table + "/#1/code}}"}]}).error
    assert error.code == "invalid_arguments", error.details      # (not refused as not supported)
    assert error.message.startswith(f"{table}/#1 is part of a table of d1, the document this call edits, not a "
                                    "value to quote")
    assert "{{<source>/#<row>/<column>}}" in error.message and "call" not in error.details


# -- every suggestion resolves (tool design rule 2) ---------------------------------------------


def _source_refusal(result, field="from"):
    return not result.ok and result.error.field == field and result.error.code in (
        "not_found", "invalid_arguments", "ambiguous")


# (with a workbook open, a suggestion of its table is tried as from: served once X1 serves
# workbook sources)
@pytest.mark.parametrize("workbooks", [0, pytest.param(1, marks=WAITS_FOR_X1), pytest.param(2, marks=WAITS_FOR_X1)])
@pytest.mark.parametrize("value", ["OWN", "d1/OWN", "d2/OWN", "t:nope", "d1/t:Stock", "d1/t:nope",
                                   "d9/t:Stock", "x:1", "PARAGRAPH"])
def test_every_from_suggestion_resolves(toolbox, workbooks, value):
    session, table = _report(toolbox, workbooks=workbooks, datasets=("counts",))
    paragraph = word_docs.paragraphs(session, "d1")[0][0]
    given = value.replace("OWN", table).replace("PARAGRAPH", paragraph)
    result = _sync(toolbox, session, table, **{"from": given})
    assert _source_refusal(result), result.to_json()
    assert result.error.valid_options, result.to_json()
    for option in result.error.valid_options:
        fresh, again = _fresh(toolbox, workbooks, ("counts",))
        tried = _sync(toolbox, fresh, again, **{"from": option})
        assert tried.ok, (given, option, tried.to_json())
        if "call" in result.error.details:
            meant = result.error.details["call"]
            assert toolbox.dispatch(session, meant["tool"], meant["arguments"]).ok


def test_every_key_suggestion_resolves(toolbox):
    session, table = _report(toolbox, datasets=("counts",))
    error = _sync(toolbox, session, table, **{"from": "d:counts", "key": "nope"}).error
    assert error.code == "not_found" and error.field == "key"
    assert error.valid_options == ["SKU", "Item", "Qty"]
    for option in error.valid_options:
        fresh, again = _report(toolbox, datasets=("counts",))
        tried = _sync(toolbox, fresh, again, **{"from": "d:counts", "key": option})
        assert not _source_refusal(tried, "key"), (option, tried.to_json())


@pytest.mark.parametrize("given", ["t:Stock", "d2/t:Stock", "t:nope"])
def test_a_table_not_in_the_document_offers_its_tables(toolbox, given):
    session, table = _report(toolbox, datasets=("counts",))
    error = _sync(toolbox, session, given, **{"from": "d:counts"}).error
    assert error.code == "not_found" and error.field == "table" and error.valid_options == [table]
    if given == "t:nope":
        assert error.message == f"no table 't:nope' in d1; d1's tables: {table}"
    else:
        assert error.message.startswith(f"{given} is a table of d2 (xlsx), not of d1: word_edit_table changes a "
                                        f"table of d1 ({table})")
        # the way out's call keeps the document's table in step with the workbook's rows (rule 2)
        assert error.try_call["tool"] == "word_edit_table"
        assert error.try_call["arguments"] == {"doc": "d1", "table": table, "action": "sync", "from": "t:Stock"}
    for option in error.valid_options:
        assert _sync(toolbox, session, option, **{"from": "d:counts"}).ok


# -- the schema ----------------------------------------------------------------------------------


def test_no_parameter_was_added_and_the_strict_set_is_full():
    from ooxml_edit.tools.adapters import anthropic_strict_plan

    from docx_agent.tools.format import STRICT_FIRST

    edit = next(t for t in TOOLS if t.name == "word_edit_table")
    plan = anthropic_strict_plan(TOOLS, first=STRICT_FIRST)
    # edit_smartart and style_by_value are out of TOOLS until their ports: the strict plan has
    # that much room (24 before).
    assert sum(len(t.optional_parameters()) for t in TOOLS if plan[t.name]) == 22
    assert "from" in edit.canonical["properties"]
