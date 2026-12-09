"""The names the siblings import from ooxml-common: renaming one fails here.

The siblings are the Python packages (``python/*``: their ``src``, ``tests`` and ``tools``)
and the crates' generators and harness scripts (``crates/*``, named by crate).
``USED_BY`` is that surface, each name with the siblings that import it -- all but
``ooxml_common.metafile._draw``, which the oracle's metafile recorder wraps for a run;
docs/used-by.md documents it, and ``test_the_documented_names_are_these`` holds the two to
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

DOC = Path(__file__).resolve().parent.parent / "docs/used-by.md"
SECTION = None

#: module -> {name: the siblings that import it}.
USED_BY: dict[str, dict[str, str]] = {
    "ooxml_common.dates": {
        "DateNames": "ooxml-edit",
        "LANGUAGES": "ooxml-edit",
        "LCIDS": "ooxml-edit",
        "NAMES": "ooxml-edit",
        "format_serial": "ooxml-edit",
        "names_tag": "ooxml-edit",
    },
    "ooxml_common.drawingml.pattern": {
        "PRESET_CELLS": "ooxml-render",
    },
    "ooxml_common.drawingml.preset_text_rects": {
        "PRESET_TEXT_RECTS": "ooxml-drawingml",
    },
    "ooxml_common.drawingml.presets": {
        "PRESETS": "ooxml-drawingml",
    },
    "ooxml_common.fonts": {
        "bundle_dir": "docx-agent, ooxml-fonts",
    },
    "ooxml_common.fonts.office": {
        "FONT_DIRS_ENV": "docx-agent",
        "WORD": "docx2svg",
        "WORD_FONTS": "docx2svg",
        "font_dirs": "docx2svg",
        "system_font_dirs": "docx2svg",
        "user_font_dirs": "docx-agent, docx2svg, ooxml-oracle, pptx-agent",
        "with_subfolders": "docx2svg",
    },
    "ooxml_common.fonts.rasterdb": {
        "file_stamps": "ooxml-edit",
        "load_order": "docx2svg",
        "resvg_system_dirs": "ooxml-edit",
    },
    "ooxml_common.fonts.sfnt": {
        "relabel": "docx-agent",
    },
    "ooxml_common.locales": {
        "EN_US": "docx-agent, docx2svg, ooxml-edit, ooxml-oracle",
        "Locale": "docx-agent, docx2svg, ooxml-edit, ooxml-oracle",
    },
    "ooxml_common.metafile": {
        "inline_metafile_images": "docx2svg",
    },
    "ooxml_common.metafile.dib": {
        "dib_to_image": "ooxml-oracle",
    },
    "ooxml_common.numfmt": {
        "DATE_KINDS": "ooxml-edit",
        "MEASURED": "ooxml-edit",
        "is_date_code": "ooxml-edit",
    },
    "ooxml_common.opc": {
        "CONTENT_TYPES_PART": "ooxml-edit",
        "REL_CHART": "ooxml-edit",
        "REL_IMAGE": "ooxml-edit",
        "REL_OFFICE_DOCUMENT": "ooxml-edit",
        "normalize_part_path": "ooxml-edit",
    },
    "ooxml_common.outlines": {
        "FontSetup": "docx2svg",
        "embed_glyphs": "docx2svg",
        "glyph_sheet": "docx2svg",
        "outline_text": "docx2svg",
    },
    "ooxml_common.raster": {
        "RasterizerNotAvailable": "docx2svg",
    },
    "ooxml_common.text.fontmap": {
        "SUBSTITUTIONS": "ooxml-fonts",
        "substitution_for": "ooxml-fonts",
    },
    "ooxml_common.text.kerning": {
        "KernTable": "ooxml-fonts",
    },
    "ooxml_common.text.measure": {
        "is_cjk": "ooxml-fonts",
    },
    "ooxml_common.text.metrics": {
        "FontMetrics": "ooxml-fonts",
        "METRICS": "ooxml-fonts",
    },
    "ooxml_common.text.recorded_symbol_faces": {
        "ADVANCES": "ooxml-fonts",
        "DECORATIONS": "ooxml-fonts",
        "METRICS": "ooxml-fonts",
    },
    "ooxml_common.text.symbol_fonts": {
        "PREFERRED": "ooxml-fonts",
        "SYMBOL_FACES": "ooxml-fonts",
    },
    "ooxml_common.text.symbol_maps": {
        "MAPS": "ooxml-fonts",
    },
    "ooxml_common.units": {
        "EMU_PER_POINT": "ooxml-edit",
    },
    "ooxml_common.xmlutil": {
        "NS_R": "ooxml-edit",
    },
    "ooxml_common.zipparts": {
        "PartStore": "ooxml-edit",
        "RawEntry": "ooxml-edit",
        "ZipPart": "ooxml-edit",
        "read_parts": "ooxml-edit",
        "with_central_records": "ooxml-edit",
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
