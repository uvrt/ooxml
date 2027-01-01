"""The tool definitions a model is sent, one JSON per tool in tests/specs/ (decision 6,
R4 #11a): every tool or argument change shows in the pull request's diff, and
tools/release_notes.py compares them between release tags.  After an intended change,
write them again: ``UPDATE_SPECS=1 python -m pytest tests/test_tool_specs.py``."""

from __future__ import annotations

import json
import os
from pathlib import Path
from typing import Any

from ooxml_edit.tools import Toolbox, strict_problems
from ooxml_edit.tools.adapters import anthropic_problems, to_anthropic

from pptx_agent.tools import FORMAT, GROUPS, TOOLS

SPECS = Path(__file__).resolve().parent / "specs"
#: What the provider's request carries beside the definition (prompt caching).
TRANSPORT = ("cache_control",)


def definitions() -> dict[str, dict[str, Any]]:
    """Every tool's Claude definition, all groups, none deferred."""
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as toolbox:
        sent = toolbox.definitions("anthropic", defer=False)
    return {d["name"]: {k: v for k, v in d.items() if k not in TRANSPORT} for d in sent}


def text(definition: dict[str, Any]) -> str:
    return json.dumps(definition, indent=1, sort_keys=True, ensure_ascii=False) + "\n"


def test_the_definitions_are_the_committed_specs() -> None:
    found = definitions()
    if os.environ.get("UPDATE_SPECS"):
        SPECS.mkdir(exist_ok=True)
        for path in SPECS.glob("*.json"):
            if path.stem not in found:
                path.unlink()
        for name, definition in found.items():
            (SPECS / f"{name}.json").write_text(text(definition), encoding="utf-8")
    assert sorted(p.stem for p in SPECS.glob("*.json")) == sorted(found), "UPDATE_SPECS=1 writes them"
    for name, definition in found.items():
        assert (SPECS / f"{name}.json").read_text(encoding="utf-8") == text(definition), name


def test_the_tools_with_one_change_for_many_shapes_are_strict_for_every_provider() -> None:
    # ppt_set_shape has the 24 optional fields Claude's strict mode allows, and none left
    optional = {"ppt_set_shape": 24, "ppt_format_text": 22, "ppt_arrange": 13, "ppt_add_picture": 15}
    chosen = [tool for tool in TOOLS if tool.name in optional]
    assert {tool.name: len(tool.optional_parameters()) for tool in chosen} == optional
    for tool in chosen:
        (sent,) = to_anthropic([tool], strict_first=(tool.name,))
        assert sent["strict"] is True, tool.name
        assert anthropic_problems([sent]) == []
    with Toolbox(chosen, formats=[FORMAT], groups=GROUPS, workers=0) as toolbox:
        for provider in ("openai-responses", "openai-chat"):
            sent = toolbox.definitions(provider)
            assert strict_problems(sent) == [], provider


def test_the_text_tools_are_never_strict_and_what_is_stays_within_the_limits() -> None:
    # a map of free names (`styles`) cannot be strict; another tool takes the place (round 84)
    six = {"ppt_set_text", "ppt_format_text", "ppt_add_shape", "ppt_set_shape", "ppt_edit_table", "batch"}
    sets = {("ppt_set_shape",): [tool for tool in TOOLS if tool.name in six],
            ("replace_text",): [tool for tool in TOOLS if tool.core]}
    for strict, chosen in sets.items():
        sent = to_anthropic(chosen, strict_first=FORMAT.strict_first)
        assert tuple(d["name"] for d in sent if d["strict"]) == strict
        assert anthropic_problems(sent) == []
        (text,) = (d for d in sent if d["name"] == "ppt_set_text")
        assert list(text["input_schema"]["properties"]) == ["doc", "styles", "items"]


def test_what_a_definition_no_longer_shows_is_still_read() -> None:
    # `target` made room for `shadow` under the 24: not sent, taken as before (round 75);
    # `flip` says what `flip_h` and `flip_v` did one each, which made room for `look` (round 89)
    (tool,) = (tool for tool in TOOLS if tool.name == "ppt_set_shape")
    item = tool.schema["properties"]["items"]["items"]["properties"]
    sent = tool.canonical["properties"]["items"]["items"]
    assert set(item) - set(sent["properties"]) == {"target", "flip_h", "flip_v"}
    assert all(item[name]["notSent"] is True for name in ("target", "flip_h", "flip_v"))
    assert sent["required"] == ["targets"]
