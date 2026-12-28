"""The generators that write the measured and compiled tables hold them to their
sources: ``crates/ooxml-fonts/tools/extract_font_metrics.py`` (``text/metrics.py``,
``text/kerning.py`` and the font crate's data) and
``crates/ooxml-drawingml/tools/derive_preset_geometry.py`` (``drawingml/preset_specs.py``
and ``drawingml/presets.py``)."""

from __future__ import annotations

import importlib.util
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

from office_tables.drawingml.preset_specs import PRESET_SPECS

REPO = Path(__file__).resolve().parents[3]
METRICS_TOOL = REPO / "crates/ooxml-fonts/tools/extract_font_metrics.py"
PRESET_TOOL = REPO / "crates/ooxml-drawingml/tools/derive_preset_geometry.py"


def test_metrics_table_still_matches_the_bundled_fonts():
    """Re-derives the tables and fails on drift.  This is the guard, not the docstring."""
    pytest.importorskip("fontTools", reason="fontTools is not installed")
    result = subprocess.run(
        [sys.executable, str(METRICS_TOOL), "--check"],
        capture_output=True,
        text=True,
    )
    assert result.returncode == 0, result.stdout + result.stderr


def _preset_tool():
    spec = importlib.util.spec_from_file_location("derive_preset_geometry", PRESET_TOOL)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_the_generated_preset_table_holds_exactly_what_the_tool_was_asked_for():
    tool = _preset_tool()
    assert sorted(PRESET_SPECS) == sorted(tool.SPEC_DRIVEN)
    assert len(tool.SPEC_DRIVEN) == len(set(tool.SPEC_DRIVEN)), "duplicate in SPEC_DRIVEN"


def test_the_generated_preset_table_records_the_source_it_was_compiled_from():
    """A shape that looks wrong gets diffed against the spec, so the file has to say
    which edition it came from -- and that has to be the edition the tool accepts."""
    tool = _preset_tool()
    source = Path(importlib.util.find_spec("office_tables.drawingml.preset_specs").origin)
    assert tool.SOURCE_SHA256["presetShapeDefinitions.xml"] in source.read_text(encoding="utf-8")


#: The crates whose ``data/generate.py`` writes their tables from this folder's.
CRATES = ("ooxml-drawingml", "ooxml-fonts", "ooxml-render", "ooxml-style-names")


@pytest.mark.parametrize("crate", CRATES)
def test_a_crates_tables_are_what_its_generator_writes(crate, tmp_path):
    """Run as a person runs it, from a copy whose only neighbours are what it reads, with no
    installed package in reach (``-I``): every file it writes is the checked-in one."""
    data = tmp_path / "crates" / crate / "data"
    data.mkdir(parents=True)
    shutil.copy(REPO / "crates" / crate / "data" / "generate.py", data)
    shutil.copytree(REPO / "tools/office-tables/office_tables", tmp_path / "tools/office-tables/office_tables")
    bundle = tmp_path / "python/ooxml-fonts/src/ooxml_fonts"
    bundle.mkdir(parents=True)
    shutil.copy(REPO / "python/ooxml-fonts/src/ooxml_fonts/__init__.py", bundle)
    subprocess.run([sys.executable, "-I", str(data / "generate.py")], check=True)
    written = sorted(path.name for path in data.iterdir() if path.name != "generate.py")
    assert written
    for name in written:
        # universal newlines: a Windows checkout may have CRLF
        assert ((data / name).read_text(encoding="utf-8")
                == (REPO / "crates" / crate / "data" / name).read_text(encoding="utf-8")), name
