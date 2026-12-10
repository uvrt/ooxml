#!/usr/bin/env python3
"""Does PowerPoint draw a picture fill's blip effects as it draws a picture's (Phase 4 lane
ph4-wf)?  ``slide-base-powerpoint.json``'s ``picture-alpha-50`` shows a background picture
fill's ``a:alphaModFix`` honoured; this asks the same of a shape's picture fill beside a
``p:pic``, for ``a:alphaModFix``, ``a:grayscl`` and ``a:duotone``.

One made-up deck: the VRT's ``authoring-integration.pptx`` with slide 1's shapes replaced by
six rectangles on its cream background (FFF7ED), in a 3 x 2 grid (``CASES``): the top row
shapes filled with a picture (``p:sp`` with ``a:blipFill``), the bottom row pictures
(``p:pic``), each column one effect.  The pictures are 8 x 8 opaque PNGs of one colour.
PowerPoint (en_US) draws it through the oracle Session, its window captured at 100 %
(``chart_rules_probe.SHOW``), the slide found as the cream area's box, and the screen's colour
read at each rectangle's centre.  Screen only: screenshots over PDF.

    ~/Documents/agent-work/venvs/ph4-ch/bin/python crates/ooxml-oracle/powerpoint/probes/picture_effects_probe.py
"""

from __future__ import annotations

import io
import json
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from chart_rules_probe import SHOW, slide_box  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402
from slide_base_probe import DECK, RELS, SLIDE, colour, png  # noqa: E402

import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402

OBSERVATION = "picture-effects-powerpoint-2026-12-09"
EMU_PER_PT = 12700
#: The pictures, by relationship id: opaque red, and opaque 336699.
PICTURES = {"rIdProbeRed": ("probe-red.png", png(8, 8, (255, 0, 0, 255))),
            "rIdProbeBlue": ("probe-blue.png", png(8, 8, (0x33, 0x66, 0x99, 255)))}
#: Each column: the picture and its blip's effects.
EFFECTS = {
    "alpha-50": ("rIdProbeRed", '<a:alphaModFix amt="50000"/>'),
    "grayscale": ("rIdProbeBlue", "<a:grayscl/>"),
    "duotone": ("rIdProbeBlue", '<a:duotone><a:srgbClr val="000080"/><a:srgbClr val="FFC000"/></a:duotone>'),
}
#: The grid, EMU: each column's left, each row's top, and a rectangle's size.
LEFTS = (900000, 3600000, 6300000)
TOPS = {"fill": 900000, "picture": 2900000}
SIZE = (2000000, 1500000)


def xfrm(x: int, y: int) -> str:
    return f'<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{SIZE[0]}" cy="{SIZE[1]}"/></a:xfrm>'


def blip(rid: str, effects: str) -> str:
    return f'<a:blip r:embed="{rid}">{effects}</a:blip><a:srcRect/><a:stretch><a:fillRect/></a:stretch>'


def shape(ident: int, kind: str, x: int, y: int, rid: str, effects: str) -> str:
    """A rectangle ``kind`` (``fill``: a shape with a picture fill; ``picture``: a ``p:pic``)."""
    geometry = '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>'
    if kind == "fill":
        return (f'<p:sp><p:nvSpPr><p:cNvPr id="{ident}" name="Fill {ident}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>'
                f'<p:spPr>{xfrm(x, y)}{geometry}<a:blipFill dpi="0" rotWithShape="1">{blip(rid, effects)}'
                f'</a:blipFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>')
    return (f'<p:pic><p:nvPicPr><p:cNvPr id="{ident}" name="Picture {ident}"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>'
            f'<p:blipFill>{blip(rid, effects)}</p:blipFill><p:spPr>{xfrm(x, y)}{geometry}</p:spPr></p:pic>')


CASES = {f"{kind}-{name}": (kind, LEFTS[column], top, rid, effects)
         for kind, top in TOPS.items()
         for column, (name, (rid, effects)) in enumerate(EFFECTS.items())}


def deck(data: bytes) -> bytes:
    """The base deck, slide 1's shapes replaced by ``CASES`` on its cream background."""
    out = io.BytesIO()
    shapes = "".join(shape(10 + i, *case) for i, case in enumerate(CASES.values()))
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for info in source.infolist():
            text = source.read(info.filename)
            if info.filename == SLIDE:
                head, rest = text.decode().split("<p:sp>", 1)
                text = (head + shapes + rest[rest.index("</p:spTree>"):]).encode()
            elif info.filename == RELS:
                extra = "".join(
                    f'<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/'
                    f'relationships/image" Target="../media/{name}"/>' for rid, (name, _) in PICTURES.items())
                text = text.decode().replace("</Relationships>", extra + "</Relationships>").encode()
            made.writestr(info, text)
        for name, body in PICTURES.values():
            made.writestr(f"ppt/media/{name}", body)
    return out.getvalue()


def main() -> int:
    data = deck(DECK.read_bytes())
    with oracle.session() as ppt:
        ppt.launch()
        for _ in range(3):  # a call PowerPoint did not answer is tried again, in en_US
            shot = ppt.capture_window(SHOW, data, name="picture-effects")
            if shot:
                break
            if not oracle.running():
                ppt.launch()
        if not shot:
            print(shot.outcome, shot.detail)
            return 1
    screen = np.asarray(Image.open(shot.path).convert("RGB"))
    box = slide_box(screen)
    if box is None:
        print("the cream slide was not found on screen")
        return 1
    cases = {}
    for name, (kind, x, y, rid, effects) in CASES.items():
        centre = ((x + SIZE[0] / 2) / EMU_PER_PT, (y + SIZE[1] / 2) / EMU_PER_PT)
        cases[name] = {"element": "p:sp a:blipFill" if kind == "fill" else "p:pic",
                       "picture": PICTURES[rid][0], "blip": effects,
                       "centre_pt": list(centre), "screen": colour(screen, box, centre)}
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/picture_effects_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "deck": "frozen/pptx2svg/decks/vrt/authoring-integration.pptx",
           "capture": shot.path.name, "slide_box_px": list(box), "background": "FFF7ED",
           "units": "points from the slide's top left; screen colours as RRGGBB", "cases": cases}
    (OBSERVATIONS / "picture-effects-powerpoint.json").write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps({k: v["screen"] for k, v in cases.items()}, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
