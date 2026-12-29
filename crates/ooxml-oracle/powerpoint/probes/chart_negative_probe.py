#!/usr/bin/env python3
"""How does PowerPoint draw a chart's negative values: which bars it fills white, where the names
stand when the axis lies above the bars, and where a value's label stands against its bar?

A case (``cases``) is what differs from ``SPEC``. ``look`` is a key of ``LOOKS``, ``inv`` the series'
``c:invertIfNegative`` (``None``: not in the file, ``""``: without a ``val``), ``points`` a data point's
``c:dPt`` by its index (its own ``c:invertIfNegative`` and look), ``app`` the application and the
``AppVersion`` the deck's ``docProps/app.xml`` states, ``axes`` what the axes leave out (``no-ticks``,
``no-line``), ``size`` the values' labels' size. Six charts stand on a slide. PowerPoint (en_US) draws
them through the oracle Session; every slide's window at 100 % is captured, the reference, and the
PDF, which agrees with it, gives the places, in points from the chart's left top: ``axis`` the values'
axis line, ``cross`` the names' one, ``texts`` each text's middle and baseline, ``fills`` and ``lines``
what is painted beside them (a line's width before its box). The cases ``kept-*`` were made by ``kept``
after the rule was stated, to test it.

    <a python with pypdfium2> crates/ooxml-oracle/powerpoint/probes/chart_negative_probe.py
"""

from __future__ import annotations

import ctypes
import io
import json
import plistlib
import random
import re
import struct
import sys
import zipfile
import zlib
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import chart_point_markers_probe as p  # noqa: E402
from chart_point_markers_probe import A, C, HEAD, NO_LINE, R, fill, line, literal, shape  # noqa: E402

NAME = "chart-negative"
OBSERVATION = "chart-negative-2026-12-28"
SPEC = {"kind": "col", "series": [[30, -20, 10, -8]], "look": "bare", "inv": 0, "points": {}, "ext": None, "vary": 0, "label": None,
        "side": "nextTo", "crosses": "autoZero", "reversed": False, "min": None, "max": None, "legend": False, "app": None,
        "names": ["A", "B", "C", "D"], "unit": None, "category": 0, "second": None, "beside": None, "axes": None, "size": 800}
#: Labels that stand off the rule by more than the others, not explained and not fitted.
OPEN = {"kept-3": "every label 1.7 pt left of where the rule has it", "small-bar-1": "the longer bar's label 1.6 pt off"}
KINDS = {"col": ("bar", "clustered"), "bar": ("bar", "clustered"), "colStacked": ("bar", "stacked"), "barStacked": ("bar", "stacked"),
         "line": ("line", "standard"), "area": ("area", "standard"), "col3D": ("bar3D", "clustered"), "bar3D": ("bar3D", "clustered"),
         "bubble": ("bubble", None)}
LYING = ("bar", "barStacked", "bar3D")
COLOURS = ("4472C4", "ED7D31", "A5A5A5")
AXIS, CROSS = "0000FF", "00AA00"
GRADIENT = ('<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFF00"/></a:gs></a:gsLst>'
            '<a:lin ang="5400000"/></a:gradFill>')
PATTERN = '<a:pattFill prst="wdUpDiag"><a:fgClr><a:srgbClr val="FF0000"/></a:fgClr><a:bgClr><a:srgbClr val="FFFF00"/></a:bgClr></a:pattFill>'
RED = line("DA291C", 19050)
#: The words of the slide itself.
SLIDES = ("LAYOUT", "MASTER", "CONTRACT", "MASTER CONTRACT", "LAYOUT CONTRACT")
#: A series' ``c:spPr``; ``bare`` states no line, ``auto`` nothing.
LOOKS = {"bare": lambda c: shape(fill(c)), "no-line": lambda c: shape(fill(c), NO_LINE), "lined": lambda c: shape(fill(c), RED),
         "auto": lambda c: "", "only-line": lambda c: shape(RED), "no-fill": lambda c: shape("<a:noFill/>", RED), "nothing": lambda c: shape("<a:noFill/>"),
         "gradient": lambda c: shape(GRADIENT), "pattern-lined": lambda c: shape(PATTERN, RED), "pattern": lambda c: shape(PATTERN), "clear": lambda c: shape(fill(c).replace('"/></a:s', '"><a:alpha val="50000"/></a:srgbClr></a:s')),
         "picture": lambda c: shape('<a:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>'),
         "gradient-across": lambda c: shape(GRADIENT.replace("5400000", "0")), "gradient-slant": lambda c: shape(GRADIENT.replace("5400000", "2700000")),
         "gradient-path": lambda c: shape(GRADIENT.replace('<a:lin ang="5400000"/>', '<a:path path="circle"><a:fillToRect l="100000" t="100000"/></a:path>')),
         "wide": lambda c: shape(fill(c), '<a:ln w="38100"/>')}


#: Who may have written a file: ``no-part`` has no ``docProps/app.xml``.
WROTE = ("no-part", "pptx-glimpse|12.0000", "Microsoft|12.0000", "Microsoft Office PowerPoint|11.0000", "Microsoft Office PowerPoint|12.0000",
         "Microsoft Office PowerPoint|14.0000", "Microsoft Office PowerPoint|16.0000", "Microsoft Office Word|12.0000", "Microsoft Excel|12.0000",
         "Microsoft Macintosh PowerPoint|12.0000", "Microsoft Office PowerPoint|", "LibreOffice|12.0000", "Microsoft Macintosh Word|12.0000")

#: The looks a case names, not asked with everything.
LATER = ("picture", "gradient-across", "gradient-slant", "gradient-path", "pattern-lined")


def cases() -> dict[str, dict]:
    out: dict[str, dict] = {}
    # which bars are white: the series' own word, a point's, the look, the kind of chart
    for inv in (None, "", 0, 1):
        for look in (look for look in LOOKS if look not in LATER):
            out[f"fill-{look}-{inv}"] = {"look": look, "inv": inv}
        out |= {f"fill-{kind}-{inv}": {"kind": kind, "inv": inv} for kind in KINDS if kind not in ("col", "line", "area")}
        out |= {f"legend-{inv}": {"inv": inv, "legend": True}, f"legend-neg-{inv}": {"inv": inv, "legend": True, "series": [[-30, -20, -10, -8]]},
                f"vary-{inv}": {"inv": inv, "vary": 1, "look": "auto"}, f"vary-legend-{inv}": {"inv": inv, "vary": 1, "look": "auto", "legend": True},
                f"two-{inv}": {"inv": inv, "series": [[30, -20, 10, -8], [-5, 12, -9, 4]]}}
        for own in (None, 0, 1):
            for look in ("own", None):
                out[f"point-{inv}-{own}-{look or 'same'}"] = {"inv": inv, "points": {"1": [own, look], "0": [own, look]}}
        for ext in ("solid", "no-colour"):
            out[f"ext-{ext}-{inv}"] = {"inv": inv, "ext": ext}
        for app in ("pptx-glimpse|12.0000", "pptx-glimpse|14.0000", "pptx-glimpse|16.0000", "Microsoft Office PowerPoint|12.0000", "Microsoft Office PowerPoint|16.0000"):
            out[f"app-{app}-{inv}"] = {"inv": inv, "app": app}
    # where the names stand
    for kind in ("col", "bar", "line"):
        for data, values in (("neg", [-30, -20, -10, -8]), ("both", [30, -20, 10, -8]), ("pos", [30, 20, 10, 8])):
            for side in ("nextTo", "low", "high", None):
                for crosses in ("autoZero", "min", "max") if kind != "line" else ("autoZero",):
                    for way in (False, True):
                        out[f"names-{kind}-{data}-{side}-{crosses}-{int(way)}"] = {"kind": kind, "series": [values], "side": side, "crosses": crosses, "reversed": way}
    for kind in ("col", "bar"):
        for crosses in (-40, -15, 0, 15, 40, 60, -60):
            for way in (False, True):
                out[f"at-{kind}-{crosses}-{int(way)}"] = {"kind": kind, "crosses": crosses, "reversed": way, "min": -40, "max": 40}
        out |= {f"far-{kind}": {"kind": kind, "series": [[-95, -90]]}, f"end-{kind}": {"kind": kind, "series": [[-30, -20]], "max": -10},
                f"end-{kind}-1": {"kind": kind, "series": [[-30, -20]], "max": -10, "reversed": True}}
    # where the labels stand
    for kind in ("col", "bar", "colStacked", "barStacked", "col3D", "bar3D", "line", "area"):
        many = [[30, -20, 10, -8], [12, -9, -6, 7]] if kind.endswith("Stacked") else [[30, -20, 10, -8]]
        places = ("t", "b", "l", "r", "ctr") if kind == "line" else (None,) if kind.endswith("3D") or kind == "area" else ("ctr", "inEnd", "inBase", "outEnd")
        for place in places[:3] if kind.endswith("Stacked") else places:
            for way in (False, True):
                for crosses in ("autoZero", "min"):
                    out[f"label-{kind}-{place}-{int(way)}-{crosses}"] = {"kind": kind, "series": many, "label": place or "", "reversed": way, "crosses": crosses}
    # labels past the plot's end
    for kind in ("col", "bar"):
        for way in (False, True):
            out |= {f"room-{kind}-neg-{int(way)}": {"kind": kind, "series": [[-90, -20]], "min": -90, "label": "outEnd", "reversed": way},
                    f"room-{kind}-neg-low-{int(way)}": {"kind": kind, "series": [[-90, -20]], "min": -90, "label": "outEnd", "side": "low", "reversed": way},
                    f"room-{kind}-pos-{int(way)}": {"kind": kind, "series": [[90, 20]], "max": 90, "label": "outEnd", "reversed": way},
                    f"room-{kind}-both-{int(way)}": {"kind": kind, "series": [[60, -60]], "min": -60, "max": 60, "label": "outEnd", "reversed": way},
                    f"small-{kind}-{int(way)}": {"kind": kind, "series": [[-90, -1]], "label": "inEnd", "reversed": way},
                    f"small-base-{kind}-{int(way)}": {"kind": kind, "series": [[-90, -1]], "label": "inBase", "reversed": way}}
    # names that wrap or turn over or under the bars
    long = ["Delivery on time", "Net promoter score", "Employee engagement", "Costs"]
    for data, values in (("neg", [-30, -20, -10, -8]), ("both", [30, -20, 10, -8])):
        for way in (False, True):
            out |= {f"long-{data}-{int(way)}": {"series": [values], "names": long, "reversed": way},
                    f"turned-{data}-{int(way)}": {"series": [values * 3], "names": [f"Region {i}" for i in range(1, 13)], "reversed": way}}
    # added when the first answers were read: which way a bar runs or its value's sign; the applications that count as Office 2007;
    # a crossing close to the plot's end; names of several lines over the plot; a label of two lines; a second pair of axes
    for inv in (0, 1):
        for crosses in ("min", "max", 15, -15):
            for kind in ("col", "bar", "colStacked"):
                out[f"way-{kind}-{crosses}-{inv}"] = {"kind": kind, "inv": inv, "crosses": crosses, "min": -40, "max": 40, "label": "ctr"}
    for app in ("Microsoft Macintosh Excel", "Microsoft Office Excel", "Microsoft Office Other", "Microsoft Macintosh Other", "Microsoft Other", "Microsoft Word",
                "Microsoft PowerPoint", "Microsoft Office", "microsoft office powerpoint", "Office"):
        out[f"app-{app}"] = {"inv": None, "app": f"{app}|12.0000"}
    for version in ("12.0", "12.0001", "9.0000", "13.0000", "15.0000"):
        out[f"app-{version}"] = {"inv": None, "app": f"Microsoft Office PowerPoint|{version}"}
    for inv in (None, 1):
        for own in (None, 1):
            out[f"app-point-{inv}-{own}"] = {"inv": inv, "points": {"1": [own, "own"]}, "app": "Microsoft Office PowerPoint|12.0000"}
    # the other defaults that depend on who wrote the file: tick marks not said, and the axes' line neither
    for app in WROTE:
        out[f"wrote-{app}"] = {"inv": None, "app": app}
        out |= {f"wrote-{app}-{axes}": {"app": app, "axes": axes} for axes in ("no-ticks", "no-line")}
    for kind in ("col", "bar"):
        for low in (-1, -2, -4, -6):
            for way in (False, True):
                out[f"near-{kind}-{low}-{int(way)}"] = {"kind": kind, "series": [[30, low]], "min": low, "max": 40, "unit": 10, "reversed": way}
    for data, values in (("neg", [-30, -20, -10, -8]), ("both", [30, -20, 10, -8])):
        out |= {f"wrapped-{data}-max": {"series": [values], "names": long, "crosses": "max"}, f"wrapped-{data}-high": {"series": [values], "names": long, "side": "high"},
                f"wrapped-{data}-min-1": {"series": [values], "names": long, "crosses": "min", "reversed": True}}
    for kind in ("col", "bar"):
        for place in ("outEnd", "inEnd", "inBase", "ctr"):
            out[f"lines-{kind}-{place}"] = {"kind": kind, "label": place, "category": 1, "series": [[60, -60, 30, -30]]}
        out[f"label-{kind}--0-autoZero"] = {"kind": kind, "label": ""}
    for kind in ("col", "bar"):  # (a label by the end of a bar shorter than it)
        for sign in (-1, 1):
            for place in ("inEnd", "inBase"):
                out[f"short-{kind}-{place}-{sign}"] = {"kind": kind, "label": place, "min": -40, "max": 40, "series": [[sign * v for v in (1, 3, 5, 6)], [sign * v for v in (7, 8, 9, 12)]]}
    for second in ("line", "col"):
        for data, values in (("neg", [-9, -8, -6, -4]), ("both", [9, -8, 6, -4])):
            out[f"second-{second}-{data}"] = {"series": [[-30, -20, -10, -8]], "second": second, "beside": values, "inv": 1, "label": "outEnd" if second == "col" else None}
    for inv in (0, 1):
        out |= {f"fill-picture-{inv}": {"look": "picture", "inv": inv}, f"legend-look-{inv}": {"look": "gradient", "inv": inv, "legend": True}}
    for look in LATER[1:4]:
        out |= {f"fill-{look}-{kind}-{inv}": {"look": look, "kind": kind, "inv": inv} for kind in ("col", "bar") for inv in (0, 1)}
    out |= {f"fill-gradient-bar-{inv}": {"look": "gradient", "kind": "bar", "inv": inv} for inv in (0, 1)}
    out |= {f"fill-pattern-lined-{inv}": {"look": "pattern-lined", "inv": inv} for inv in (0, 1)}
    for kind in ("col", "bar"):  # (larger labels, held at the foot and at the chart's edges)
        for way in (False, True):
            for place in ("outEnd", "inEnd", "ctr"):
                out[f"large-{kind}-{place}-{int(way)}"] = {"kind": kind, "series": [[60, -60, 4, -4]], "min": -60, "max": 60, "label": place, "reversed": way, "size": 1600}
            out[f"short-ctr-{kind}-{int(way)}"] = {"kind": kind, "series": [[3, -3, 7, -7]], "min": -40, "max": 40, "label": "ctr", "reversed": way}
    for kind in ("col", "bar", "line", "area"):  # (a crossing the file states, all values over nought)
        for at in (15, 25):
            for way in (False, True):
                out[f"stated-{kind}-{at}-{int(way)}"] = {"kind": kind, "series": [[30, 20, 10, 18]], "crosses": at, "reversed": way}
    return out


def kept(count: int = 60) -> dict[str, dict]:
    """Charts made by chance, the same every time."""
    chance, out = random.Random(2812), {}
    for number in range(count):
        kind = chance.choice(("col", "col", "bar", "bar", "colStacked", "barStacked", "line"))
        values = [[chance.choice((-1, -1, 1)) * chance.randint(2, 60) for _ in range(chance.randint(2, 5))]]
        if kind.endswith("Stacked"):
            values.append([chance.choice((-1, 1)) * chance.randint(5, 40) for _ in values[0]])
        places = ("t", "b", "l", "r", "ctr") if kind == "line" else ("ctr", "inEnd", "inBase", "outEnd")[:3 if kind.endswith("Stacked") else 4]
        out[f"kept-{number}"] = {
            "kind": kind, "series": values, "inv": chance.choice((None, 0, 1)), "look": chance.choice(("bare", "no-line", "lined", "auto")),
            "side": chance.choice(("nextTo", "nextTo", "low", "high")), "crosses": chance.choice(("autoZero", "autoZero", "min", "max", chance.randint(-30, 30))),
            "reversed": chance.random() < 0.35, "label": chance.choice((None, *places, *places)), "app": chance.choice((None, "Microsoft Office PowerPoint|12.0000", "Microsoft Office PowerPoint|16.0000"))}
    return out


def point(index: str, own: list) -> str:
    inverted, look = own
    said = "" if inverted is None else f'<c:invertIfNegative val="{inverted}"/>'
    return f'<c:dPt><c:idx val="{index}"/>{said}<c:bubble3D val="0"/>{shape(fill("7030A0")) if look else ""}</c:dPt>'


def series(spec: dict, i: int, values: list) -> str:
    kind = spec["kind"]
    said = {None: "", "": "<c:invertIfNegative/>"}.get(spec["inv"], f'<c:invertIfNegative val="{spec["inv"]}"/>')
    look, points, end = LOOKS[spec["look"]](COLOURS[i]), "".join(point(n, own) for n, own in sorted(spec["points"].items())), ""
    if kind in ("line", "area"):
        said, look = "", shape(line(COLOURS[i])) if kind == "line" else shape(fill(COLOURS[i]))
    label = ""
    if spec["label"] is not None:
        label = p.labels(spec["label"] or None).replace("<c:dLbls>", '<c:dLbls><c:numFmt formatCode="0&quot;v&quot;" sourceLinked="0"/>')
        label = label.replace('sz="1000"/>', f'sz="{spec["size"]}"><a:latin typeface="Arial"/></a:defRPr>').replace('CatName val="0"', f'CatName val="{spec["category"]}"')
    data = f'<c:cat>{literal("strLit", spec["names"][:len(values)])}</c:cat><c:val>{literal("numLit", values)}</c:val>'
    if kind == "bubble":
        data = (f'<c:xVal>{literal("numLit", range(1, len(values) + 1))}</c:xVal><c:yVal>{literal("numLit", [5] * len(values))}</c:yVal>'
                f'<c:bubbleSize>{literal("numLit", values)}</c:bubbleSize><c:bubble3D val="0"/>')
    if spec["ext"]:
        colour = f'<c14:spPr xmlns:c14="http://schemas.microsoft.com/office/drawing/2007/8/2/chart">{fill("00B050")}</c14:spPr>' if spec["ext"] == "solid" else ""
        end = ('<c:extLst><c:ext uri="{6F2FDCE9-48DA-4B69-8628-5D25D57E5C99}" xmlns:c14="http://schemas.microsoft.com/office/drawing/2007/8/2/chart">'
               f"<c14:invertSolidFillFmt>{colour}</c14:invertSolidFillFmt></c:ext></c:extLst>")
    mark = '<c:marker><c:symbol val="none"/></c:marker>' if kind == "line" else ""
    straight = '<c:smooth val="0"/>' if kind == "line" else ""
    return f'<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx><c:v>S{i}</c:v></c:tx>{look}{said}{mark}{points}{label}{data}{straight}{end}</c:ser>'


TEXT = ('<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="800"><a:latin typeface="Arial"/></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>')


def square(side: int = 48) -> bytes:
    """A PNG of four squares: red and green over blue and yellow."""
    def chunk(tag: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    rows = [b"\0" + left * (side // 2) + right * (side // 2) for left, right in ((b"\xff\0\0", b"\0\xff\0"), (b"\0\0\xff", b"\xff\xff\0"))]
    body = b"".join(row * (side // 2) for row in rows)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", side, side, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(body))
            + chunk(b"IEND", b""))


PICTURE_LINK = (f'{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}/image" '
                'Target="../media/square.png"/></Relationships>')


def ids(first: int, tag: str) -> str:
    return f'<c:axId val="{first}"/><c:axId val="{first + 1}"/>' + ('<c:axId val="0"/>' if tag == "bar3D" else "")


def second(spec: dict) -> str:
    """The series ``beside`` as a line or as narrow columns, on the axes 3 and 4."""
    own = spec | {"kind": spec["second"]}
    if spec["second"] == "line":
        return f'<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{series(own, 1, spec["beside"])}<c:marker val="1"/>{ids(3, "line")}</c:lineChart>'
    return (f'<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>{series(own, 1, spec["beside"])}<c:gapWidth val="300"/>'
            f'{ids(3, "bar")}</c:barChart>')


def chart(case: dict) -> str:
    """The chart part of ``case`` (``negative_tests.rs`` makes the same one)."""
    spec = SPEC | case
    kind, lying = spec["kind"], spec["kind"] in LYING
    tag, grouping = KINDS[kind]
    before = (f'<c:barDir val="{"bar" if lying else "col"}"/>' if tag.startswith("bar") else "") + (f'<c:grouping val="{grouping}"/>' if grouping else "")
    after = '<c:gapWidth val="100"/>' if tag.startswith("bar") else '<c:showNegBubbles val="1"/>' if tag == "bubble" else ""
    after += '<c:overlap val="100"/>' if tag == "bar" and grouping == "stacked" else ""
    body = "".join(series(spec, i, values) for i, values in enumerate(spec["series"]))
    crosses = f'<c:crosses val="{spec["crosses"]}"/>' if isinstance(spec["crosses"], str) else f'<c:crossesAt val="{spec["crosses"]}"/>'
    side = "" if spec["side"] is None else f'<c:tickLblPos val="{spec["side"]}"/>'
    ends = "".join(f'<c:{end} val="{spec[end]}"/>' for end in ("max", "min") if spec[end] is not None)
    unit = "" if spec["unit"] is None else f'<c:majorUnit val="{spec["unit"]}"/>'
    names, own = ("valAx", "") if kind == "bubble" else ("catAx", '<c:auto val="0"/>')
    axes = (f'<c:{names}><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{"l" if lying else "b"}"/>'
            f'<c:numFmt formatCode="General" sourceLinked="0"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/>{side}{shape(line(CROSS, 6350))}{TEXT}'
            f'<c:crossAx val="2"/>{crosses}{own}</c:{names}>'
            f'<c:valAx><c:axId val="2"/><c:scaling><c:orientation val="{"maxMin" if spec["reversed"] else "minMax"}"/>{ends}</c:scaling><c:delete val="0"/>'
            f'<c:axPos val="{"b" if lying else "l"}"/><c:numFmt formatCode="General" sourceLinked="0"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/>'
            f'<c:tickLblPos val="nextTo"/>{shape(line(AXIS, 6350))}{TEXT}<c:crossAx val="1"/><c:crosses val="min"/><c:crossBetween val="between"/>{unit}</c:valAx>')
    plots = f'<c:{tag}Chart>{before}<c:varyColors val="{spec["vary"]}"/>{body}{after}{ids(1, tag)}</c:{tag}Chart>'
    if spec["second"]:  # (on axes of its own, its names not shown, its numbers at the right)
        plots += second(spec)
        axes += (f'<c:catAx><c:axId val="3"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="1"/><c:axPos val="b"/><c:majorTickMark val="none"/>'
                 f'<c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="4"/><c:crosses val="autoZero"/></c:catAx><c:valAx><c:axId val="4"/>'
                 f'<c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="r"/><c:numFmt formatCode="General" sourceLinked="0"/>'
                 f'<c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/>{shape(line("D9D9D9", 6350))}{TEXT}<c:crossAx val="3"/>'
                 '<c:crosses val="max"/><c:crossBetween val="between"/></c:valAx>')
    if spec["axes"]:
        axes = axes.replace('<c:majorTickMark val="none"/><c:minorTickMark val="none"/>', "")
    if spec["axes"] == "no-line":
        axes = axes.replace(shape(line(CROSS, 6350)), "").replace(shape(line(AXIS, 6350)), "")
    view = '<c:view3D><c:rotX val="15"/><c:rotY val="20"/><c:rAngAx val="1"/></c:view3D>' if tag == "bar3D" else ""
    at = "r" if spec["legend"] is True else spec["legend"]
    legend = f'<c:legend><c:legendPos val="{at}"/><c:overlay val="0"/>{TEXT}</c:legend>' if at else ""
    return (f'{HEAD}<c:chartSpace xmlns:c="{C}" xmlns:a="{A}" xmlns:r="{R}"><c:roundedCorners val="0"/><c:chart><c:autoTitleDeleted val="1"/>{view}'
            f'<c:plotArea><c:layout/>{plots}{axes}</c:plotArea>{legend}'
            f'<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart>{shape(fill("FFFFFF"), NO_LINE)}</c:chartSpace>')


def deck(every: dict[str, dict], names: list[str], app: str | None) -> bytes:
    """The deck of the cases ``names``, written by the application ``app``."""
    p.CASES = {name: chart(every[name]) for name in names}
    pictures = any("r:embed" in made for made in p.CASES.values())
    return p.deck() if app is None and not pictures else written_by(p.deck(), app, pictures)


def written_by(data: bytes, app: str | None, pictures: bool = False) -> bytes:
    """The file ``data`` as ``app`` would have written it, its picture put in where a chart shows one."""
    out, (name, version) = io.BytesIO(), app.split("|") if app and "|" in app else (None, None)
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for item in source.infolist():
            part = source.read(item.filename)
            if item.filename == "docProps/app.xml" and app == "no-part":
                continue
            if app == "no-part" and item.filename in ("[Content_Types].xml", "_rels/.rels"):
                part = re.sub(rb"<(Override|Relationship) [^>]*docProps/app\.xml[^>]*/>", b"", part)
            if item.filename == "docProps/app.xml" and name:
                part = re.sub(rb"<AppVersion>.*?</AppVersion>", b"", part)
                part = re.sub(rb"<Application>.*?</Application>", f"<Application>{name}</Application>".encode(), part)
                part = part.replace(b"</Properties>", (f"<AppVersion>{version}</AppVersion>" if version else "").encode() + b"</Properties>")
            if item.filename == "[Content_Types].xml" and pictures and b'Extension="png"' not in part:
                part = part.replace(b"<Override", b'<Default Extension="png" ContentType="image/png"/><Override', 1)
            made.writestr(item, part)
            if pictures and b'r:embed="rId1"' in part and item.filename.startswith("ppt/charts/"):
                made.writestr(item.filename.replace("charts/", "charts/_rels/") + ".rels", PICTURE_LINK)
                if "ppt/media/square.png" not in made.namelist():
                    made.writestr("ppt/media/square.png", square())
    return out.getvalue()


def decks(every: dict[str, dict], size: int = 60):
    """Each deck's names and application."""
    for app in dict.fromkeys((SPEC | case)["app"] for case in every.values()):
        names = [name for name, case in every.items() if (SPEC | case)["app"] == app]
        yield from ((names[i:i + size], app) for i in range(0, len(names), size))


def read(pdf: Path) -> dict[str, dict]:
    """What the pages of ``pdf`` show of each case of ``p.CASES``."""
    import pypdfium2 as pdfium
    import pypdfium2.raw as raw

    def colour(get, thing) -> str:
        channels = [ctypes.c_uint() for _ in range(4)]
        get(thing.raw, *channels)
        return "%02X%02X%02X" % tuple(c.value for c in channels[:3])

    found: dict[str, dict] = {name: {"axis": None, "cross": None, "texts": [], "fills": [], "lines": []} for name in p.CASES}
    for page, names in zip(pdfium.PdfDocument(str(pdf)), p.slides()):
        height, words = page.get_height(), page.get_textpage()
        for thing in page.get_objects(max_depth=10):
            left, bottom, right, top = thing.get_bounds()
            at = next((i for i, (x, y, w, h) in enumerate(p.FRAMES[:len(names)]) if x / 12700 - 1 <= (left + right) / 2 <= (x + w) / 12700 + 1
                       and y / 12700 - 10 <= height - (top + bottom) / 2 <= (y + h) / 12700 + 5), None)
            if at is None or right - left > 300:
                continue
            x, y = p.FRAMES[at][0] / 12700, p.FRAMES[at][1] / 12700
            box, case = [round(v, 1) for v in (left - x, height - top - y, right - x, height - bottom - y)], found[names[at]]
            if thing.type == raw.FPDF_PAGEOBJ_TEXT:
                size = raw.FPDFTextObj_GetText(thing.raw, words.raw, None, 0)
                buffer = ctypes.create_string_buffer(size * 2)
                raw.FPDFTextObj_GetText(thing.raw, words.raw, ctypes.cast(buffer, ctypes.POINTER(ctypes.c_ushort)), size)
                text = buffer.raw.decode("utf-16-le", "replace").rstrip("\0")
                if text.strip() and text.strip() not in SLIDES:
                    case["texts"].append([text, box[0], box[2], round(height - thing.get_matrix().f - y, 1)])
            elif thing.type == raw.FPDF_PAGEOBJ_PATH:
                mode, stroked, width = ctypes.c_int(), ctypes.c_int(), ctypes.c_float()
                raw.FPDFPath_GetDrawMode(thing.raw, mode, stroked)
                raw.FPDFPageObj_GetStrokeWidth(thing.raw, width)
                plain = box[2] - box[0] > 100 and box[3] - box[1] > 100 and colour(raw.FPDFPageObj_GetFillColor, thing) == "FFFFFF"
                if mode.value and not plain:  # (the chart's and the plot's own white)
                    case["fills"].append([colour(raw.FPDFPageObj_GetFillColor, thing), *box])
                if stroked.value:
                    own = colour(raw.FPDFPageObj_GetStrokeColor, thing)
                    if own in (AXIS, CROSS) and max(box[2] - box[0], box[3] - box[1]) < 9:
                        case.setdefault("marks", []).append(box)
                    elif own in (AXIS, CROSS):
                        case["axis" if own == AXIS else "cross"] = box
                    else:
                        case["lines"].append([own, round(width.value * thing.get_matrix().a, 2), *box])
            else:
                case["fills"].append([f"type {thing.type}", *box])
    for case in found.values():
        case["texts"] = joined(case["texts"])
    return found


def joined(texts: list[list]) -> list[list]:
    """Each text with its middle and baseline; a page's pieces beside each other are one."""
    whole: list[list] = []
    for text, left, right, y in sorted(texts, key=lambda t: t[1]):
        near = next((n for n in whole if abs(n[3] - y) < 0.3 and -1 < left - n[2] < 2.5), None)
        if near is None:
            whole.append([text, left, right, y])
        else:
            near[0], near[2] = near[0] + text, right
    return [[text.strip(), round((left + right) / 2, 1), y] for text, left, right, y in whole]


def measured(ppt, every: dict[str, dict], show: bool = True) -> tuple[dict[str, dict], list[str]]:
    """What PowerPoint shows of ``every`` case, and the captures' names."""
    found, captures = {}, []
    for names, app in decks(every):
        data = deck(every, names, app)
        made = ppt.export_pdf(data, name=NAME)
        if not made:
            raise SystemExit(f"{names[0]}: {made.outcome} {made.detail}")
        found |= read(made.path)
        for number in range(1, len(p.slides()) + 1) if show else ():
            shot = ppt.capture_window(p.SHOW, data, name=NAME, args=[str(number)])
            if not shot:
                raise SystemExit(f"{names[0]} {number}: {shot.outcome} {shot.detail}")
            captures.append(shot.path.name)
    return found, captures


def written(head: dict, every: dict[str, dict], found: dict[str, dict]) -> str:
    rows = ",\n".join(f"  {json.dumps(name)}: {json.dumps({'spec': every[name]} | case)}" for name, case in found.items())
    return json.dumps(head, indent=1)[:-2] + ',\n "cases": {\n' + rows + "\n }\n}\n"


def main() -> int:
    every = cases()
    with p.oracle.session() as ppt:
        ppt.launch()
        found, captures = measured(ppt, every)
        if "--kept" in sys.argv:
            more, shots = measured(ppt, kept())
            every, found, captures = every | kept(), found | more, captures + shots
    version = plistlib.loads(p.APP.read_bytes()).get("CFBundleShortVersionString")
    head = {"_about": " ".join(__doc__.split("\n\n")[0].split()) + f" Generated by probes/{Path(__file__).name}.",
            "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
            "date": date.today().isoformat(), "captures": captures, "open": OPEN, "spec": SPEC}
    (p.OBSERVATIONS / f"{NAME}.json").write_text(written(head, every, found))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
