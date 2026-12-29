#!/usr/bin/env python3
"""Does PowerPoint draw an SVG picture turned, mirrored, cropped, see-through, stretched and cut out by a rounded
rectangle or an ellipse, from the SVG itself, as `ppt_add_svg` writes one (round 83, lane svgicon)?

One made-up deck: the VRT's ``authoring-integration.pptx``, slide 1's shapes replaced by ``CASES`` on its cream
background (FFF7ED): one SVG of 24 by 24, the PNG behind it plain magenta.  PowerPoint (en_US) draws it through the
oracle Session, its window captured at 100 %.  Each place of the SVG is looked for where the frame, turn, flip and crop
of the case put it (``at``); the first case, plain, says what colour is there.

    python3 crates/ooxml-oracle/powerpoint/probes/svg_pictures_probe.py
"""

from __future__ import annotations

import io
import json
import math
import plistlib
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]

import oracle  # noqa: E402
from chart_rules_probe import SHOW, slide_box  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402
from slide_base_probe import DECK, RELS, SLIDE, colour, png  # noqa: E402

import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402

ICON = (b'<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><rect width="24" height="24" '
        b'fill="#E8EEF6"/><path d="M2 2h5v15H2z" fill="#156082"/><circle cx="18" cy="18" r="4" fill="#E97132"/></svg>')
PLACES = {"bar": (4.5, 10.0), "dot": (18.0, 18.0), "middle": (12.0, 9.0), "corner": (0.7, 0.7)}
NOT_CUT = (0, 0, 0, 0)
#: Each case: width and height in points, degrees, flips, crop (left, top, right, bottom, percent), opacity (percent), outline.
CASES = {
    "plain": (80, 80, 0, "", NOT_CUT, 100, "rect"),
    "turned": (80, 80, 30, "", NOT_CUT, 100, "rect"),
    "half turned": (80, 80, 180, "", NOT_CUT, 100, "rect"),
    "flipped across": (80, 80, 0, "H", NOT_CUT, 100, "rect"),
    "flipped down": (80, 80, 0, "V", NOT_CUT, 100, "rect"),
    "flipped across, turned": (80, 80, 30, "H", NOT_CUT, 100, "rect"),
    "see-through": (80, 80, 0, "", NOT_CUT, 40, "rect"),
    "cropped at its sides": (52, 80, 0, "", (25, 0, 10, 0), 100, "rect"),
    "cropped above, turned": (80, 56, 30, "", (0, 30, 0, 0), 100, "rect"),
    "cropped left, flipped": (40, 80, 0, "H", (50, 0, 0, 0), 100, "rect"),
    "stretched": (110, 60, 0, "", NOT_CUT, 100, "rect"),
    "rounded": (80, 80, 0, "", NOT_CUT, 100, "roundRect"),
    "round": (80, 80, 0, "", NOT_CUT, 100, "ellipse"),
}
PIC = """<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="Graphic {id}"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill>\
<a:blip r:embed="rIdPng"><a:alphaModFix amt="{shown}000"/><a:extLst><a:ext uri="{{96DAC541-7B7A-43D3-8B79-37D633B846F1}}">\
<asvg:svgBlip xmlns:asvg="http://schemas.microsoft.com/office/drawing/2016/SVG/main" r:embed="rIdSvg"/></a:ext></a:extLst>\
</a:blip><a:srcRect l="{cut[0]}000" t="{cut[1]}000" r="{cut[2]}000" b="{cut[3]}000"/><a:stretch><a:fillRect/></a:stretch>\
</p:blipFill><p:spPr><a:xfrm rot="{rot}"{flip}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>\
<a:prstGeom prst="{outline}"><a:avLst/></a:prstGeom></p:spPr></p:pic>"""


def corner(index: int) -> tuple[int, int]:
    """The top left of a case's frame, points: five in a row."""
    return 40 + 130 * (index % 5), 30 + 120 * (index // 5)


def shape(index: int, w, h, turn, flip, cut, shown, outline) -> str:
    x, y, cx, cy = (v * 12700 for v in (*corner(index), w, h))
    return PIC.format(id=10 + index, shown=shown, cut=cut, rot=turn * 60000, flip=flip and f' flip{flip}="1"', x=x, y=y, cx=cx,
                      cy=cy, outline=outline)


def at(index: int, place, w, h, turn, flip, cut, *_) -> tuple[float, float] | None:
    """Where the place of the SVG lies on the slide; ``None`` where it is cropped away."""
    left, top, right, bottom = (part / 100 for part in cut)
    across, down = (place[0] / 24 - left) / (1 - left - right), (place[1] / 24 - top) / (1 - top - bottom)
    if not (0 < across < 1 and 0 < down < 1):
        return None
    dx, dy = (across - 0.5) * w * (-1 if flip == "H" else 1), (down - 0.5) * h * (-1 if flip == "V" else 1)
    (x, y), sin, cos = corner(index), math.sin(math.radians(turn)), math.cos(math.radians(turn))
    return x + w / 2 + dx * cos - dy * sin, y + h / 2 + dx * sin + dy * cos


def deck(data: bytes) -> bytes:
    """The base deck, slide 1's shapes replaced by ``CASES``."""
    out, shapes = io.BytesIO(), "".join(shape(index, *case) for index, case in enumerate(CASES.values()))
    related = "".join(f'<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
                      f'image" Target="../media/{name}"/>' for rid, name in (("rIdPng", "probe.png"), ("rIdSvg", "probe.svg")))
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for info in source.infolist():
            text = source.read(info.filename)
            if info.filename == SLIDE:
                head, rest = text.decode().split("<p:sp>", 1)
                text = (head + shapes + rest[rest.index("</p:spTree>"):]).encode()
            elif info.filename == RELS:
                text = text.decode().replace("</Relationships>", related + "</Relationships>").encode()
            elif info.filename == "[Content_Types].xml":
                text = text.replace(b"</Types>", b'<Default Extension="svg" ContentType="image/svg+xml"/></Types>')
            made.writestr(info, text)
        made.writestr("ppt/media/probe.png", png(8, 8, (255, 0, 255, 255)))
        made.writestr("ppt/media/probe.svg", ICON)
    return out.getvalue()


def main() -> int:
    with oracle.session() as ppt:
        ppt.launch()
        shot = ppt.capture_window(SHOW, deck(DECK.read_bytes()), name="svg-pictures")
    if not shot:
        print(shot.outcome, shot.detail)
        return 1
    screen = np.asarray(Image.open(shot.path).convert("RGB"))
    box, cases = slide_box(screen), {}
    for index, (name, case) in enumerate(CASES.items()):
        spots = {place: at(index, own, *case) for place, own in PLACES.items()}
        cases[name] = {place: f"{colour(screen, box, spot)} at {spot[0]:.1f} {spot[1]:.1f}" if spot else "cropped"
                       for place, spot in spots.items()}
        print(name.ljust(24), cases[name])
    out = {"_about": "PowerPoint draws an SVG picture turned, mirrored, cropped, see-through, stretched and cut out by a "
                     "rounded rectangle or an ellipse from the SVG itself: at each place of it the colour it has plain "
                     "(see-through: that over the background). Colours on screen, places in points of the slide. Generated "
                     "by probes/svg_pictures_probe.py.",
           "observation": "svg-pictures-powerpoint-2026-12-29",
           "powerpoint": plistlib.loads(APP.read_bytes()).get("CFBundleShortVersionString"), "platform": "macOS",
           "locale": "en_US", "date": date.today().isoformat(), "capture": shot.path.name, "background": "FFF7ED",
           "png_behind": "FF00FF", "cases": cases}
    (OBSERVATIONS / "svg-pictures.json").write_text(json.dumps(out, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
