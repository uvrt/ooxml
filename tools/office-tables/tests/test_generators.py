"""The generators that write this package's measured and compiled tables hold them to their
sources: ``crates/ooxml-fonts/tools/extract_font_metrics.py`` (``text/metrics.py``,
``text/kerning.py`` and the font crate's data) and
``crates/ooxml-drawingml/tools/derive_preset_geometry.py`` (``drawingml/preset_specs.py``
and ``drawingml/presets.py``).  Both live in the repository, beside the crate whose data they
write, so these tests skip outside a checkout."""

from __future__ import annotations

import importlib.util
import subprocess
import sys
from pathlib import Path

import pytest

from ooxml_common.drawingml.preset_specs import PRESET_SPECS
from ooxml_common.fonts import bundle_dir

REPO = Path(__file__).resolve().parents[3]
METRICS_TOOL = REPO / "crates/ooxml-fonts/tools/extract_font_metrics.py"
PRESET_TOOL = REPO / "crates/ooxml-drawingml/tools/derive_preset_geometry.py"


def _tool(path: Path) -> Path:
    if not path.exists():
        pytest.skip(f"{path.name} is not here: not a checkout of the repository")
    return path


def test_metrics_table_still_matches_the_bundled_fonts():
    """Re-derives the tables and fails on drift.  This is the guard, not the docstring."""
    pytest.importorskip("fontTools", reason="fontTools is not installed")
    if bundle_dir() is None:
        pytest.skip("ooxml-fonts is not importable")
    result = subprocess.run(
        [sys.executable, str(_tool(METRICS_TOOL)), "--check"],
        capture_output=True,
        text=True,
    )
    assert result.returncode == 0, result.stdout + result.stderr


def _preset_tool():
    spec = importlib.util.spec_from_file_location("derive_preset_geometry", _tool(PRESET_TOOL))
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
    source = Path(importlib.util.find_spec("ooxml_common.drawingml.preset_specs").origin)
    assert tool.SOURCE_SHA256["presetShapeDefinitions.xml"] in source.read_text(encoding="utf-8")
