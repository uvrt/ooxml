"""Blank chart points (round 29, C1): ``edit_chart``'s definition takes ``null`` for a blank
value where its schema says so and ``blanks`` for how they draw, and a result names blank
points in runs.
"""

from __future__ import annotations

import pytest

from ooxml_edit.tools import shared
from ooxml_edit.tools.adapters import openai_strict_schema
from ooxml_edit.tools.schema import CallError, canonical, validate_call
from ooxml_edit.tools.sources import blank_text


def test_a_blank_is_null_only_where_the_schema_says_so():
    spec = shared.SPECS["edit_chart"]
    tool_schema = {"type": "object", "properties": {name: param.schema
                                                    for name, param in spec.params.items()},
                   "additionalProperties": False}
    found = validate_call(tool_schema, {"doc": "d1", "target": "c", "action": "set_values",
                                        "values": [1, None]})
    assert found["values"] == [1, None]
    with pytest.raises(CallError, match="must be a string"):
        validate_call(tool_schema, {"doc": "d1", "target": "c", "action": "set_point_labels",
                                    "labels": ["a", None]})


def test_the_provider_schemas_say_null_for_a_blank():
    tool = shared.definition("edit_chart")
    assert "orNull" not in str(tool.canonical)                    # validation only
    assert tool.canonical["properties"]["values"]["items"] == {"type": "number"}
    assert "null for a blank" in tool.canonical["properties"]["values"]["description"]
    strict = openai_strict_schema(tool.canonical, tool.schema)
    assert strict["properties"]["values"]["items"]["type"] == ["number", "null"]
    data = strict["properties"]["data"]["items"]["properties"]["values"]["items"]
    assert data["type"] == ["number", "null"]
    assert strict["properties"]["box"]["properties"]["x"]["type"] == "number"
    assert canonical(tool.schema)["properties"]["blanks"]["enum"] == list(shared.BLANKS)


def test_the_blanks_actions_are_edit_charts():
    assert set(shared.BLANKS_ACTIONS) <= set(shared.SPECS["edit_chart"].params["action"]
                                             .schema["enum"])


def test_blank_text_runs_and_counts():
    assert blank_text([13], "row", "rows", start=1) == "1 blank point (row 14)"
    assert blank_text([3, 4, 8], "row", "rows", start=1) == "3 blank points (rows 4-5, 9)"
    assert blank_text([0, 1, 2], "category", "categories", start=0) == \
        "3 blank points (categories 0-2)"
