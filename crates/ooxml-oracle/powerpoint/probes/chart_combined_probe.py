#!/usr/bin/env python3
"""How does PowerPoint draw a chart whose lone series has a formatted point (its legend), a chart
with two plots on two axis pairs, and error bars (`c:errBars`) (round 80, lane hdot)?

Every case (``CASES``) is a made-up chart drawn as ``chart_point_markers_probe`` draws its own: six
to a slide, each slide's window captured at 100 % (the colours and shapes were read there) and the
PDF, which agrees with it, giving the sizes.

    python crates/ooxml-oracle/powerpoint/probes/chart_combined_probe.py
"""

from __future__ import annotations

import json
import sys
from datetime import date

import chart_point_markers_probe as p
from chart_point_markers_probe import BLUE, GREEN, NO_LINE, ORANGE, RED, fill, line, literal, marker, point, shape

NAME = "chart-combined-plots"
OBSERVATION = "chart-combined-plots-2026-12-26"
VALUES, LOW = (3, 5, 2, 4, 3), (1, 2, 1, 1, 2)
GREY, DARK = shape(fill("BBBBBB")), shape(line(BLUE))
RED_POINT = shape(fill(RED))


def text(size: int = 800) -> str:
    return (f'<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="{size}"/></a:pPr><a:endParaRPr lang="en-US"/></a:p>'
            "</c:txPr>")


def axis(kind: str, own: int, other: int, side: str, *, delete: int = 0, crosses: str | None = "autoZero",
         labels: str = "nextTo", limits: str = "", way: str = "minMax", grid: bool = False) -> str:
    return (f'<c:{kind}><c:axId val="{own}"/><c:scaling><c:orientation val="{way}"/>{limits}</c:scaling>'
            f'<c:delete val="{delete}"/><c:axPos val="{side}"/>{"<c:majorGridlines/>" if grid else ""}'
            '<c:numFmt formatCode="General" sourceLinked="0"/><c:majorTickMark val="out"/>'
            f'<c:minorTickMark val="none"/><c:tickLblPos val="{labels}"/>{text()}<c:crossAx val="{other}"/>'
            + (f'<c:crosses val="{crosses}"/>' if crosses else "") + f"</c:{kind}>")


def series(kind: str = "bar", index: int = 0, values=VALUES, look: str | None = None, points: str = "",
           errors: str = "", names=tuple("ABCDE"), named: bool = True) -> str:
    look = look if look is not None else shape(line(ORANGE)) if kind in ("line", "scatter") else GREY
    mark = marker("circle", 6, fill(ORANGE), NO_LINE) if kind in ("line", "scatter") else ""
    data = (f'<c:xVal>{literal("numLit", (1, 2, 3, 4, 5))}</c:xVal><c:yVal>{numbers(values)}</c:yVal>'
            if kind in ("scatter", "bubble") else
            (f'<c:cat>{literal("strLit", names)}</c:cat>' if names else "") + f"<c:val>{numbers(values)}</c:val>")
    if kind == "bubble":
        data += f'<c:bubbleSize>{literal("numLit", (1, 2, 1, 1, 2))}</c:bubbleSize>'
    return (f'<c:ser><c:idx val="{index}"/><c:order val="{index}"/>'
            + (f"<c:tx><c:v>S{index}</c:v></c:tx>" if named else "") + look + mark + points + errors + data
            + ('<c:smooth val="0"/>' if kind in ("line", "scatter") else "") + "</c:ser>")


def numbers(values) -> str:
    given = "".join(f'<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>' for i, v in enumerate(values) if v is not None)
    return f'<c:numLit><c:ptCount val="{len(values)}"/>{given}</c:numLit>'


def plot(kind: str, *sers: str, axes=(1, 2), vary: int | None = 0, way: str = "col", grouping: str = "") -> str:
    varied = "" if vary is None else f'<c:varyColors val="{vary}"/>'
    head = {"bar": f'<c:barDir val="{way}"/><c:grouping val="{grouping or "clustered"}"/>',
            "line": '<c:grouping val="standard"/>', "area": '<c:grouping val="standard"/>',
            "scatter": '<c:scatterStyle val="lineMarker"/>', "pie": "", "doughnut": "", "bubble": "",
            "radar": '<c:radarStyle val="marker"/>'}[kind]
    tail = {"bar": '<c:gapWidth val="100"/>' + ('<c:overlap val="100"/>' if "tacked" in grouping else ""),
            "line": '<c:marker val="1"/>', "doughnut": '<c:holeSize val="50"/>'}.get(kind, "")
    ids = "" if kind in ("pie", "doughnut") else "".join(f'<c:axId val="{a}"/>' for a in axes)
    return f"<c:{kind}Chart>{head}{varied}{''.join(sers)}{tail}{ids}</c:{kind}Chart>"


def space(body: str, legend: str = "", blanks: str = "gap") -> str:
    return (f'{p.HEAD}<c:chartSpace xmlns:c="{p.C}" xmlns:a="{p.A}" xmlns:r="{p.R}"><c:roundedCorners val="0"/>'
            f'<c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/>{body}</c:plotArea>{legend}'
            f'<c:plotVisOnly val="1"/><c:dispBlanksAs val="{blanks}"/></c:chart>{shape(fill("FFFFFF"))}'
            f"{text(900)}</c:chartSpace>")


def key(side: str = "b", *gone: int) -> str:
    entries = "".join(f'<c:legendEntry><c:idx val="{i}"/><c:delete val="1"/></c:legendEntry>' for i in gone)
    return f'<c:legend><c:legendPos val="{side}"/>{entries}<c:overlay val="0"/></c:legend>'


BASE = axis("catAx", 1, 2, "b") + axis("valAx", 2, 1, "l")
NUMERIC = axis("valAx", 1, 2, "b") + axis("valAx", 2, 1, "l")
LYING = axis("catAx", 1, 2, "l") + axis("valAx", 2, 1, "b")
RINGS = "".join(point(i, "", shape(fill(c))) for i, c in ((1, RED), (3, GREEN)))


def bar_point(index: int, colour: str) -> str:
    return (f'<c:dPt><c:idx val="{index}"/><c:invertIfNegative val="0"/><c:bubble3D val="0"/>'
            f"{shape(fill(colour))}</c:dPt>")


ONE, TWO = bar_point(1, RED), bar_point(1, RED) + bar_point(3, GREEN)


def listed(kind: str, legend: str, points: str = "", vary: int | None = 0, axes: str = BASE, way: str = "col",
           grouping: str = "", more: str = "", **ser) -> str:
    return space(plot(kind, series(kind, points=points, **ser) + more, vary=vary, way=way, grouping=grouping)
                 + ("" if kind in ("pie", "doughnut") else axes), legend)


def errors(way: str | None = "y", sides: str = "both", kind: str = "fixedVal", value: float | None = 1,
           cap: int = 0, plus=None, minus=None, look: str = DARK) -> str:
    return ("<c:errBars>" + (f'<c:errDir val="{way}"/>' if way else "") + f'<c:errBarType val="{sides}"/>'
            f'<c:errValType val="{kind}"/><c:noEndCap val="{1 - cap}"/>'
            + (f"<c:plus>{numbers(plus)}</c:plus>" if plus else "")
            + (f"<c:minus>{numbers(minus)}</c:minus>" if minus else "")
            + (f'<c:val val="{value}"/>' if value is not None else "") + look + "</c:errBars>")


def barred(kind: str, bars: str, axes: str = BASE, way: str = "col", grouping: str = "", more: str = "",
           blanks: str = "gap", **ser) -> str:
    return space(plot(kind, series(kind, errors=bars, **ser) + more, way=way, grouping=grouping) + axes,
                 blanks=blanks)


LABELS = ('<c:dLbls><c:numFmt formatCode="0.0" sourceLinked="0"/><c:spPr/>' + text() + '<c:dLblPos val="r"/>'
          + "".join(f'<c:show{n} val="{int(n in ("Val", "CatName"))}"/>' for n in
                    ("LegendKey", "Val", "CatName", "SerName", "Percent", "BubbleSize")) + "</c:dLbls>")


def two(first: str = "bar", then: str = "line", way: str = "col", swapped: bool = False, vary: int = 0,
        **second) -> str:
    """``first`` on the axes 1 and 2, ``then`` on 3 and 4 (or ``swapped`` in the file), the second pair as
    ``second`` states it."""
    kinds = {"scatter": "valAx"}
    value = {"crosses": "autoZero", "delete": 0, **{k[6:]: v for k, v in second.items() if k.startswith("value_")}}
    names = {"delete": 0, **{k[5:]: v for k, v in second.items() if k.startswith("name_")}}
    own = {k[4:]: v for k, v in second.items() if k.startswith("own_")}
    first_value = {k[6:]: v for k, v in second.items() if k.startswith("first_")}
    lying = way == "bar"
    pairs = (axis(kinds.get(first, "catAx"), 1, 2, "l" if lying else "b", **own)
             + axis("valAx", 2, 1, "b" if lying else "l", **{**own, **first_value})
             + axis(kinds.get(then, "catAx"), 3, 4, "b", **names) + axis("valAx", 4, 3, "r", **value))
    high = tuple(v * 10 for v in VALUES)
    plots = [plot(first, series(first, 0, LOW, look="" if vary else None), way=way, vary=vary),
             plot(then, series(then, 1, high, look=GREY if then == "bar" else None), axes=(3, 4))]
    return space("".join(reversed(plots) if swapped else plots) + pairs)


CASES: dict[str, str] = {
    # the legend of a chart with one series
    "legend-bar-two-points": listed("bar", key(), TWO),
    "legend-bar-entry-0-deleted": listed("bar", key("b", 0), TWO),
    "legend-bar-entry-1-deleted": listed("bar", key("b", 1), TWO),
    "legend-bar-vary-own-point": listed("bar", key(), ONE, 1, look=""),
    "legend-bar-vary-entry-2-deleted": listed("bar", key("b", 2), "", 1, look=""),
    "legend-bar-right": listed("bar", key("r"), ONE),
    "legend-lying-right": listed("bar", key("r"), ONE, axes=LYING, way="bar"),
    "legend-lying-reversed-right": listed("bar", key("r"), ONE, way="bar", axes=axis("catAx", 1, 2, "l", way="maxMin")
                                          + axis("valAx", 2, 1, "t")),
    "legend-stacked-right": listed("bar", key("r"), ONE, grouping="stacked"),
    "legend-stacked-vary": listed("bar", key(), "", 1, grouping="stacked", look=""),
    "legend-area-own-point": listed("area", key(), ONE.replace('<c:invertIfNegative val="0"/>', "")),
    "legend-area-vary": listed("area", key(), "", 1, look=""),
    "legend-pie-own-points": listed("pie", key(), RINGS, 1, look=""),
    "legend-pie-entry-1-deleted": listed("pie", key("b", 1), RINGS, 1, look=""),
    "legend-pie-not-varied": listed("pie", key(), RINGS, 0),
    "legend-doughnut-own-points": listed("doughnut", key(), RINGS, 1, look=""),
    "legend-doughnut-two-rings": listed("doughnut", key("b", 1), RINGS, 1, look="",
                                        more=series("doughnut", 1, LOW, look="")),
    "legend-bubble-own-point": listed("bubble", key(), ONE, axes=NUMERIC),
    "legend-unnamed-series": listed("bar", key(), ONE, named=False),
    "legend-no-categories": listed("bar", key(), ONE, names=()),
    "legend-no-name-no-categories": listed("bar", key(), "", names=(), named=False),
    "legend-two-plots-one-series-each": space(
        plot("bar", series("bar", points=ONE)) + plot("line", series("line", 1)) + BASE, key()),
    "legend-long-names": listed("bar", key(), ONE, names=tuple(f"Region {i} north" for i in range(1, 6))),
    "legend-long-names-right": listed("bar", key("r"), ONE, names=tuple(f"Region {i} north" for i in range(1, 6))),
    **{f"legend-marker-{size}": listed("line", key(), point(1, marker("square", size, fill(RED), NO_LINE)))
       .replace('size val="6"', f'size val="{size + 1}"') for size in (3, 5, 7, 9, 14, 30)},
    # two plots on two pairs of axes: bars reach 2, the other plot 50
    "axes-second-max": two(value_crosses="max", name_delete=1),
    "axes-second-at-zero": two(name_delete=1),
    "axes-second-min": two(value_crosses="min", name_delete=1),
    "axes-second-unstated": two(value_crosses=None, name_delete=1),
    "axes-second-names-shown": two(),
    "axes-second-names-shown-max": two(value_crosses="max"),
    "axes-second-value-deleted": two(value_delete=1, name_delete=1),
    "axes-second-value-deleted-max": two(value_delete=1, name_delete=1, value_crosses="max"),
    "axes-first-deleted": two(own_delete=1, name_delete=1, value_crosses="max"),
    "axes-all-deleted": two(own_delete=1, name_delete=1, value_delete=1),
    "axes-second-value-only-deleted": two(value_delete=1),
    "axes-second-no-labels": two(value_labels="none", name_labels="none"),
    "axes-bars-and-bars": two("bar", "bar", name_delete=1),
    "axes-area-and-line": two("area", "line", name_delete=1),
    "axes-line-and-line": two("line", "line", name_delete=1),
    "axes-bars-and-scatter": two("bar", "scatter", name_delete=0),
    "axes-bars-and-scatter-max": two("bar", "scatter", name_delete=1, value_crosses="max"),
    "axes-bars-and-scatter-deleted": two("bar", "scatter", name_delete=1, value_delete=1),
    "axes-bars-and-scatter-one-pair": space(plot("bar", series("bar", 0, LOW)) + plot("scatter", series("scatter", 1))
                                            + BASE),
    "axes-line-and-scatter": two("line", "scatter", name_delete=1, value_crosses="max"),
    "axes-lying-and-scatter": two("bar", "scatter", way="bar", name_crosses="max", name_labels="nextTo"),
    "axes-lying-and-scatter-hidden-y": two("bar", "scatter", way="bar", name_crosses="max", value_labels="none",
                                           value_crosses="max", own_labels="nextTo"),
    "axes-lying-and-line": two("bar", "line", way="bar", name_delete=1, value_crosses="max"),
    "axes-scatter-and-scatter": two("scatter", "scatter", name_delete=1, value_crosses="max"),
    "axes-second-plot-first-in-file": two(name_delete=1, swapped=True),
    "axes-first-without-labels": two(name_delete=1, first_labels="none"),
    "axes-names-first-without-labels": two(own_labels="none"),
    "axes-names-second-at-max": two(name_crosses="max", value_crosses="max"),
    "axes-shared-limit-on-kept": two(value_delete=1, name_delete=1, first_limits='<c:max val="80"/><c:min val="0"/>'),
    "axes-shared-limit-on-deleted": two(value_delete=1, name_delete=1, value_limits='<c:max val="80"/><c:min val="0"/>'),
    "axes-bars-vary-beside-a-line": two(name_delete=1, value_crosses="max", vary=1),
    "axes-names-reversed-second-max": two(name_way="maxMin", name_delete=1, value_crosses="max"),
    "axes-second-wide-labels": two(name_delete=1, value_limits='<c:max val="1000000"/><c:min val="0"/>'),
    # error bars
    "errors-bar-caps": barred("bar", errors(cap=1)),
    "errors-bar-unstated-look": barred("bar", errors(cap=1, look="")),
    "errors-bar-percentage-minus": barred("bar", errors("y", "minus", "percentage", 100)),
    "errors-bar-percentage-both": barred("bar", errors("y", "both", "percentage", 20, 1)),
    "errors-bar-deviation": barred("bar", errors(kind="stdDev", value=1, cap=1)),
    "errors-bar-standard-error": barred("bar", errors(kind="stdErr", value=None, cap=1)),
    "errors-bar-custom": barred("bar", errors(kind="cust", value=None, cap=1, plus=(1, 0.5, None, -1, 2),
                                              minus=(0.5, 1, 1))),
    "errors-bar-negative-plus": barred("bar", errors(sides="plus", cap=1), values=(3, -2, 2, -4, 3)),
    "errors-bar-negative-percentage": barred("bar", errors(sides="plus", kind="percentage", value=50, cap=1),
                                             values=(3, -2, 2, -4, 3)),
    "errors-bar-past-the-axis": barred("bar", errors(value=4, cap=1)),
    "errors-lying": barred("bar", errors(None, cap=1), LYING, "bar"),
    "errors-lying-reversed": barred("bar", errors("x", "plus", cap=1), way="bar",
                                    axes=axis("catAx", 1, 2, "l", way="maxMin") + axis("valAx", 2, 1, "b", way="maxMin")),
    "errors-line": barred("line", errors(cap=1)),
    "errors-line-no-direction": barred("line", errors(None, "minus", "percentage", 100)),
    "errors-scatter-both-ways": barred("scatter", errors("x", cap=1) + errors("y", value=0.5, cap=1), NUMERIC),
    "errors-scatter-x": barred("scatter", errors("x", "minus", "percentage", 100), NUMERIC),
    "errors-scatter-no-direction": barred("scatter", errors(None, cap=1), NUMERIC),
    "errors-scatter-x-deviation": barred("scatter", errors("x", kind="stdDev", value=1, cap=1), NUMERIC),
    "errors-area": barred("area", errors(cap=1)),
    "errors-bubble": barred("bubble", errors("y", cap=1), NUMERIC),
    "errors-stacked": barred("bar", errors(value=0.5, cap=1), grouping="stacked",
                             more=series("bar", 1, LOW, shape(fill(ORANGE)), errors=errors(value=0.5, cap=1))),
    "errors-percent-stacked": barred("bar", errors(value=0.1, cap=1), grouping="percentStacked",
                                     more=series("bar", 1, LOW, shape(fill(ORANGE)))),
    "errors-two-clustered": barred("bar", errors(cap=1), more=series("bar", 1, LOW, shape(fill(ORANGE)),
                                                                     errors=errors(cap=1, look=shape(line(RED, 38100))))),
    "errors-blank-point": barred("line", errors(cap=1), values=(3, None, 2, 4, 3)),
    "errors-blank-as-zero": barred("line", errors(cap=1), values=(3, None, 2, 4, 3), blanks="zero"),
    "errors-wide-line": barred("scatter", errors("y", cap=1, look=shape(line(RED, 57150))), NUMERIC),
    "errors-no-line": barred("bar", errors(cap=1, look=shape(NO_LINE))),
    "errors-width-only": barred("bar", errors(cap=1, look=shape('<a:ln w="28575"/>'))),
    "errors-dashed": barred("bar", errors(cap=1, look=shape(line(GREEN, 19050, '<a:prstDash val="dash"/>')))),
    "errors-custom-one-value": barred("bar", errors(kind="cust", value=None, cap=1, plus=(1,), minus=(0.5,))),
    "errors-past-a-stated-maximum": barred("bar", errors(cap=1), axes=axis("catAx", 1, 2, "b") + axis(
        "valAx", 2, 1, "l", limits='<c:max val="5"/><c:min val="2.5"/>')),
    "errors-line-past-a-stated-maximum": barred("line", errors(cap=1), axes=axis("catAx", 1, 2, "b") + axis(
        "valAx", 2, 1, "l", limits='<c:max val="5"/><c:min val="2.5"/>')),
    "errors-varied-points": space(plot("bar", series("bar", look="", errors=errors(cap=1, look="")), vary=1) + BASE, key()),
    "errors-half-value": barred("bar", errors(kind="stdDev", value=0.5, cap=1)),
    # c:varyColors left out, as other programs write it, the series' colour stated
    "legend-absent-bar-own-fill": listed("bar", key(), "", None),
    "legend-absent-stacked": listed("bar", key(), "", None, grouping="stacked", look=""),
    "legend-absent-line": listed("line", key(), "", None),
    "legend-absent-scatter": listed("scatter", key(), "", None, axes=NUMERIC),
    # a scatter's x and y in labels with a format of their own
    "labels-scatter-own-format": space(plot("scatter", series("scatter", errors=LABELS)) + NUMERIC),
}


def stated(chart: str, code: str, xs) -> str:
    """``chart`` with its x values ``xs`` from a sheet, their format ``code``."""
    points = "".join(f'<c:pt idx="{i}"><c:v>{x}</c:v></c:pt>' for i, x in enumerate(xs))
    held = (f'<c:xVal><c:numRef><c:f>Sheet1!$A$2:$A$6</c:f><c:numCache><c:formatCode>{code}</c:formatCode>'
            f'<c:ptCount val="{len(xs)}"/>{points}</c:numCache></c:numRef></c:xVal>')
    head, tail = chart.index("<c:xVal>"), chart.index("</c:xVal>") + len("</c:xVal>")
    return chart[:head] + held + chart[tail:]


# a legend of x values that state a format
CASES |= {
    "legend-scatter-x-decimals": stated(CASES["legend-absent-scatter"], "0.00", (1.5, 1234.5678, 3, 4, 5)),
    "legend-scatter-x-dates": stated(CASES["legend-absent-scatter"], "yyyy\\-mm\\-dd",
                                     (46000, 46031, 46059, 46090, 46120)),
    "legend-bubble-x-decimals": stated(CASES["legend-bubble-own-point"], "0.00", (1.5, 1234.5678, 3, 4, 5)),
}


#: What the pictures answer.
ANSWER = {
    "legend": "the only series of a chart, not an area's, with a point that has a c:marker or c:spPr, or whose colours "
              "vary (c:varyColors 1 or absent; stacked bars too): its categories (a scatter's x values), each in its "
              "point's look, first to last whatever way the axis runs; else the series. A c:legendEntry deleted is a "
              "category there, in a pie and a doughnut too. An x is written plainly, whatever format the x values "
              "state",
    "legend_marker": "no larger than the key, 0.549 of the text's size rounded up: 5 pt at 9 pt, 6 pt at 10 pt",
    "second_value_axis": "crosses max: right of the plot; else left of the first; the other way round where the axis "
                         "it crosses is reversed. The first pair is the one first in the file's axes",
    "deleted_value_axis": "either one deleted: every plot on one scale, that of the axis kept, its limits with it",
    "second_other_axis": "under the first pair's, or over the plot where it crosses at max",
    "scatter": "without an x axis of its own shown, x counts categories: 1 at the first",
    "labels": "a scatter's x in a label takes the label's own format, as its y does",
    "error_amounts": "fixedVal the value; percentage of the point's value; stdErr the sample deviation over root n; "
                     "stdDev that many sample deviations round the mean; cust its own numbers, a negative one the other "
                     "way, one number for every point, none for a missing one",
    "error_look": "a cap 4.5 pt long, cut at the axis' ends without its cap; no c:spPr: a 0.5 pt line in the automatic "
                  "colour; over bars and areas, under lines and markers; c:errDir counts in a scatter only",
    "error_scale": "an automatic axis reaches the bars' ends",
    "second_ticks": "a second axis without labels has its ticks at the first axis",
    "area": "unstated c:crossBetween: in bands where bars or a line are drawn with it",
    "right_edge": "the half of a last number that overhangs the plot stands beside a second axis' labels, not past them",
    "not_followed": "two scatters on two pairs of axes; a value axis that crosses reversed names stands at the top; an "
                    "unlabelled series without a name is Series1 in the legend; marks past a stated minimum are cut; "
                    "the unit of an axis with stated limits is taken from them; an area's error bars at the plot's "
                    "edge are cut to it",
}


def main() -> int:
    p.CASES = CASES
    data, shots = p.deck(), []
    with p.oracle.session() as ppt:
        ppt.launch()
        for number in range(1, len(p.slides()) + 1):
            shot = ppt.capture_window(p.SHOW, data, name=NAME, args=[str(number)])
            if not shot:
                print(number, shot.outcome, shot.detail)
                return 1
            shots.append(shot.path)
            print(number, shot.path, flush=True)
        pdf = ppt.export_pdf(data, name=NAME)
        if not pdf:
            print(pdf.outcome, pdf.detail)
            return 1
    version = __import__("plistlib").loads(p.APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": " ".join(__doc__.split("\n\n")[0].split()) + " Generated by probes/chart_combined_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "date": date.today().isoformat(),
           "answer": ANSWER, "captures": [s.name for s in shots], "pdf": pdf.path.name, "painted": p.painted(pdf.path)}
    where = sys.argv[1] if len(sys.argv) > 1 else p.OBSERVATIONS / f"{NAME}.json"
    with open(where, "w", encoding="utf-8") as made:
        made.write(json.dumps(out, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
