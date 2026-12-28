"""Round 10's speed-up that must not change a pixel: the indexed font mapping
(``text.fontmap.mapped_font``)."""

from __future__ import annotations

from office_tables.text import fontmap


def test_mapped_font_finds_what_the_scan_found():
    mapping = {"Calibri": "Carlito", "calibri": "Other", "ＭＳ ゴシック": "Noto Sans JP"}
    assert fontmap.mapped_font("CALIBRI ", mapping) == "Carlito"     # the first key wins
    assert fontmap.mapped_font("calibri", mapping) == "Other"        # an exact key first
    mapping["Cambria"] = "Caladea"                                   # changed in place
    assert fontmap.mapped_font("cambria", mapping) == "Caladea"
    assert fontmap.mapped_font("Nothing Like It", {"x": ["unhashable"]}) is None
    assert fontmap.mapped_font("X", {"x": ["unhashable"]}) == ["unhashable"]

