"""The tool definitions a model is sent, one JSON per tool in tests/specs/ (decision 6,
R4 #11a): every tool or argument change shows in the pull request's diff, and
tools/release_notes.py compares them between release tags.  The definitions the opt-in
data tools add or change (``DATA_TOOLS``) are in tests/specs/data/ (release_notes.py's
CONDITIONAL).  After an intended change, write them again:
``UPDATE_SPECS=1 python -m pytest tests/test_tool_specs.py``."""

from __future__ import annotations

import json
import os
from pathlib import Path
from typing import Any

from ooxml_edit.tools import Toolbox

from xlsx_agent.tools import DATA_TOOLS, FORMAT, GROUPS, TOOLS

SPECS = Path(__file__).resolve().parent / "specs"
#: The definitions the data tools add to TOOLS' or change in them.
DATA_SPECS = SPECS / "data"
#: What the provider's request carries beside the definition (prompt caching).
TRANSPORT = ("cache_control",)


def definitions(tools: list[Any] = TOOLS, **given: Any) -> dict[str, dict[str, Any]]:
    """Every tool's Claude definition, all groups, none deferred."""
    with Toolbox(tools, formats=[FORMAT], groups=GROUPS, workers=0, **given) as toolbox:
        sent = toolbox.definitions("anthropic", defer=False)
    return {d["name"]: {k: v for k, v in d.items() if k not in TRANSPORT} for d in sent}


def text(definition: dict[str, Any]) -> str:
    return json.dumps(definition, indent=1, sort_keys=True, ensure_ascii=False) + "\n"


def held(folder: Path, found: dict[str, dict[str, Any]]) -> None:
    """``folder`` holds exactly ``found``, one JSON each (written with UPDATE_SPECS)."""
    if os.environ.get("UPDATE_SPECS"):
        folder.mkdir(exist_ok=True)
        for path in folder.glob("*.json"):
            if path.stem not in found:
                path.unlink()
        for name, definition in found.items():
            (folder / f"{name}.json").write_text(text(definition), encoding="utf-8")
    assert sorted(p.stem for p in folder.glob("*.json")) == sorted(found), "UPDATE_SPECS=1 writes them"
    for name, definition in found.items():
        assert (folder / f"{name}.json").read_text(encoding="utf-8") == text(definition), name


def test_the_definitions_are_the_committed_specs() -> None:
    held(SPECS, definitions())


def test_the_data_tools_definitions_are_the_committed_specs(tmp_path: Path) -> None:
    plain = definitions()
    with_data = definitions([*TOOLS, *DATA_TOOLS], data_dir=tmp_path)
    held(DATA_SPECS, {name: d for name, d in with_data.items() if plain.get(name) != d})
