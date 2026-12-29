"""The names the sibling repositories import from ooxml-edit: renaming one fails here.

Siblings' CI installs ooxml-edit from ``main``, so a rename that breaks one shows only at
its next run, not on the pull request that made it.  ``USED_BY`` is that surface, each name
with the siblings that import it (in their ``src``, ``tests`` and ``tools``);
docs/USED-BY.md documents it, and ``test_the_documented_names_are_these`` holds the two to
the same names.

A sibling that starts importing a name: add it here and there.  Renaming one: keep the old
name as an alias for one release, with a comment saying who it is kept for (``OLD_NAMES``),
and move the sibling to the new one.
"""

from __future__ import annotations

import importlib
import re
from pathlib import Path

import pytest

DOC = Path(__file__).resolve().parent.parent / "docs/USED-BY.md"
SECTION = None

#: module -> {name: the siblings that import it}.
USED_BY: dict[str, dict[str, str]] = {
    "ooxml_edit.chunks": {
        "chunk_file": "docx-agent",
        "file_changes": "docx-agent",
    },
    "ooxml_edit.convert": {
        "Converter": "docx-agent, pptx-agent, xlsx-agent",
        "Describer": "docx-agent, pptx-agent, xlsx-agent",
        "Embedded": "docx-agent, pptx-agent, xlsx-agent",
        "LIMIT_SETTINGS": "docx-agent, pptx-agent, xlsx-agent",
        "Media": "docx-agent, pptx-agent, xlsx-agent",
        "PartReader": "docx-agent, pptx-agent, xlsx-agent",
        "Picture": "docx-agent, pptx-agent, xlsx-agent",
        "limits_of": "docx-agent, pptx-agent, xlsx-agent",
    },
    "ooxml_edit.streams": {
        "EncryptedDocumentError": "docx-agent, pptx-agent, xlsx-agent",
        "GridTile": "docx-agent, pptx-agent, xlsx-agent",
        "Image": "docx-agent, pptx-agent, xlsx-agent",
        "NotAPackageError": "pptx-agent, xlsx-agent",
        "NotAWordPackageError": "docx-agent",
        "PackageLimitError": "docx-agent, pptx-agent, xlsx-agent",
        "PackageStream": "xlsx-agent",
        "Prepared": "docx-agent, pptx-agent, xlsx-agent",
        "PreparedTiles": "docx-agent, pptx-agent, xlsx-agent",
        "Source": "docx-agent, pptx-agent, xlsx-agent",
        "Tile": "docx-agent, pptx-agent, xlsx-agent",
        "open_stream": "docx-agent, pptx-agent, xlsx-agent",
    },
    "ooxml_edit.errors": {
        "ArgumentError": "docx-agent, xlsx-agent",
        "UnitError": "docx-agent",
    },
    "ooxml_edit.tools": {
        "ACCEPT": "docx-agent",
        "CORE": "docx-agent, xlsx-agent",
        "Dataset": "docx-agent, xlsx-agent",
        "DatasetEntry": "docx-agent, xlsx-agent",
        "DocumentFormat": "docx-agent, pptx-agent, xlsx-agent",
        "FolderCatalogue": "docx-agent",
        "LimitError": "docx-agent",
        "Limits": "docx-agent",
        "REVIEW": "docx-agent, pptx-agent",
        "ROLES": "docx-agent",
        "Result": "docx-agent",
        "StateRefused": "docx-agent",
        "SubprocessPool": "docx-agent",
        "Tool": "docx-agent",
        "ToolError": "docx-agent, pptx-agent, xlsx-agent",
        "ToolGroup": "docx-agent, pptx-agent, xlsx-agent",
        "Toolbox": "docx-agent, pptx-agent, xlsx-agent",
        "adapters": "docx-agent",
        "hosted": "docx-agent",
        "offered_by": "pptx-agent, xlsx-agent",
        "prompts": "xlsx-agent",
        "shared": "docx-agent, pptx-agent, xlsx-agent",
        "strict_problems": "docx-agent",
        "string": "docx-agent",
        "tool": "docx-agent",
    },
    "ooxml_edit.tools.adapters": {
        "anthropic_problems": "docx-agent",
        "anthropic_strict_plan": "docx-agent",
        "anthropic_tool_result": "docx-agent",
        "openai_function_call_output": "docx-agent",
        "openai_problems": "docx-agent",
        "openai_strict_schema": "docx-agent",
        "results_for": "docx-agent",
        "to_anthropic": "docx-agent",
        "to_openai_chat": "docx-agent",
        "to_openai_responses": "docx-agent",
    },
    "ooxml_edit.tools.assets": {
        "FolderCatalogue": "docx-agent, pptx-agent",
    },
    "ooxml_edit.tools.data": {
        "LANGUAGES": "xlsx-agent",
        "LOCALES": "xlsx-agent",
        "PROMPT": "xlsx-agent",
        "TOOLS": "xlsx-agent",
    },
    "ooxml_edit.tools.datasets": {
        "Dataset": "xlsx-agent",
        "DatasetEntry": "xlsx-agent",
    },
    "ooxml_edit.tools.hints": {
        "tool_hints": "docx-agent",
    },
    "ooxml_edit.tools.hosted": {
        "HostResult": "docx-agent",
        "HostedSession": "docx-agent",
        "check_settings": "xlsx-agent",
        "host_tools": "docx-agent, pptx-agent, xlsx-agent",
        "on_host": "docx-agent, pptx-agent, xlsx-agent",
        "tool_error": "xlsx-agent",
        "tool_of": "docx-agent, pptx-agent, xlsx-agent",
        "tool_specs": "docx-agent, pptx-agent, xlsx-agent",
    },
    "ooxml_edit.tools.hosted_data": {
        "HostDatasets": "docx-agent",
        "OtherValue": "docx-agent",
    },
    "ooxml_edit.tools.limits": {
        "Limits": "xlsx-agent",
    },
    "ooxml_edit.tools.prompts": {
        "CHANGER": "docx-agent",
        "EDITOR": "docx-agent, pptx-agent, xlsx-agent",
        "Fragment": "docx-agent, pptx-agent, xlsx-agent",
        "bullet": "docx-agent, pptx-agent, xlsx-agent",
        "either": "docx-agent, pptx-agent, xlsx-agent",
        "fragment_problems": "docx-agent, pptx-agent, xlsx-agent",
        "part": "docx-agent, pptx-agent, xlsx-agent",
        "section": "docx-agent, pptx-agent, xlsx-agent",
        "tools_named": "docx-agent, pptx-agent, xlsx-agent",
    },
    "ooxml_edit.tools.results": {
        "ToolError": "docx-agent, xlsx-agent",
    },
    "ooxml_edit.tools.schema": {
        "CallError": "docx-agent",
        "example_arguments": "docx-agent",
        "is_path_name": "docx-agent",
        "subset_problems": "docx-agent",
        "validate_call": "docx-agent",
        "walk_properties": "docx-agent",
    },
    "ooxml_edit.tools.session": {
        "Output": "docx-agent",
    },
}

#: (module, old underscore name) -> the public name; aliases kept for one release.
OLD_NAMES: dict[tuple[str, str], str] = {}


def _used() -> list[tuple[str, str]]:
    return [(module, name) for module, names in USED_BY.items() for name in names]


@pytest.mark.parametrize(("module", "name"), _used())
def test_a_name_a_sibling_imports_is_there(module, name):
    owner = importlib.import_module(module)
    if hasattr(owner, name):
        return
    try:
        importlib.import_module(f"{module}.{name}")     # a submodule not imported yet
    except ImportError:
        pytest.fail(f"{module}.{name} is gone, and {USED_BY[module][name]} import it: keep the "
                    "old name as an alias for one release and move them to the new one")


def test_siblings_import_no_private_name():
    private = [f"{module}.{name}" for module, name in _used() if name.startswith("_")]
    assert not private, f"give these a public name (keep the old one as an alias): {private}"


def test_an_old_name_is_the_public_one():
    for (module, old), new in OLD_NAMES.items():
        owner = importlib.import_module(module)
        assert getattr(owner, old) is getattr(owner, new), f"{module}.{old} is not {new}"
        assert new in USED_BY.get(module, {}), f"{module}.{new} is missing from USED_BY"


def _documented() -> set[tuple[str, str]]:
    lines = DOC.read_text(encoding="utf-8").splitlines()
    if SECTION is not None:
        start, depth = lines.index(SECTION) + 1, len(SECTION) - len(SECTION.lstrip("#"))
        end = next((i for i in range(start, len(lines)) if lines[i].startswith("#")
                    and len(lines[i]) - len(lines[i].lstrip("#")) <= depth), len(lines))
        lines = lines[start:end]
    found = set()
    for line in lines:
        if line.startswith("- `"):
            module, *names = re.findall(r"`([^`]+)`", line)
            found.update((module, name) for name in names)
    return found


def test_the_documented_names_are_these():
    documented, used = _documented(), set(_used())
    assert not used - documented, f"add to {DOC.name}: {sorted(used - documented)}"
    extra = sorted(documented - used)
    assert not extra, f"add to USED_BY, or take out of {DOC.name}: {extra}"
