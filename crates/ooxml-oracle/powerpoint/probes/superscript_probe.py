#!/usr/bin/env python3
"""How PowerPoint draws superscript and subscript (``a:rPr/@baseline``; round 79, decision
text-superscript-2026-12-25): the size such a run is set at and how that is rounded, under a stored
``fontScale`` too; how far it rises or sinks; where its underline, strike and highlight stand; what
it does to its line; East Asian, stacked and turned text; and what a table cell takes of the
presentation's default text style.

Made-up decks from the frozen ``sample.pptx``, one text box a case, exported as PDF (each text show's
size and origin) and shown in PowerPoint's window. ``rows`` are the captured window's: for each
character the PDF places, the rows of ink over its width, points from the box's top; the screen is
the reference for where things stand, the PDF (whose baselines lie on a 0.24 pt grid) for sizes.

    python crates/ooxml-oracle/powerpoint/probes/superscript_probe.py [CASE ...]

writes crates/ooxml-oracle/powerpoint/observations/text-superscript.json.
"""

from __future__ import annotations

import io
import json
import re
import statistics
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import justify_probe as jp  # noqa: E402
import oracle  # noqa: E402
import spacing_probe as sp  # noqa: E402
import text_probe as tp  # noqa: E402

TIMES = ("Times New Roman", "Yu Gothic", "en-US")
#: sizes in points: whole ones, those whose two thirds are a half, and some between
SIZES = [*range(1, 21), 22, 23, 24, 25, 26, 28, 32, 36, 44, 60,
         2.25, 3.75, 5.25, 6.75, 8.25, 9.75, 11.25, 12.75, 14.25, 15.75, 20.25, 24.75, 10.5, 11.5, 12.7]
#: (size, stored scale in percent) where scaling and rounding in another order give another size
SCALED = [(24, 92.5), (20, 92.5), (18, 70), (28, 62.5), (32, 77.5), (16, 85), (40, 47.5), (11, 90), (44, 25), (13, 55)]


def raised(text: str, base: int | None, size: float, script=jp.LATIN, extra: str = "", inside: str = "") -> str:
    return sp.run(text, None, script, size, extra + ("" if base is None else f' baseline="{base}"'), inside)


def mixed(base: int | None, size: float, script=jp.LATIN, text: str = "HxH") -> str:
    return sp.p(raised("H", None, size, script) + raised(text, base, size, script) + raised("H", None, size, script))


def cases() -> dict:
    """name -> (width, height, body, paragraphs)."""
    found = {}
    for size in SIZES:
        found[f"size-{size}"] = (max(30, size * 3), size * 1.3 + 2, jp.body(), mixed(30000, size))
    for size, scale in SCALED:
        fit = f'<a:normAutofit fontScale="{round(scale * 1000)}" lnSpcReduction="10000"/>'
        found[f"scaled-{size}@{scale}"] = (110, size * 1.3, jp.body(fit), mixed(30000, size))
    for base in (30000, -25000, 10000, -10000, 60000, -50000, 1000, -1000, 600, 900, 400, 100, -100, 100000):
        found[f"shift-{base}"] = (300, 125, jp.body(), mixed(base, 80, text="H"))
    for base in (30000, -25000):
        found[f"shift-times-{base}"] = (300, 125, jp.body(), mixed(base, 80, TIMES, "H"))
        found[f"shift-odd-{base}"] = (300, 75, jp.body(), mixed(base, 43, text="H"))
        fit = '<a:normAutofit fontScale="70000" lnSpcReduction="10000"/>'
        found[f"shift-scaled-{base}"] = (300, 125, jp.body(fit), mixed(base, 80, text="H"))
    marks = {"underline": {"extra": ' u="sng"'}, "strike": {"extra": ' strike="sngStrike"'},
             "highlight": {"inside": sp.YELLOW}}
    for name, how in marks.items():
        for base in (None, 30000, -25000):
            # (what stands over a space is the mark alone)
            found[f"mark-{name}-{base}"] = (300, 85, jp.body(), sp.p(
                raised("H", None, 60) + raised("H H", base, 60, **how) + raised("H", None, 60)))
        found[f"mark-{name}-through"] = (300, 85, jp.body(), sp.p(
            raised("H H", None, 60, **how) + raised("H H", 30000, 60, **how)))
    # runs marked one after another: whose line, and how high a highlight
    under = {"extra": ' u="sng"'}
    joins = {"sup-full": ((30000, 60), (None, 60)), "full-sub": ((None, 60), (-25000, 60)),
             "small-full": ((None, 40), (None, 60)), "full-small": ((None, 60), (None, 40)),
             "sup-sub": ((30000, 60), (-25000, 60)), "full-sup-full": ((None, 60), (30000, 60), (None, 60))}
    for name, parts in joins.items():
        for mark, how in (("underline", under), ("strike", marks["strike"])):
            found[f"join-{mark}-{name}"] = (300, 85, jp.body(), sp.p("".join(
                raised("H H", base, size, **how) for base, size in parts)))
    red = raised("H H", 30000, 60, **under).replace("000000", "FF0000", 1)
    found["join-underline-full-red"] = (300, 85, jp.body(), sp.p(raised("H H", None, 60, **under) + red))
    found["mark-highlight-small"] = (300, 85, jp.body(), sp.p(
        raised("H", None, 60) + raised("H H", None, 30, inside=sp.YELLOW)))
    for base in (None, 30000):
        found[f"mark-highlight-spaced-{base}"] = (300, 125, jp.body(), sp.p(
            raised("H", None, 60) + raised("H H", base, 60, inside=sp.YELLOW), "l",
            '<a:lnSpc><a:spcPct val="150000"/></a:lnSpc>'))
        found[f"mark-highlight-alone-{base}"] = (300, 85, jp.body(), sp.p(raised("H H", base, 60, inside=sp.YELLOW)))
    found["mark-underline-plain-40"] = (300, 85, jp.body(), sp.p(raised("H H", None, 40, extra=' u="sng"')))
    for base in (None, 30000, -25000):
        found[f"alone-{base}"] = (200, 100, jp.body(), sp.p(raised("Hx", base, 30)) * 2)
        found[f"ea-{base}"] = (200, 60, jp.body(), sp.p(raised("日", None, 36, jp.JAPANESE)
                                                       + raised("日本", base, 36, jp.JAPANESE)))
        found[f"caps-{base}"] = (200, 60, jp.body(), sp.p(raised("Hx", None, 36)
                                                         + raised("Hx", base, 36, extra=' cap="small"')))
        found[f"vert-{base}"] = (60, 150, jp.body(attrs='vert="vert"'), mixed(base, 36, text="H"))
        found[f"stacked-{base}"] = (60, 170, jp.body(attrs='vert="wordArtVert"'), mixed(base, 36, text="H"))
        found[f"dist-{base}"] = (300, 40, jp.body(), sp.p(raised("a b c d", base, 24), "dist"))
        bullet = '<a:buFont typeface="Arial"/><a:buChar char="•"/>'
        found[f"bullet-{base}"] = (200, 50, jp.body(), sp.p(raised("HH", base, 36), "l", bullet,
                                                           'marL="457200" indent="-457200"'))
    return found


def slides(wanted: dict) -> list[list[dict]]:
    """The cases' frames, slide by slide, in rows."""
    out, x, y, deep = [[]], 15.0, 8.0, 0.0
    for name, (width, height, _, _) in wanted.items():
        if x + width > 710:
            x, y, deep = 15.0, y + deep + 8, 0.0
        if y + height > 532:
            out.append([])
            x, y, deep = 15.0, 8.0, 0.0
        out[-1].append({"case": name, "left": x, "top": y, "width": width, "height": height})
        x, deep = x + width + 12, max(deep, height)
    return out


def rows(image, frame: dict, x0: float, x1: float, origin: tuple[float, float, float]) -> list[list[float]]:
    """The runs of rows with ink between ``x0`` and ``x1`` (points on the slide), points from the
    frame's top."""
    left, top, scale = origin
    a, b = round(left + x0 * scale), round(left + x1 * scale)
    crop = image.crop((a, round(top + (frame["top"] - 6) * scale), max(b, a + 1),
                       round(top + (frame["top"] + frame["height"] + 6) * scale)))
    zero = round(top + (frame["top"] - 6) * scale) - top - frame["top"] * scale
    dark = [min(crop.crop((0, y, crop.width, y + 1)).tobytes()) < 110 for y in range(crop.height)] + [False]
    found = []
    for y, is_dark in enumerate(dark):
        if is_dark and (y == 0 or not dark[y - 1]):
            found.append([y])
        elif not is_dark and y and dark[y - 1]:
            found[-1].append(y)
    return [[round((c + zero) / scale, 2) for c in pair] for pair in found]


def inside(x: float, y: float, f: dict) -> bool:
    return f["left"] - 3 <= x <= f["left"] + f["width"] + 10 and f["top"] - 8 <= y <= f["top"] + f["height"] + 8


def read(pdf: Path, shot: Path | None, frames: list[dict], origin) -> dict:
    letters, shown = jp.chars(pdf), tp.shows(pdf.read_bytes())
    screen = sp.blue(shot) if shot and origin else None
    out = {}
    for f in frames:
        mine = [c for c in letters if inside(c["x"], c["baseline"], f)]
        record = {"shows": [[s["size"], round(s["x"] - f["left"], 2), round(s["y"] - f["top"], 2)]
                            for s in shown if inside(s["x"], s["y"], f)],
                  "letters": [[c["ch"], round(c["x"] - f["left"], 2), round(c["baseline"] - f["top"], 2)] for c in mine]}
        if screen is not None:
            record["rows"] = [rows(screen, f, c["x"], c["x"] + c["w"], origin) for c in mine]
            if f["case"].startswith("mark"):
                ends = sorted((c["x"], c["x"] + c["w"]) for c in mine)
                record["between"] = [rows(screen, f, a + 2, b - 2, origin)
                                     for (_, a), (b, _) in zip(ends, ends[1:]) if b - a > 6]
        out[f["case"]] = record
    return out


#: one line of letters in the slide's middle: (size, baseline) each
LINE = [(40, None), (40, -25000), (40, -50000), (40, -10000), (40, -2000), (40, 30000), (40, 10000)]


def zoomed(ppt) -> dict:
    """How far the foot of each letter of ``LINE`` stands above the first's, points, at four zooms:
    the window draws a run's baseline on a whole point of its own (two pixels), so only what stays
    as the zoom grows is the run's."""
    text = sp.p("".join(raised("H", base, size) + sp.run(" ", None, jp.LATIN, 12) for size, base in LINE))
    data = tp.deck(tp.slide(tp.box(2, "line", 350, 230, 280, 90, jp.body(), text).replace("BFBFBF", "FFFFFF")))
    out = {"line": [list(part) for part in LINE]}
    for zoom in (50, 75, 150, 200):
        shot = ppt.capture_window(SHOW.replace("to 110", f"to {zoom}"), data, name=f"superscript-zoom-{zoom}")
        if not shot:
            out[f"{zoom} %"] = {"error": shot.detail}
            continue
        pane = sp.blue(shot.path).crop((520, 290, 3000, 1590))  # the slide's, dark round the slide
        middle = [x for x in range(pane.width) if pane.getpixel((x, pane.height // 2)) >= 250]
        column = [y for y in range(pane.height) if pane.getpixel((middle[0] + 4, y)) >= 250]
        page = pane.crop((middle[0] + 2, column[0] + 2, middle[-1] - 1, column[-1] - 1)).point(lambda v: 255 * (v < 128))
        dark = [page.crop((x, 0, x + 1, page.height)).getbbox() is not None for x in range(page.width)] + [False]
        starts = [x for x in range(1, page.width) if dark[x] and not dark[x - 1]]
        ends = [x for x in range(1, page.width + 1) if dark[x - 1] and not dark[x]]
        found = [page.crop((a, 0, b, page.height)).getbbox() for a, b in zip(starts, ends)]
        scale = zoom / 50
        out[f"{zoom} %"] = {"above": [round((found[0][3] - box[3]) / scale, 2) for box in found],
                            "height": [round((box[3] - box[1]) / scale, 2) for box in found]}
    return out


#: texts at 24 points that end near a width: (their runs, the width)
WRAPS = {"note": ([("Hamburg", None), ("12", 30000), (" Hill", None)], 145),
         "raised": ([("Hamburg Hill", 30000)], 86),
         "sunk": ([("x", None), ("Hamburg", -25000), (" Hill", None)], 109)}


def wraps(ppt) -> dict:
    """The lines of each text in boxes a quarter of a point apart round where it breaks, and the
    size and height the object model gives the first."""
    out = {}
    for name, (parts, wide) in WRAPS.items():
        text = sp.p("".join(raised(t, base, 24) for t, base in parts))
        widths = [wide - 13 + 0.25 * k for k in range(104)]
        shapes = "".join(tp.box(k + 2, str(w), 5 + (k % 4) * 175, 4 + (k // 4) * 20, w, 18, jp.body(), text)
                         for k, w in enumerate(widths))
        done = ppt.run_script(tp.DUMP, tp.deck(tp.slide(shapes)), name=f"superscript-wrap-{name}", tag="model",
                              suffix=".txt", timeout=400)
        if not done:
            out[name] = done.detail
            continue
        steps, last = [], None
        for width, shape in zip(widths, tp.model(done.path.read_text())):
            lines = [line["text"] for line in shape["lines"]]
            if lines != last:
                steps.append({"from": width, "lines": lines, "heights": [line["height"] for line in shape["lines"]]})
                last = lines
        out[name] = {"runs": [list(part) for part in parts], "steps": steps}
    return out


def chart(ppt) -> dict:
    """A chart's title with a raised and a sunk run: sizes and places in the PDF."""
    import chart_rules_probe as cr

    part = cr.chart(cr.bar(), title="H").replace(
        '<a:r><a:rPr lang="en-US"/><a:t>H</a:t></a:r>',
        "".join(f'<a:r><a:rPr lang="en-US" sz="2400" b="0"{more}/><a:t>HH</a:t></a:r>'
                for more in ("", ' baseline="30000"', "", ' baseline="-25000"', "")))
    pdf = ppt.export_pdf(cr.variant(cr.DECK.read_bytes(), part, None), name="superscript-chart")
    return {"title": [[s["size"], s["x"], s["y"]] for s in tp.shows(pdf.path.read_bytes()) if s["size"] > 13]
            if pdf else pdf.detail}


STYLED = '<a:tblPr firstRow="1" bandRow="1"><a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId></a:tblPr>'
LOUD = ('<a:lvl1pPr algn="r"><a:lnSpc><a:spcPct val="200000"/></a:lnSpc><a:spcBef><a:spcPts val="1200"/></a:spcBef>'
        '<a:defRPr sz="3000" b="1" i="1" u="sng" spc="600"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>'
        '<a:latin typeface="Times New Roman"/></a:defRPr></a:lvl1pPr>')
#: name -> (the default text style's first level, the master's otherStyle's: None as the sample's, the cell's table)
CELLS = {"sample": (None, None, False), "loud": (LOUD, None, False), "loud, table style": (LOUD, None, True),
         "loud, no otherStyle": (LOUD, "", False), "loud, no otherStyle, table style": (LOUD, "", True),
         "loud, otherStyle bold only": (LOUD, '<p:otherStyle><a:lvl1pPr><a:defRPr b="1"/></a:lvl1pPr></p:otherStyle>', False),
         "loud, otherStyle Times 20": (LOUD, '<p:otherStyle><a:lvl1pPr><a:defRPr sz="2000"><a:latin typeface="Times New Roman"/>'
                                       '</a:defRPr></a:lvl1pPr></p:otherStyle>', False),
         "plain default, otherStyle loud": (None, f"<p:otherStyle>{LOUD}</p:otherStyle>", False)}


def cell_deck(default: str | None, other: str | None, styled: bool) -> bytes:
    text = '<a:p><a:r><a:rPr lang="en-US"/><a:t>HIH</a:t></a:r></a:p>'
    table = sp.table(text)
    if styled:
        table = table.replace("<a:tblPr/>", STYLED)
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(tp.deck(tp.slide(tp.box(2, "box", 20, 150, 400, 90, jp.body(), text) + table)))) as src, \
            zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            if item.filename == "ppt/presentation.xml" and default is not None:
                data = sp.stated(data, r"(<p:defaultTextStyle>.*?)<a:lvl1pPr.*?</a:lvl1pPr>", rf"\g<1>{default}")
            if item.filename == "ppt/slideMasters/slideMaster1.xml" and other is not None:
                data = sp.stated(data, r"<p:otherStyle>.*?</p:otherStyle>", other)
            if item.filename == "ppt/theme/theme1.xml":
                data = sp.stated(data, r"<a:dk1>.*?</a:dk1>", '<a:dk1><a:srgbClr val="0000FF"/></a:dk1>')
            dst.writestr(item, data)
    return out.getvalue()


def colours(pdf: Path) -> list[str]:
    """The colour each text of the first page is filled with."""
    import ctypes

    import pypdfium2

    document = pypdfium2.PdfDocument(str(pdf))
    found = []
    for thing in document[0].get_objects():
        if thing.type == pypdfium2.raw.FPDF_PAGEOBJ_TEXT:
            rgba = [ctypes.c_uint() for _ in range(4)]
            pypdfium2.raw.FPDFPageObj_GetFillColor(thing.raw, *[ctypes.byref(v) for v in rgba])
            found.append("".join(f"{v.value:02X}" for v in rgba[:3]))
    return found


def cells(ppt) -> dict:
    """The box's and the cell's letters, each text show's size and place, and the page's faces under
    each pair of styles, the theme's text colour blue: a cell takes nothing of the default text style, a box all."""
    out = {}
    for name, how in CELLS.items():
        data = cell_deck(*how)
        pdf = ppt.export_pdf(data, name="superscript-cell")
        if not pdf:
            out[name] = {"error": pdf.detail}
            continue
        shot = ppt.capture_window(SHOW, data, name="superscript-cell")
        letters = jp.chars(pdf.path)
        out[name] = {"shows": [[s["size"], s["x"], s["y"]] for s in tp.shows(pdf.path.read_bytes())],
                     "letters": [[c["ch"], c["x"], c["baseline"]] for c in letters], "faces": tp.faces(pdf.path.read_bytes()),
                     "colours": colours(pdf.path)}
        print(name, out[name], shot.path or shot.detail, flush=True)
    return out


SHOW = tp.SHOW.replace("to 1100", "to 1500").replace("to 760", "to 1050").replace("to 40", "to 0").replace("to 60", "to 30")
SHOW = SHOW.replace("set zoom of view of w to 100", "set zoom of view of w to 110")


def main() -> int:
    every, asked = cases(), sys.argv[1:]
    wanted = {k: v for k, v in every.items() if not asked or any(k.startswith(a) for a in asked)}
    path = tp.OBSERVATIONS / "text-superscript.json"
    kept = json.loads(path.read_text()) if path.exists() else {"cases": {}, "cells": {}}
    results, found, zoom = kept["cases"], kept["cells"], kept.get("zoom", {})
    title, wrap = kept.get("chart", {}), kept.get("wrap", {})
    with oracle.session() as ppt:
        ppt.launch("en_US", "en-US")
        made = []
        for k, frames in enumerate(slides(wanted) if wanted else []):
            shapes = "".join(tp.box(n + 2, f["case"], f["left"], f["top"], f["width"], f["height"], *wanted[f["case"]][2:])
                             for n, f in enumerate(frames)).replace("BFBFBF", "F4F4F4")
            data = tp.deck(tp.slide(shapes))
            pdf = ppt.export_pdf(data, name=f"superscript-{k}")
            if not pdf:
                print(k, pdf.outcome, pdf.detail)
                continue
            shot = ppt.capture_window(SHOW, data, name=f"superscript-{k}")
            print(k, pdf.path, shot.path or shot.detail, flush=True)
            made.append((pdf.path, shot.path if shot else None, frames))
        origins = [sp.slide_origin(sp.blue(shot)) for _, shot, _ in made if shot]
        origin = tuple(statistics.median(v) for v in zip(*origins)) if origins else None
        for pdf, shot, frames in made:
            results.update(read(pdf, shot, frames, origin))
        if not asked or "cells" in asked:
            found = cells(ppt)
        if not asked or "zoom" in asked:
            zoom = zoomed(ppt)
        if not asked or "wrap" in asked:
            wrap = wraps(ppt)
        if not asked or "chart" in asked:
            title = chart(ppt)
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": " ".join(__doc__.split("\n\n")[:2]).replace("\n", " ") + " Generated by probes/superscript_probe.py.",
           "decision": "text-superscript-2026-12-25", "powerpoint": version, "date": date.today().isoformat(),
           "cases": {k: results[k] for k in every if k in results}, "cells": found, "zoom": zoom, "chart": title, "wrap": wrap}
    text = json.dumps(out, indent=1, ensure_ascii=False)
    text = re.sub(r"\[([^\[\]{}]*)\]", lambda m: "[" + re.sub(r"\s+", " ", m.group(1)).strip() + "]", text)
    path.write_text(text + "\n")
    for name in wanted:
        print(name, json.dumps(results.get(name), ensure_ascii=False))
    print("origin", origin)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
