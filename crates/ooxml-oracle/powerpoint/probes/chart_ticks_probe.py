#!/usr/bin/env python3
"""Where are a value axis' numbers, tick marks and gridlines when its stated ends are no whole
number of steps apart: does the last one pass the maximum, and do they start at the minimum or at
a multiple of the step?

Every case (``cases``) is a made-up chart given as what differs from ``SPEC``; an end or a step
that is ``None`` is left to PowerPoint. Six stand on a slide, the slides in one deck a chart height.
PowerPoint (en_US) draws each deck through the oracle Session: every slide's window at 100 % is captured, the reference, and the PDF,
which agrees with it, gives the places. The observation keeps for each case its spec and, for each
of its value axes, the numbers with their places, the major and minor gridlines and the tick marks,
each as a share of the way from the axis' minimum (0) to its maximum (1).

``crates/ooxml-chart/src/layout/ticks_tests.rs`` lays every case out and compares.
``word_ticks_probe.py`` draws some of them in Word.

    <a python with pypdfium2> crates/ooxml-oracle/powerpoint/probes/chart_ticks_probe.py
"""

from __future__ import annotations

import ctypes
import json
import plistlib
import sys
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import chart_point_markers_probe as p  # noqa: E402
from chart_point_markers_probe import A, C, HEAD, NO_LINE, R, fill, line, literal, shape  # noqa: E402

NAME = "chart-ticks"
SPEC = {"kind": "col", "min": 0, "max": 37, "unit": 10, "minor": None, "reversed": False, "values": [12, 30], "h": 2350000 / 12700}
#: The value axis' colours (its line and tick marks, major and minor gridlines); a scatter's x axis has the second.
COLOURS = (("0000FF", "FF0000", "00AA00"), ("000080", "FF00FF", "00AAAA"))

#: More ends and steps left to PowerPoint: kind, minimum, maximum, step, the data.
LEFT = {
    # both the minimum and the step: the room over the data is measured from the minimum
    "both-41": ("col", 3, None, 10, 12, 41), "both-42": ("col", 3, None, 10, 12, 42), "both-43": ("col", 3, None, 10, 12, 43),
    "both-neg-37": ("col", -20, None, 10, 12, 37), "both-neg-38": ("col", -20, None, 10, 12, 38), "both-neg-40": ("col", -20, None, 10, 12, 40),
    "both-neg-data": ("col", -27, None, 10, -12, 30), "both-all-neg": ("col", -47, None, 10, -30, -12), "both-0": ("col", 0, None, 10, 12, 40),
    # the step alone
    "unit-42": ("col", None, None, 15, 12, 42), "unit-43": ("col", None, None, 15, 12, 43), "unit-45": ("col", None, None, 15, 12, 45),
    "unit-neg": ("col", None, None, 15, -20, 30), "unit-neg-28": ("col", None, None, 15, -28, 30), "unit-40": ("col", None, None, 40, 12, 33),
    "unit-far": ("col", None, None, 3, 90, 95),
    # the minimum alone: which step
    "min-50": ("col", 50, None, None, 90, 95), "min-80": ("col", 80, None, None, 90, 95), "min-10.5": ("col", 10.5, None, None, 12, 33),
    "min-neg-50": ("col", -50, None, None, 12, 33), "min-0-45": ("col", 0, None, None, 12, 45),
    # the maximum alone: which step, and which minimum
    "max-100": ("col", None, 100, None, 12, 30), "max-37-neg": ("col", None, 37, None, -12, 30), "max-37-neg-10": ("col", None, 37, 10, -12, 30),
    "max-37-neg-20": ("col", None, 37, 10, -19.5, 30),
    "max-neg": ("col", None, -1, 10, -30, -12), "max-far": ("col", None, 100, None, 90, 95), "max-far-3": ("col", None, 100, 3, 90, 95),
    # a minimum over all the data; nothing stated, the data far from zero
    "min-over": ("col", 50, None, None, 12, 33), "min-over-10": ("col", 50, None, 10, 12, 33), "min-neg-over": ("col", -5, None, None, -30, -12),
    "far": ("col", None, None, None, 90, 95), "line-far": ("line", None, None, None, 90, 95), "scatter-far": ("scatter", None, None, None, 90, 95),
    "scatter-max-far": ("scatter", None, 100, 3, 90, 95),
    # a scatter, a line, a radar
    "scatter-both-41": ("scatter", 3, None, 10, 12, 41), "scatter-both-42": ("scatter", 3, None, 10, 12, 42), "scatter-min-50": ("scatter", 50, None, None, 90, 95),
    "scatter-unit-far": ("scatter", None, None, 3, 90, 95), "scatter-unit-45": ("scatter", None, None, 15, 12, 45), "scatter-max-100": ("scatter", None, 100, None, 12, 30),
    "line-min-50": ("line", 50, None, None, 90, 95), "line-both-42": ("line", 3, None, 10, 12, 42),
    "radar-both-42": ("radar", 3, None, 10, 12, 42, 20, 25), "radar-both-43": ("radar", 3, None, 10, 12, 43, 20, 25), "radar-unit-45": ("radar", 0, None, 15, 12, 45, 20, 25),
}


def cases() -> dict[str, dict]:
    small = [0.1, 0.25]
    return {
        # an end off the step
        "37-10": {}, "36-10": {"max": 36}, "35-10": {"max": 35}, "34-10": {"max": 34}, "45-10": {"max": 45},
        "100-15": {"max": 100, "unit": 15}, "8-10": {"max": 8, "values": [2, 5]}, "1-0.3": {"max": 1, "unit": 0.3, "values": small},
        # where they start
        "-7-37-10": {"min": -7}, "-25-25-10": {"min": -25, "max": 25, "values": [-12, 20]},
        "-7-30-10": {"min": -7, "max": 30}, "-37--1-10": {"min": -37, "max": -1, "values": [-12, -30]}, "3-40-10": {"min": 3, "max": 40},
        # a whole number of steps, but for how the numbers are kept
        "0.3-0.1": {"max": 0.3, "unit": 0.1, "values": small}, "0.7-0.1": {"max": 0.7, "unit": 0.1, "values": small},
        "4.35-0.15": {"max": 4.35, "unit": 0.15, "values": [1, 3]}, "-0.3-0.3-0.1": {"min": -0.3, "max": 0.3, "unit": 0.1, "values": small},
        "1-third": {"max": 1, "unit": 0.3333333333333333, "values": small},
        # (the two whose last step passes the maximum by most, in how doubles are kept)
        "noise-ends": {"min": -83.71, "max": 68.57, "unit": 16.92}, "noise-near-0": {"min": -1301.47, "max": 0.02, "unit": 144.61, "values": [-900, -200]},
        **{f"short-{k}": {"max": 30 * (1 - 10.0**-k), "values": [12, 20]} for k in (2, 3, 5, 7, 9, 11, 13, 14, 15)},
        # the other charts
        "bar": {"kind": "bar"}, "bar-reversed": {"kind": "bar", "reversed": True}, "col-reversed": {"reversed": True},
        "line": {"kind": "line"}, "scatter": {"kind": "scatter"}, "scatter-negative": {"kind": "scatter", "min": -7},
        "radar": {"kind": "radar", "values": [12, 30, 20, 25]}, "radar-100-15": {"kind": "radar", "max": 100, "unit": 15, "values": [12, 30, 20, 25]},
        "percent": {"kind": "percent", "max": None, "unit": None}, "percent-0.9-0.2": {"kind": "percent", "max": 0.9, "unit": 0.2},
        "percent-0.75-0.1": {"kind": "percent", "max": 0.75, "unit": 0.1}, "percent-1-0.3": {"kind": "percent", "max": 1, "unit": 0.3},
        # minor steps of their own
        "minor-5": {"minor": 5}, "minor-4": {"minor": 4}, "minor-3": {"minor": 3, "max": 39}, "minor-2-35": {"minor": 2, "max": 35},
        "minor-negative": {"minor": 5, "min": -7},
        # an end or a step left to PowerPoint
        "max-38": {"max": 38, "unit": None}, "max-39": {"max": 39, "unit": None}, "max-99": {"max": 99, "unit": None, "values": [12, 90]},
        "min-3": {"min": 3, "max": None, "values": [12, 33]}, "min-3-only": {"min": 3, "max": None, "unit": None, "values": [12, 33]},
        "unit-15": {"min": None, "max": None, "unit": 15, "values": [12, 33]},
        "scatter-max-38": {"kind": "scatter", "max": 38, "unit": None},
        **{name: {"kind": kind, "min": low, "max": high, "unit": unit, "values": list(values)}
           for name, (kind, low, high, unit, *values) in LEFT.items()},
        # little room: which step between stated ends (a slide's six are equally high)
        **{f"high-{h}-{top}": {"h": h, "max": top, "unit": None, "values": [top / 3, top / 2]} for h in (40, 50, 60, 80, 110, 150) for top in (4, 6, 8, 37, 60, 100)},
    }


def axis(own: int, other: int, side: str, spec: dict, colours) -> str:
    """A value axis with everything drawn."""
    asked = "".join(f'<c:{tag} val="{spec[tag]!r}"/>' for tag in ("max", "min") if spec[tag] is not None)
    steps = "".join(f'<c:{tag}Unit val="{value!r}"/>' for tag, value in (("major", spec["unit"]), ("minor", spec["minor"]))
                    if value is not None)
    along, major, minor = (shape(line(colour, 6350)) for colour in colours)
    code = "0%" if spec["kind"] == "percent" else "General"
    return (f'<c:valAx><c:axId val="{own}"/><c:scaling><c:orientation val="{"maxMin" if spec["reversed"] else "minMax"}"/>{asked}'
            f'</c:scaling><c:delete val="{spec.get("delete", 0)}"/><c:axPos val="{side}"/><c:majorGridlines>{major}</c:majorGridlines>'
            f'<c:minorGridlines>{minor}</c:minorGridlines><c:numFmt formatCode="{code}" sourceLinked="0"/>'
            f'<c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="low"/>{along}'
            '<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="{}"><a:latin typeface="Arial"/></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>'.format(spec.get("sz", 800))
            + f'<c:crossAx val="{other}"/><c:crosses val="min"/>{steps}</c:valAx>')


def chart(case: dict) -> str:
    """The chart part of ``case`` (``ticks_tests.rs`` makes the same one)."""
    spec = SPEC | case
    kind, values = spec["kind"], spec["values"]
    names = [chr(65 + i) for i in range(len(values))]
    data = f'<c:cat>{literal("strLit", names)}</c:cat><c:val>{literal("numLit", values)}</c:val>'
    if kind == "scatter":
        data = f'<c:xVal>{literal("numLit", values)}</c:xVal><c:yVal>{literal("numLit", values)}</c:yVal>'
    look = shape(fill("DDDDDD"), NO_LINE) if kind in ("col", "bar", "percent") else shape(line("DDDDDD"))
    series = "".join(f'<c:ser><c:idx val="{i}"/><c:order val="{i}"/>{look}{data}</c:ser>' for i in range(1 + (kind == "percent")))
    grouping = '<c:grouping val="{}"/>'.format({"line": "standard", "percent": "percentStacked"}.get(kind, "clustered"))
    tag, before = {"line": ("line", grouping), "scatter": ("scatter", '<c:scatterStyle val="lineMarker"/>'),
                   "radar": ("radar", '<c:radarStyle val="standard"/>'),
                   }.get(kind, ("bar", f'<c:barDir val="{"bar" if kind == "bar" else "col"}"/>{grouping}'))
    overlap = '<c:overlap val="100"/>' if kind == "percent" else ""
    lying = kind == "bar"
    if kind == "scatter":
        across = axis(1, 2, "b", spec, COLOURS[1])
    else:
        across = (f'<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/>'
                  f'<c:axPos val="{"l" if lying else "b"}"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/>'
                  f'<c:tickLblPos val="none"/>{shape(NO_LINE)}<c:crossAx val="2"/><c:crosses val="min"/></c:catAx>')
    return (f'{HEAD}<c:chartSpace xmlns:c="{C}" xmlns:a="{A}" xmlns:r="{R}"><c:roundedCorners val="0"/><c:chart>'
            f'<c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:{tag}Chart>{before}<c:varyColors val="0"/>{series}{overlap}'
            f'<c:axId val="1"/><c:axId val="2"/></c:{tag}Chart>{across}{axis(2, 1, "b" if lying else "l", spec, COLOURS[0])}'
            f'</c:plotArea><c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart>{shape(fill("FFFFFF"), NO_LINE)}</c:chartSpace>')


Frame = tuple[str, float, float, float, float]


def frames(names: list[str]) -> list[Frame]:
    """A slide's cases with their places, points."""
    return [(name, *(v / 12700 for v in box)) for name, box in zip(names, p.FRAMES)]


def read(pdf: Path, number: int, placed: list[Frame], every: dict[str, dict], base: dict = SPEC) -> dict[str, dict]:
    """What the page ``number`` (from 0) of ``pdf`` shows of each case's value axes (``base``: a case's defaults)."""
    import pypdfium2 as pdfium
    import pypdfium2.raw as raw
    from chart_rules_probe import _rgb, subpaths

    page = pdfium.PdfDocument(str(pdf))[number]
    height, words = page.get_height(), page.get_textpage()
    painted: dict[str, dict[str, list]] = {name: {"texts": []} for name, *_ in placed}
    for thing in page.get_objects(max_depth=10):
        left, bottom, right, top = thing.get_bounds()
        x, y = (left + right) / 2, height - (top + bottom) / 2
        name = next((n for n, x0, y0, w, h in placed if x0 <= x <= x0 + w and y0 - 20 <= y <= y0 + h), None)
        if name is None:
            continue
        if thing.type == raw.FPDF_PAGEOBJ_TEXT:
            size = raw.FPDFTextObj_GetText(thing.raw, words.raw, None, 0)
            buffer = ctypes.create_string_buffer(size * 2)
            raw.FPDFTextObj_GetText(thing.raw, words.raw, ctypes.cast(buffer, ctypes.POINTER(ctypes.c_ushort)), size)
            text = buffer.raw.decode("utf-16-le", "replace").rstrip("\0").strip()
            if text and text != "LAYOUT" and "CONTRACT" not in text:  # (the slide's own)
                painted[name]["texts"].append([text, left, x, right, y])
        elif thing.type == raw.FPDF_PAGEOBJ_PATH:
            mode, stroked = ctypes.c_int(), ctypes.c_int()
            raw.FPDFPath_GetDrawMode(thing.raw, mode, stroked)
            if stroked.value:
                painted[name].setdefault(_rgb(thing, raw.FPDFPageObj_GetStrokeColor), []).extend(subpaths(thing, height))
            elif mode.value and _rgb(thing, raw.FPDFPageObj_GetFillColor) == "DDDDDD":
                painted[name].setdefault("bars", []).extend(subpaths(thing, height))
    out = {}
    for name, found in painted.items():
        spec = base | every[name]
        axes = [along(spec, found, COLOURS[0], spec["kind"] in ("bar", "barStacked", "bar3D"))]
        if spec["kind"] in ("scatter", "bubble"):
            axes.append(along(spec, found, COLOURS[1], True))
        elif spec.get("apart"):
            axes.append(along(spec, found, COLOURS[1], False, right=True))
        out[name] = {"spec": every[name], "axes": axes}
    return out


def _joined(texts: list[list]) -> list[list]:
    """The numbers of a page's pieces of text: those beside each other are one."""
    numbers: list[list] = []
    for text, left, middle, end, y in sorted(texts, key=lambda t: t[1]):
        near = next((n for n in numbers if abs(n[4] - y) < 3 and left - n[3] < 2.5), None)
        if near is None:
            numbers.append([text, left, middle, end, y])
        else:
            near[0], near[3] = near[0] + text, end
    return numbers


def along(spec: dict, found: dict, colours, lying: bool, right: bool = False) -> dict:
    """An axis' numbers, gridlines and tick marks, as shares of its length; ``right`` of the plot."""
    radar = spec["kind"].startswith("radar")
    length, start = (2, 0) if lying else (3, 1)
    own = found.get(colours[0])
    if "3D" in spec["kind"]:  # (its line stands off its gridlines: from its first number to its last)
        middles = sorted((a + b) / 2 if lying else y for _, a, _, b, y in _joined(found["texts"]))
        found = {"texts": found["texts"]}
        own = [[middles[0], 1e6, middles[-1] - middles[0], 0] if lying else [1e6, middles[0], 0, middles[-1] - middles[0]]]
    elif own is None:  # (not shown: from the first gridline to the last)
        lines = found[colours[1]]
        first, last = min(b[start] for b in lines), max(b[start] for b in lines)
        own = [[first, 0, last - first, 0] if lying else [0, first, 0, last - first]]
    longest = max(b[length] for b in own)
    # of a radar's spokes, the one that stands up: its numbers are along it
    whole = min((b for b in own if b[length] > longest - 0.3), key=lambda b: b[1])
    first, size = whole[start], whole[length]

    def share(at: float) -> float:
        part = (at - first) / size
        return round(part if lying != spec["reversed"] else 1 - part, 3) + 0.0

    def places(boxes) -> list[float]:
        # a ring's top is where it meets the axis
        return sorted({share(b[start] + (0 if radar else b[length] / 2)) for b in boxes})

    if lying:
        texts = [t for t in found["texts"] if t[4] > whole[1] + 3 or "3D" in spec["kind"]]
    else:
        texts = [t for t in found["texts"] if (t[1] > whole[0] - 1 if right else t[3] < whole[0] + 1)]
    numbers = [[text, left, end, y] for text, left, _, end, y in _joined(texts)]
    marks = [b for b in own if b[length] < 0.3 and b is not whole]
    if radar:
        marks = [b for b in marks if b[0] < whole[0] + 0.3 < b[0] + b[2] + 0.6 and b[1] < first + size]
    bars = [[share(b[start] + b[length]), share(b[start])][::-1 if lying else 1] for b in found.get("bars", [])] if not right else []
    return {**({"bars": bars} if bars and "series" in spec and not radar and "3D" not in spec["kind"] else {}),
            "numbers": sorted(([t, share((a + b) / 2 if lying else y)] for t, a, b, y in numbers), key=lambda n: n[1]),
            "majors": places(found.get(colours[1], [])), "minors": places(found.get(colours[2], [])), "marks": places(marks)}


FRAMES = p.FRAMES


def deck(every: dict[str, dict], height: float) -> bytes:
    """The deck of the cases ``height`` points high; ``p.slides`` then names its slides' cases."""
    p.CASES = {name: chart(case) for name, case in every.items() if (SPEC | case)["h"] == height}
    p.FRAMES = [(x, y, w, round(height * 12700)) for x, y, w, _ in FRAMES]
    return p.deck()


def written(head: dict, found: dict[str, dict]) -> str:
    """The observation's text: a case a line."""
    rows = ",\n".join(f"  {json.dumps(name)}: {json.dumps(case)}" for name, case in found.items())
    return json.dumps(head, indent=1)[:-2] + ',\n "cases": {\n' + rows + "\n }\n}\n"


def main() -> int:
    every, found, captures = cases(), {}, []
    with p.oracle.session() as ppt:
        ppt.launch()
        for height in dict.fromkeys((SPEC | case)["h"] for case in every.values()):
            data = deck(every, height)
            made = ppt.export_pdf(data, name=NAME)
            if not made:
                print(height, made.outcome, made.detail)
                return 1
            for number, names in enumerate(p.slides()):
                found |= read(made.path, number, frames(names), every)
                shot = ppt.capture_window(p.SHOW, data, name=NAME, args=[str(number + 1)])
                if not shot:
                    print(height, number, shot.outcome, shot.detail)
                    return 1
                captures.append(shot.path.name)
    for name, case in found.items():
        print(name, *case["axes"], sep="\n   ")
    version = plistlib.loads(p.APP.read_bytes()).get("CFBundleShortVersionString")
    head = {"_about": " ".join(__doc__.split("\n\n")[0].split()) + f" Generated by probes/{Path(__file__).name}.",
            "observation": f"{NAME}-2026-12-28", "powerpoint": version, "platform": "macOS", "locale": "en_US",
            "date": date.today().isoformat(), "captures": captures, "spec": SPEC}
    (p.OBSERVATIONS / f"{NAME}.json").write_text(written(head, found))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
