#!/usr/bin/env python3
"""Where does PowerPoint put a chart's plot, axis labels and automatic title in the cases
``chart_rules_probe.py`` left open (Phase 4 R3c-3 PR3)?

- Horizontal bars under an automatic layout: all negative, mixed, positive, with the category
  labels ``nextTo`` or ``low``, with and without a legend, at two text sizes.  0.3.10 always
  gave the category labels a band left of the plot.
- A manual inner plot layout in a short, wide frame with a manual legend under it (the small
  bar charts of a real deck, with made-up data), with and without a value-axis title.
- The automatic title of a chart with Office's chart style (``c14:style``), stated text size
  and not: 0.3.10 took 18 pt, never measured in PowerPoint.
- A manual outer plot layout at other text sizes and faces, and on horizontal bars, beside
  ``chart_rules_probe``'s one ``layout-outer`` case (each label band 5 pt less than the
  automatic layout's).

Each case is a made-up chart in the frame of the VRT's ``authoring-integration.pptx`` slide 1,
made the slide's only shape, drawn by PowerPoint (en_US) through the oracle Session: its PDF,
read as geometry (``chart_rules_probe.geometry``), and its window at 100 %, kept beside it as
the screen's reference.

    ~/Documents/agent-work/venvs/ph4-ch/bin/python crates/ooxml-oracle/powerpoint/probes/chart_layout_probe.py
"""

from __future__ import annotations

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
from chart_rules_probe import (  # noqa: E402
    CATEGORIES, CHART, DECK, EMU, NS, SHOW, SLIDE, THREE, TWO_FILLED, geometry, numbers, strings,
)
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

OBSERVATION = "chart-layout-powerpoint-2026-12-09"
#: The probe's usual frame: 0.5 inch in from the 10 x 5.625 inch slide's top left, 9 x 4.625 inch.
FRAME = (457200, 457200, 8229600, 4229100)
#: A short, wide frame (the small bar charts' 431 x 75 pt).
STRIP = (457200, 1270000, 5477764, 958000)

MIXED = (("Alpha", (-40.0, 25.0, -10.0, 35.0), "1F3FBF"), ("Beta", (15.0, -30.0, 20.0, -5.0), "F5C000"))
POSITIVE = (("Alpha", (96.0, 40.0, 60.0, 20.0), "1F3FBF"), ("Beta", (15.0, 30.0, 8.0, 45.0), "F5C000"))
#: Two shares that fell, as the small bar charts show (made-up values).
SHARES = (("Second", (-0.92,), "1F3FBF"), ("First", (-0.17,), "F5C000"))
ONE = (("Revenue", (12.0, 18.0, 9.0, 15.0), None),)
WIDE = (("With", (18766.0, 17903.0), "F7941D"), ("Without", (2619.0, 3226.0), "1B365D"))


def txpr(size: int, face: str | None = None, bold: bool = False) -> str:
    latin = f'<a:latin typeface="{face}"/>' if face else ""
    return (f'<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="{size}" b="{int(bold)}">{latin}'
            '</a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>')


def axis_title(text: str) -> str:
    return (f'<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t>'
            '</a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>')


def series(rows, cats, *, label: str | None, fmt: str) -> str:
    out = []
    for i, (name, values, fill) in enumerate(rows):
        col = "BCDEFG"[i]
        sp = f'<c:spPr><a:solidFill><a:srgbClr val="{fill}"/></a:solidFill></c:spPr>' if fill else ""
        dl = ""
        if label:
            pos = f'<c:dLblPos val="{label}"/>' if label != "default" else ""
            dl = (f'<c:dLbls>{pos}<c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/>'
                  '<c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls>')
        n = len(cats) + 1
        out.append(f'<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx>{strings(f"Sheet1!${col}$1", (name,))}'
                   f'</c:tx>{sp}<c:invertIfNegative val="0"/>{dl}<c:cat>{strings(f"Sheet1!$A$2:$A${n}", cats)}'
                   f'</c:cat><c:val>{numbers(f"Sheet1!${col}$2:${col}${n}", values, fmt)}</c:val></c:ser>')
    return "".join(out)


def axes(horizontal: bool, *, fmt="General", cat_pos="nextTo", cat_deleted=False, minimum=None, value_title="",
         category_title="", text="") -> str:
    """A category and a value axis; ``text``: a ``c:txPr`` both take."""
    cat_side, val_side = ("l", "b") if horizontal else ("b", "l")
    quoted = fmt.replace('"', "&quot;")
    scaling = '<c:orientation val="minMax"/>' + (f'<c:min val="{minimum}"/>' if minimum is not None else "")
    return ('<c:catAx><c:axId val="501"/><c:scaling><c:orientation val="minMax"/></c:scaling>'
            f'<c:delete val="{int(cat_deleted)}"/><c:axPos val="{cat_side}"/>{category_title}'
            '<c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/>'
            f'<c:tickLblPos val="{cat_pos}"/>{text}<c:crossAx val="502"/><c:crosses val="autoZero"/><c:auto val="1"/>'
            '<c:lblAlgn val="ctr"/><c:lblOffset val="100"/><c:noMultiLvlLbl val="0"/></c:catAx>'
            f'<c:valAx><c:axId val="502"/><c:scaling>{scaling}</c:scaling><c:delete val="0"/>'
            f'<c:axPos val="{val_side}"/><c:majorGridlines/>{value_title}<c:numFmt formatCode="{quoted}" '
            'sourceLinked="1"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/>'
            f'{text}<c:crossAx val="501"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx>')


def bar(rows, *, horizontal=True, cats=CATEGORIES, label=None, **axis) -> str:
    """A clustered bar chart's plot and its axes (``axis``: as ``axes`` takes)."""
    fmt = axis.get("fmt", "General")
    return (f'<c:barChart><c:barDir val="{"bar" if horizontal else "col"}"/><c:grouping val="clustered"/>'
            f'<c:varyColors val="0"/>{series(rows, cats, label=label, fmt=fmt)}<c:gapWidth val="182"/>'
            f'<c:axId val="501"/><c:axId val="502"/></c:barChart>{axes(horizontal, **axis)}')


def line(rows=ONE) -> str:
    """A line chart's plot (no markers) and its axes."""
    plotted = series(rows, CATEGORIES, label=None, fmt="General").replace('<c:invertIfNegative val="0"/>', "")
    return (f'<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{plotted}<c:marker val="1"/>'
            f'<c:axId val="501"/><c:axId val="502"/></c:lineChart>{axes(False)}')


def manual(target: str | None, x: float, y: float, w: float, h: float) -> str:
    kind = f'<c:layoutTarget val="{target}"/>' if target else ""
    return (f'<c:layout><c:manualLayout>{kind}<c:xMode val="edge"/><c:yMode val="edge"/><c:x val="{x}"/>'
            f'<c:y val="{y}"/><c:w val="{w}"/><c:h val="{h}"/></c:manualLayout></c:layout>')


def chart(plot: str, *, c14: bool = False, title: str | None = None, deleted: int | None = 1,
          plot_layout: str = "", legend: str | None = "r", legend_layout: str = "", text: str = "") -> str:
    """One chart part.  ``title``: ``None`` no ``c:title``, ``""`` one without text.  ``text``:
    the chart's own ``c:txPr``."""
    head = '<c:date1904 val="0"/><c:lang val="en-US"/><c:roundedCorners val="0"/>'
    if c14:
        head += ('<mc:AlternateContent><mc:Choice Requires="c14"><c14:style val="102"/></mc:Choice>'
                 '<mc:Fallback><c:style val="2"/></mc:Fallback></mc:AlternateContent>')
    body = ""
    if title is not None:
        tx = (f'<c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{title}</a:t></a:r>'
              '</a:p></c:rich></c:tx>') if title else ""
        body += f'<c:title>{tx}<c:overlay val="0"/></c:title>'
    if deleted is not None:
        body += f'<c:autoTitleDeleted val="{deleted}"/>'
    body += f'<c:plotArea>{plot_layout or "<c:layout/>"}{plot}</c:plotArea>'
    if legend:
        body += f'<c:legend><c:legendPos val="{legend}"/>{legend_layout}<c:overlay val="0"/></c:legend>'
    body += '<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/>'
    return (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<c:chartSpace {NS}>{head}'
            f'<c:chart>{body}</c:chart>{text}</c:chartSpace>')


ARIAL_9 = txpr(900, "Arial")
STRIP_PLOT = manual("inner", 0.0583, 0.1543, 0.8992, 0.4680)
STRIP_LEGEND = manual(None, 0.3263, 0.7763, 0.3473, 0.2237)
OUTER = manual("outer", 0.12, 0.2, 0.6, 0.6)

#: Each case: name -> (chart part, frame).
CASES = {
    # 1. Horizontal bars under the automatic layout: where the category labels stand.
    "bar-positive": (chart(bar(POSITIVE)), FRAME),
    "bar-negative": (chart(bar(TWO_FILLED)), FRAME),
    "bar-negative-14": (chart(bar(TWO_FILLED, text=txpr(1400))), FRAME),
    "bar-negative-no-legend": (chart(bar(TWO_FILLED), legend=None), FRAME),
    "bar-negative-low": (chart(bar(TWO_FILLED, cat_pos="low")), FRAME),
    "bar-mixed": (chart(bar(MIXED)), FRAME),
    "col-negative": (chart(bar(TWO_FILLED, horizontal=False)), FRAME),
    # 2. A manual inner plot in a short frame, a manual legend under it.
    "strip-inner": (chart(bar(SHARES, cats=("YTD",), fmt="0%", label="outEnd", cat_deleted=True, minimum=-1),
                          c14=True, plot_layout=STRIP_PLOT, legend="b", legend_layout=STRIP_LEGEND,
                          text=ARIAL_9), STRIP),
    "strip-inner-title": (chart(bar(SHARES, cats=("YTD",), fmt="0%", label="outEnd", cat_deleted=True, minimum=-1,
                                    value_title=axis_title("Change")),
                                c14=True, plot_layout=STRIP_PLOT, legend="b", legend_layout=STRIP_LEGEND,
                                text=ARIAL_9), STRIP),
    "strip-auto-legend": (chart(bar(SHARES, cats=("YTD",), fmt="0%", label="outEnd", cat_deleted=True, minimum=-1),
                                c14=True, plot_layout=STRIP_PLOT, legend="b", text=ARIAL_9), STRIP),
    "inner-legend-title": (chart(bar(WIDE, horizontal=False, cats=("Children", "Adults"),
                                     value_title=axis_title("Visits")),
                                 plot_layout=manual("inner", 0.12, 0.1, 0.8, 0.7), legend="b"), FRAME),
    "inner-titles-14": (chart(bar(WIDE, horizontal=False, cats=("Children", "Adults"), text=txpr(1400),
                                  value_title=axis_title("Visits"), category_title=axis_title("Group")),
                              plot_layout=manual("inner", 0.2, 0.1, 0.6, 0.6)), FRAME),
    "outer-titles": (chart(bar(WIDE, horizontal=False, cats=("Children", "Adults"), value_title=axis_title("Visits"),
                               category_title=axis_title("Group")), plot_layout=OUTER), FRAME),
    "legend-bottom-manual": (chart(bar(WIDE, horizontal=False, cats=("Children", "Adults")), legend="b",
                                   legend_layout=manual(None, 0.5, 0.85, 0.4, 0.1)), FRAME),
    "legend-right-manual": (chart(bar(WIDE, horizontal=False, cats=("Children", "Adults")),
                                  legend_layout=manual(None, 0.05, 0.05, 0.2, 0.3)), FRAME),
    "strip-inner-three": (chart(bar(SHARES + (("Third", (-0.5,), "2E8B57"),), cats=("YTD",), fmt="0%",
                                    label="outEnd", cat_deleted=True, minimum=-1),
                                c14=True, plot_layout=STRIP_PLOT, legend="b", legend_layout=STRIP_LEGEND,
                                text=ARIAL_9), STRIP),
    # 3. The automatic title with Office's chart style.
    "title-c14-series": (chart(bar(ONE, horizontal=False), c14=True, deleted=0), FRAME),
    "title-c14-empty": (chart(bar(ONE, horizontal=False), c14=True, title="", deleted=None), FRAME),
    "title-c14-text-12": (chart(bar(ONE, horizontal=False), c14=True, deleted=0, text=txpr(1200)), FRAME),
    "title-c14-line": (chart(line(), c14=True, deleted=0), FRAME),
    # 4. A manual outer plot layout at other sizes and faces, and on horizontal bars.
    "outer-arial-14": (chart(bar(WIDE, horizontal=False, cats=("Children", "Adults"), text=txpr(1400, "Arial")),
                             plot_layout=OUTER), FRAME),
    "outer-times-8": (chart(bar(WIDE, horizontal=False, cats=("Children", "Adults"),
                                text=txpr(800, "Times New Roman")), plot_layout=OUTER), FRAME),
    "outer-bar": (chart(bar(WIDE, cats=("Children", "Adults")), plot_layout=OUTER), FRAME),
}


def slide(original: str, frame: tuple[int, int, int, int]) -> str:
    """Slide 1 with the chart's frame alone, spread over ``frame``."""
    found = re.search(r"<p:graphicFrame>(?:(?!<p:graphicFrame>).)*?drawingml/2006/chart.*?</p:graphicFrame>",
                      original, re.S)
    assert found, "the chart's frame as the probe knows it"
    x, y, cx, cy = frame
    moved = re.sub(r"<p:xfrm>.*?</p:xfrm>", f'<p:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></p:xfrm>',
                   found.group(0), count=1)
    head, rest = original.split("<p:sp>", 1)
    return head + moved + rest[rest.index("</p:spTree>"):]


def variant(data: bytes, part: str, frame) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for info in source.infolist():
            text = source.read(info.filename)
            if info.filename == CHART:
                text = part.encode()
            elif info.filename == SLIDE:
                text = slide(text.decode(), frame).encode()
            made.writestr(info, text)
    return out.getvalue()


def decks(folder: Path) -> None:
    """Write every case's deck to ``folder`` (for our renderer), without PowerPoint."""
    folder.mkdir(parents=True, exist_ok=True)
    original = DECK.read_bytes()
    for name, (part, frame) in CASES.items():
        (folder / f"case-{name}.pptx").write_bytes(variant(original, part, frame))


def main(argv: list[str]) -> int:
    if argv[:1] == ["--decks"]:
        decks(Path(argv[1]))
        return 0
    only = set(argv)
    original = DECK.read_bytes()
    cases = {}
    with oracle.session() as ppt:
        ppt.launch()
        for name, (part, frame) in CASES.items():
            if only and name not in only:
                continue
            data = variant(original, part, frame)
            for _ in range(3):  # a call PowerPoint did not answer is tried again, in en_US
                pdf = ppt.export_pdf(data, name=f"chart-layout-{name}")
                shot = ppt.capture_window(SHOW, data, name=f"chart-layout-{name}") if pdf else pdf
                if pdf and shot:
                    break
                if not oracle.running():
                    ppt.launch()
            if not pdf or not shot:
                print(name, pdf.outcome, pdf.detail, shot.outcome, shot.detail)
                return 1
            cases[name] = (pdf.path, shot.path, frame)
    path = OBSERVATIONS / "chart-layout-powerpoint.json"
    kept = json.loads(path.read_text())["cases"] if only and path.exists() else {}
    for name, (pdf, png, frame) in cases.items():
        kept[name] = {"pdf": pdf.name, "capture": png.name, "frame_pt": [v / EMU for v in frame], **geometry(pdf)}
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/chart_layout_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "deck": "frozen/pptx2svg/decks/vrt/authoring-integration.pptx",
           "units": "points from the slide's top left: [x, y, w, h]", "fills": "[colour, x, y, w, h]",
           "strokes": "[colour, width (the PDF's user space: EMU), x, y, w, h]",
           "texts": "[text, size, colour, x, y, w, h]", "cases": {k: kept[k] for k in CASES if k in kept}}
    path.write_text(json.dumps(out, indent=1) + "\n")
    print(f"{len(cases)} cases -> {path.name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
