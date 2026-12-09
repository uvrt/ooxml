"""The metafile players' output on made-up inputs, held byte for byte (``tests/goldens.py``).

EMF and WMF files of every record kind the players read (``tests/metafile_sweep.py``)
drawn as SVG, and the bitmaps they carry decoded.  Every input is generated; no Office
output and no third-party document is among them.
"""

from __future__ import annotations

import json

import pytest

import goldens
import metafile_sweep
from ooxml_common.metafile import inline_metafile_images, metafile_to_svg
from ooxml_common.metafile.dib import decode_dib, dib_to_image


@pytest.mark.parametrize("name", list(metafile_sweep.METAFILES))
def test_a_metafile_draws_as_it_did(request, name):
    drawing = metafile_to_svg(metafile_sweep.METAFILES[name]())
    assert drawing is not None
    notes = [f"{drawing.width:g} x {drawing.height:g} px; {drawing.drawn} drawn; emf+ {drawing.emf_plus}; "
             f"gdi fallback {drawing.gdi_fallback}; truncated {drawing.truncated}",
             f"warning: {drawing.warning()}"]
    produced = "".join(f"<!-- {note} -->\n" for note in notes) + drawing.svg.decode("utf-8") + "\n"
    goldens.check(request, goldens.GOLDEN / "metafiles" / f"{name}.svg", goldens.stable(produced))


def test_a_metafile_picture_in_a_page_is_drawn_in_place(request):
    """``inline_metafile_images``: a page's pictures that :func:`metafile_to_svg` drew,
    written inline as nested ``<svg>``s for a rasteriser that draws no text in an SVG
    picture; any other picture left as it is."""
    import base64

    def image(data, extra="", mime="image/svg+xml"):
        return f'<image {extra}width="40" height="30" href="data:{mime};base64,{base64.b64encode(data).decode()}"/>'

    drawn = metafile_to_svg(metafile_sweep.emf_text()).svg
    page = ('<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">'
            + image(drawn, 'x="5" y="5" transform="rotate(5)" ')
            + image(metafile_to_svg(metafile_sweep.wmf_placeable()).svg, 'preserveAspectRatio="none" ')
            + image(drawn, 'clip-path="url(#c)" ')
            + image(b'<svg xmlns="http://www.w3.org/2000/svg"><rect width="1" height="1"/></svg>')
            + image(b"<svg " + b" " * 200 + b'xmlns="http://www.w3.org/2000/svg"/>')
            + image(b"\x89PNG\r\n\x1a\n", mime="image/png")
            + '<image width="1" height="1" href="data:image/svg+xml;base64,!!!!"/>'
            + "</svg>")
    goldens.check(request, goldens.GOLDEN / "metafiles" / "inlined-page.svg",
                  goldens.stable(inline_metafile_images(page)) + "\n")
    assert inline_metafile_images("<svg/>") == "<svg/>"


def test_a_device_independent_bitmap_decodes_as_it_did(request):
    out = {}
    for name, (header, bits) in metafile_sweep.DIBS.items():
        image = dib_to_image(header, bits)
        pixels = decode_dib(header, bits)
        out[name] = {
            "image": None if image is None else [image.mime_type, goldens.png_identity(image.data)
                                                 if image.mime_type == "image/png" else len(image.data)],
            "pixels": None if pixels is None else goldens.dump(pixels),
        }
    goldens.check(request, goldens.GOLDEN / "metafiles" / "dibs.json", json.dumps(out, indent=1) + "\n")


def test_every_golden_has_a_case():
    expected = {f"{name}.svg" for name in metafile_sweep.METAFILES} | {"inlined-page.svg", "dibs.json"}
    found = {path.name for path in (goldens.GOLDEN / "metafiles").iterdir() if path.is_file()}
    assert found == expected, sorted(found ^ expected)
