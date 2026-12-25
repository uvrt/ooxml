#!/usr/bin/env python3
"""Measure what Word paints over what (lane fid-borders): cell shading, table borders, paragraph
shading and borders, in tables nested up to three deep, reaching out of their cells and
floating in them; borders thick and double on the line two shaded cells share; table-, row- and
cell-level shading; and a bordered paragraph broken beside a drawing or over two columns.

Each case is a small page (300 x 200 pt) of filled rectangles, each shading and border of its
own colour (text, where a case needs any, is drawn in its paragraph's fill), in compatibility
mode 15 and 14.  Word -- through ``oracle.py``'s machine-wide lock, started in ``en_US`` --
shows it and its window is captured (``Session.capture_window``): **the screen is the
reference**.  The page is recorded whole, as bands from the top, each the colours across it.
The same is read off Word's PDF export, and where the two differ the case says so.

    python crates/ooxml-oracle/word/probes/paint_order_probe.py [case...]
    # writes crates/ooxml-oracle/word/observations/paint-order-word.json
    python crates/ooxml-oracle/word/probes/paint_order_probe.py --freeze
    # writes the documents (no Word) to
    # crates/ooxml-oracle/tests/data/word-probes/paint_order_probe/, which
    # tests/integration/word_observed/paint_order.rs lays out

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import io
import json
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import wf_cases as wf  # noqa: E402
from svg_pictures_probe import png  # noqa: E402
from word_contrast_probe import SHOW  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "paint-order-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "paint_order_probe"
MODES = (15, 14)
#: The page, pt, and its margins.
PAGE, MARGIN = (300, 200), 30
SECTION = (f'<w:sectPr><w:pgSz w:w="{PAGE[0] * 20}" w:h="{PAGE[1] * 20}"/><w:pgMar w:top="600" w:right="600" '
           'w:bottom="600" w:left="600" w:header="200" w:footer="200" w:gutter="0"/>{}</w:sectPr>')
#: Fills (light) and borders (dark), each told from the others on a screen's colours.
FILLS = {"yellow": "FFD966", "green": "A9D08E", "blue": "9DC3E6", "pink": "F4A6C2"}
LINES = {"red": "C00000", "navy": "0000A0", "forest": "006000", "purple": "8000A0"}
PALETTE = {"white": "FFFFFF", **FILLS, **LINES}
#: Runs and bands thinner than this, pt, are edges' blends (or the caret), not recorded.
THIN = 0.9
#: At 200 %, the caret after the table (Word draws a table's handles over it while it is in it).
SHOW_LARGE = SHOW.replace("to 100", "to 200\n      end key selection move unit a story")
SMALL = '<w:spacing w:before="0" w:after="0" w:line="200" w:lineRule="exact"/>'


def shd(name: str | None) -> str:
    return wf.shd(FILLS[name]) if name else ""


def lines(name: str, size: int = 32, kind: str = "single", sides: str = "top left bottom right",
          space: int = 0) -> str:
    """Borders of ``size`` eighths of a point on ``sides``."""
    return "".join(f'<w:{s} w:val="{kind}" w:sz="{size}" w:space="{space}" w:color="{LINES[name]}"/>'
                   for s in sides.split())


def para(ppr: str = "", text: str = "", fill: str = "yellow") -> str:
    return wf.para(text, ppr + SMALL, f'<w:color w:val="{FILLS[fill]}"/>')


#: A cell's own margins, none at its sides.
FLUSH = '<w:tcMar><w:left w:w="0" w:type="dxa"/><w:right w:w="0" w:type="dxa"/></w:tcMar>'


def cell(width: int, fill: str | None = None, body: str = "", borders: str = "", margins: str = "") -> str:
    edges = f"<w:tcBorders>{borders}</w:tcBorders>" if borders else ""
    return (f'<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/>{edges}{shd(fill)}{margins}</w:tcPr>'
            f"{body}{para()}</w:tc>")


def row(cells: list[str], height: int = 600, *, rule: str = "atLeast", ex: str = "") -> str:
    return (f'<w:tr>{ex}<w:trPr><w:trHeight w:val="{height}" w:hRule="{rule}"/></w:trPr>{"".join(cells)}</w:tr>')


def table(widths: list[int], rows: list[str], borders: str = "", *, ind: int = 0, fill: str | None = None,
          floating: str = "") -> str:
    edges = f"<w:tblBorders>{borders}</w:tblBorders>" if borders else ""
    indent = "" if floating else f'<w:tblInd w:w="{ind}" w:type="dxa"/>'
    return (f'<w:tbl><w:tblPr>{floating}<w:tblW w:w="{sum(widths)}" w:type="dxa"/>{indent}{edges}{shd(fill)}<w:tblLayout w:type="fixed"/></w:tblPr><w:tblGrid>'
            + "".join(f'<w:gridCol w:w="{w}"/>' for w in widths) + f'</w:tblGrid>{"".join(rows)}</w:tbl>')


def one(width: int, within: str | None, line: str, body: str = "", **kw) -> str:
    """A table of one cell, bordered."""
    return table([width], [row([cell(width, within, body)])], lines(line), **kw)


def at(x: int, y: int) -> str:
    return (f'<w:tblpPr w:leftFromText="0" w:rightFromText="0" w:vertAnchor="text" w:horzAnchor="text" '
            f'w:tblpX="{x}" w:tblpY="{y}"/>')


def grid(kind: str, size: int) -> str:
    """Four cells of four fills, lines of ``kind`` between and around them."""
    return table([1800, 1800], [row([cell(1800, "yellow"), cell(1800, "green")]),
                                row([cell(1800, "blue"), cell(1800, "pink")])],
                 lines("red", size, kind) + lines("navy", size, kind, "insideH") + lines("forest", size, kind, "insideV"))


#: A box 110 pt wide, drawn as nothing, the text wraps around, at the column's right.
BESIDE = wf.shape(1, 110, 55, anchor=(130, 0)).replace(
    "<wp:wrapNone/>", '<wp:wrapSquare wrapText="bothSides"/>')
BOXED = f'<w:pBdr>{lines("red", 24, space=2)}</w:pBdr>{shd("yellow")}'
WORDS = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon"
#: A line of thick strokes 28 pt tall and a picture of one colour, both 130 pt wide or wider.
CONTENT = (wf.para("HHHHHHHH", '<w:spacing w:before="0" w:after="0" w:line="560" w:lineRule="exact"/>',
                   f'<w:b/><w:color w:val="{LINES["navy"]}"/><w:sz w:val="56"/>')
           + wf.para("", '<w:spacing w:before="0" w:after="0"/>').replace("</w:p>", (
               '<w:r><w:drawing><wp:inline><wp:extent cx="1651000" cy="254000"/><wp:docPr id="7" name="P"/><a:graphic>'
               '<a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic xmlns:pic='
               '"http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:nvPicPr><pic:cNvPr id="7" name="P"/>'
               '<pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId9"/><a:stretch><a:fillRect/></a:stretch>'
               '</pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1651000" cy="254000"/></a:xfrm>'
               '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic>'
               '</wp:inline></w:drawing></w:r></w:p>')))
COLUMNS = ('<w:cols w:num="2" w:equalWidth="0"><w:col w:w="1800" w:space="600"/><w:col w:w="2400"/></w:cols>')

CASES: dict[str, str] = {
    "nested": table([2300, 2300], [row([cell(2300, "yellow", one(1500, "green", "red")),
                                        cell(2300, None, one(1500, "green", "red"))])]),
    "nested_plain": table([2300, 2300], [row([cell(2300, "yellow", one(1500, None, "red")),
                                              cell(2300, "blue", one(1500, None, "red"))])], lines("navy")),
    "three_deep": one(4400, "yellow", "navy", one(3600, "green", "red", one(2600, "blue", "forest"))),
    "three_deep_grid": one(4600, "yellow", "navy", table([1900, 1900], [row([
        cell(1900, "green", one(1100, "blue", "forest")), cell(1900, "pink", one(1100, "blue", "forest"))])],
        lines("red") + lines("purple", sides="insideV"))),
    "into_next_cell": table([1800, 2800], [row([cell(1800, "yellow", one(2600, "green", "red")),
                                                cell(2800, "blue")])], lines("navy") + lines("forest", sides="insideV")),
    "into_plain_cell": table([1800, 2800], [row([cell(1800, "yellow", one(2600, "green", "red")), cell(2800)])],
                             lines("navy")),
    "past_table": one(1800, "yellow", "navy", one(2600, "green", "red")),
    "flush": table([2300, 2300], [row([cell(2300, "yellow", one(2300, "green", "red"), margins=FLUSH),
                                       cell(2300, None, one(2300, "green", "red"), margins=FLUSH)])]),
    "flush_bordered": table([2300, 2300], [row([cell(2300, "yellow", one(2300, "green", "red"), margins=FLUSH),
                                                cell(2300, None, one(2300, "green", "red"), margins=FLUSH)])],
                            lines("navy", 16)),
    "into_cell_before": table([2300, 2300], [row([cell(2300, "yellow"),
                                                  cell(2300, "blue", one(1500, "green", "red", ind=-700))])],
                              lines("navy") + lines("forest", sides="insideV")),
    "into_next_nested": table([1800, 2800], [row([cell(1800, "yellow", one(2600, "green", "red")),
                                                  cell(2800, "blue", one(1500, "pink", "purple"))])]),
    "exact_row": table([4400], [row([cell(4400, "yellow", one(2000, "green", "red"))], 400, rule="exact"),
                                row([cell(4400, "blue")])], lines("navy") + lines("forest", sides="insideH")),
    "grid_thick": grid("single", 48),
    "grid_double": grid("double", 24),
    "one_shaded": table([1800, 1800], [row([cell(1800, "yellow"), cell(1800)]), row([cell(1800), cell(1800, "blue")])],
                        lines("red", 48) + lines("navy", 48, sides="insideH") + lines("forest", 48, sides="insideV")),
    "cell_borders": table([1800, 1800], [row([cell(1800, "yellow", borders=lines("red", 48, sides="bottom right")),
                                              cell(1800, "green")]),
                                         row([cell(1800, "blue"),
                                              cell(1800, "pink", borders=lines("navy", 24, "double", "top left"))])]),
    "uneven_top": table([1800, 1800, 1000], [
        row([cell(1800, "yellow"), cell(1800, "green"), cell(1000, "yellow")]),
        row([cell(1800, "blue", borders=lines("red", 48, sides="top")), cell(1800, "pink"),
             cell(1000, "blue", borders=lines("navy", 16, sides="top"))])]),
    "uneven_bottom": table([1800, 1800, 1000], [
        row([cell(1800, "blue", borders=lines("red", 48, sides="bottom")), cell(1800, "pink"),
             cell(1000, "blue", borders=lines("navy", 16, sides="bottom"))])]),
    "content_past_cell": table([1800, 2800], [row([cell(1800, "yellow", one(3400, "green", "red", CONTENT)),
                                                   cell(2800)])], lines("navy")),
    "content_past_text_row": table([4400], [row([cell(4400, "yellow", one(3400, "green", "red", CONTENT))], 500,
                                                rule="exact"), row([cell(4400)], 1400)], lines("navy")),
    "content_past_picture_row": table([4400], [row([cell(4400, "yellow", one(3400, "green", "red", CONTENT))], 900,
                                                   rule="exact"), row([cell(4400)], 800)], lines("navy")),
    "table_shading": table([1800, 1800], [row([cell(1800), cell(1800, "green")]), row([cell(1800), cell(1800)])],
                           lines("red") + lines("navy", sides="insideH insideV"), fill="yellow"),
    "row_shading": table([1800, 1800], [row([cell(1800), cell(1800, "green")],
                                            ex=f'<w:tblPrEx>{shd("blue")}</w:tblPrEx>'),
                                        row([cell(1800), cell(1800)])],
                         lines("red") + lines("navy", sides="insideH insideV"), fill="yellow"),
    "nested_table_shading": one(4400, "yellow", "navy", one(2600, None, "red", fill="green")),
    "boxed_in_cell": table([2300, 2300], [row([
        cell(2300, "yellow", para(f'<w:pBdr>{lines("red", 24, space=2)}</w:pBdr>{shd("green")}')),
        cell(2300, None, para(f'<w:pBdr>{lines("red", 24, space=2)}</w:pBdr>{shd("green")}'))])], lines("navy")),
    "shaded_past_cell": table([2300, 2300], [row([
        cell(2300, "yellow", para(shd("green") + '<w:ind w:left="0" w:right="-600"/>')),
        cell(2300, "blue", para(shd("pink") + '<w:ind w:left="-200" w:right="0"/>'))])],
        lines("navy") + lines("forest", 48, sides="insideV")),
    "floating": table([2300, 2300], [row([cell(2300, "yellow", one(1000, "green", "red", floating=at(300, 200))),
                                          cell(2300, "blue")], 1200)], lines("navy")),
    "floating_over_line": table([2300, 2300], [row([
        cell(2300, "yellow", one(1000, "green", "red", floating=at(1800, 200))), cell(2300, "blue")], 1200)],
        lines("navy") + lines("forest", sides="insideV")),
    "floating_over_nested": one(4400, "yellow", "navy", one(1000, "green", "red", floating=at(600, 300))
                                + one(2600, "blue", "forest")),
    "beside_drawing": f'<w:p><w:pPr>{BOXED}{SMALL}</w:pPr>{BESIDE}<w:r><w:rPr><w:color w:val="{FILLS["yellow"]}"/>'
                      f"</w:rPr><w:t>{WORDS} {WORDS}</w:t></w:r></w:p>" + para(),
    "beside_drawing_only": f'<w:p><w:pPr>{SMALL}</w:pPr>{BESIDE}</w:p>' + para(BOXED, WORDS[:70]) + para() * 4,
    "over_columns": para() * 10 + para(BOXED, f"{WORDS} {WORDS}") + para(),
}


def document(name: str, mode: int) -> bytes:
    body = CASES[name]
    if body.endswith("</w:tbl>"):
        body += para()
    kept, wf.SECTION = wf.SECTION, SECTION.format(COLUMNS if name == "over_columns" else "")
    try:
        data = wf.package(body, mode=mode)
    finally:
        wf.SECTION = kept
    if not name.startswith("content"):
        return data
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w") as archive:
        for part in source.infolist():
            text = source.read(part).replace(b"</Relationships>", b'<Relationship Id="rId9" Type="http://schemas.'
                                             b'openxmlformats.org/officeDocument/2006/relationships/image" '
                                             b'Target="media/p.png"/></Relationships>'
                                             if "document" in part.filename else b"</Relationships>")
            archive.writestr(part, text.replace(b"<Override", b'<Default Extension="png" ContentType="image/png"/>'
                                                b"<Override", 1))
        archive.writestr(zipfile.ZipInfo("word/media/p.png", (2026, 12, 23, 12, 0, 0)), png(26, 4, rgb(FILLS["pink"])))
    return out.getvalue()


# --- reading Word's answers ------------------------------------------------------------

def rgb(value: str) -> tuple[int, ...]:
    return tuple(int(value[k:k + 2], 16) for k in (0, 2, 4))


COLOURS = {name: rgb(value) for name, value in PALETTE.items()}


def named(pixel: tuple, known: dict = {}) -> str | None:
    """The palette's colour a pixel shows (``None``: a blend of two)."""
    if pixel not in known:
        far, name = min((sum((a - b) ** 2 for a, b in zip(pixel, c)), n) for n, c in COLOURS.items())
        known[pixel] = name if far < 60 ** 2 else None
    return known[pixel]


def page_on_screen(rows: list) -> tuple[int, int, float]:
    """The page's left, top and px per pt on a capture: the first row with a run of one white as
    wide as the page at 2 to 8 px per pt that goes on down its left margin as the page does."""
    for y in range(0, len(rows) // 2):
        line, start = rows[y], 0
        for x in range(1, len(line) + 1):
            if x < len(line) and line[x] == line[start]:
                continue
            width = x - start
            if min(line[start]) > 250 and 2 * PAGE[0] < width < 8 * PAGE[0]:
                scale = width / PAGE[0]
                down = y + int(scale * PAGE[1]) - 3
                if down < len(rows) and all(rows[k][start + 3] == line[start] for k in range(y, down)):
                    return start, y, scale
            start = x
    raise ValueError("no page found on the capture")


def bands(rows: list, left: int, top: int, scale: float) -> list:
    """The page as bands ``[top, bottom, [[colour, left, right]...]]`` in pt: each pixel row its
    runs of the palette's colours (blends given to the run before), alike rows together."""
    out: list = []
    for y in range(int(PAGE[1] * scale)):
        line = rows[top + y][left:left + int(PAGE[0] * scale)]
        runs: list = []
        for x, pixel in enumerate(line):
            name = named(pixel)
            if runs and (name is None or name == runs[-1][0]):
                runs[-1][2] = x + 1
            else:
                runs.append([name or "white", x, x + 1])
        wide: list = []
        for name, a, b in runs:
            if (b - a) / scale < THIN and wide:
                wide[-1][2] = b
            elif wide and wide[-1][0] == name:
                wide[-1][2] = b
            else:
                wide.append([name, a, b])
        found = [[n, round(a / scale, 1), round(b / scale, 1)] for n, a, b in wide]
        same = out and len(out[-1][2]) == len(found) and all(
            p[0] == q[0] and abs(p[1] - q[1]) < THIN for p, q in zip(out[-1][2], found))
        if same:
            out[-1][1] = round((y + 1) / scale, 1)
        else:
            out.append([round(y / scale, 1), round((y + 1) / scale, 1), found])
    return [b for b in out if b[1] - b[0] >= THIN]


def pixel_rows(image) -> list:
    data, width = list(image.convert("RGB").getdata()), image.width
    return [data[k:k + width] for k in range(0, len(data), width)]


def on_screen(capture: Path) -> list:
    from PIL import Image

    rows = pixel_rows(Image.open(capture))
    return bands(rows, *page_on_screen(rows))


def in_pdf(pdf: Path, page: int = 0) -> list:
    import pypdfium2

    document_ = pypdfium2.PdfDocument(str(pdf))
    rows = pixel_rows(document_[page].render(scale=4).to_pil())
    document_.close()
    return bands(rows, 0, 0, 4)


def differing(screen: list, pdf: list) -> dict:
    """Where the PDF shows other colours than a screen's area at least 1.5 pt wide and tall, on the
    line through its middle: ``pdf_differs`` ``[left, right, y, on screen, in the PDF]``; and
    ``handles`` ``[x, y]``, the middles of the small white areas only the screen shows (the marks
    on the table the caret is in)."""
    out: dict = {"handles": [], "pdf_differs": []}
    for top, bottom, runs in screen:
        y = round((top + bottom) / 2, 1)
        for name, a, b in runs:
            if bottom - top < 1.5 or b - a < 1.5:
                continue
            found = next((r for t, u, r in pdf if t <= y < u), [])
            parts = [[round(max(a, c), 1), round(min(b, d), 1), y, name, n] for n, c, d in found
                     if n != name and min(b, d) - max(a, c) >= 1.5]
            if parts and name == "white" and b - a < 7:
                out["handles"].append([round((a + b) / 2, 1), y])
            else:
                out["pdf_differs"] += parts
    return out


def written(observed: dict) -> str:
    """The observations as JSON, a line per band."""
    cases = ",\n".join(
        f'  {json.dumps(key)}: {{"handles": {json.dumps(case["handles"])}, "pdf_differs": '
        f'{json.dumps(case["pdf_differs"])}, "screen": [\n   '
        + ",\n   ".join(map(json.dumps, case["screen"])) + "]}"
        for key, case in sorted(observed["cases"].items()))
    notes = "".join(f" {json.dumps(k)}: {json.dumps(v)},\n" for k, v in observed.items() if k != "cases")
    return f'{{\n{notes} "cases": {{\n{cases}\n }}\n}}\n'


def main() -> int:
    args = sys.argv[1:]
    if "--freeze" in args:
        FROZEN.mkdir(parents=True, exist_ok=True)
        for name in CASES:
            for mode in MODES:
                (FROZEN / f"{name}-{mode}.docx").write_bytes(document(name, mode))
        return 0
    observed: dict = {"cases": {}}
    if OBSERVATIONS.exists() and args:
        observed = json.loads(OBSERVATIONS.read_text())
    observed["_about"] = (
        "What Word paints over what: per case and compatibility mode, the page on screen as bands [top, bottom, "
        "[[colour, left, right]...]] in pt from its top-left, the marks only the screen shows, and where Word's PDF "
        "differs [left, right, y, on screen, in the PDF]. Regenerate with crates/ooxml-oracle/word/probes/paint_order_probe.py.")
    observed["word"] = "Word for Mac, en_US"
    observed["palette"] = PALETTE
    with oracle.session(locale="en_US") as word:
        for name in args or CASES:
            for mode in MODES:
                key, data = f"{name}-{mode}", document(name, mode)
                shown = word.capture_window(SHOW_LARGE, data, name=f"paintorder-{key}")
                pdf = word.export_pdf(data, name=f"paintorder-{key}")
                if not shown or not pdf:
                    print(key, "failed:", shown.detail, pdf.detail, flush=True)
                    continue
                screen = on_screen(shown.path)
                observed["cases"][key] = {"screen": screen, **differing(screen, in_pdf(pdf.path))}
                print(key, len(screen), "bands", observed["cases"][key]["pdf_differs"], shown.path, flush=True)
    OBSERVATIONS.write_text(written(observed))
    return 0


if __name__ == "__main__":
    sys.exit(main())
