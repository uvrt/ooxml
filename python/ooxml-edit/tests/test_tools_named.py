"""Values a call names once (round 84): the validation keywords eachValue, orObject and orNumeric,
and the order a tool never sent strict keeps."""

from __future__ import annotations

import pytest

from ooxml_edit.tools import CallError, Tool, adapters, validate_call
from ooxml_edit.tools.schema import canonical, subset_problems

LOOK = {"type": "object", "additionalProperties": False,
        "properties": {"size": {"type": "number", "minimum": 1, "orNumeric": True}, "color": {"type": "string"}}}
SCHEMA = {"type": "object", "additionalProperties": False, "required": ["doc", "style"], "properties": {
    "doc": {"type": "string", "description": "Doc."},
    "styles": {"type": "object", "description": "Looks by name.", "additionalProperties": True, "eachValue": LOOK},
    "style": {"type": "string", "description": "One.", "orObject": LOOK}}}


def test_the_provider_is_sent_a_free_form_object_and_a_string_in_the_order_declared():
    assert subset_problems(SCHEMA, allow_bounds=True, allow_free=True) == []
    assert any("additionalProperties" in p for p in subset_problems(SCHEMA, allow_bounds=True))
    sent = canonical(SCHEMA)
    assert sent["properties"]["styles"] == {"type": "object", "description": "Looks by name.",
                                            "additionalProperties": True}
    assert sent["properties"]["style"] == {"type": "string", "description": "One."}
    tool = Tool("toy", "A tool.", SCHEMA, handlers={None: lambda call, **kw: None}, mutates=True, strict=False)
    for provider in ("anthropic", "openai-responses", "openai-chat"):
        (out,) = adapters.definitions_for(provider, [tool])
        out = out.get("function", out)
        assert out["strict"] is False
        assert list((out.get("input_schema") or out["parameters"])["properties"]) == ["doc", "styles", "style"]


def test_each_value_is_checked_by_its_path_and_other_forms_are_read_as_meant():
    head = {"size": 13, "color": "red"}
    notes: list[str] = []
    for styles in ({"head": head}, {"head": {**head, "size": "13"}, "gone": None}, [{"name": "head", **head}]):
        assert validate_call(SCHEMA, {"doc": "d1", "styles": styles, "style": "head"}, notes)["styles"] == {"head": head}
    assert notes == ["styles given as a list: read by its names"]
    assert validate_call(SCHEMA, {"doc": "d1", "style": {"size": "10.5"}})["style"] == {"size": 10.5}
    for wrong, field in (({"head": {"colour": "red"}}, "styles.head.colour"), ({"head": {"size": "big"}}, "styles.head.size"),
                         ({"head": {"size": 0}}, "styles.head.size"), ("head", "styles"), (["head"], "styles")):
        with pytest.raises(CallError) as caught:
            validate_call(SCHEMA, {"doc": "d1", "styles": wrong, "style": "head"})
        assert caught.value.field == field
