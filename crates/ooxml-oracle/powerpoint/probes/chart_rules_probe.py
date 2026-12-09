#!/usr/bin/env python3
"""How does PowerPoint lay out and draw a chart where pptx2svg 0.3.10's chart rules were never
measured (Phase 4 R3c-3)?  ``ooxml_chart::rules::POWERPOINT`` holds 0.3.10's values: no chart or
plot fill or line where the chart states none, no automatic title, and its bar, label and
layout rules.  The BetterOffice chart slides show PowerPoint differing from them (thin bars,
labels at the bar's start, a manual inner layout, an axis maximum).

Each case is a made-up chart (``CASES``) put in the frame of the VRT's
``authoring-integration.pptx`` slide 1, made the slide's only shape and spread over most of it;
the slide's own cream background (FFF7ED) shows where the chart draws nothing.  Every case is
drawn by PowerPoint (en_US) through the oracle Session:

- its PDF, read as geometry: each filled path (colour, box), stroked path (colour, width, box)
  and text object (text, size, colour, box), in points from the slide's top left;
- its window at 100 % (``SHOW``), the slide found as the cream area's box, and the screen's
  colour read at the middle of the chart's area, its plot and its first filled mark, so a
  colour is the screen's and the PDF only places it (screenshots over PDF).

Two background cases answer the pptarena-033 question beside the charts: a slide background
of ``bg1`` with ``lumMod 85000`` and ``alpha 0`` (and ``alpha 50000``), and the colour the
screen shows at the slide's corner.

    ~/Documents/agent-work/venvs/ph4-ch/bin/python crates/ooxml-oracle/powerpoint/probes/chart_rules_probe.py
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
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402

OBSERVATION = "chart-rules-powerpoint-2026-12-09"
DECK = HERE.parents[1] / "frozen/pptx2svg/decks/vrt/authoring-integration.pptx"
CHART = "ppt/charts/chart1.xml"
SLIDE = "ppt/slides/slide1.xml"
#: The slide's background as the deck states it: the cream the slide shows round the chart.
CREAM = (0xFF, 0xF7, 0xED)
#: The chart's frame: 0.5 inch in from the 10 x 5.625 inch slide's top left, 9 x 4.625 inch.
FRAME = (457200, 457200, 8229600, 4229100)
EMU = 12700

#: The window at 100 %, the slide in view (``placeholder_probe.SHOW`` at another zoom).
SHOW = r'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set inFile to POSIX file inputPath
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      activate
      open inFile
      set opened to missing value
      repeat with i from 1 to count of presentations
        if (full name of presentation i as text) is inputPath then set opened to presentation i
      end repeat
      set w to document window 1 of opened
      set view type of w to normal view
      set left position of w to 40
      set top of w to 60
      set width of w to 1300
      set height of w to 820
      set zoom of view of w to 100
      go to slide (view of w) number 1
    end tell
  end timeout
  delay 4
  tell application "Microsoft PowerPoint"
    set w to document window 1 of opened
    set report to "" & ((left position of w) as integer) & "|" & ((top of w) as integer) & "|" & ((width of w) as integer) & "|" & ((height of w) as integer)
  end tell
  do shell script "printf %s " & quoted form of report & " > " & quoted form of outputPath
end run
'''

NS = ('xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" '
      'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
      'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
      'xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" '
      'xmlns:c14="http://schemas.microsoft.com/office/drawing/2007/8/2/chart"')
CATEGORIES = ("North", "South", "East", "West")
#: Series: name, values, fill (None: the chart states none).
THREE = (("Alpha", (4.0, 2.5, 3.5, 4.5), None), ("Beta", (2.4, 4.4, 1.8, 2.8), None),
         ("Gamma", (2.0, 2.0, 3.0, 5.0), None))
ONE = (("Revenue", (12.0, 18.0, 9.0, 15.0), None),)
TWO_FILLED = (("Alpha", (-96.0, -40.0, -60.0, -20.0), "1F3FBF"), ("Beta", (-15.0, -30.0, -8.0, -45.0), "F5C000"))
#: Two categories, values of the size pptarena-033's clustered chart holds (made-up names).
WIDE = (("With", (18766.0, 17903.0), "F7941D"), ("Without", (2619.0, 3226.0), "1B365D"))


def strings(ref: str, values) -> str:
    pts = "".join(f'<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>' for i, v in enumerate(values))
    return f'<c:strRef><c:f>{ref}</c:f><c:strCache><c:ptCount val="{len(values)}"/>{pts}</c:strCache></c:strRef>'


def numbers(ref: str, values, fmt: str = "General") -> str:
    pts = "".join(f'<c:pt idx="{i}"><c:v>{v:g}</c:v></c:pt>' for i, v in enumerate(values))
    return (f'<c:numRef><c:f>{ref}</c:f><c:numCache><c:formatCode>{fmt}</c:formatCode>'
            f'<c:ptCount val="{len(values)}"/>{pts}</c:numCache></c:numRef>')


def labels(position: str | None) -> str:
    pos = f'<c:dLblPos val="{position}"/>' if position else ""
    return (f'<c:dLbls>{pos}<c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/>'
            '<c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls>')


def series(kind: str, rows, cats, *, label: str | None = None, fmt: str = "General") -> str:
    out = []
    col = "BCDEFG"
    for i, (name, values, fill) in enumerate(rows):
        sp = f'<c:spPr><a:solidFill><a:srgbClr val="{fill}"/></a:solidFill></c:spPr>' if fill else ""
        invert = '<c:invertIfNegative val="0"/>' if kind == "bar" else ""
        marker = '<c:marker><c:symbol val="none"/></c:marker>' if kind == "line" else ""
        dl = labels(label) if label is not False and label is not None else ""
        if label == "default":
            dl = labels(None)
        n = len(cats) + 1
        out.append(f'<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx>{strings(f"Sheet1!${col[i]}$1", (name,))}'
                   f'</c:tx>{sp}{invert}{marker}{dl}<c:cat>{strings(f"Sheet1!$A$2:$A${n}", cats)}</c:cat>'
                   f'<c:val>{numbers(f"Sheet1!${col[i]}$2:${col[i]}${n}", values, fmt)}</c:val>'
                   + ('<c:smooth val="0"/>' if kind == "line" else "") + '</c:ser>')
    return "".join(out)


def axes(horizontal: bool, fmt: str = "General") -> str:
    cat_pos, val_pos = ("l", "b") if horizontal else ("b", "l")
    quoted = fmt.replace('"', "&quot;")
    return ('<c:catAx><c:axId val="501"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/>'
            f'<c:axPos val="{cat_pos}"/><c:numFmt formatCode="General" sourceLinked="1"/>'
            '<c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/>'
            '<c:crossAx val="502"/><c:crosses val="autoZero"/><c:auto val="1"/><c:lblAlgn val="ctr"/>'
            '<c:lblOffset val="100"/><c:noMultiLvlLbl val="0"/></c:catAx>'
            '<c:valAx><c:axId val="502"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/>'
            f'<c:axPos val="{val_pos}"/><c:majorGridlines/><c:numFmt formatCode="{quoted}" sourceLinked="1"/>'
            '<c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/>'
            '<c:crossAx val="501"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx>')


def bar(rows=THREE, *, horizontal=False, gap=None, overlap=None, label=None, cats=CATEGORIES,
        fmt="General") -> str:
    g = f'<c:gapWidth val="{gap}"/>' if gap is not None else ""
    o = f'<c:overlap val="{overlap}"/>' if overlap is not None else ""
    return (f'<c:barChart><c:barDir val="{"bar" if horizontal else "col"}"/><c:grouping val="clustered"/>'
            f'<c:varyColors val="0"/>{series("bar", rows, cats, label=label, fmt=fmt)}{g}{o}'
            f'<c:axId val="501"/><c:axId val="502"/></c:barChart>{axes(horizontal, fmt)}')


def line(rows=THREE) -> str:
    return (f'<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{series("line", rows, CATEGORIES)}'
            f'<c:marker val="1"/><c:axId val="501"/><c:axId val="502"/></c:lineChart>{axes(False)}')


def pie(rows=ONE) -> str:
    return (f'<c:pieChart><c:varyColors val="1"/>{series("pie", rows, CATEGORIES)}'
            '<c:firstSliceAng val="0"/></c:pieChart>')


def chart(plot: str, *, style: int | None = None, c14: int | None = None, rounded: int | None = None,
          title: str | None = None, deleted: int | None = None, space: str = "", plot_layout: str = "",
          over: str = "", legend: bool = True) -> str:
    """One chart part.  ``title``: ``None`` no ``c:title``, ``""`` one without text, else its
    text.  ``style``/``c14``: ``c:style`` and the ``c14:style`` Office writes beside it."""
    head = '<c:date1904 val="0"/><c:lang val="en-US"/>'
    if rounded is not None:
        head += f'<c:roundedCorners val="{rounded}"/>'
    if c14 is not None:
        head += (f'<mc:AlternateContent><mc:Choice Requires="c14"><c14:style val="{c14}"/></mc:Choice>'
                 f'<mc:Fallback><c:style val="{style or 2}"/></mc:Fallback></mc:AlternateContent>')
    elif style is not None:
        head += f'<c:style val="{style}"/>'
    head += over
    body = ""
    if title is not None:
        tx = (f'<c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{title}</a:t></a:r>'
              '</a:p></c:rich></c:tx>') if title else ""
        body += f'<c:title>{tx}<c:overlay val="0"/></c:title>'
    if deleted is not None:
        body += f'<c:autoTitleDeleted val="{deleted}"/>'
    body += f'<c:plotArea><c:layout>{plot_layout}</c:layout>{plot}</c:plotArea>'
    if legend:
        body += '<c:legend><c:legendPos val="r"/><c:overlay val="0"/></c:legend>'
    body += '<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/>'
    return (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<c:chartSpace {NS}>{head}'
            f'<c:chart>{body}</c:chart>{space}</c:chartSpace>')


def manual(target: str) -> str:
    return (f'<c:manualLayout><c:layoutTarget val="{target}"/><c:xMode val="edge"/><c:yMode val="edge"/>'
            '<c:x val="0.12"/><c:y val="0.2"/><c:w val="0.6"/><c:h val="0.6"/></c:manualLayout>')


LINED = ('<c:spPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:ln w="25400"><a:solidFill>'
         '<a:srgbClr val="000000"/></a:solidFill></a:ln></c:spPr>')
#: A chart colour map that swaps the light and dark slots, the chart area filled bg1.
SWAP = ('<c:clrMapOvr bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2" accent1="accent1" accent2="accent2" '
        'accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" '
        'folHlink="folHlink"/>')
BG1 = '<c:spPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill></c:spPr>'

#: Each case: name -> (chart part, the slide background's fill, or None for the deck's).
CASES = {
    # 1. Nothing stated: chart and plot fill and line, gridlines, axes, text size and colour.
    "bare": (chart(bar()), None),
    "bare-style2": (chart(bar(), style=2), None),
    "bare-c14-102": (chart(bar(), style=2, c14=102), None),
    "bare-line": (chart(line()), None),
    # 2. The automatic title.
    "one-series": (chart(bar(ONE)), None),
    "one-series-deleted-0": (chart(bar(ONE), deleted=0), None),
    "one-series-empty-title": (chart(bar(ONE), title=""), None),
    "pie-one-series": (chart(pie(), deleted=0), None),
    "three-series-empty-title": (chart(bar(), title=""), None),
    # 3. Rounded corners on a lined chart area.
    "lined-rounded-absent": (chart(bar(), space=LINED), None),
    "lined-rounded-1": (chart(bar(), rounded=1, space=LINED), None),
    "lined-rounded-0": (chart(bar(), rounded=0, space=LINED), None),
    # 4. Bar thickness: gap and overlap, columns and horizontal bars.
    "col-gap-default": (chart(bar(TWO_FILLED), deleted=1), None),
    "bar-gap-default": (chart(bar(TWO_FILLED, horizontal=True), deleted=1), None),
    "bar-gap-50-overlap-0": (chart(bar(TWO_FILLED, horizontal=True, gap=50, overlap=0), deleted=1), None),
    "bar-gap-50-overlap-100": (chart(bar(TWO_FILLED, horizontal=True, gap=50, overlap=100), deleted=1), None),
    "bar-gap-219-overlap--27": (chart(bar(TWO_FILLED, horizontal=True, gap=219, overlap=-27), deleted=1), None),
    # 5. Data labels: each position and the default, columns and horizontal bars.
    "labels-col-default": (chart(bar(WIDE, label="default"), deleted=1), None),
    "labels-col-outEnd": (chart(bar(WIDE, label="outEnd"), deleted=1), None),
    "labels-col-inEnd": (chart(bar(WIDE, label="inEnd"), deleted=1), None),
    "labels-col-ctr": (chart(bar(WIDE, label="ctr"), deleted=1), None),
    "labels-col-inBase": (chart(bar(WIDE, label="inBase"), deleted=1), None),
    "labels-bar-default": (chart(bar(TWO_FILLED, horizontal=True, label="default"), deleted=1), None),
    # 6/8. The value axis' automatic maximum (pptarena-033's sizes), currency format.
    "axis-max-wide": (chart(bar(WIDE, cats=("Children", "Adults"), fmt='"$"#,##0'), deleted=1), None),
    # 7. A manual plot layout, inner and outer.
    "layout-inner": (chart(bar(WIDE, cats=("Children", "Adults")), deleted=1, plot_layout=manual("inner")), None),
    "layout-outer": (chart(bar(WIDE, cats=("Children", "Adults")), deleted=1, plot_layout=manual("outer")), None),
    # 9. The chart's colour map over the master's, and the theme's faces.
    "colour-map-swapped": (chart(bar(), deleted=1, over=SWAP, space=BG1), None),
    # The pptarena-033 background: bg1 at 85 % luminance, transparent.
    "background-alpha-0": (chart(bar(), deleted=1),
                           '<a:schemeClr val="bg1"><a:lumMod val="85000"/><a:alpha val="0"/></a:schemeClr>'),
    "background-alpha-50": (chart(bar(), deleted=1),
                            '<a:schemeClr val="bg1"><a:lumMod val="85000"/><a:alpha val="50000"/></a:schemeClr>'),
}


def slide(original: str, background: str | None) -> str:
    """Slide 1 with the chart's frame alone, spread over ``FRAME``; its background ``background``."""
    frame = re.search(r"<p:graphicFrame>(?:(?!<p:graphicFrame>).)*?drawingml/2006/chart.*?</p:graphicFrame>",
                      original, re.S)
    assert frame, "the chart's frame as the probe knows it"
    x, y, cx, cy = FRAME
    moved = re.sub(r"<p:xfrm>.*?</p:xfrm>", f'<p:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></p:xfrm>',
                   frame.group(0), count=1)
    head, rest = original.split("<p:sp>", 1)
    tail = rest[rest.index("</p:spTree>"):]
    out = head + moved + tail
    if background is not None:
        out = re.sub(r"<p:bgPr><a:solidFill>.*?</a:solidFill>", f"<p:bgPr><a:solidFill>{background}</a:solidFill>",
                     out, count=1, flags=re.S)
    return out


def variant(data: bytes, part: str, background: str | None) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for info in source.infolist():
            text = source.read(info.filename)
            if info.filename == CHART:
                text = part.encode()
            elif info.filename == SLIDE:
                text = slide(text.decode(), background).encode()
            made.writestr(info, text)
    return out.getvalue()


def _rgb(obj, getter) -> str | None:
    r, g, b, a = (ctypes.c_uint() for _ in range(4))
    if not getter(obj.raw, r, g, b, a) or not a.value:
        return None
    return f"{r.value:02X}{g.value:02X}{b.value:02X}" + ("" if a.value == 255 else f"@{a.value}")


def subpaths(obj, height: float) -> list[list[float]]:
    """Each subpath's box of a path object (a series' bars are one path), on the page."""
    import pypdfium2.raw as raw

    m = obj.get_matrix()
    out, points = [], []

    def close() -> None:
        if points:
            xs, ys = [p[0] for p in points], [p[1] for p in points]
            out.append([round(min(xs), 1), round(height - max(ys), 1), round(max(xs) - min(xs), 1),
                        round(max(ys) - min(ys), 1)])
            points.clear()

    for i in range(raw.FPDFPath_CountSegments(obj.raw)):
        segment = raw.FPDFPath_GetPathSegment(obj.raw, i)
        if raw.FPDFPathSegment_GetType(segment) == raw.FPDF_SEGMENT_MOVETO:
            close()
        x, y = ctypes.c_float(), ctypes.c_float()
        raw.FPDFPathSegment_GetPoint(segment, x, y)
        points.append((m.a * x.value + m.c * y.value + m.e, m.b * x.value + m.d * y.value + m.f))
    close()
    return out


def geometry(pdf: Path) -> dict:
    """Slide 1's filled paths, stroked paths and text objects, in points from its top left."""
    import pypdfium2 as pdfium
    import pypdfium2.raw as raw

    page = pdfium.PdfDocument(str(pdf))[0]
    height = page.get_height()
    text_page = page.get_textpage()
    fills, strokes, texts = [], [], []
    for obj in page.get_objects(max_depth=8):
        left, bottom, right, top = obj.get_bounds()
        box = [round(left, 1), round(height - top, 1), round(right - left, 1), round(top - bottom, 1)]
        if obj.type == raw.FPDF_PAGEOBJ_PATH:
            mode, stroke = ctypes.c_int(), ctypes.c_int()
            raw.FPDFPath_GetDrawMode(obj.raw, mode, stroke)
            fill = _rgb(obj, raw.FPDFPageObj_GetFillColor) if mode.value else None
            boxes = subpaths(obj, height)
            if fill:
                fills.extend([fill, *b] for b in boxes)
            if stroke.value:
                width = ctypes.c_float()
                raw.FPDFPageObj_GetStrokeWidth(obj.raw, width)
                colour = _rgb(obj, raw.FPDFPageObj_GetStrokeColor)
                if colour:
                    strokes.extend([colour, round(width.value, 3), *b] for b in boxes)
        elif obj.type == raw.FPDF_PAGEOBJ_TEXT:
            n = raw.FPDFTextObj_GetText(obj.raw, text_page.raw, None, 0)
            buffer = ctypes.create_string_buffer(n * 2)
            raw.FPDFTextObj_GetText(obj.raw, text_page.raw, ctypes.cast(buffer, ctypes.POINTER(ctypes.c_ushort)), n)
            text = buffer.raw.decode("utf-16-le", errors="replace").rstrip("\x00")
            size = ctypes.c_float()
            raw.FPDFTextObj_GetFontSize(obj.raw, size)
            matrix = raw.FS_MATRIX()
            raw.FPDFPageObj_GetMatrix(obj.raw, matrix)
            scale = (matrix.a ** 2 + matrix.b ** 2) ** 0.5 or 1.0
            texts.append([text, round(size.value * scale, 2), _rgb(obj, raw.FPDFPageObj_GetFillColor), *box])
    return {"fills": fills, "strokes": strokes, "texts": texts}


def slide_box(screen: np.ndarray) -> tuple[int, int, int, int] | None:
    """The slide in the window: the box of the cream background's pixels right of the
    thumbnails (left, top, right, bottom)."""
    pane = screen.shape[1] // 4  # right of the thumbnails, which show the cream too
    ys, xs = np.nonzero(np.all(np.abs(screen[:, pane:].astype(int) - CREAM) <= 2, axis=2))
    if len(xs) < 1000:
        return None
    return int(xs.min()) + pane, int(ys.min()), int(xs.max()) + pane + 1, int(ys.max()) + 1


def screen_colour(screen: np.ndarray, box, point: tuple[float, float]) -> str:
    left, top, right, bottom = box
    x = left + (right - left) * point[0] / 720.0
    y = top + (bottom - top) * point[1] / 405.0
    r, g, b = screen[int(y), int(x)][:3]
    return f"{r:02X}{g:02X}{b:02X}"


def readings(drawn: dict, screen: np.ndarray, background: tuple | None) -> dict:
    """The screen's colours at the points the PDF places: the chart area's middle-left inset,
    the plot's middle, the first filled mark's middle; for a background case, the slide's
    corner, the slide found where the cream cases found it (``background``, the same window)."""
    x, y, cx, cy = (v / EMU for v in FRAME)
    box = background or slide_box(screen)
    if box is None:
        return {"slide_found": False}
    out = {"slide_found": True, "slide_box_px": list(box)}
    if background:
        out["slide_corner"] = screen_colour(screen, box, (6.0, 6.0))
        return out
    out["chart_area_inset"] = screen_colour(screen, box, (x + 3, y + cy / 2))
    out["chart_middle"] = screen_colour(screen, box, (x + cx / 2, y + 3))
    marks = [f for f in drawn["fills"] if f[3] < cx * 0.9 and f[4] < cy * 0.9 and f[3] > 2 and f[4] > 2]
    if marks:
        mark = marks[0]
        out["first_mark"] = {"pdf": mark[0], "screen": screen_colour(screen, box, (mark[1] + mark[3] / 2,
                                                                                    mark[2] + mark[4] / 2))}
    return out


def main() -> int:
    original = DECK.read_bytes()
    cases = {}
    with oracle.session() as ppt:
        ppt.launch()
        for name, (part, background) in CASES.items():
            data = variant(original, part, background)
            for _ in range(3):  # a call PowerPoint did not answer is tried again, in en_US
                pdf = ppt.export_pdf(data, name=f"chart-rules-{name}")
                shot = ppt.capture_window(SHOW, data, name=f"chart-rules-{name}") if pdf else pdf
                if pdf and shot:
                    break
                if not oracle.running():
                    ppt.launch()
            if not pdf or not shot:
                print(name, pdf.outcome, pdf.detail, shot.outcome, shot.detail)
                return 1
            cases[name] = (pdf.path, shot.path, background is not None)
    out_cases = {}
    cream_box = None
    for name, (pdf, png, background) in cases.items():
        drawn = geometry(pdf)
        screen = np.asarray(Image.open(png).convert("RGB"))
        found = readings(drawn, screen, cream_box if background else None)
        cream_box = cream_box or (tuple(found["slide_box_px"]) if found["slide_found"] else None)
        out_cases[name] = {"pdf": pdf.name, "capture": png.name, "screen": found, **drawn}
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/chart_rules_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "deck": "frozen/pptx2svg/decks/vrt/authoring-integration.pptx",
           "frame_pt": [v / EMU for v in FRAME], "units": "points from the slide's top left: [x, y, w, h]",
           "fills": "[colour, x, y, w, h]", "strokes": "[colour, width (the PDF's user space: EMU), x, y, w, h]",
           "texts": "[text, size, colour, x, y, w, h]", "cases": out_cases}
    (OBSERVATIONS / "chart-rules-powerpoint.json").write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps({k: v["screen"] for k, v in out_cases.items()}, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
