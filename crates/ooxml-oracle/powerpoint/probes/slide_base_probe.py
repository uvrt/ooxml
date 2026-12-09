#!/usr/bin/env python3
"""What does PowerPoint show beneath a slide background that is not opaque (Phase 4 lane
ph4-wf, pptarena-033)?  pptarena-033's master background has ``alpha 0``; PowerPoint shows the
slide white (``chart-rules-powerpoint.json``'s ``background-alpha-0``) where pptx2svg 0.3.10's
PNG keeps the transparency, which a PNG viewer shows black.  This asks what the base is: white
always, or the theme's background colour, with a dark colour map or a dark ``lt1``; and how a
gradient, a picture with ``alphaModFix`` and a picture with transparent pixels composite.

Each case is the VRT's ``authoring-integration.pptx`` with slide 1's shapes taken away and its
background set (``CASES``); a case may map the master's ``bg1`` to ``dk1`` (and ``tx1`` to
``lt1``), or make the theme's ``lt1`` dark.  Each is drawn by PowerPoint (en_US) through the
oracle Session, its window captured at 100 % (``chart_rules_probe.SHOW``), and the screen's
colour read at three points of the slide (``POINTS``), the slide found where the opaque cream
case shows it (the same window).  Screen only: screenshots over PDF.

    ~/Documents/agent-work/venvs/ph4-ch/bin/python crates/ooxml-oracle/powerpoint/probes/slide_base_probe.py
"""

from __future__ import annotations

import io
import json
import re
import struct
import sys
import zipfile
import zlib
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from chart_rules_probe import SHOW, slide_box  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402

OBSERVATION = "slide-base-powerpoint-2026-12-09"
DECK = HERE.parents[1] / "frozen/pptx2svg/decks/vrt/authoring-integration.pptx"
SLIDE = "ppt/slides/slide1.xml"
RELS = "ppt/slides/_rels/slide1.xml.rels"
MASTER = "ppt/slideMasters/slideMaster1.xml"
THEME = "ppt/theme/theme1.xml"
#: Where the screen is read, in points from the slide's top left (720 x 405): the top-left
#: corner, the middle, and the right edge's middle (clear of the layout's text box).
POINTS = {"corner": (6.0, 6.0), "middle": (360.0, 202.5), "right": (714.0, 202.5)}
BLUE = '<a:srgbClr val="336699">{}</a:srgbClr>'
DARK_MAP = ('<p:clrMap bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" '
            'accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" '
            'folHlink="folHlink"/>')


def png(width: int, height: int, rgba: tuple[int, int, int, int]) -> bytes:
    """A PNG of one colour."""
    def chunk(kind: bytes, body: bytes) -> bytes:
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)
    rows = b"".join(b"\0" + bytes(rgba) * width for _ in range(height))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


#: Pictures the cases fill with, added to the deck: opaque red, and fully transparent.
PICTURES = {"ppt/media/probe-red.png": png(8, 8, (255, 0, 0, 255)),
            "ppt/media/probe-clear.png": png(8, 8, (255, 0, 0, 0))}


def solid(colour: str) -> str:
    return f"<a:solidFill>{colour}</a:solidFill>"


def picture(rid: str, effects: str = "") -> str:
    return f'<a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="{rid}">{effects}</a:blip><a:srcRect/><a:stretch><a:fillRect/></a:stretch></a:blipFill>'


#: Each case: the slide's background fill (``None``: the slide states none, nor the master),
#: whether the master maps ``bg1`` to ``dk1``, and the theme's ``lt1`` (``None``: white).
CASES = {
    "cream": (solid('<a:srgbClr val="FFF7ED"/>'), False, None),
    "solid-alpha-0": (solid(BLUE.format('<a:alpha val="0"/>')), False, None),
    "solid-alpha-50": (solid(BLUE.format('<a:alpha val="50000"/>')), False, None),
    "dark-map-alpha-0": (solid('<a:schemeClr val="bg1"><a:alpha val="0"/></a:schemeClr>'), True, None),
    "dark-map-alpha-50": (solid('<a:schemeClr val="bg1"><a:alpha val="50000"/></a:schemeClr>'), True, None),
    "dark-map-blue-alpha-0": (solid(BLUE.format('<a:alpha val="0"/>')), True, None),
    "dark-map-no-background": (None, True, None),
    "dark-lt1-alpha-0": (solid('<a:schemeClr val="bg1"><a:alpha val="0"/></a:schemeClr>'), False, "1F1F1F"),
    "dark-lt1-blue-alpha-50": (solid(BLUE.format('<a:alpha val="50000"/>')), False, "1F1F1F"),
    "no-background": (None, False, None),
    "gradient-alpha": ('<a:gradFill rotWithShape="1"><a:gsLst>'
                       '<a:gs pos="0"><a:srgbClr val="336699"><a:alpha val="0"/></a:srgbClr></a:gs>'
                       '<a:gs pos="100000"><a:srgbClr val="336699"/></a:gs></a:gsLst>'
                       '<a:lin ang="0" scaled="0"/></a:gradFill>', False, None),
    "gradient-alpha-dark-map": ('<a:gradFill rotWithShape="1"><a:gsLst>'
                                '<a:gs pos="0"><a:srgbClr val="336699"><a:alpha val="0"/></a:srgbClr></a:gs>'
                                '<a:gs pos="100000"><a:srgbClr val="336699"/></a:gs></a:gsLst>'
                                '<a:lin ang="0" scaled="0"/></a:gradFill>', True, None),
    "picture-alpha-50": (picture("rIdProbeRed", '<a:alphaModFix amt="50000"/>'), False, None),
    "picture-clear": (picture("rIdProbeClear"), False, None),
    "picture-clear-dark-map": (picture("rIdProbeClear"), True, None),
}


def slide(original: str, background: str | None) -> str:
    """Slide 1 with no shapes, its background ``background`` (none where ``None``)."""
    head, rest = original.split("<p:sp>", 1)
    out = head + rest[rest.index("</p:spTree>"):]
    if background is None:
        return re.sub(r"<p:bg>.*?</p:bg>", "", out, count=1, flags=re.S)
    return re.sub(r"<p:bgPr>.*?<a:effectLst/>", f"<p:bgPr>{background}<a:effectLst/>", out, count=1, flags=re.S)


def variant(data: bytes, background: str | None, dark_map: bool, lt1: str | None) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for info in source.infolist():
            text = source.read(info.filename)
            if info.filename == SLIDE:
                text = slide(text.decode(), background).encode()
            elif info.filename == RELS:
                extra = "".join(
                    f'<Relationship Id="{rid}" Type="http://schemas.openxmlformats.org/officeDocument/2006/'
                    f'relationships/image" Target="../media/{Path(name).name}"/>'
                    for rid, name in (("rIdProbeRed", "probe-red.png"), ("rIdProbeClear", "probe-clear.png")))
                text = text.decode().replace("</Relationships>", extra + "</Relationships>").encode()
            elif info.filename == MASTER:
                text = text.decode()
                if background is None:
                    text = re.sub(r"<p:bg>.*?</p:bg>", "", text, count=1, flags=re.S)
                if dark_map:
                    text = re.sub(r"<p:clrMap [^>]*/>", DARK_MAP, text, count=1)
                text = text.encode()
            elif info.filename == THEME and lt1:
                text = re.sub(r"<a:lt1>.*?</a:lt1>", f'<a:lt1><a:srgbClr val="{lt1}"/></a:lt1>', text.decode(),
                              count=1, flags=re.S).encode()
            made.writestr(info, text)
        for name, body in PICTURES.items():
            made.writestr(name, body)
    return out.getvalue()


def colour(screen: np.ndarray, box, point: tuple[float, float]) -> str:
    left, top, right, bottom = box
    x = left + (right - left) * point[0] / 720.0
    y = top + (bottom - top) * point[1] / 405.0
    r, g, b = screen[int(y), int(x)][:3]
    return f"{r:02X}{g:02X}{b:02X}"


def main() -> int:
    original = DECK.read_bytes()
    shots = {}
    with oracle.session() as ppt:
        ppt.launch()
        for name, (background, dark_map, lt1) in CASES.items():
            data = variant(original, background, dark_map, lt1)
            for _ in range(3):  # a call PowerPoint did not answer is tried again, in en_US
                shot = ppt.capture_window(SHOW, data, name=f"slide-base-{name}")
                if shot:
                    break
                if not oracle.running():
                    ppt.launch()
            if not shot:
                print(name, shot.outcome, shot.detail)
                return 1
            shots[name] = shot.path
    box = slide_box(np.asarray(Image.open(shots["cream"]).convert("RGB")))
    if box is None:
        print("the cream slide was not found on screen")
        return 1
    cases = {}
    for name, path in shots.items():
        screen = np.asarray(Image.open(path).convert("RGB"))
        background, dark_map, lt1 = CASES[name]
        cases[name] = {"capture": path.name, "background": background, "master_bg1_dk1": dark_map,
                       "theme_lt1": lt1, "screen": {k: colour(screen, box, p) for k, p in POINTS.items()}}
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/slide_base_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "deck": "frozen/pptx2svg/decks/vrt/authoring-integration.pptx",
           "slide_box_px": list(box), "points": {k: list(v) for k, v in POINTS.items()},
           "units": "points from the slide's top left; screen colours as RRGGBB", "cases": cases}
    (OBSERVATIONS / "slide-base-powerpoint.json").write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps({k: v["screen"] for k, v in cases.items()}, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
