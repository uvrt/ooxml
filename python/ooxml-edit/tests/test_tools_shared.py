"""The shared tools (S1-S13), refs, central checks and the generic batch, on toy formats."""

from __future__ import annotations

import dataclasses

import pytest

from ooxml_edit.tools import (SubsetError, Tool, check_subset, shared, string)
from ooxml_edit.tools.registry import merge_tools



# -- a toy format with refs and checks -----------------------------------------------------------


# -- definitions ---------------------------------------------------------------------------------


def test_every_shared_definition_is_in_the_subset_and_batch_alone_is_not_strict():
    for name, spec in shared.SPECS.items():
        definition = shared.definition(name)
        if name in ("batch", "read_batch"):     # and read_batch (round 32): free-form ops
            assert not definition.strict and definition.composite
            with pytest.raises(SubsetError):
                check_subset(definition.canonical)
        else:
            assert definition.strict
            check_subset(definition.canonical)
    assert set(shared.SPECS) >= {
        "open_document", "new_document", "save_document", "close_document",
        "undo", "describe", "find_text", "replace_text", "render", "check", "edit_chart",
        "edit_smartart", "set_properties", "batch", "read_batch"}
    assert "read_chart" not in shared.SPECS          # edit_chart's read action (T5b)
    assert "list_documents" not in shared.SPECS      # the application names them (post-T4)
    assert shared.CORE_NAMES == ["open_document", "new_document", "save_document", "undo",
                                 "describe", "find_text", "replace_text", "render", "check",
                                 "batch", "read_batch"]


def test_edit_chart_reads_without_changing():
    chart = shared.definition("edit_chart")
    assert chart.canonical["properties"]["action"]["enum"][0] == "read"
    assert chart.mutates and not chart.changes({"action": "read"})
    assert chart.changes({"action": "set_title"})


def test_a_handler_changes_no_definition_and_an_unknown_name_is_refused():
    with pytest.raises(KeyError):
        shared.handler("no_such_tool", kind="pptx")
    with pytest.raises(ValueError):
        shared.handler("render", kind="odt")
    altered = Tool(name="render", description="Something else.",
                   schema=shared.SPECS["render"].schema, handlers={"docx": lambda c: None})
    with pytest.raises(ValueError, match="two different tools"):
        merge_tools([shared.definition("render"), altered])


def test_find_texts_stories_body_or_all_ask_nothing_of_a_kind_without_stories():
    """find_text's kind_neutral: on a kind stories does not apply to (a workbook), body and
    all are its whole search; layouts and masters are still refused there."""
    find = shared.definition("find_text")
    assert find.kind_neutral == {"stories": ("body", "all")}
    for value in ("body", "all"):
        arguments = {"doc": "d1", "text": "x", "stories": value, "slides": [], "range": "A1"}
        assert find.ignored_for("xlsx", arguments) == [
            "slides ignored: it applies to pptx, not to this xlsx document",
            "stories ignored: it applies to pptx and docx, not to this xlsx document"]
        assert arguments == {"doc": "d1", "text": "x", "range": "A1"}
    kept = {"doc": "d1", "text": "x", "stories": "layouts", "slides": [2], "regex": False}
    assert find.ignored_for("xlsx", kept) == [] and set(kept) == {"doc", "text", "stories", "slides", "regex"}
    # where it applies, nothing is taken out
    kept = {"doc": "d1", "text": "x", "stories": "body", "range": ""}
    assert find.ignored_for("docx", kept) == [] and kept["range"] == ""
    assert find.ignored_for("docx", {"slides": False}) == ["slides ignored: it applies to pptx, not to this docx document"]
    # 0 is a measure, not false
    check = shared.definition("check")
    assert check.ignored_for("docx", {"spacing": 0}) == []
    with pytest.raises(SubsetError, match="kind_neutral names 'doc', which is not in kind_fields"):
        Tool(name="t", description="A tool.", schema=shared.SPECS["check"].schema,
             kind_neutral={"doc": ("d1",)})
    with pytest.raises(SubsetError, match="a list of values"):
        Tool(name="t", description="A tool.", schema=shared.SPECS["check"].schema,
             kind_fields={"boxes": ("pptx",)}, kind_neutral={"boxes": "no"})


def test_kind_fields_name_optional_parameters_and_known_kinds():
    with pytest.raises(SubsetError, match="kind_fields names 'doc'"):
        Tool(name="t", description="A tool.", schema=shared.SPECS["check"].schema,
             kind_fields={"doc": ("pptx",)})
    with pytest.raises(SubsetError, match="a list of kinds"):
        Tool(name="t", description="A tool.", schema=shared.SPECS["check"].schema,
             kind_fields={"boxes": "pptx"})
    with pytest.raises(ValueError, match="kind_fields, kind_values or kind_descriptions name"):
        shared.Spec("t", "A tool.", {"doc": string("Document id.")}, kind_fields={"doc": ("odt",)})
    with pytest.raises(SubsetError, match="kind_values names 'doc', which has no enum"):
        Tool(name="t", description="A tool.", schema=shared.SPECS["check"].schema,
             kind_values={"doc": {"x": ("pptx",)}})
    with pytest.raises(SubsetError, match="'nope', which is not in its enum"):
        Tool(name="t", description="A tool.", schema=shared.SPECS["check"].schema,
             kind_values={"include": {"nope": ("pptx",)}})
    with pytest.raises(SubsetError, match="kind_descriptions names 'nowhere'"):
        Tool(name="t", description="A tool.", schema=shared.SPECS["check"].schema,
             kind_descriptions={"nowhere": {"pptx": "Text."}})
    # two definitions that differ in kind_fields are two tools
    other = dataclasses.replace(shared.definition("check"), kind_fields={})
    with pytest.raises(ValueError, match="two different tools"):
        merge_tools([shared.definition("check"), other])


# -- the session tools ---------------------------------------------------------------------------


# -- refs and checks -----------------------------------------------------------------------------


# -- batch ---------------------------------------------------------------------------------------


# -- undo by scope: one writer per page ------------------------------------------------------------


def test_stories_take_a_decks_layouts_and_masters_too():
    for name in ("find_text", "replace_text"):
        stories = shared.SPECS[name].params["stories"]
        assert stories.schema["enum"] == ["body", "all", "layouts", "masters"]
        assert stories.optional


# -- reading an input's text ---------------------------------------------------------------------


# -- what a call changed: Result.touched (round 13, R2) --------------------------------------------




def test_every_limit_is_read_by_the_host_or_the_pool_or_named_as_read_by_nothing():
    """A field added to ``Limits`` is given a reader, or its reason not to have one."""
    from ooxml_edit.tools.hosted import limit_fields
    from ooxml_edit.tools.limits import POOL_FIELDS, UNREAD_FIELDS, Limits

    lists = [list(limit_fields()), list(POOL_FIELDS), list(UNREAD_FIELDS)]
    assert sorted(name for names in lists for name in names) == sorted(f.name for f in dataclasses.fields(Limits))
    assert all(UNREAD_FIELDS.values())
