#!/usr/bin/env python3
"""How tall PowerPoint draws a table's rows whose text needs more than their stored height, the
cells merged over columns or rows among them (round 80, decision table-merged-width-2026-12-26).

Made-up decks from the frozen ``sample.pptx``, one table each: every row is stored 21.6 pt, the
texts are Arial 12 pt, and the last column, 40 pt wide, holds no text but a plain red or blue
fill, row by row, so that a row is a band of one colour. Each deck is asked three ways: the
object model's row heights and cells (``model``), the PDF PowerPoint exports, drawn at 4 pixels a
point (``pdf``), and PowerPoint's own window (``screen``, its scale read from the marker column's
width, read a pixel or two wide of it: 3 % at most): the bands' heights, points. The screen is the
reference: it shows which rows grow, the model by how much.

    python crates/ooxml-oracle/powerpoint/probes/table_row_heights_probe.py [CASE ...]

writes crates/ooxml-oracle/powerpoint/observations/table-row-heights.json.
"""

from __future__ import annotations

import io
import json
import plistlib
import sys
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
import table_insert_probe as ti  # noqa: E402
import text_probe as tp  # noqa: E402

EMU = 12700
STORED, MARKER = 21.6, 40
COLOURS = {"FF0000": (255, 0, 0), "0000FF": (0, 0, 255)}
LONG = ("The harbour survey moves forward by two weeks so that its results reach the planning board "
        "before the budget round closes in early spring")

#: name: the text columns' widths and the rows' cells, each (column, text, columns, rows).
CASES = {
    "plain": ([220, 220], [[(0, "Topic", 1, 1), (1, "Status", 1, 1)],
                           [(0, "Survey", 1, 1), (1, LONG, 1, 1)],
                           [(0, "Budget", 1, 1), (1, "Closed", 1, 1)]]),
    "merged-narrow-first": ([100, 300], [[(0, "Topic", 1, 1), (1, "Status", 1, 1)],
                                         [(0, LONG, 2, 1)],
                                         [(0, "Budget", 1, 1), (1, "Closed", 1, 1)]]),
    "merged-wide-first": ([300, 100], [[(0, "Topic", 1, 1), (1, "Status", 1, 1)],
                                       [(0, LONG, 2, 1)],
                                       [(0, "Budget", 1, 1), (1, "Closed", 1, 1)]]),
    "merged-inside": ([60, 80, 260], [[(0, "A", 1, 1), (1, "B", 1, 1), (2, "C", 1, 1)],
                                      [(0, "Topic", 1, 1), (1, LONG, 2, 1)],
                                      [(0, "D", 1, 1), (1, "E", 1, 1), (2, "F", 1, 1)]]),
    "merged-even": ([200, 200], [[(0, "Topic", 1, 1), (1, "Status", 1, 1)],
                                 [(0, LONG, 2, 1)],
                                 [(0, "Budget", 1, 1), (1, "Closed", 1, 1)]]),
    "rows-spanned": ([120, 220], [[(0, "Topic", 1, 1), (1, "Status", 1, 1)],
                                  [(0, LONG, 1, 2), (1, "Open", 1, 1)],
                                  [(1, "Closed", 1, 1)],
                                  [(0, "Budget", 1, 1), (1, "Done", 1, 1)]]),
    "rows-spanned-tall-beside": ([120, 120], [[(0, "Topic", 1, 1), (1, "Status", 1, 1)],
                                             [(0, LONG, 1, 2), (1, LONG, 1, 1)],
                                             [(1, "Closed", 1, 1)],
                                             [(0, "Budget", 1, 1), (1, "Done", 1, 1)]]),
    # two cells spanning rows, ending in different ones: which is given its room first
    "spans-overlap": ([120, 120], [[(0, "A", 1, 1), (1, "B", 1, 1)],
                                   [(0, LONG, 1, 2), (1, "C", 1, 1)],
                                   [(1, LONG, 1, 2)],
                                   [(0, "D", 1, 1)],
                                   [(0, "E", 1, 1), (1, "F", 1, 1)]]),
    "spans-longer-left": ([120, 120], [[(0, "A", 1, 1), (1, "B", 1, 1)],
                                       [(0, LONG, 1, 3), (1, LONG, 1, 2)],
                                       [],
                                       [(1, "C", 1, 1)],
                                       [(0, "D", 1, 1), (1, "E", 1, 1)]]),
    "spans-longer-right": ([120, 120], [[(0, "A", 1, 1), (1, "B", 1, 1)],
                                        [(0, LONG, 1, 2), (1, LONG, 1, 3)],
                                        [],
                                        [(0, "C", 1, 1)],
                                        [(0, "D", 1, 1), (1, "E", 1, 1)]]),
    "spans-around": ([120, 120], [[(0, "A", 1, 1), (1, "B", 1, 1)],
                                  [(0, LONG, 1, 4), (1, "C", 1, 1)],
                                  [(1, LONG, 1, 2)],
                                  [],
                                  [(1, "D", 1, 1)],
                                  [(0, "E", 1, 1), (1, "F", 1, 1)]]),
    "spans-both-ways": ([60, 60, 120], [[(0, "A", 1, 1), (1, "B", 1, 1), (2, "C", 1, 1)],
                                        [(0, LONG, 2, 2), (2, "D", 1, 1)],
                                        [(2, "E", 1, 1)],
                                        [(0, "F", 1, 1), (1, "G", 1, 1), (2, "H", 1, 1)]]),
}

#: The rows' heights as the object model gives them, a line each.
HEIGHTS = r'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set report to ""
  set inFile to POSIX file inputPath
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      open inFile
      delay 3
      set opened to active presentation
      set t to table object of shape 1 of slide 1 of opened
      repeat with i from 1 to count of rows of t
        set report to report & (height of row i of t) & linefeed
      end repeat
      close opened saving no
    end tell
  end timeout
  do shell script "printf %s " & quoted form of report & " > " & quoted form of outputPath
end run
'''


def cell(text: str | None, attrs: str = "", fill: str | None = None) -> str:
    said = "" if not text else (f'<a:r><a:rPr lang="en-US" sz="1200"><a:latin typeface="Arial"/></a:rPr>'
                                f"<a:t>{text}</a:t></a:r>")
    end = '<a:endParaRPr lang="en-US" sz="1200"><a:latin typeface="Arial"/></a:endParaRPr>'
    paint = "<a:noFill/>" if fill is None else f'<a:solidFill><a:srgbClr val="{fill}"/></a:solidFill>'
    return (f"<a:tc{attrs}><a:txBody><a:bodyPr/><a:lstStyle/><a:p>{said}{end}</a:p></a:txBody>"
            f"<a:tcPr>{paint}</a:tcPr></a:tc>")


def slide(widths: list[float], rows: list[list[tuple]]) -> str:
    count = len(widths)
    covered: dict[tuple[int, int], str] = {}
    trs = []
    for r, given in enumerate(rows):
        at = {c: (text, columns, spanned) for c, text, columns, spanned in given}
        made = []
        for c in range(count):
            if c not in at:
                made.append(cell(None, covered[r, c]))
                continue
            text, columns, spanned = at[c]
            made.append(cell(text, (f' rowSpan="{spanned}"' if spanned > 1 else "")
                             + (f' gridSpan="{columns}"' if columns > 1 else "")))
            for k in range(spanned):
                for j in range(columns):
                    covered[r + k, c + j] = (' hMerge="1"' if j else "") + (' vMerge="1"' if k else "")
        made.append(cell(None, fill=list(COLOURS)[r % 2]))
        trs.append(f'<a:tr h="{round(STORED * EMU)}">{"".join(made)}</a:tr>')
    every = [*widths, MARKER]
    grid = "".join(f'<a:gridCol w="{round(w * EMU)}"/>' for w in every)
    frame = ('<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Table 1"/><p:cNvGraphicFramePr/><p:nvPr/>'
             f'</p:nvGraphicFramePr><p:xfrm><a:off x="{40 * EMU}" y="{40 * EMU}"/>'
             f'<a:ext cx="{round(sum(every) * EMU)}" cy="{round(STORED * len(rows) * EMU)}"/></p:xfrm>'
             f'<a:graphic><a:graphicData uri="{ti.TABLE_URI}"><a:tbl><a:tblPr/><a:tblGrid>{grid}</a:tblGrid>'
             f'{"".join(trs)}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>')
    return ti.EMPTY_SLIDE.replace("<p:grpSpPr/>", "<p:grpSpPr/>" + frame)


def bands(image) -> list[float]:
    """The marker column's bands from the top, points: the longest run of rows of pixels that are
    all red or blue at its middle, cut where the colour changes, the scale its width."""
    pixels = image.convert("RGB")
    wide, high = pixels.size
    data = pixels.load()

    def colour(x: int, y: int) -> int | None:
        r, g, b = data[x, y]
        # a display's profile moves the pure colours a little
        return 0 if r > 180 and g < 90 and b < 90 else 1 if b > 180 and r < 90 and g < 90 else None

    counts = [sum(colour(x, y) is not None for y in range(0, high, 3)) for x in range(wide)]
    top = max(counts)
    columns = [x for x, n in enumerate(counts) if n > 0.9 * top]
    first, last = columns[0], columns[-1]
    scale = (last - first + 1) / MARKER
    middle, runs = (first + last) // 2, []
    for y in range(high):
        seen = colour(middle, y)
        if seen is None:
            continue
        if runs and runs[-1][0] == seen and y - runs[-1][2] <= 3:
            runs[-1][2] = y
        else:
            runs.append([seen, y, y])
    edges = [r[1] for r in runs] + [runs[-1][2] + 1]
    return [round((b - a) / scale, 2) for a, b in zip(edges, edges[1:])]


def main() -> int:
    import pypdfium2
    from PIL import Image

    wanted = sys.argv[1:] or list(CASES)
    path = ti.OBSERVATIONS / "table-row-heights.json"
    kept = json.loads(path.read_text())["cases"] if path.exists() else {}
    with oracle.session() as session:
        session.launch()
        for name in wanted:
            widths, rows = CASES[name]
            data = ti.deck(slide(widths, rows))
            told = {"widths": widths, "rows": [[list(c) for c in row] for row in rows]}
            model = session.run_script(HEIGHTS, data, name=f"rows-{name}", tag="heights", suffix=".txt")
            told["model"] = ([round(float(v.replace(",", ".")), 2) for v in model.path.read_text().split()]
                             if model else model.detail)
            pdf = session.export_pdf(data, name=f"rows-{name}")
            told["pdf"] = (bands(pypdfium2.PdfDocument(pdf.path)[0].render(scale=4).to_pil()) if pdf else pdf.detail)
            screen = session.capture_window(tp.SHOW, data, name=f"rows-{name}")
            told["screen"] = bands(Image.open(io.BytesIO(screen.path.read_bytes()))) if screen else screen.detail
            print(name, {k: told[k] for k in ("model", "pdf", "screen")}, flush=True)
            kept[name] = told
    with open(oracle.POWERPOINT_APP / "Contents/Info.plist", "rb") as info:
        version = plistlib.load(info)["CFBundleShortVersionString"]
    about = " ".join(__doc__.split("\n\n    python")[0].split()) + " Generated by probes/table_row_heights_probe.py."
    path.write_text(json.dumps({"_about": about, "decision": "table-merged-width-2026-12-26", "powerpoint": version,
                                "date": str(date.today()), "stored": STORED, "marker": MARKER,
                                "cases": {n: kept[n] for n in CASES if n in kept}}, indent=1, ensure_ascii=False) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
