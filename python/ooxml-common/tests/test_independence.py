"""What makes this package shareable, held as tests rather than as a hope.

Two promises: nothing here imports a consumer, and nothing here needs anything but the
standard library at runtime.  Both are easy to break by accident -- one convenient
``from docx2svg import ...`` would turn a shared package back into one renderer's
internals -- and neither would fail any other test.
"""

from __future__ import annotations

import ast
import importlib
import pkgutil
import sys
from pathlib import Path

import pytest

import ooxml_common

PACKAGE_DIR = Path(ooxml_common.__file__).resolve().parent
SOURCES = sorted(PACKAGE_DIR.rglob("*.py"))


def _imports(path: Path) -> list[tuple[str, int]]:
    """Every absolute module an import statement in ``path`` names, with its level."""
    found = []
    for node in ast.walk(ast.parse(path.read_text(encoding="utf-8"))):
        if isinstance(node, ast.Import):
            found.extend((alias.name, 0) for alias in node.names)
        elif isinstance(node, ast.ImportFrom):
            found.append((node.module or "", node.level))
    return found


def test_the_package_has_the_modules_it_claims():
    names = {module.name for module in pkgutil.walk_packages([str(PACKAGE_DIR)], "ooxml_common.")}
    assert {
        "ooxml_common.dates",
        "ooxml_common.drawingml",
        "ooxml_common.drawingml.pattern",
        "ooxml_common.drawingml.preset_specs",
        "ooxml_common.drawingml.preset_text_rects",
        "ooxml_common.drawingml.presets",
        "ooxml_common.fonts",
        "ooxml_common.fonts.office",
        "ooxml_common.fonts.rasterdb",
        "ooxml_common.fonts.sfnt",
        "ooxml_common.fonts.slowfs",
        "ooxml_common.locales",
        "ooxml_common.metafile",
        "ooxml_common.metafile.dib",
        "ooxml_common.metafile.emf",
        "ooxml_common.metafile.emfplus",
        "ooxml_common.metafile.gdi",
        "ooxml_common.metafile.wmf",
        "ooxml_common.numfmt",
        "ooxml_common.opc",
        "ooxml_common.outlines",
        "ooxml_common.outlines.face",
        "ooxml_common.outlines.fontdb",
        "ooxml_common.outlines.shaper",
        "ooxml_common.outlines.svgtext",
        "ooxml_common.raster",
        "ooxml_common.text",
        "ooxml_common.text.fontmap",
        "ooxml_common.text.kerning",
        "ooxml_common.text.measure",
        "ooxml_common.text.metrics",
        "ooxml_common.text.recorded_symbol_faces",
        "ooxml_common.text.symbol_fonts",
        "ooxml_common.text.symbol_maps",
        "ooxml_common.units",
        "ooxml_common.xmlutil",
        "ooxml_common.zipparts",
    } == names


@pytest.mark.parametrize("path", SOURCES, ids=lambda p: str(p.relative_to(PACKAGE_DIR)))
def test_no_module_imports_a_consumer(path):
    for module, level in _imports(path):
        if level:
            continue
        top = module.split(".")[0]
        assert top not in {"docx2svg", "docx_agent", "pptx_agent", "xlsx_agent", "ooxml_edit"}, f"{path.name} imports {module}"


@pytest.mark.parametrize("path", SOURCES, ids=lambda p: str(p.relative_to(PACKAGE_DIR)))
def test_every_runtime_import_is_the_standard_library(path):
    for module, level in _imports(path):
        if level or not module:
            continue
        top = module.split(".")[0]
        if top in ("ooxml_common", "__future__"):
            continue
        assert top in sys.stdlib_module_names, f"{path.name} imports {module}"


def test_every_module_imports_without_a_consumer_installed(monkeypatch):
    """Importing everything here must not reach for a consumer, even indirectly."""
    for blocked in ("docx2svg", "docx_agent"):
        monkeypatch.setitem(sys.modules, blocked, None)  # `import docx2svg` now raises
    for module in pkgutil.walk_packages([str(PACKAGE_DIR)], "ooxml_common."):
        importlib.import_module(module.name)


def test_no_font_file_is_in_the_package():
    """The tables are measurements; the files they were measured from are not ours."""
    for suffix in ("*.ttf", "*.ttc", "*.otf", "*.woff", "*.woff2", "*.eot"):
        assert not list(PACKAGE_DIR.rglob(suffix))
