#!/usr/bin/env python3
"""How does PowerPoint draw a data point's own look (`c:dPt`) in line, scatter and radar charts:
its marker (`c:marker`), the line to it (its own `c:spPr`), what each takes from the series where
it leaves something out, `c:varyColors`, data labels beside a larger marker, and the legend
(round 80, lane markers)?

Every case (``CASES``) is a made-up chart of five points (3, 5, 2, 4, 3), its series an orange
2 pt line with 12 pt orange circles outlined in 1.5 pt blue unless the case says otherwise, its
axes not shown. Six stand on a slide, on the cream slide of the VRT's
``authoring-integration.pptx``. Each deck is drawn by PowerPoint (en_US) through the oracle
Session: every slide's window at 100 % is captured, which is where the colours and shapes were
read, and the PDF, which agrees with it, gives the sizes. The observation lists, by case, what the
PDF paints in the chart in order: each filled path (`fill`), stroked path (`line`, width in
points) and text, with its box in points from the chart's left top.

Word draws the same rules (27 such charts in two made-up documents, their windows captured
2026-12-26), so ``ooxml-chart`` applies them for both.

    python crates/ooxml-oracle/powerpoint/probes/chart_point_markers_probe.py
"""

from __future__ import annotations

import ctypes
import io
import json
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from chart_rules_probe import DECK, SHOW as SHOW_FIRST  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

OBSERVATION = "chart-point-markers-2026-12-26"
#: ``chart_rules_probe.SHOW`` with the slide's number as the third argument.
SHOW = SHOW_FIRST.replace("(view of w) number 1", "(view of w) number ((item 3 of argv) as integer)")
ORANGE, RED, GREEN, BLUE = "ED8B00", "DA291C", "00A651", "0000FF"
C = "http://schemas.openxmlformats.org/drawingml/2006/chart"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
VALUES, LOW = (3, 5, 2, 4, 3), (1, 2, 1, 1, 2)
NO_LINE = "<a:ln><a:noFill/></a:ln>"
WIDE = '<a:ln w="76200"/>'


def fill(colour: str) -> str:
    return f'<a:solidFill><a:srgbClr val="{colour}"/></a:solidFill>'


def line(colour: str, width: int = 19050, dash: str = "") -> str:
    return f'<a:ln w="{width}">{fill(colour)}{dash}</a:ln>'


def shape(*parts: str) -> str:
    return "<c:spPr>" + "".join(parts) + "</c:spPr>"


def marker(symbol: str | None = None, size: int | None = None, *look: str) -> str:
    return ("<c:marker>" + (f'<c:symbol val="{symbol}"/>' if symbol else "")
            + (f'<c:size val="{size}"/>' if size else "") + (shape(*look) if look else "") + "</c:marker>")


def point(index: int, own: str = "", look: str = "") -> str:
    return f'<c:dPt><c:idx val="{index}"/>{own}<c:bubble3D val="0"/>{look}</c:dPt>'


def literal(kind: str, values) -> str:
    points = "".join(f'<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>' for i, v in enumerate(values))
    return f'<c:{kind}><c:ptCount val="{len(values)}"/>{points}</c:{kind}>'


CATEGORIES = f'<c:cat>{literal("strLit", "ABCDE")}</c:cat>'
LINE, MARKER = shape(line(ORANGE, 25400)), marker("circle", 12, fill(ORANGE), line(BLUE))
CIRCLE, LARGE = marker("circle", 12), marker("circle", 20, fill(RED), line(RED))
SEGMENT = shape(line(GREEN, 57150))
TWO_LARGE = "".join(point(i, marker("circle", 36, fill(RED), line(RED))) for i in (1, 3))


def series(kind: str = "line", look: str = LINE, mark: str = MARKER, points: str = "", labels: str = "",
           values=VALUES, smooth: int = 0, index: int = 0) -> str:
    if kind == "scatter":
        data = f'<c:xVal>{literal("numLit", (1, 2, 3, 4, 5))}</c:xVal><c:yVal>{literal("numLit", values)}</c:yVal>'
    else:
        data = f'{CATEGORIES}<c:val>{literal("numLit", values)}</c:val>'
    end = "" if kind in ("radar", "bar") else f'<c:smooth val="{smooth}"/>'
    return (f'<c:ser><c:idx val="{index}"/><c:order val="{index}"/><c:tx><c:v>S{index}</c:v></c:tx>'
            f"{look}{mark}{points}{labels}{data}{end}</c:ser>")


def chart(kind: str = "line", vary: int | None = 0, legend: bool = False, before: str = "", own: str | None = None,
          **parts) -> str:
    varied = "" if vary is None else f'<c:varyColors val="{vary}"/>'
    body = varied + (own or series(kind, **parts))
    body = {"line": f'<c:lineChart><c:grouping val="standard"/>{body}<c:marker val="1"/>',
            "bar": f'<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{body}',
            "scatter": f'<c:scatterChart><c:scatterStyle val="lineMarker"/>{body}',
            "radar": f'<c:radarChart><c:radarStyle val="marker"/>{body}'}[kind]
    body += f'<c:axId val="1"/><c:axId val="2"/></c:{kind}Chart>'

    def axis(name: str, own: int, other: int, side: str, limits: str) -> str:
        return (f'<c:{name}><c:axId val="{own}"/><c:scaling><c:orientation val="minMax"/>{limits}</c:scaling>'
                f'<c:delete val="{0 if kind == "radar" else 1}"/><c:axPos val="{side}"/>'
                '<c:numFmt formatCode="General" sourceLinked="0"/><c:majorTickMark val="none"/>'
                '<c:minorTickMark val="none"/><c:tickLblPos val="none"/>'
                f'<c:crossAx val="{other}"/><c:crosses val="autoZero"/></c:{name}>')

    limits = '<c:max val="6"/><c:min val="0"/>'
    across = axis("valAx", 1, 2, "b", limits) if kind == "scatter" else axis("catAx", 1, 2, "b", "")
    key = '<c:legend><c:legendPos val="b"/><c:overlay val="0"/></c:legend>' if legend else ""
    return (f'{HEAD}<c:chartSpace xmlns:c="{C}" xmlns:a="{A}" xmlns:r="{R}"><c:roundedCorners val="0"/><c:chart>'
            f'<c:autoTitleDeleted val="1"/><c:plotArea><c:layout/>{before}{body}{across}'
            f'{axis("valAx", 2, 1, "l", limits)}</c:plotArea>{key}<c:plotVisOnly val="1"/>'
            f'<c:dispBlanksAs val="gap"/></c:chart>{shape(fill("FFFFFF"))}</c:chartSpace>')


def labels(position: str | None = None) -> str:
    place = f'<c:dLblPos val="{position}"/>' if position else ""
    shown = "".join(f'<c:show{name} val="{int(name == "Val")}"/>'
                    for name in ("LegendKey", "Val", "CatName", "SerName", "Percent", "BubbleSize"))
    return (f'<c:dLbls><c:spPr><a:noFill/></c:spPr><c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="1000"/></a:pPr>'
            f'<a:endParaRPr lang="en-US"/></a:p></c:txPr>{place}{shown}</c:dLbls>')


BARS = ('<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>'
        + series("bar", shape(fill("CCCCCC")), "", values=LOW, index=1)
        + '<c:axId val="1"/><c:axId val="2"/></c:barChart>')


def second(**parts) -> str:
    return series() + series(values=LOW, index=1, **parts)


def bar(points: str = "", vary: int | None = 0, look: str = shape(fill("888888"))) -> str:
    return chart("bar", vary, True, look=look, mark="",
                 points=points.replace("<c:bubble3D", '<c:invertIfNegative val="0"/><c:bubble3D'))


def varying(kind: str, vary: int | None, bars: bool) -> str:
    """A series of automatic markers and line, alone or with bars on axes of their own beside it."""
    alone = chart(kind, vary, look="", mark=CIRCLE)
    if not bars:
        return alone
    axes = "".join(
        f'<c:{name}><c:axId val="{own}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="1"/>'
        f'<c:axPos val="{side}"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="none"/>'
        f'<c:crossAx val="{other}"/><c:crosses val="autoZero"/></c:{name}>'
        for name, own, other, side in (("catAx", 3, 4, "b"), ("valAx", 4, 3, "r")))
    plot = BARS.replace('axId val="1"', 'axId val="3"').replace('axId val="2"', 'axId val="4"')
    return alone.replace("<c:layout/>", "<c:layout/>" + plot).replace("</c:plotArea>", axes + "</c:plotArea>")


CASES: dict[str, str] = {
    # what a point's marker takes from the series
    "marker-fill-only": chart(points=point(2, marker(None, None, fill(RED)))),
    "marker-size-only": chart(points=point(2, marker(None, 24))),
    "marker-symbol-only": chart(points=point(2, marker("square"))),
    "marker-same-symbol-only": chart(points=point(2, marker("circle"))),
    "marker-line-only": chart(points=point(2, marker(None, None, line(GREEN, 38100)))),
    "marker-empty": chart(points=point(2, "<c:marker/>")),
    "marker-auto-symbol": chart(points=point(2, marker("auto", 20, fill(RED)))),
    "marker-auto-symbol-series-unstated": chart(mark="", points=point(2, marker("auto", 20, fill(RED)))),
    "marker-no-fill-and-no-line": chart(points=point(2, marker(None, None, "<a:noFill/>", line(GREEN)))
                                        + point(3, marker(None, None, fill(RED), NO_LINE))),
    "marker-line-width-only": chart(mark=marker("circle", 14, fill(RED), WIDE),
                                    points=point(2, marker(None, None, fill(GREEN), WIDE))),
    "marker-none-at-a-point": chart(points=point(2, marker("none"))),
    "series-none-point-full": chart(mark=marker("none"), points=point(2, LARGE)),
    "series-none-point-without-symbol": chart(mark=marker("none"), points=point(2, marker(None, 20, fill(RED)))),
    "second-series": chart(own=second(points=point(1, "", shape(fill(RED))) + point(2, marker(None, None, fill(RED)))
                                      + point(3, marker(None, None, line(GREEN, 38100))))),
    # the line to a point
    "segment": chart(points=point(2, "", SEGMENT)),
    "segment-and-fill": chart(points=point(2, "", shape(fill(RED), line(GREEN, 57150)))),
    "segment-none": chart(points=point(2, "", shape(NO_LINE))),
    "segment-width-only": chart(points=point(2, "", shape(WIDE))),
    "segment-unstated": chart(points=point(2, "", shape(fill(RED)))),
    "segment-dashed-no-width": chart(points=point(
        2, "", shape(f'<a:ln>{fill(GREEN)}<a:prstDash val="sysDash"/></a:ln>'))),
    "segment-smooth": chart(smooth=1, points=point(2, marker("none"), SEGMENT)),
    # the other charts with markers
    "scatter": chart("scatter", points=point(0, "", SEGMENT) + point(2, LARGE, SEGMENT)),
    "scatter-dots": chart("scatter", look=shape(NO_LINE),
                          points=point(2, marker("none")) + point(3, marker(None, 20, fill(RED)))),
    "radar": chart("radar", points=point(0, "", SEGMENT) + point(2, LARGE, shape(line(RED, 57150)))),
    "combined-with-bars": chart(before=BARS, points=point(2, LARGE, SEGMENT)),
    # automatic looks
    "vary-nothing-stated": chart(vary=1, look="", mark=""),
    "vary-series-line": chart(vary=1, mark=CIRCLE),
    "vary-series-marker": chart(vary=1, look=""),
    "vary-own-points": chart(vary=1, look="", mark=CIRCLE,
                             points=point(2, marker(None, 24, fill(RED))) + point(3, "", shape(WIDE))),
    "vary-two-series": chart(vary=1, own=series(look="", mark=CIRCLE)
                             + series(look="", mark=CIRCLE, values=LOW, index=1)),
    "vary-absent-bar": bar(vary=None, look=""),
    "vary-absent-two-series-radar": chart("radar", None, own=series("radar", look="", mark=CIRCLE)
                                          + series("radar", look="", mark=CIRCLE, values=LOW, index=1)),
    **{f"vary-{'absent' if vary is None else vary}-{kind}{'-with-bars' if bars else ''}": varying(kind, vary, bars)
       for bars in (False, True) for kind in ("line", "scatter", "radar") for vary in (None, 0, 1)},
    "series-automatic-marker": chart(mark=CIRCLE),
    "series-marker-no-line": chart(mark=marker("circle", 14, fill(RED), NO_LINE)),
    "series-marker-no-size": chart(mark=marker("circle")),
    "series-line-width-only": chart(look=shape('<a:ln w="38100"/>'), mark=CIRCLE),
    "series-line-no-width": chart(look=shape(f"<a:ln>{fill(ORANGE)}</a:ln>"),
                                  mark=marker("circle", 12, fill(ORANGE), f"<a:ln>{fill(BLUE)}</a:ln>")),
    # labels beside a larger marker, and beside none
    "labels-unstated": chart(points=TWO_LARGE, labels=labels()),
    **{f"labels-{p}": chart(points=TWO_LARGE, labels=labels(p)) for p in ("t", "b", "l", "ctr")},
    "labels-at-no-marker": chart(points=point(1, marker("none")) + point(3, marker("none")), labels=labels("r")),
    "labels-scatter-r": chart("scatter", points=TWO_LARGE, labels=labels("r")),
    "labels-scatter-t": chart("scatter", points=TWO_LARGE, labels=labels("t")),
    "labels-radar": chart("radar", points=TWO_LARGE, labels=labels()),
    # the legend: a lone series with a formatted point lists its categories
    "legend-line": chart(legend=True),
    "legend-line-own-point": chart(legend=True, points=point(0, LARGE) + point(2, "", SEGMENT)),
    "legend-line-point-as-series": chart(legend=True, points=point(1, MARKER, LINE)),
    "legend-line-bare-point": chart(legend=True, points=point(1)),
    "legend-two-series-own-point": chart(legend=True, own=second(points=point(0, LARGE))),
    "legend-vary": chart(vary=1, legend=True, look="", mark=CIRCLE),
    "legend-scatter-own-point": chart("scatter", legend=True, points=point(0, LARGE)),
    "legend-radar-own-point": chart("radar", legend=True, points=point(0, LARGE)),
    "legend-dots-one-recoloured": chart(legend=True, look=shape(NO_LINE), mark=marker("circle", 12, fill(ORANGE)),
                                        points=point(1, marker("circle", 20, fill(RED)), shape(NO_LINE))),
    "legend-bar-own-point": bar(point(1, "", shape(fill(RED)))),
    "legend-bar-bare-point": bar(point(1)),
    "legend-bar-vary": bar(vary=1),
}
#: Each frame on a slide: left, top, width, height, EMU.
FRAMES = [(100000 + (i % 3) * 3020000, 130000 + (i // 3) * 2470000, 2900000, 2350000) for i in range(6)]
#: What the pictures answer.
ANSWER = {
    "marker_symbol": "the series' where the point names none or auto; a series' none stays none",
    "marker_size": "the point's; without one the series' where the point names no symbol, else 5 pt",
    "marker_look": "c:marker/c:spPr replaces the series' whole: a fill or line it leaves out is the series' accent "
                   "(0.5 pt; a line's colour without a width 0.5 pt too), a line's width without a colour in the "
                   "accent; without c:spPr the series' look",
    "marker_and_c_spPr": "the point's own c:spPr leaves its marker as it is",
    "segment": "the point's c:spPr replaces the series' for the line that ends at it (a radar's first point closes "
               "the ring): no a:ln is the accent at 1.5 pt, a width alone the accent, a colour alone 1.5 pt (a series' too), "
               "noFill a gap",
    "vary_colors": "1 or absent, with one series in the whole chart (bars beside it, and nothing varies): markers without c:spPr and lines without a colour take the accents by point, "
                   "unstated symbols the cycle",
    "series_automatic_marker": "the series' accent, whatever colour its line has",
    "labels": "line and scatter: off the point's own marker (one without: as a 5 pt one); radar: off the series'",
    "legend_not_followed": "one series and any point with a c:marker or c:spPr: the legend lists the categories, "
                           "each with its point's look, in bar charts too and with varyColors 0; a c:dPt without "
                           "either, or two series: the series. Its markers are 6 pt for 12 and 20 pt ones",
    "bars_not_followed": "one bar series without c:varyColors varies too",
    "sizes_not_followed": "a series' marker without c:size is 5 pt, without c:marker 7 pt; a series' line with a "
                          "width and no colour has that width",
}


def slides() -> list[list[str]]:
    names = list(CASES)
    return [names[i:i + 6] for i in range(0, len(names), 6)]


def deck() -> bytes:
    with zipfile.ZipFile(DECK) as source:
        parts = {n: source.read(n) for n in source.namelist()
                 if not re.match(r"ppt/(slides|charts|embeddings|media)/", n)}
        slide = source.read("ppt/slides/slide1.xml").decode()
    head, tail = slide[:slide.index("</p:grpSpPr>") + 12], slide[slide.index("</p:spTree>"):]
    types = re.sub(r'<Override PartName="/ppt/(slides|charts|embeddings)/[^>]*/>', "",
                   parts["[Content_Types].xml"].decode())
    links = re.sub(r'<Relationship Id="rId2"[^>]*/>', "", parts["ppt/_rels/presentation.xml.rels"].decode())
    office, ids, count = "application/vnd.openxmlformats-officedocument", "", 0
    for number, names in enumerate(slides(), 1):
        frames, rels = "", f'<Relationship Id="rId1" Type="{R}/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>'
        for k, (name, (x, y, w, h)) in enumerate(zip(names, FRAMES), 2):
            count += 1
            parts[f"ppt/charts/chart{count}.xml"] = CASES[name].encode()
            types = types.replace("</Types>", f'<Override PartName="/ppt/charts/chart{count}.xml" '
                                              f'ContentType="{office}.drawingml.chart+xml"/></Types>')
            rels += f'<Relationship Id="rId{k}" Type="{R}/chart" Target="../charts/chart{count}.xml"/>'
            frames += (f'<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{k}" name="{name}"/><p:cNvGraphicFramePr/>'
                       f'<p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/>'
                       f'</p:xfrm><a:graphic><a:graphicData uri="{C}"><c:chart xmlns:c="{C}" r:id="rId{k}"/>'
                       "</a:graphicData></a:graphic></p:graphicFrame>")
        parts[f"ppt/slides/slide{number}.xml"] = (head + frames + tail).encode()
        parts[f"ppt/slides/_rels/slide{number}.xml.rels"] = (
            f'{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}'
            "</Relationships>").encode()
        types = types.replace("</Types>", f'<Override PartName="/ppt/slides/slide{number}.xml" '
                                          f'ContentType="{office}.presentationml.slide+xml"/></Types>')
        ids += f'<p:sldId id="{255 + number}" r:id="rId{100 + number}"/>'
        links = links.replace("</Relationships>", f'<Relationship Id="rId{100 + number}" Type="{R}/slide" '
                                                  f'Target="slides/slide{number}.xml"/></Relationships>')
    parts["[Content_Types].xml"] = types.encode()
    parts["ppt/_rels/presentation.xml.rels"] = links.encode()
    parts["ppt/presentation.xml"] = re.sub(rb"<p:sldIdLst>.*?</p:sldIdLst>", f"<p:sldIdLst>{ids}</p:sldIdLst>".encode(),
                                           parts["ppt/presentation.xml"])
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for name, data in parts.items():
            made.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), data)
    return out.getvalue()


def painted(pdf: Path) -> dict[str, list[str]]:
    """What each case's chart paints, in order: ``fill|line COLOUR [width] left top right bottom``,
    points from the chart's left top (its own white left out)."""
    import pypdfium2 as pdfium
    import pypdfium2.raw as raw

    def colour(get, obj) -> str:
        channels = [ctypes.c_uint() for _ in range(4)]
        get(obj.raw, *channels)
        return "%02X%02X%02X" % tuple(c.value for c in channels[:3])

    found: dict[str, list[str]] = {name: [] for name in CASES}
    for page, names in zip(pdfium.PdfDocument(str(pdf)), slides()):
        height = page.get_height()
        for obj in page.get_objects(max_depth=10):
            left, bottom, right, top = obj.get_bounds()
            box = (left, height - top, right, height - bottom)
            at = next((i for i, (x, y, w, h) in enumerate(FRAMES[:len(names)])
                       if x / 12700 <= (box[0] + box[2]) / 2 <= (x + w) / 12700
                       and y / 12700 <= (box[1] + box[3]) / 2 <= (y + h) / 12700), None)
            if at is None or box[2] - box[0] > 300:
                continue
            x, y = FRAMES[at][0] / 12700, FRAMES[at][1] / 12700
            place = "%.1f %.1f %.1f %.1f" % (box[0] - x, box[1] - y, box[2] - x, box[3] - y)
            if obj.type == raw.FPDF_PAGEOBJ_TEXT:
                found[names[at]].append(f"text {place}")
            elif obj.type == raw.FPDF_PAGEOBJ_PATH:
                mode, stroked, width = ctypes.c_int(), ctypes.c_int(), ctypes.c_float()
                raw.FPDFPath_GetDrawMode(obj.raw, mode, stroked)
                raw.FPDFPageObj_GetStrokeWidth(obj.raw, width)
                if mode.value and colour(raw.FPDFPageObj_GetFillColor, obj) != "FFFFFF":
                    found[names[at]].append(f"fill {colour(raw.FPDFPageObj_GetFillColor, obj)} {place}")
                if stroked.value:
                    found[names[at]].append(
                        f"line {colour(raw.FPDFPageObj_GetStrokeColor, obj)} {width.value / 12700:.3g} {place}")
    return found


def main() -> int:
    data, shots = deck(), []
    assert "item 3 of argv" in SHOW, "chart_rules_probe.SHOW goes to slide 1"
    with oracle.session() as ppt:
        ppt.launch()
        for number in range(1, len(slides()) + 1):
            shot = ppt.capture_window(SHOW, data, name="chart-point-markers", args=[str(number)])
            if not shot:
                print(number, shot.outcome, shot.detail)
                return 1
            shots.append(shot.path.name)
        pdf = ppt.export_pdf(data, name="chart-point-markers")
        if not pdf:
            print(pdf.outcome, pdf.detail)
            return 1
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": " ".join(__doc__.split("\n\n")[0].split()) + " Generated by probes/chart_point_markers_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "date": date.today().isoformat(),
           "answer": ANSWER, "captures": shots, "pdf": pdf.path.name, "painted": painted(pdf.path)}
    (OBSERVATIONS / "chart-point-markers.json").write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps(ANSWER, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
