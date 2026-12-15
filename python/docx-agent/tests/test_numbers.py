"""Numbers in a Word document's text (round 36, R28; ooxml-edit 0.84.0).

``check`` with ``include: ["numbers"]`` reads each body paragraph's and table cell's text
(``FORMAT.number_texts``) and compares its numbers with the session's values: a dataset,
and the tables of an open workbook (their saved values, X1).  A number written by reference is left out: the
document keeps it on its paragraph (its records, :func:`kept_records.text_facts`), through
edits of the text around it and a save.  A table placed with ``from``, a table of contents
and the headers are not read.

All data made up: :mod:`test_tables_from_data`'s checks, as a dataset and in a frozen
workbook.
"""

from __future__ import annotations

import pytest

from ooxml_edit.tools import DatasetEntry, Toolbox  # noqa: E402

from docx_agent.tools import FORMAT, GROUPS, TOOLS  # noqa: E402

import word_docs  # noqa: E402
from kept_records import text_facts  # noqa: E402
from test_tables_from_data import (CLOCK, call, checks, failed, ok,  # noqa: E402
                                   workbook_session, workbook_toolbox)

@pytest.fixture(scope="module")
def toolbox():
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
        yield box


def _session(toolbox, markdown: str, **options):
    session = toolbox.session(clock=CLOCK, **options)
    session.open(word_docs.blank(), "report.docx")                       # d1
    session.keep_datasets([DatasetEntry("checks", checks())])            # d:checks
    ok(call(toolbox, session, "word_insert_markdown", doc="d1", at="end", markdown=markdown))
    return session


def numbers(toolbox, session, **arguments):
    return ok(call(toolbox, session, "check", doc="d1", include=["numbers"], **arguments)).data["numbers"]


def paragraph_with(session, text) -> str:
    """The id of the first paragraph whose text holds ``text``."""
    return next(block for block, found in word_docs.paragraphs(session, "d1") if text in found)


def test_check_offers_numbers_for_a_document(toolbox):
    sent = toolbox.definitions("anthropic", groups="core")
    check = next(d for d in sent if d["name"] == "check")
    assert "numbers" in check["input_schema"]["properties"]["include"]["items"]["enum"]


def test_paragraphs_and_cells_are_read_with_their_page(toolbox):
    session = _session(toolbox, "Alpha rated 3.4 in 2026.\n\n| check | rating |\n|---|---|\n"
                                "| Gamma | 1.3 |\n")
    found = numbers(toolbox, session)
    assert (found["unverified"], found["typed"], found["values"]) == (1, 1, 3)
    first, cell = found["texts"]
    assert first["unverified"][0]["text"] == "3.4" and first["page"] == 1
    assert first["unverified"][0]["near"][0]["from"] == "d:checks/Alpha/rating"
    assert cell["at"].endswith("/c1,1") and cell["typed"][0]["from"] == "d:checks/Gamma/rating"
    assert cell["typed"][0]["fix"]["arguments"] == {
        "doc": "d1", "find": "1.3", "replace": "{{d:checks/Gamma/rating:0.0}}", "expect": "one",
        "range": cell["at"]}
    assert found["left_aside"] == {"years": 1}


def test_a_workbooks_tables_are_values_too():
    with workbook_toolbox() as box:
        session = workbook_session(box, word_docs.blank())
        ok(call(box, session, "word_insert_markdown", doc="d1", at="end",
                markdown="A1 rated 3.4 in 2026.\n\n| code | rating |\n|---|---|\n| B1 | 2.5 |\n"))
        found = numbers(box, session)
        assert (found["unverified"], found["typed"]) == (1, 1)
        first, cell = found["texts"]
        assert first["unverified"][0]["near"][0]["from"] == "t:checks/A1/rating"
        # 2.5 is in other tables of the workbook too: every one it may be, this one first
        assert cell["typed"][0]["from"][0] == "t:checks/B1/rating"


def test_the_fix_writes_by_reference_and_the_number_is_left_out_after(toolbox):
    session = _session(toolbox, "Gamma came in at 1.3 points.")
    fix = numbers(toolbox, session)["texts"][0]["typed"][0]["fix"]
    ok(call(toolbox, session, fix["tool"], **fix["arguments"]))
    after = numbers(toolbox, session)
    assert (after["typed"], after["unverified"], after["texts"]) == (0, 0, [])
    kept = text_facts(session, "d1")[paragraph_with(session, "Gamma came")]
    assert [(f["source"], f["text"], f["at"]) for f in kept] == [("d:checks/Gamma/rating", "1.3", 17)]
    # Kept in the file: read back from its bytes.
    again = toolbox.session(clock=CLOCK)
    reopened = again.open(word_docs.saved(session, "d1"), "again.docx")
    assert text_facts(again, reopened) == text_facts(session, "d1")


def test_written_values_follow_their_text_and_go_when_it_changes(toolbox):
    session = _session(toolbox, "Start.")
    target = paragraph_with(session, "Start")
    ok(call(toolbox, session, "word_set_text", doc="d1", target=target,
            text="Alpha {{d:checks/Alpha/rating}} and Beta {{d:checks/Beta/rating}}."))
    assert [f["at"] for f in text_facts(session, "d1")[target]] == [6, 19]
    ok(call(toolbox, session, "replace_text", doc="d1", find="Alpha", replace="Now Alpha", expect="one"))
    assert [(f["text"], f["at"]) for f in text_facts(session, "d1")[target]] == [("3.5", 10), ("4", 23)]
    ok(call(toolbox, session, "replace_text", doc="d1", find="3.5", replace="3.6", expect="one"))
    assert [f["text"] for f in text_facts(session, "d1")[target]] == ["4"]            # typed over: gone
    found = numbers(toolbox, session)
    assert found["texts"][0]["unverified"][0]["text"] == "3.6"
    ok(call(toolbox, session, "undo", doc="d1"))                                    # one step back
    assert [f["text"] for f in text_facts(session, "d1")[target]] == ["3.5", "4"]
    ok(call(toolbox, session, "word_set_text", doc="d1", target=target, text="Rewritten."))
    assert target not in text_facts(session, "d1")                                  # the entry goes


def test_replace_everywhere_keeps_each_place(toolbox):
    session = _session(toolbox, "Rated 9.9 here.\n\nAnd 9.9 there.")
    ok(call(toolbox, session, "replace_text", doc="d1", find="9.9",
            replace="{{d:checks/Gamma/rating:0.00}}", expect="all"))
    kept = text_facts(session, "d1")
    assert sorted((f["text"], f["at"]) for facts in kept.values() for f in facts) == [
        ("1.25", 4), ("1.25", 6)]
    assert numbers(toolbox, session)["texts"] == []


def test_markdown_written_by_reference_is_kept_too(toolbox):
    session = _session(toolbox, "Beta came in at **{{d:checks/Beta/rating:0.0}}** points.")
    assert numbers(toolbox, session)["texts"] == []
    kept = text_facts(session, "d1")[paragraph_with(session, "Beta came")]
    assert kept[0]["text"] == "4.0" and kept[0]["at"] == 16


def test_a_table_placed_from_a_source_and_a_range_narrow_what_is_read(toolbox):
    session = _session(toolbox, "Intro 7.7.\n\nBody 8.8.")
    ok(call(toolbox, session, "word_insert_markdown", doc="d1", at="end", **{"from": "d:checks"}))
    found = numbers(toolbox, session)
    assert [t["unverified"][0]["text"] for t in found["texts"]] == ["7.7", "8.8"]   # the table: not read
    body = paragraph_with(session, "Body")
    scoped = numbers(toolbox, session, range=body)
    assert [t["at"] for t in scoped["texts"]] == [body]
    assert numbers(toolbox, session, pages=[2])["texts"] == []


def test_numbers_alone_runs_no_other_check_and_a_bad_range_says_the_way_out(toolbox):
    session = _session(toolbox, "Intro 7.7.")
    data = ok(call(toolbox, session, "check", doc="d1", include=["numbers"])).data
    assert set(data) == {"numbers", "validation"}     # and what saving would refuse (round 53)
    error = failed(call(toolbox, session, "check", doc="d1", include=["numbers"], range="p:7FFFFFFF"),
                   "not_found")
    assert "give a block" in error.message


def test_deleted_text_a_header_and_a_table_of_contents_are_not_read(toolbox):
    # Whole numbers on: a table of contents' page numbers would be read if it were.
    session = _session(toolbox, "# Part one\n\nIntro 7.7.", numbers={"whole_numbers": True})
    ok(call(toolbox, session, "word_set_tracking", doc="d1", on=True, author="Reviewer"))
    ok(call(toolbox, session, "replace_text", doc="d1", find="7.7", replace="6.6", expect="one"))
    ok(call(toolbox, session, "word_set_tracking", doc="d1", on=False))
    ok(call(toolbox, session, "word_headers_footers", doc="d1", section="s:body", which="header",
            action="set", text="Header score 5.5"))
    first = word_docs.paragraphs(session, "d1")[0][0]
    ok(call(toolbox, session, "word_fields", doc="d1", action="insert_toc", before=first))
    ok(call(toolbox, session, "word_fields", doc="d1", action="update"))
    found = numbers(toolbox, session)
    assert [n["text"] for t in found["texts"] for n in t.get("unverified", ())] == ["6.6"]
    assert "1" in word_docs.paragraphs(session, "d1")[0][1]                       # the TOC's page


def test_the_rules_are_the_hosts_and_a_field_it_does_not_take_is_refused_when_made():
    # p5-py6: the Rust host alone reads the rules; the toolbox makes its host at once to ask it.
    with pytest.raises(ValueError, match="whole_number"):
        Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0, numbers={"whole_number": True})
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0,
                 numbers={"ignore": ["7.7"]}) as box:
        assert box.numbers == {"ignore": ["7.7"]}
        session = _session(box, "Intro 7.7 and 6.6.")
        found = numbers(box, session)
        assert [n["text"] for t in found["texts"] for n in t.get("unverified", ())] == ["6.6"]

