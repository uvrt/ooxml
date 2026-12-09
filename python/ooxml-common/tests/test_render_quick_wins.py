"""Round 10's speed-ups that must not change a pixel: the indexed font mapping
(``text.fontmap.mapped_font``) and the head-only scan of an SVG picture's data."""

from __future__ import annotations

from ooxml_common.text import fontmap


def test_mapped_font_finds_what_the_scan_found():
    mapping = {"Calibri": "Carlito", "calibri": "Other", "ＭＳ ゴシック": "Noto Sans JP"}
    assert fontmap.mapped_font("CALIBRI ", mapping) == "Carlito"     # the first key wins
    assert fontmap.mapped_font("calibri", mapping) == "Other"        # an exact key first
    mapping["Cambria"] = "Caladea"                                   # changed in place
    assert fontmap.mapped_font("cambria", mapping) == "Caladea"
    assert fontmap.mapped_font("Nothing Like It", {"x": ["unhashable"]}) is None
    assert fontmap.mapped_font("X", {"x": ["unhashable"]}) == ["unhashable"]


def test_a_large_svg_picture_not_drawn_here_is_not_decoded_whole(monkeypatch):
    import base64

    from ooxml_common import metafile

    big = b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1">' + b"<!-- " + b"x" * 100_000 + b" --></svg>"
    href = "data:image/svg+xml;base64," + base64.b64encode(big).decode()
    page = f'<svg xmlns="http://www.w3.org/2000/svg"><image width="1" height="1" href="{href}"/></svg>'
    decoded = []
    real = base64.b64decode
    monkeypatch.setattr(metafile.base64, "b64decode", lambda data, **k: decoded.append(len(data)) or real(data, **k))
    metafile._INLINE.clear()
    assert metafile.inline_metafile_images(page) == page
    assert decoded == [metafile._HEAD]          # the head only
    assert metafile.inline_metafile_images(page) == page
    assert decoded == [metafile._HEAD]          # and once
