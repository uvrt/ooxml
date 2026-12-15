"""``check`` and ``render`` scoped to blocks, and copies compared with their reference
(round 35, R18 and R19): the shared definitions docx-agent's handlers serve.

``range`` (both tools) and ``copies`` (``check``) are a document's parameters alone: a deck's
or a workbook's toolbox is not sent them, and a handler that does not take them refuses one
given, naming it.  ``range`` takes one string as a list of one (``orSingle``, never sent).
``check`` locks every document a copy's reference is in.  ``render(range=...)`` runs in a
``read_batch`` as alone.  Made-up documents and toy handlers only."""

from __future__ import annotations


import pytest

from ooxml_edit.tools import shared
from ooxml_edit.tools.registry import array, merge_tools, string
from ooxml_edit.tools.schema import CallError, subset_problems, validate_call


def _sent(name, *kinds):
    tools = [shared.handler(name, kind=kind)(lambda call, **given: None) for kind in kinds]
    return merge_tools(tools)[name].canonical["properties"]


def test_range_and_copies_are_a_documents_parameters_alone():
    assert {"range", "copies"} <= set(_sent("check", "docx"))
    assert "range" in _sent("render", "docx")
    for kind in ("pptx", "xlsx"):
        assert not {"range", "copies"} & set(_sent("check", kind)), kind
        assert "range" not in _sent("render", kind), kind
    copies = _sent("check", "docx")["copies"]["items"]
    assert copies["required"] == ["blocks", "reference"]
    assert copies["properties"]["reference"]["required"] == ["block"]


def test_one_string_is_read_as_a_list_of_one_and_anything_else_is_refused():
    schema = {"type": "object", "properties": {
        "range": array(string(), "Blocks.", or_single=True).schema}}
    assert validate_call(schema, {"range": "A..B"}) == {"range": ["A..B"]}
    assert validate_call(schema, {"range": ["A", "B"]}) == {"range": ["A", "B"]}
    with pytest.raises(CallError, match="must be an array"):
        validate_call(schema, {"range": 3})
    problems = subset_problems({"type": "string", "orSingle": True}, allow_bounds=True)
    assert any("orSingle must be true, on an array" in problem for problem in problems)


