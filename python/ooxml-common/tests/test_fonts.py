"""The font bundle: :mod:`ooxml_common.fonts` finds its folder and names its families.

What each family is measured with, and what is drawn with it, is held beside the tables
(``tools/office-tables/tests/test_fonts.py``).
"""

from __future__ import annotations

from pathlib import Path

import pytest

from ooxml_common.fonts import BUNDLED_FAMILIES, bundle_dir


def _bundle() -> Path:
    directory = bundle_dir()
    if directory is None:
        pytest.skip("ooxml-fonts is not importable; run `pip install -e ../ooxml-fonts`")
    return directory


def test_every_declared_family_resolves_to_a_readable_file():
    """A wheel that declares nine families and ships none is the failure mode."""
    directory = _bundle()
    files = list(directory.glob("*.ttf"))
    assert files, f"no font files in {directory}"
    stems = " ".join(path.stem for path in files).replace(" ", "")
    for family in BUNDLED_FAMILIES:
        # File names drop the spaces ("NotoSansJP"), so compare without them.
        assert family.replace(" ", "") in stems, family
    for path in files:
        assert path.stat().st_size > 1024, path


def test_every_font_ships_its_licence():
    """SIL OFL 1.1 requires the licence to travel with the font."""
    directory = _bundle()
    licenses = directory.parent / "licenses"
    assert licenses.is_dir()
    for family in BUNDLED_FAMILIES:
        path = licenses / f"{family.replace(' ', '')}-OFL.txt"
        assert path.is_file(), path
        assert "SIL OPEN FONT LICENSE Version 1.1" in path.read_text(encoding="utf-8")


def test_the_families_are_the_ones_the_distribution_says_it_supplies():
    ooxml_fonts = pytest.importorskip("ooxml_fonts")
    assert BUNDLED_FAMILIES == ooxml_fonts.FAMILIES
