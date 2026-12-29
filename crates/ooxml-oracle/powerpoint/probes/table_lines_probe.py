#!/usr/bin/env python3
"""Whose line PowerPoint draws on an edge of a table (decision ``table-lines-2026-12-29``).

Made-up tables, one a deck, whose cells state different lines on an edge they share: red, blue or
green, 4 or 1.5 pt, "none" for a:noFill, or a width without a fill. ``states`` is what the file says,
``drawn`` every length of an edge that shows a line on screen (100 % zoom, 2 pixels a point), by the
cell it lies beside: ``rows 1, 0`` is below row 0 in column 0, ``columns 1, 0`` right of column 0 in
row 0. A slide is laid under its picture by the magenta marks at two corners.

    python3 table_lines_probe.py measure DIR [CASE...]  # PowerPoint, under its lock: DIR/<case>.png
    python3 table_lines_probe.py read DIR           # the observation, from the pictures
"""

from __future__ import annotations

import io
import json
import shutil
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import table_insert_probe as ti  # noqa: E402

EMU, W, H, LEFT, TOP = 12700, 110, 44, 70, 200
STYLES = {False: "{2D5ABB26-0587-4C30-8999-92F81FD0307C}", True: "{5940675A-B579-460E-94D1-54222C63F5DA}"}
#: The deck's own style of the header cases: 1.5 pt blue between all cells, 4 pt red behind a header row or column.
LINE = '<a:{0}><a:ln w="{1}"><a:solidFill><a:srgbClr val="{2}"/></a:solidFill></a:ln></a:{0}>'
OWN = "{11111111-2222-4333-8444-555555555555}"
OWN_STYLE = (f'<a:tblStyle styleId="{OWN}" styleName="Ruled header"><a:wholeTbl><a:tcTxStyle/><a:tcStyle><a:tcBdr>'
             + "".join(f"<a:{side}><a:ln><a:noFill/></a:ln></a:{side}>" for side in ("left", "right", "top", "bottom"))
             + LINE.format("insideH", 19050, "0000C0") + LINE.format("insideV", 19050, "0000C0") + "</a:tcBdr></a:tcStyle></a:wholeTbl>"
             + "<a:firstCol><a:tcTxStyle/><a:tcStyle><a:tcBdr>" + LINE.format("right", 50800, "C00000") + "</a:tcBdr></a:tcStyle></a:firstCol>"
             + "<a:firstRow><a:tcTxStyle/><a:tcStyle><a:tcBdr>" + LINE.format("bottom", 50800, "C00000") + "</a:tcBdr></a:tcStyle></a:firstRow></a:tblStyle>")
INKS = {"C00000": "red", "0000C0": "blue", "008000": "green", "000000": "black"}
RED, BLUE, GREEN, NONE, THIN = (4, "C00000"), (4, "0000C0"), (4, "008000"), (1, "none"), 1.5
MARKS = ((30, 185), (900, 345))
CASES: dict[str, dict] = {}


def case(name: str, states: dict, merges: tuple = (), grid: bool | str = False) -> None:
    CASES[name] = {"states": states, "merges": list(merges), "grid": grid}


for axis in "rc":  # an edge between rows, then the same between columns
    far, near = ("bottom", "top") if axis == "r" else ("right", "left")
    at = (lambda r, c: (r, c)) if axis == "r" else (lambda r, c: (c, r))
    thin = lambda line: (THIN, line[1])  # noqa: E731

    def along(main: int, side: str, line: tuple) -> dict:
        return {(at(main, k), side): line for k in range(3)}

    def first(name: str, *said: tuple, merges: tuple = (), grid: bool = False) -> None:
        case(name, {(at(r, c), side): line for r, c, side, line in said}, merges, grid)

    for n, (before, behind) in enumerate(((RED, thin(BLUE)), (thin(RED), BLUE), (NONE, BLUE), (RED, NONE), (RED, None), (None, BLUE)), 1):
        case(f"a{axis}{n}", {**(along(0, far, before) if before else {}), **(along(1, near, behind) if behind else {})})
    for n, (before, behind) in enumerate(((RED, None), (None, BLUE), (NONE, None), (None, NONE)), 1):
        case(f"b{axis}{n}", along(0, far, before) if before else along(1, near, behind), grid=True)
    deep = (at(0, 0) + at(1, 0),)
    end = (at(1, 0) + at(2, 0),)
    first(f"c{axis}1", (1, 0, far, RED), merges=deep)
    first(f"c{axis}2", (0, 0, far, RED), merges=deep)
    first(f"c{axis}3", (2, 0, near, BLUE), merges=deep)
    first(f"c{axis}4", (0, 0, far, RED), (1, 0, far, GREEN), (2, 0, near, BLUE), merges=deep)
    first(f"c{axis}5", (2, 0, far, RED), merges=end)
    first(f"c{axis}6", (1, 0, far, RED), merges=end)
    wide = [(at(r, 0) + at(r, 1),) for r in range(3)]
    first(f"d{axis}1", (1, 0, near, BLUE), (1, 1, near, GREEN), merges=wide[0])
    first(f"d{axis}2", (0, 0, far, RED), (1, 0, near, BLUE), (1, 1, near, GREEN), merges=wide[0])
    first(f"d{axis}3", (0, 0, far, RED), (0, 1, far, BLUE), (1, 0, near, GREEN), merges=wide[1])
    first(f"d{axis}4", (0, 0, far, RED), (1, 0, near, GREEN), merges=wide[1])
    first(f"d{axis}5", (0, 0, far, RED), (0, 1, far, BLUE), merges=wide[0])
    first(f"x1{axis}", (2, 0, far, RED), merges=wide[2])
    first(f"x2{axis}", (2, 1, far, RED), merges=wide[2])
    first(f"x3{axis}", (2, 0, far, RED), (2, 1, far, RED), merges=wide[2])
    first(f"x4{axis}", (0, 0, far, RED), (0, 1, far, RED), (1, 0, near, RED), (1, 1, near, RED), merges=wide[0])
    first(f"x5{axis}", (0, 0, far, RED), (1, 0, near, RED), (1, 1, near, RED), merges=wide[0])
    first(f"x6{axis}", (0, 0, near, RED), merges=wide[0])
    first(f"x7{axis}", (0, 0, near, RED), (0, 1, near, RED), merges=wide[0])
    first(f"x8{axis}", (0, 0, far, RED), merges=wide[0], grid=True)
    first(f"x9{axis}", (1, 0, near, RED), merges=wide[1])
    both = wide[0] + wide[1]  # a merge behind a merge, then one that starts a column later
    first(f"m1{axis}", (0, 0, far, RED), merges=both)
    first(f"m2{axis}", (1, 0, near, RED), merges=both)
    first(f"m3{axis}", (0, 0, far, RED), (1, 0, near, RED), merges=both)
    first(f"m4{axis}", (0, 0, far, RED), (1, 1, near, GREEN), merges=both)
    first(f"m5{axis}", (0, 0, far, RED), (1, 1, near, GREEN), merges=wide[0] + (at(1, 1) + at(1, 2),))
    whole, rest = at(0, 0) + at(0, 2), at(1, 1) + at(1, 2)
    first(f"m6{axis}", (0, 0, far, RED), (1, 1, near, GREEN), merges=(whole, rest))
    first(f"m7{axis}", (0, 0, far, RED), (0, 1, far, BLUE), (1, 0, near, GREEN), merges=(at(0, 1) + at(0, 2), at(1, 0) + at(1, 2)))
    case(f"g1{axis}", {**along(0, far, (4, None)), **along(1, near, (4, None))}, grid=True)
    case(f"g2{axis}", along(0, far, (4, None)), grid=True)
    header = "firstRow" if axis == "r" else "firstCol"  # the style's own lines: a header, plain and merged
    case(f"h1{axis}", {}, grid=header)
    case(f"h2{axis}", {}, wide[0], grid=header)
for n, line in enumerate(((0, "C00000"), (0, None), (0, "none"), (4, None)), 1):  # a width of 0, a line without a fill
    case(f"e{n}", {((0, c), "bottom"): line for c in range(3)} | {((1, c), "top"): line for c in range(3)})


def table(said: dict) -> str:
    kinds = {}
    for top, left, bottom, right in said["merges"]:
        for r in range(top, bottom + 1):
            for c in range(left, right + 1):
                spans = (f' rowSpan="{bottom - top + 1}"' if bottom > top else "") + (f' gridSpan="{right - left + 1}"' if right > left else "")
                covered = (' hMerge="1"' if c > left else "") + (' vMerge="1"' if r > top else "")
                kinds[r, c] = covered or spans
    rows = ""
    for r in range(3):
        rows += f'<a:tr h="{H * EMU}">'
        for c in range(3):
            lines = ""
            for side in ("left", "right", "top", "bottom"):
                width, ink = said["states"].get(((r, c), side), (None, None))
                paint = "" if ink is None else "<a:noFill/>" if ink == "none" else f'<a:solidFill><a:srgbClr val="{ink}"/></a:solidFill>'
                tag = f"a:ln{side[0].upper()}"
                lines += "" if width is None else f'<{tag} w="{round(width * EMU)}">{paint}</{tag}>'
            rows += (f'<a:tc{kinds.get((r, c), "")}><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US" sz="1200"/></a:p></a:txBody>'
                     f"<a:tcPr>{lines}</a:tcPr></a:tc>")
        rows += "</a:tr>"
    grid = f'<a:gridCol w="{W * EMU}"/>' * 3
    header = said["grid"] if isinstance(said["grid"], str) else None
    flags, style = (f' {header}="1"', OWN) if header else ("", STYLES[said["grid"]])
    return ('<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Table 1"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>'
            f'<p:xfrm><a:off x="{LEFT * EMU}" y="{TOP * EMU}"/><a:ext cx="{3 * W * EMU}" cy="{3 * H * EMU}"/></p:xfrm><a:graphic>'
            f'<a:graphicData uri="{ti.TABLE_URI}"><a:tbl><a:tblPr{flags}><a:tableStyleId>{style}</a:tableStyleId></a:tblPr>'
            f"<a:tblGrid>{grid}</a:tblGrid>{rows}</a:tbl></a:graphicData></a:graphic></p:graphicFrame>")


def mark(n: int) -> str:
    x, y = MARKS[n]
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{8 + n}" name="Mark {n}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x * EMU}" y="{y * EMU}"/>'
            f'<a:ext cx="{6 * EMU}" cy="{6 * EMU}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FF00FF"/></a:solidFill>'
            "<a:ln><a:noFill/></a:ln></p:spPr></p:sp>")


def deck(name: str) -> bytes:
    """``sample.pptx`` with the case's table on slide 1, and the header cases' style."""
    made = ti.deck(ti.EMPTY_SLIDE.replace("<p:grpSpPr/>", "<p:grpSpPr/>" + table(CASES[name]) + mark(0) + mark(1)))
    if not isinstance(CASES[name]["grid"], str):
        return made
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(made)) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as new:
        for item in src.infolist():
            data = src.read(item)
            if item.filename == "ppt/tableStyles.xml":
                data = data.replace(b'"/>', f'">{OWN_STYLE}</a:tblStyleLst>'.encode())
            new.writestr(item, data)
    return out.getvalue()


#: Shows slide 1 in a window that holds all of it, whatever this session opened before closed.
SHOW = r'''
on run argv
  set inFile to POSIX file (item 1 of argv)
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      activate
      repeat with i from (count of presentations) to 1 by -1
        if (full name of presentation i as text) contains "ppt-oracle-" then close presentation i saving no
      end repeat
      open inFile
      set w to document window 1 of active presentation
      set view type of w to normal view
      set left position of w to 0
      set top of w to 40
      set width of w to 1500
      set height of w to 860
      set zoom of view of w to 100
      go to slide (view of w) number 1
      delay 3
      set report to "" & ((left position of w) as integer) & "|" & ((top of w) as integer) & "|" & ((width of w) as integer) & "|" & ((height of w) as integer)
    end tell
  end timeout
  do shell script "printf %s " & quoted form of report & " > " & quoted form of (item 2 of argv)
end run
'''


def measure(folder: Path, only: list[str]) -> None:
    folder.mkdir(parents=True, exist_ok=True)
    with ti.oracle.session() as session:
        session.launch()
        for name in only or CASES:
            shot = session.capture_window(SHOW, deck(name), name=f"table-lines-{name}")
            print(name, shot.outcome, shot.detail, flush=True)
            if shot:
                shutil.copy(shot.path, folder / f"{name}.png")
            elif shot.outcome == "rejected":
                return


def slide_in(path: Path):
    """The slide in a picture of the window, by its marks (the window's top and its thumbnails left out)."""
    import numpy as np
    from PIL import Image

    image = Image.open(path).convert("RGB")
    a = np.asarray(image).astype(int)
    hit = (a[..., 0] > 200) & (a[..., 1] < 110) & (a[..., 2] > 200)
    hit[:, : a.shape[1] // 5] = hit[: a.shape[0] // 6] = False
    ys, xs = np.nonzero(hit)
    left = xs < xs.mean()
    scale = (xs[~left].min() - xs[left].min()) / (MARKS[1][0] - MARKS[0][0])
    x, y = xs[left].min() - MARKS[0][0] * scale, ys[left].min() - MARKS[0][1] * scale
    return image.crop(tuple(round(v) for v in (x, y, x + 960 * scale, y + 540 * scale)))


def drawn(image) -> list[list]:
    """The lines on the table's grid: [axis, line, at, colour, points], met at two of three places along each."""
    import numpy as np

    page = np.asarray(image).astype(float)
    scale, out = page.shape[1] / 960, []
    for axis in ("rows", "columns"):
        for line in range(4):
            for at in range(3):
                met = []
                for along in (0.3, 0.5, 0.7):
                    x, y = (LEFT + (at + along) * W, TOP + line * H) if axis == "rows" else (LEFT + line * W, TOP + (at + along) * H)
                    x, y, reach = round(x * scale), round(y * scale), round(5 * scale)
                    strip = page[y - reach : y + reach, x] if axis == "rows" else page[y, x - reach : x + reach]
                    cover = 1 - strip.min(axis=1) / 255
                    inks: dict[str, float] = {}
                    for pixel, part in zip(strip, cover):
                        if part >= 0.08:
                            full = 255 - (255 - pixel) / part  # the colour under a part cover
                            ink = min(INKS, key=lambda c: sum(abs(full - [int(c[i : i + 2], 16) for i in (0, 2, 4)])))
                            inks[INKS[ink]] = inks.get(INKS[ink], 0) + part / scale
                    met.append(max(inks.items(), key=lambda i: i[1]) if inks else ("", 0))
                ink, width = sorted(met)[1]
                if ink:
                    out.append([axis, line, at, ink, round(float(width), 1)])
    return out


def observation(source: Path) -> dict:
    said = lambda states: [[*cell, side, *line] for (cell, side), line in states.items()]  # noqa: E731
    cases = {name: {"merges": CASES[name]["merges"], "grid": CASES[name]["grid"], "states": said(CASES[name]["states"]), "drawn": drawn(slide_in(source / f"{name}.png"))}
             for name in CASES}
    return {"_about": " ".join(__doc__.split("\n\n    python")[0].split()) + " states: row, column, side, points, colour; drawn: axis, line, "
            "the column (row) beside it, colour, points on screen. grid: the table's style, one without lines, one with a black grid, or own_style with that header on. "
            "Generated by probes/table_lines_probe.py.",
            "decision": "table-lines-2026-12-29", "powerpoint": "16.106", "date": str(date.today()), "own_style": OWN_STYLE, "cases": cases}


def main() -> int:
    what, where = sys.argv[1], Path(sys.argv[2])
    if what == "measure":
        measure(where, sys.argv[3:])
    else:
        kept = ti.OBSERVATIONS / "table-lines.json"
        told = observation(where)
        before = json.loads(kept.read_text())  # what PowerPoint for Windows drew, measured by hand: kept as it is
        lists = {"windows": before["windows"], "cases": told.pop("cases")}
        head = json.dumps({**told, "windows_about": before["windows_about"]}, indent=1, ensure_ascii=False)[:-2]
        for key, answers in lists.items():
            head += f',\n "{key}": {{\n' + ",\n".join(f"  {json.dumps(n)}: {json.dumps(a)}" for n, a in answers.items()) + "\n }"
        kept.write_text(head + "\n}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
