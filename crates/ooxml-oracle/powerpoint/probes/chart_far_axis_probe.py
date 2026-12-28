#!/usr/bin/env python3
"""When does an automatic value axis leave zero, and where does it then start and end: by the
data's spread, its sign and size, the chart's type and height, and what the axis states?

``chart_ticks_probe.py`` measures the same axes for data near zero; its charts, colours and reading
are used here. A case (``cases``) is what differs from ``SPEC``: ``series`` are the values of each
series, ``kind`` a key of ``KINDS``, ``second`` the values of a line beside it (on the same axes, or with
``apart`` on axes of its own), ``error`` the length of error bars both ways. PowerPoint (en_US) draws
them through the oracle Session; every slide's window at 100 % is captured, the reference, and the
PDF, which agrees with it, gives the places. ``bars`` are the drawn columns' ends, as shares of the
axis. The cases ``kept-*`` were made by ``kept`` after the rule was stated, to test it.

    <a python with pypdfium2> crates/ooxml-oracle/powerpoint/probes/chart_far_axis_probe.py
"""

from __future__ import annotations

import json
import plistlib
import random
import re
import sys
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import chart_ticks_probe as ticks  # noqa: E402
from chart_ticks_probe import A, C, COLOURS, HEAD, NO_LINE, R, fill, line, literal, p, shape  # noqa: E402

NAME = "chart-far-axis"
OBSERVATION = "chart-far-axis-2026-12-28"
SPEC = {"kind": "col", "min": None, "max": None, "unit": None, "minor": None, "reversed": False, "h": 2350000 / 12700,
        "sz": 800, "delete": 0, "crosses": "min", "series": [[90, 95]], "second": None, "apart": False, "error": None, "blanks": "gap"}
#: The grouping of each kind, and its element; a lying one's axis runs along the bottom.
KINDS = {"col": ("bar", "clustered"), "bar": ("bar", "clustered"), "colStacked": ("bar", "stacked"), "barStacked": ("bar", "stacked"),
         "line": ("line", "standard"), "lineStacked": ("line", "stacked"), "area": ("area", "standard"), "areaStacked": ("area", "stacked"),
         "col3D": ("bar3D", "clustered"), "bar3D": ("bar3D", "clustered"), "line3D": ("line3D", "standard"), "area3D": ("area3D", "standard"),
         "radar": ("radar", None), "radarFilled": ("radar", None), "scatter": ("scatter", None), "bubble": ("bubble", None),
         "stock": ("stock", None), "surface3D": ("surface3D", None)}
NUMBER = re.compile(r"-?\d+(\.\d+)?")
LYING, XY = ("bar", "barStacked", "bar3D"), ("scatter", "bubble")


def cases() -> dict[str, dict]:
    def two(low, high, **more) -> dict:
        return {"series": [[low, high]]} | more

    out: dict[str, dict] = {"far": {}}
    # the border: the lowest against 5/6 of the highest
    for name, low, high in (("on", 50, 60), ("over", 50.1, 60), ("under", 49.9, 60), ("just-over", 50.001, 60), ("just-under", 49.999, 60),
                            ("noise-over", 50.0000000001, 60), ("on-6", 5, 6), ("on-0.6", 0.5, 0.6), ("on-1200", 1000, 1200),
                            ("80", 80, 100), ("83", 83, 100), ("84", 84, 100), ("88", 88, 100)):
        out[f"border-{name}"] = two(low, high)
    for kind in ("line", "scatter", "bar", "area", "bubble"):
        out |= {f"{kind}-on": two(50, 60, kind=kind), f"{kind}-over": two(50.1, 60, kind=kind), f"{kind}-under": two(49.9, 60, kind=kind)}
    # no spread
    for kind in ("col", "line", "scatter"):
        out |= {f"{kind}-equal": two(90, 90, kind=kind), f"{kind}-one": {"kind": kind, "series": [[90]]}}
    out |= {"equal-0": two(0, 0), "equal-neg": two(-90, -90), "equal-small": two(0.9, 0.9), "equal-7": two(7, 7), "nearly-equal": two(90, 90.001)}
    # the types
    for kind in KINDS:
        many = [[90, 95, 92, 93]] if kind.startswith("radar") else [[95, 96], [90, 91], [92, 94]] if kind in ("stock", "surface3D") else [[90, 95]]
        if kind != "col":
            out[f"kind-{kind}"] = {"kind": kind, "series": many}
        if kind.endswith("Stacked") or kind.endswith("3D") or kind in ("area", "radar"):
            out[f"totals-{kind}"] = {"kind": kind, "series": [[50, 52, 51, 50], [40, 43, 41, 42]]}
    out |= {"parts-far": {"kind": "colStacked", "series": [[90, 95], [91, 94]]}, "parts-one": {"kind": "colStacked", "series": [[90, 95]]},
            "parts-area": {"kind": "areaStacked", "series": [[90, 95], [1, 1]]}, "parts-neg": {"kind": "colStacked", "series": [[90, 95], [-1, -2]]},
            "parts-all-neg": {"kind": "colStacked", "series": [[-50, -52], [-40, -43]]}}
    # a point without a value, as each way of drawing it (None: not said), and no value at all
    for blanks in ("gap", "zero", "span", None):
        for kind in ("col", "line", "area", "scatter", "colStacked", "radar"):
            out[f"blank-{kind}-{blanks or 'unsaid'}"] = {"kind": kind, "blanks": blanks, "series": [[90, None, 95, 92]]}
    out |= {"blank-short": {"series": [[90, 95, 92], [91, 94]]}, "blank-short-line": {"kind": "line", "series": [[90, 95, 92], [91, 94]], "blanks": "zero"},
            "blank-all": {"series": [[None, None]]}, "blank-all-line": {"kind": "line", "series": [[None, None]], "blanks": "zero"}}
    # a line beside the columns, and error bars
    out |= {"both-line": {"second": [92, 98]}, "both-line-low": {"second": [70, 72]}, "both-line-zero": {"second": [2, 3]},
            "apart": {"second": [900, 960], "apart": True}, "apart-line-near": {"second": [2, 9], "apart": True},
            "apart-bars-near": {"series": [[20, 95]], "second": [900, 960], "apart": True},
            "error-2": {"error": 2}, "error-10": {"error": 10}, "line-error-2": {"kind": "line", "error": 2}, "line-error-10": {"kind": "line", "error": 10},
            "scatter-error-2": {"kind": "scatter", "error": 2}, "scatter-error-10": {"kind": "scatter", "error": 10}}
    # signs
    for kind in ("col", "line", "scatter"):
        out |= {f"{kind}-neg": two(-95, -90, kind=kind), f"{kind}-both": two(-5, 95, kind=kind), f"{kind}-neg-on": two(-60, -50, kind=kind)}
    out |= {"neg-over": two(-60, -50.1), "neg-1": two(-1, -0.95)}
    # sizes, more values, several series
    out |= {"small": two(0.90, 0.95), "smaller": two(0.0012, 0.00125), "large": two(9e6, 9.5e6), "year": two(2019, 2026), "1003": two(1003, 1007),
            "99.9": two(99.9, 100), "whole": two(100, 104), "whole-top": two(96, 100), "wide": two(870, 1000), "five": {"series": [[90, 91, 93, 95, 94]]},
            "series-2": {"series": [[90, 95], [88, 89]]}, "series-near": {"series": [[90, 95], [10, 12]]}, "series-zero": {"series": [[90, 95], [0, 91]]}}
    # what the axis states
    for name, stated in {"min-0": {"min": 0}, "min-85": {"min": 85}, "min-89": {"min": 89}, "max-96": {"max": 96}, "max-107": {"max": 107},
                         "max-108": {"max": 108}, "max-109": {"max": 109}, "max-200": {"max": 200}, "max-95": {"max": 95}, "max-93": {"max": 93},
                         "unit-2": {"unit": 2}, "unit-5": {"unit": 5}, "unit-20": {"unit": 20}, "unit-50": {"unit": 50}, "unit-100": {"unit": 100},
                         "unit-0.7": {"unit": 0.7}, "max-100-unit-7": {"max": 100, "unit": 7}, "min-neg": {"min": -10}}.items():
        for kind in ("col", "scatter"):
            out[f"{kind}-{name}"] = {"kind": kind} | stated
    out |= {"near-max": two(50, 90, max=100), "neg-max": two(-95, -90, max=-80), "neg-max-0": two(-95, -90, max=0), "neg-min": two(-95, -90, min=-100),
            "neg-unit": two(-95, -90, unit=3), "neg-min-100-7": two(-95, -90, min=-100, unit=7), "neg-min-114": two(-95, -90, min=-114), "neg-min-120": two(-95, -90, min=-120)}
    # added when the first answers were read: how exact the border is, sums of a stack, equal values with more stated
    for low, high in ((3.5, 4.2), (1.75, 2.1), (0.35, 0.42), (7, 8.4), (0.1, 0.12), (1.1, 1.32), (2.3, 2.76), (49.9999999999, 60), (49.99999999999, 60),
                      (49.99999999, 60)):
        out[f"edge-{low}-{high}"] = two(low, high)
    out |= {"stack-90-1": {"kind": "colStacked", "series": [[90, 95], [1, 1]]}, "stack-1-90": {"kind": "colStacked", "series": [[1, 1], [90, 95]]},
            "stack-90-0": {"kind": "colStacked", "series": [[90, 95], [0, 0]]}, "stack-0-90": {"kind": "colStacked", "series": [[0, 0], [90, 95]]},
            "stack-90-8": {"kind": "colStacked", "series": [[90, 95], [8, 8]]}, "stack-line-90-8": {"kind": "lineStacked", "series": [[90, 95], [8, 8]]},
            "stack-bar-90-8": {"kind": "barStacked", "series": [[90, 95], [8, 8]]}, "stack-neg": {"kind": "colStacked", "series": [[-90, -95], [-3, -3]]},
            "stack-area-1-90": {"kind": "areaStacked", "series": [[1, 1], [90, 95]]}}
    out |= {"equal-max-100": two(90, 90, max=100), "equal-max-90": two(90, 90, max=90), "equal-min-80": two(90, 90, min=80), "equal-unit": two(90, 90, unit=7),
            "equal-error": two(90, 90, error=2), "equal-scatter-max": two(90, 90, max=100, kind="scatter"), "equal-neg-min": two(-90, -90, min=-100),
            "radar-max-100": {"kind": "radar", "series": [[90, 95, 92, 93]], "max": 100}, "radar-equal": {"kind": "radar", "series": [[90] * 4]},
            # a maximum alone with values near zero (what the axis counts down from), and nothing but zeros
            "near-max-37": two(12, 30, max=37), "near-max-37-10": two(12, 30, max=37, unit=10), "near-max-45-line": two(12, 30, max=45, kind="line"),
            "near-max-95": two(12, 30, max=95), "zeros-line": two(0, 0, kind="line"), "zeros-high": two(0, 0, h=300), "zeros-scatter": two(0, 0, kind="scatter"),
            # the room over the data: from the axis' own minimum (98), or a share of the spread (97)?
            "room-over": two(81, 96, unit=1), "room-under": two(-96, -81, unit=1), "room-scatter": two(81, 96, unit=4.8385, kind="scatter"),
            "radar-neg": {"kind": "radar", "series": [[-90, -95, -92, -93]]}, "radar-on": {"kind": "radar", "series": [[50, 60, 52, 53]]}}
    # where the columns stand, an axis not shown or run the other way
    out |= {"auto-zero": {"crosses": "autoZero"}, "auto-zero-neg": two(-95, -90, crosses="autoZero"), "auto-zero-line": {"kind": "line", "crosses": "autoZero"},
            "auto-zero-area": {"kind": "area", "crosses": "autoZero"}, "not-shown": {"delete": 1}, "not-shown-line": {"kind": "line", "delete": 1},
            "reversed": {"reversed": True}, "auto-zero-scatter": {"kind": "scatter", "crosses": "autoZero"}}
    # room: heights and sizes of the numbers
    for high in (60, 110, 300):
        for name, low, high_value in (("far", 90, 95), ("97", 88, 97), ("1300", 1234, 1300), ("58", 50.5, 58), ("0.31", 0.27, 0.31), ("61", 60, 61)):
            out[f"high-{high}-{name}"] = two(low, high_value, h=high)
    for size in (600, 1200, 1800):
        out |= {f"size-{size}": {"sz": size}, f"size-{size}-line": two(88, 97, sz=size, kind="line"), f"size-{size}-bar": {"sz": size, "kind": "bar"}}
    return out


def kept(count: int = 60) -> dict[str, dict]:
    """Charts made by chance, the same every time: data near the border and far over it."""
    chance, out = random.Random(1228), {}
    for number in range(count):
        size = chance.choice((0.01, 1, 1, 100, 1e5))
        high = round(chance.uniform(20, 99), 1)
        low = high * chance.choice((chance.uniform(0.78, 0.88), chance.uniform(0.84, 0.99)))
        values = [float(f"{v * size:.4g}") for v in (low, high, chance.uniform(low, high))]
        case = {"kind": chance.choice(("col", "col", "line", "bar", "area", "scatter", "colStacked")), "h": chance.choice((60, 110, 185, 300))}
        stated = chance.choice((None, None, None, "max", "unit"))
        if stated == "max":
            case["max"] = float(f"{size * high * chance.uniform(1.0, 1.15):.2g}")
            if case["max"] < max(values):
                del case["max"]
        elif stated == "unit":
            case["unit"] = float(f"{size * high * chance.uniform(0.01, 0.1):.1g}")
        sign = -1 if number % 5 == 4 else 1
        if sign < 0 and "max" in case:
            case["min"] = -case.pop("max")
        out[f"kept-{number}"] = case | {"series": [[sign * v for v in values]]}
    return out


def group(kind: str, spec: dict, every: list, ids: tuple[int, int], first: int = 0) -> str:
    """The plot of ``every`` series as ``kind``, on the axes ``ids``."""
    tag, grouping = KINDS[kind]
    filled = tag in ("bar", "bar3D", "area", "area3D", "bubble") or kind == "radarFilled"
    look = shape(fill("DDDDDD"), NO_LINE) if filled else shape(line("DDDDDD"))
    body = ""
    for i, values in enumerate(every, first):
        names = [chr(65 + k) for k in range(len(values))]
        value, error, way_of = re.sub(r'<c:pt idx="\d+"><c:v>None</c:v></c:pt>', "", literal("numLit", values)), "", '<c:errDir val="{}"/>' if tag != "bar" else ""
        if spec["error"] and kind == spec["kind"]:
            ways = ("x", "y") if kind in XY else ("y",)
            error = "".join(f'<c:errBars>{way_of.format(way)}<c:errBarType val="both"/><c:errValType val="fixedVal"/>'
                            f'<c:noEndCap val="1"/><c:val val="{spec["error"]}"/>{shape(line("DDDDDD"))}</c:errBars>' for way in ways)
        data = f'<c:cat>{literal("strLit", names)}</c:cat><c:val>{value}</c:val>'
        if kind in XY:
            data = f"<c:xVal>{value}</c:xVal><c:yVal>{value}</c:yVal>"
        if kind == "bubble":
            data += f'<c:bubbleSize>{literal("numLit", [1] * len(values))}</c:bubbleSize><c:bubble3D val="0"/>'
        # (a line that says nothing is smoothed, and the axis holds its curve)
        straight = '<c:smooth val="0"/>' if tag in ("line", "line3D", "scatter", "stock") else ""
        body += f'<c:ser><c:idx val="{i}"/><c:order val="{i}"/>{look}{error}{data}{straight}</c:ser>'
    before = f'<c:grouping val="{grouping}"/>' if grouping else ""
    if tag in ("bar", "bar3D"):
        before = f'<c:barDir val="{"bar" if kind in LYING else "col"}"/>{before}'
    before += {"scatter": '<c:scatterStyle val="lineMarker"/>', "radar": f'<c:radarStyle val="{"filled" if kind == "radarFilled" else "standard"}"/>'}.get(tag, "")
    varied = "" if tag in ("stock", "surface3D") else '<c:varyColors val="0"/>'
    after = '<c:overlap val="100"/>' if tag == "bar" and grouping == "stacked" else "<c:hiLowLines/>" if tag == "stock" else ""
    own = "".join(f'<c:axId val="{n}"/>' for n in ids) + ('<c:axId val="9"/>' if tag in ("line3D", "area3D", "surface3D") else '<c:axId val="0"/>' if tag == "bar3D" else "")
    return f"<c:{tag}Chart>{before}{varied}{body}{after}{own}</c:{tag}Chart>"


def names_axis(own: int, other: int, side: str, crosses: str, tag: str = "catAx") -> str:
    return (f'<c:{tag}><c:axId val="{own}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="{int(tag == "serAx" or own == 3)}"/>'
            f'<c:axPos val="{side}"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="none"/>{shape(NO_LINE)}'
            f'<c:crossAx val="{other}"/><c:crosses val="{crosses}"/></c:{tag}>')


def chart(case: dict) -> str:
    """The chart part of ``case`` (``far_axis_tests.rs`` makes the same one)."""
    spec = SPEC | case
    kind, lying = spec["kind"], spec["kind"] in LYING
    plots, own = group(kind, spec, spec["series"], (1, 2)), {**spec, "kind": "col"}
    across = ticks.axis(1, 2, "b", own, COLOURS[1]) if kind in XY else names_axis(1, 2, "l" if lying else "b", "min")
    # where the names' axis crosses the values' is said on the names' axis
    across = across.replace('<c:crosses val="min"/>', f'<c:crosses val="{spec["crosses"]}"/>')
    axes = across + ticks.axis(2, 1, "b" if lying else "l", own, COLOURS[0])
    if KINDS[kind][0] in ("line3D", "area3D", "surface3D"):
        axes += names_axis(9, 1, "b", "autoZero", "serAx")
    if spec["second"]:
        ids = (3, 4) if spec["apart"] else (1, 2)
        plots += group("line", spec, [spec["second"]], ids, len(spec["series"]))
        if spec["apart"]:
            right = ticks.axis(4, 3, "r", own, COLOURS[1]).replace('<c:tickLblPos val="low"/>', '<c:tickLblPos val="nextTo"/>')
            axes += right.replace('<c:crosses val="min"/>', '<c:crosses val="max"/>') + names_axis(3, 4, "b", "min")
    blanks = f'<c:dispBlanksAs val="{spec["blanks"]}"/>' if spec["blanks"] else ""
    view = '<c:view3D><c:rotX val="15"/><c:rotY val="20"/><c:rAngAx val="1"/></c:view3D>' if "3D" in kind else ""
    return (f'{HEAD}<c:chartSpace xmlns:c="{C}" xmlns:a="{A}" xmlns:r="{R}"><c:roundedCorners val="0"/><c:chart><c:autoTitleDeleted val="1"/>{view}'
            f'<c:plotArea><c:layout/>{plots}{axes}</c:plotArea><c:plotVisOnly val="1"/>{blanks}</c:chart>'
            f'{shape(fill("FFFFFF"), NO_LINE)}</c:chartSpace>')


def pages(every: dict[str, dict]) -> list[tuple[float, list[list[str]]]]:
    """The decks: a chart height, and the names on each slide (three where the charts are high)."""
    out = []
    for high in dict.fromkeys((SPEC | case)["h"] for case in every.values()):
        names, size = [n for n, case in every.items() if (SPEC | case)["h"] == high], 3 if high > 190 else 6
        out.append((high, [names[i:i + size] for i in range(0, len(names), size)]))
    return out


def deck(every: dict[str, dict], high: float, slides: list[list[str]]) -> bytes:
    p.CASES = {name: chart(every[name]) for names in slides for name in names}
    p.FRAMES = [(x, y, w, round(high * 12700)) for x, y, w, _ in ticks.FRAMES]
    p.slides = lambda: slides
    return p.deck()


def measured(ppt, every: dict[str, dict], tag: str, show: bool = True) -> tuple[dict[str, dict], list[str]]:
    """What PowerPoint shows of ``every`` case, and the captures' names."""
    found, captures = {}, []
    for high, slides in pages(every):
        data = deck(every, high, slides)
        made = ppt.export_pdf(data, name=NAME)
        if not made:
            raise SystemExit(f"{tag} {high}: {made.outcome} {made.detail}")
        for number, names in enumerate(slides):
            found |= ticks.read(made.path, number, ticks.frames(names), every, SPEC)
            if show:
                shot = ppt.capture_window(p.SHOW, data, name=NAME, args=[str(number + 1)])
                if not shot:
                    raise SystemExit(f"{tag} {high} {number}: {shot.outcome} {shot.detail}")
                captures.append(shot.path.name)
    return found, captures


def readable(case: dict) -> bool:
    """Whether every number of the case's axes was read as one (numbers over each other are not)."""
    texts = [text for axis in case["axes"] for text, _ in axis["numbers"]]
    values = [[float(t) for t, _ in axis["numbers"]] for axis in case["axes"]] if all(NUMBER.fullmatch(t) for t in texts) else [[1, 0]]
    alone = any(len(axis["numbers"]) == 1 and len(axis["majors"]) > 1 for axis in case["axes"])
    return not alone and all(row == sorted(row) and len(set(row)) == len(row) for row in values)


def main() -> int:
    with p.oracle.session() as ppt:
        ppt.launch()
        found, captures = measured(ppt, cases(), "cases")
        if "--kept" in sys.argv:
            more, shots = measured(ppt, kept(), "kept", show=False)
            found, captures = found | more, captures + shots
    unread = [name for name, case in found.items() if not readable(case)]
    found = {name: case for name, case in found.items() if name not in unread}
    version = plistlib.loads(p.APP.read_bytes()).get("CFBundleShortVersionString")
    head = {"_about": " ".join(__doc__.split("\n\n")[0].split()) + f" Generated by probes/{Path(__file__).name}.",
            "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
            "date": date.today().isoformat(), "captures": captures, "unread": unread, "spec": SPEC}
    (p.OBSERVATIONS / f"{NAME}.json").write_text(ticks.written(head, found))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
