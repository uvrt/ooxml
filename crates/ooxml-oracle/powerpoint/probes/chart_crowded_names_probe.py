#!/usr/bin/env python3
"""How does PowerPoint write the names along a chart's axis where they do not fit: when are they
wrapped, turned, left out and cut, down the side and along the bottom (round 80, lane hdot-c)?

Every case (``cases``) is a made-up chart of one series, given as what differs from a plain
column chart (``SPEC``), drawn at its own size on one large slide a deck. PowerPoint (en_US)
exports each deck through the oracle Session; its PDF, which agrees with the window captured at
100 % (``SHOWN``), gives every text with its angle and place. The observation keeps for each case
its spec, the plot's box and each text that is not a value axis' number: ``[text, degrees read
upwards, x, y]``, points from the chart's left top, x and y where the text's baseline starts.

``crates/ooxml-chart/src/layout/names_tests.rs`` lays every case out and compares. ``word_crowded_names_probe.py``
draws some of them in Word.

    python crates/ooxml-oracle/powerpoint/probes/chart_crowded_names_probe.py
"""

from __future__ import annotations

import io
import json
import math
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

import chart_point_markers_probe as p
from chart_point_markers_probe import HEAD, NO_LINE, A, C, R, fill, line, literal, shape

NAME = "chart-crowded-names"
OBSERVATION = "chart-crowded-names-2026-12-27"
#: A case's spec where it says nothing: a clustered column chart in Arial 10.
SPEC = {"w": 228, "h": 185, "kind": "col", "size": 10, "face": "Arial", "rot": None, "skip": None, "values": None,
        "on_ticks": False, "crosses": "autoZero", "labels": "nextTo", "legend": None, "title": False,
        "value_rot": None, "unit": None, "reversed": False}
#: The slide each deck has, points, and the gap between its charts.
SLIDE, GAP = (3000, 2600), 8
#: The cases captured on screen as well.
SHOWN = ("side-200", "sk16", "r20", "cut90-180", "rl-90", "tall-420-100")

LONG = ("Customer satisfaction with service", "Net promoter score", "Employee engagement in the northern offices", "Cost",
        "Delivery on time")
SEVEN = ("Student services and support", "Teaching quality and feedback", "Library and study spaces",
         "Campus food and housing", "Careers advice and placements", "Sports and social clubs",
         "Digital tools and access")
WORDS = ("Internationalisation", "Responsibility", "Accountability", "Communication", "Transformation")
LONGER = "Representative accommodation arrangements for international postgraduate students"
ONE_WORD = "Internationalisationalistically" * 2
COUNTED = ("one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten")
MONTHS = ("Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec")
MILLIONS = [1000000 * (k + 1) for k in range(5)]
MIXED = [3, -5, 2, -4, 1]

#: The cases ``ooxml-chart`` draws otherwise, and why. A test holds the list to be the whole of it.
SLANT = "names slanted by another angle than 45 degrees: PowerPoint's skip was not explained"
EDGE = "at the very width where PowerPoint changes: ours and its sums differ by under 0.07 pt a name"
NOT_FOLLOWED = {
    **{f"rm{turn}": SLANT for turn in (-30, 30, -10)},
    "rl-10": "a name slanted by 10 degrees may be 2 % longer than the plot is wide",
    **{name: EDGE for name in ("flip45-Arial-6", "flip90-Arial-6", "flip0-Verdana-9", "flip45-Verdana-9",
                               "flip90-Verdana-9", "flip45-Georgia-8", "flip90-Georgia-8", "sizeb-7")},
    **{f"legendr-side-{w}": "a legend at the right with one short name is 1 pt wider in ours" for w in (170, 190, 210)},
    "value-rot0": "how many numbers a value axis along the bottom has, not how they stand",
}
#: The cases whose texts or plot stand further than 1.4 pt from PowerPoint's.
STANDS_OFF = {"side-150": "the plot's top 3 pt lower, not explained", "sidel-150": "as side-150",
              "rows-17": "as side-150", "sizeb-24": "names of 24 pt down the side stand 1.7 pt lower"}


def regions(count: int) -> list[str]:
    return [f"Region {k + 1}" for k in range(count)]


def wide(count: int, step: float) -> float:
    """The width of a chart whose ``count`` names have ``step`` points each (Arial 10 values)."""
    return round(count * step + 31.7, 2)


def width(text: str, size: float = 10, face: str = "Arial") -> float:
    """``text``'s advance in one of the faces macOS has."""
    from fontTools.ttLib import TTFont

    font = _FACES.setdefault(face, TTFont(f"/System/Library/Fonts/Supplemental/{face}.ttf"))
    names, advances = font.getBestCmap(), font["hmtx"]
    return sum(advances[names[ord(c)]][0] for c in text) / font["head"].unitsPerEm * size


_FACES: dict = {}
#: Ascent and descent, ems.
LINES = {"Arial": 1.11719, "Verdana": 1.21534, "Times New Roman": 1.10742, "Georgia": 1.13623}


def cases() -> dict[str, dict]:
    out: dict[str, dict] = {}

    def add(name: str, names, w: float = 228, h: float = 185, **more) -> None:
        out[name] = {"names": list(names), "w": w, "h": h, **more}

    # the example of the team that asked, and the first look, in the deck's own face too
    for w, h in ((300, 160), (420, 300), (300, 240), (420, 160)):
        add(f"team-{w}-{h}", SEVEN, w, h)
        add(f"teamb-{w}-{h}", SEVEN, w, h, kind="bar")
    for w in (500, 600, 700, 800, 900):
        add(f"team-{w}", SEVEN, w, 160)
    for face in ("Aptos", "Arial"):
        for count in (6, 9, 12, 20, 30, 45, 60):
            add(f"{face}-{count}", regions(count), face=face)
        add(f"{face}-long", LONG, face=face)
        add(f"{face}-words", WORDS, face=face)
        add(f"{face}-side", LONG, kind="bar", face=face)
    # the room at which a word, two words, a line at 45 and at 90 degrees fit
    word = width("Accountability")
    for i in range(15):
        add(f"one-{i}", ["Accountability"] * 5, wide(5, word * (0.86 + i * 0.03)), 180)
    word = width("Region")
    for i in range(16):
        add(f"two-{i}", regions(6), wide(6, word * (0.86 + i * 0.04)), 180)
    for i in range(28):
        add(f"many-{i}", regions(20), wide(20, 11.5 * (0.4 + i * 0.05)), 180)
    for i in range(16):
        add(f"many14-{i}", regions(20), wide(20, 16.1 * (0.4 + i * 0.1)), 220, size=14)
    for i in range(12):
        add(f"n90-{i}", regions(20), wide(20, 10.95 + i * 0.05), 180)
        add(f"n45-{i}", regions(20), wide(20, 15.5 + i * 0.07), 180)
    for i in range(20):
        add(f"n16-{i}", regions(16), wide(16, 3.6 + i * 0.25), 150)
    for i in range(16):
        add(f"n7-{i}", regions(7), wide(7, 3.8 + i * 0.5), 150)
    for face, size, text in (("Arial", 10, "Accountability"), ("Verdana", 12, "Representative"),
                             ("Times New Roman", 9, "Internationalisation"), ("Georgia", 14, "Transformation")):
        word, high = width(text, size, face), LINES[face] * size
        for i, more in enumerate((-0.6, -0.4, -0.3, -0.2, -0.1, -0.05, 0, 0.05, 0.1, 0.2, 0.4)):
            add(f"flip0-{face}-{i}", [text] * 5, wide(5, word + more), 200, size=size, face=face)
            add(f"flip45-{face}-{i}", ["Mmmmm"] * 20, wide(20, high * 2**0.5 + more / 4), 200, size=size, face=face)
            add(f"flip90-{face}-{i}", ["Mmmmm"] * 20, wide(20, high + more / 4), 200, size=size, face=face)
    # which names' widths count
    for w in (100, 140, 180, 220, 260):
        add(f"numbers-{w}", [str(k + 1) for k in range(40)], w, 150)
    for w in (150, 200, 260, 320, 400, 500):
        add(f"months-{w}", MONTHS * 3, w, 150)
    for name, pair, step in (("a", ("1", "Mmmmmm"), 9.1), ("b", ("Mmmmmm", "1"), 9.1), ("c", ("1", "Mmmmm"), 10),
                             ("d", ("Mmmmm", "1"), 10), ("e", ("1", "Mmm"), 10), ("f", ("Mmm", "1"), 10)):
        add(f"shown-{name}", pair * 18, wide(36, step), 150)
    add("mixed-1", ("A", "Internationalisation", "C", "D") * 5, 300, 180)
    add("mixed-2", ("1", "Internationalisation") * 10, 350, 180)
    add("months12", ("January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
                     "November", "December"), 300, 160)
    # how many lines, and what is done where they pass half the chart's height
    for h in (100, 140, 180, 240, 320):
        add(f"lines-{h}", [" ".join(COUNTED)] * 4, wide(4, 30), h)
    for k in range(2, 11):
        add(f"words-{k}", [" ".join(COUNTED[:k])] * 4, wide(4, 30), 200)
    for w in (300, 360, 420, 500):
        for h in (80, 100, 120, 150, 200):
            add(f"tall-{w}-{h}", LONG, w, h)
    add("tall-110", LONG, 500, 110)
    add("tall-title", LONG, 500, 130, title=True)
    add("tall-legend", LONG, 500, 130, legend="b")
    # where a turned name is cut
    for h in (90, 120, 150, 180, 220, 280, 360, 480):
        for name, text in (("cut", LONGER), ("cutw", ONE_WORD)):
            add(f"{name}45-{h}", [text] * 5, wide(5, 30), h)
            add(f"{name}90-{h}", [text] * 8, wide(8, 13), h)
    for w in (100, 140, 240, 300, 420):
        add(f"narrow5-{w}", [ONE_WORD] * 5, w, 600)
        add(f"narrow2-{w}", [ONE_WORD] * 2, w, 600)
    for count in (3, 9):
        add(f"narrow{count}-182", [ONE_WORD] * count, 181.7, 600)
    for size in (7, 8, 12, 14, 18, 24):
        add(f"size45-{size}", [ONE_WORD] * 5, wide(5, size * 3), 260, size=size)
        add(f"size90-{size}", [ONE_WORD] * 8, wide(8, size * 1.3), 260, size=size)
        add(f"sizeb-{size}", (LONGER, "Cost", "Net promoter score"), 300, 260, size=size, kind="bar")
    for face in ("Verdana", "Georgia", "Times New Roman"):
        add(f"face45-{face}", [ONE_WORD] * 5, 190, 260, face=face)
        add(f"face90-{face}", [ONE_WORD] * 8, 150, 260, face=face)
        add(f"faceb-{face}", (LONGER, "Cost", "Net promoter score"), 300, 260, face=face, kind="bar")
    for legend in ("b", "t", "r", "l"):
        add(f"legend{legend}-45", [ONE_WORD] * 5, 240, 260, legend=legend)
        add(f"legend{legend}-long", [LONGER] * 5, 300, 200, legend=legend)
        add(f"legend{legend}-side", LONG, 300, 240, kind="bar", legend=legend)
    for w in (170, 190, 210):
        add(f"legendr-side-{w}", ("One", ONE_WORD, "Two"), w, 200, kind="bar", legend="r")
    add("title-45", [ONE_WORD] * 5, 220, 260, title=True)
    add("title-90", [ONE_WORD] * 8, wide(8, 13), 200, title=True)
    add("title-side", LONG, 300, 240, kind="bar", title=True)
    add("wide-45", ("Internationalisationalistically of the many", "Extraordinarily representational meetings held",
                    "Cost of all of the things and the other things"), 330, 200)
    # down the side
    for w in (150, 200, 250, 300, 400, 600):
        add(f"side-{w}", LONG, w, 240, kind="bar")
        add(f"sidel-{w}", (LONGER, "Cost", LONGER + " " + LONGER, "Internationalisationalistically" * 3, "One"), w, 240,
            kind="bar")
    for i in range(18):
        add(f"rows-{i}", [LONGER] * 4, 220, 60 + i * 12, kind="bar")
    for count in (8, 12, 16, 24):
        for h in (100, 150, 200):
            add(f"skip-{count}-{h}", regions(count), 250, h, kind="bar")
    for i in range(26):
        add(f"sk10-{i}", regions(10), 250, round(10 * (10.6 + i * 0.12) + 34.7, 1), kind="bar")
    for i in range(14):
        add(f"sk14-{i}", regions(10), 250, round(10 * (15.2 + i * 0.3) + 34.7, 1), kind="bar", size=14)
        add(f"skv-{i}", regions(10), 250, round(10 * (11.6 + i * 0.2) + 34.7, 1), kind="bar", face="Verdana")
    add("side-up", SEVEN, 300, 160, kind="bar", reversed=True)
    # a rotation or a skip of the axis' own
    for turn in (0, -90, 90, 45, -45, -30, 30, -60, -10):
        add(f"rl{turn}", LONG, rot=turn)
        add(f"rr{turn}", regions(12), rot=turn)
        add(f"rm{turn}", regions(30), rot=turn)
    for skip in (1, 2, 3):
        add(f"asked{skip}-12", regions(12), skip=skip)
        add(f"asked{skip}-30", regions(30), skip=skip)
        add(f"asked{skip}-12-level", regions(12), skip=skip, rot=0)
        add(f"asked{skip}-side", regions(12), 228, 120, skip=skip, kind="bar")
    add("asked1-long", LONG, skip=1)
    add("asked2-long", LONG, skip=2)
    add("asked1-long-level", LONG, skip=1, rot=0)
    add("asked1-side-long", [LONGER] * 8, 300, 120, skip=1, kind="bar")
    add("automatic-9", regions(9), rot=-1000)
    add("automatic-20", regions(20), rot=-1000)
    for h in (200, 300):
        add(f"rot90-{h}", [LONGER] * 4, 300, h, rot=-90)
    add("rot90-word", [ONE_WORD] * 4, 300, 200, rot=-90)
    add("rot0-long", [LONGER] * 6, 300, 200, rot=0)
    add("rot0-word", [ONE_WORD] * 6, 300, 200, rot=0)
    add("rot0-words", WORDS, rot=0)
    # points on the ticks, an axis over the plot, negative values
    for kind in ("line", "area"):
        for on_ticks in (False, True):
            for name, names in (("6", regions(6)), ("9", regions(9)), ("20", regions(20)), ("long", LONG)):
                add(f"{kind}-{'on' if on_ticks else 'between'}-{name}", names, kind=kind, on_ticks=on_ticks)
    for name, names in (("9", regions(9)), ("20", regions(20)), ("long", LONG), ("4", regions(4))):
        add(f"over-{name}", names, crosses="max")
        add(f"high-{name}", names, labels="high")
    add("negative-9", regions(9), values=[3, -5, 2, -4, 1, 3, 2, 1, -2])
    add("negative-long", LONG, values=MIXED)
    add("negative-low", LONG, values=MIXED, labels="low")
    add("negative-side", LONG, 250, 240, values=MIXED, kind="bar")
    add("negative-side-low", LONG, 250, 240, values=MIXED, kind="bar", labels="low")
    # a line break in a name; the numbers along the bottom
    add("break", ("First line\nsecond line", "Cost", "Time"), 228, 160)
    add("break-side", ("First line\nsecond line", "Cost", "Time"), 228, 160, kind="bar")
    for unit in (None, 250000, 500000, 1000000):
        add(f"value-{unit}", "ABCDE", 300, 160, values=MILLIONS, kind="bar", unit=unit)
    for turn in (0, -45, -90):
        add(f"value-rot{turn}", "ABCDE", 300, 160, values=MILLIONS, kind="bar", value_rot=turn)
    # the regimes together, as captured
    add("sk16", regions(16), 200, 100, kind="bar")
    add("r20", regions(20))
    return out


def axis(kind: str, own: int, other: int, side: str, spec: dict, size: float, turn, more: str = "", **own_spec) -> str:
    rotation = "" if turn is None else f' rot="{turn * 60000}" vert="horz"'
    text = (f'<c:txPr><a:bodyPr{rotation}/><a:p><a:pPr><a:defRPr sz="{round(size * 100)}"><a:latin typeface="{spec["face"]}"/>'
            '</a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>')
    return (f'<c:{kind}><c:axId val="{own}"/><c:scaling><c:orientation val="{own_spec["way"]}"/></c:scaling><c:delete val="0"/>'
            f'<c:axPos val="{side}"/><c:numFmt formatCode="General" sourceLinked="0"/><c:majorTickMark val="none"/>'
            f'<c:minorTickMark val="none"/><c:tickLblPos val="{own_spec["labels"]}"/>{shape(line("888888", 9525))}{text}'
            f'<c:crossAx val="{other}"/><c:crosses val="{own_spec["crosses"]}"/>{more}</c:{kind}>')


def chart(case: dict) -> str:
    """The chart part of ``case`` (``names_tests.rs`` makes the same one)."""
    spec = SPEC | case
    names, kind = spec["names"], spec["kind"]
    values = spec["values"] or [3 + (i * 7) % 5 for i in range(len(names))]
    lying, bars = kind == "bar", kind in ("bar", "col")
    look = shape(line("4472C4") if kind == "line" else fill("4472C4"))
    series = (f'<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:v>S</c:v></c:tx>{look}'
              + ('<c:invertIfNegative val="0"/>' if bars else "")
              + ('<c:marker><c:symbol val="none"/></c:marker>' if kind == "line" else "")
              + f'<c:cat>{literal("strLit", names)}</c:cat><c:val>{literal("numLit", values)}</c:val>'
              + ('<c:smooth val="0"/>' if kind == "line" else "") + "</c:ser>")
    ids = '<c:axId val="1"/><c:axId val="2"/>'
    if bars:
        plot = (f'<c:barChart><c:barDir val="{kind}"/><c:grouping val="clustered"/><c:varyColors val="0"/>{series}'
                f'<c:gapWidth val="60"/>{ids}</c:barChart>')
    else:
        marker = '<c:marker val="1"/>' if kind == "line" else ""
        plot = (f'<c:{kind}Chart><c:grouping val="standard"/><c:varyColors val="0"/>{series}{marker}{ids}'
                f"</c:{kind}Chart>")
    skip = f'<c:tickLblSkip val="{spec["skip"]}"/>' if spec["skip"] else ""
    unit = f'<c:majorUnit val="{spec["unit"]}"/>' if spec["unit"] else ""
    down = lying and not spec["reversed"]
    axes = (axis("catAx", 1, 2, "l" if lying else "b", spec, spec["size"], spec["rot"],
                 f'<c:auto val="0"/><c:lblOffset val="100"/>{skip}', way="maxMin" if down else "minMax",
                 labels=spec["labels"], crosses=spec["crosses"])
            + axis("valAx", 2, 1, "b" if lying else "l", spec, 10, spec["value_rot"],
                   f'<c:crossBetween val="{"midCat" if spec["on_ticks"] else "between"}"/>{unit}', way="minMax",
                   labels="nextTo", crosses="max" if down else "autoZero"))
    legend = (f'<c:legend><c:legendPos val="{spec["legend"]}"/><c:overlay val="0"/></c:legend>' if spec["legend"] else "")
    title = ('<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:pPr><a:defRPr sz="1400"/></a:pPr><a:r><a:rPr lang="en-US" sz="1400"/>'
             "<a:t>Title</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title>" if spec["title"] else "")
    return (f'{HEAD}<c:chartSpace xmlns:c="{C}" xmlns:a="{A}" xmlns:r="{R}"><c:roundedCorners val="0"/><c:chart>{title}'
            f'<c:autoTitleDeleted val="{int(not spec["title"])}"/><c:plotArea><c:layout/>{plot}{axes}</c:plotArea>{legend}'
            '<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart>'
            f'{shape(fill("FFFFFF"), NO_LINE)}</c:chartSpace>')


Frame = tuple[str, float, float, float, float]


def pages(every: dict[str, dict], slide: tuple[float, float] = SLIDE) -> list[list[Frame]]:
    """The cases laid out in rows on slides: ``(case, left, top, width, height)``."""
    out: list[list[Frame]] = [[]]
    x = y = GAP
    row = 0.0
    for name, case in every.items():
        w, h = (SPEC | case)["w"], (SPEC | case)["h"]
        if x + w + GAP > slide[0]:
            x, y, row = GAP, y + row + GAP, 0.0
        if y + h + GAP > slide[1]:
            out.append([])
            x = y = GAP
            row = 0.0
        out[-1].append((name, x, y, w, h))
        x, row = x + w + GAP, max(row, h)
    return out


def deck(every: dict[str, dict], frames: list[Frame], slide: tuple[float, float] = SLIDE) -> bytes:
    """One slide with ``frames``' charts, made as ``chart_point_markers_probe`` makes its own."""
    p.CASES = {name: chart(every[name]) for name, *_ in frames}
    p.FRAMES = [tuple(round(v * 12700) for v in box) for _, *box in frames]
    p.slides = lambda: [list(p.CASES)]
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(p.deck())) as made, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as sized:
        for item in made.infolist():
            data = made.read(item.filename)
            if item.filename == "ppt/presentation.xml":
                size = f'<p:sldSz cx="{slide[0] * 12700}" cy="{slide[1] * 12700}"/>'
                data = re.sub(rb"<p:sldSz [^>]*/>", size.encode(), data)
            sized.writestr(item, data)
    return out.getvalue()


def read(pdf: Path, frames: list[Frame], every: dict[str, dict], page: int = 0) -> dict[str, dict]:
    """Each case's plot and texts in ``pdf`` (see the module's text)."""
    import ctypes

    import pypdfium2 as pdfium
    import pypdfium2.raw as raw
    from chart_rules_probe import subpaths

    sheet = pdfium.PdfDocument(str(pdf))[page]
    height, words = sheet.get_height(), sheet.get_textpage()
    found = {name: ([], []) for name, *_ in frames}
    for thing in sheet.get_objects(max_depth=10):
        left, bottom, right, top = thing.get_bounds()
        x, y = (left + right) / 2, height - (top + bottom) / 2
        frame = next((f for f in frames if f[1] - 3 <= x <= f[1] + f[3] + 3 and f[2] - 3 <= y <= f[2] + f[4] + 3), None)
        if frame is None:
            continue
        name, x0, y0, *_ = frame
        lines, texts = found[name]
        if thing.type == raw.FPDF_PAGEOBJ_TEXT:
            size = raw.FPDFTextObj_GetText(thing.raw, words.raw, None, 0)
            buffer = ctypes.create_string_buffer(size * 2)
            raw.FPDFTextObj_GetText(thing.raw, words.raw, ctypes.cast(buffer, ctypes.POINTER(ctypes.c_ushort)), size)
            text = buffer.raw.decode("utf-16-le", "replace").rstrip("\0").strip()
            m = raw.FS_MATRIX()
            raw.FPDFPageObj_GetMatrix(thing.raw, m)
            if text:
                texts.append([text, round(math.degrees(math.atan2(m.b, m.a))), round(m.e - x0, 2),
                              round(height - m.f - y0, 2)])
        elif thing.type == raw.FPDF_PAGEOBJ_PATH:
            stroked, mode = ctypes.c_int(), ctypes.c_int()
            raw.FPDFPath_GetDrawMode(thing.raw, mode, stroked)
            if stroked.value:
                lines.extend([bx - x0, by - y0, bx - x0 + bw, by - y0 + bh] for bx, by, bw, bh in subpaths(thing, height))
    out = {}
    for name, (lines, texts) in found.items():
        spec = SPEC | every[name]
        up = max((b for b in lines if b[2] - b[0] < 0.3), key=lambda b: b[3] - b[1])
        along = max((b for b in lines if b[3] - b[1] < 0.3), key=lambda b: b[2] - b[0])
        lying = spec["kind"] == "bar"
        plot = [along[0], up[1], along[2], up[3]]

        def number(text) -> bool:  # a value axis' own
            if not re.fullmatch(r"-?\d+", text[0]):
                return False
            if lying:
                return spec["value_rot"] is None and text[3] > plot[3] + 3
            return text[1] == 0 and text[2] < plot[0] - 2 and plot[1] - 9 < text[3] < plot[3] + 9

        kept = [t for t in texts if not number(t) and t[0] not in ("S", "Title") and "CONTRACT" not in t[0]
                and t[0] != "LAYOUT"]
        out[name] = {"spec": every[name], "plot": [round(v, 1) for v in plot], "texts": kept}
    return out


def written(head: dict, found: dict[str, dict]) -> str:
    """The observation's text: a case a line."""
    rows = ",\n".join(f"  {json.dumps(name)}: {json.dumps(case, ensure_ascii=False)}" for name, case in found.items())
    return json.dumps(head, indent=1)[:-2] + ',\n "cases": {\n' + rows + "\n }\n}\n"


def main() -> int:
    import plistlib

    every = cases()
    found: dict[str, dict] = {}
    captures = []
    with p.oracle.session() as ppt:
        ppt.launch()
        for number, frames in enumerate(pages(every), 1):
            data = deck(every, frames)
            made = ppt.export_pdf(data, name=f"{NAME}-{number}", timeout=400)
            if not made:
                print(number, made.outcome, made.detail)
                return 1
            found |= read(made.path, frames, every)
        shown = {name: every[name] for name in SHOWN}
        for number, frames in enumerate(pages(shown, (720, 405)), 1):
            made = ppt.capture_window(p.SHOW, deck(shown, frames, (720, 405)), name=f"{NAME}-shown-{number}", args=["1"])
            print(number, made.outcome, made.detail, made.path)
            if made:
                captures.append(made.path.name)
    version = plistlib.loads(Path("/Applications/Microsoft PowerPoint.app/Contents/Info.plist").read_bytes())
    head = {"_about": " ".join(__doc__.split("\n\n")[0].split()) + f" Generated by probes/{Path(__file__).name}.",
            "observation": OBSERVATION, "powerpoint": version["CFBundleShortVersionString"], "platform": "macOS",
            "locale": "en_US", "date": date.today().isoformat(), "captures": captures, "spec": SPEC}
    text = written(head | {"not_followed": NOT_FOLLOWED, "stands_off": STANDS_OFF}, found)
    (p.OBSERVATIONS / f"{NAME}.json").write_text(text)
    print(len(found), "cases")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
