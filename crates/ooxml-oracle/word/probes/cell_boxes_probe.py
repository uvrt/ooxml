#!/usr/bin/env python3
"""Measure the borders and shading of paragraphs in table cells (lane fid-cellboxes): one
paragraph, equal and different neighbours, `w:between`, indents, space before and after, the
cell's margins and vertical alignment, exact and split rows, cells merged down, tables nested,
floating, in a header, a footer and a text box, and a cell with a floating table; and some of
the same in the body (``body_...``).

The pages, their colours and how they are read are ``paint_order_probe.py``'s: areas of one
colour on **Word's screen**, and where Word's PDF differs from it.  A header and a footer Word's
screen shows dimmed: those two are the PDF's.  A case over two pages is
recorded as two, ``case@2`` the second.

    python crates/ooxml-oracle/word/probes/cell_boxes_probe.py [case...]
    # writes crates/ooxml-oracle/word/observations/cell-boxes-word.json
    python crates/ooxml-oracle/word/probes/cell_boxes_probe.py --freeze
    # writes the documents (no Word) to
    # crates/ooxml-oracle/tests/data/word-probes/cell_boxes_probe/, which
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
import paint_order_probe as paint  # noqa: E402
import wf_cases as wf  # noqa: E402
from paint_order_probe import FILLS, lines, shd  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "cell-boxes-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "cell_boxes_probe"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"


def box(line: str | None = "red", fill: str | None = "yellow", *, rows: int = 1, ind: str = 'w:left="200" w:right="200"',
        before: int = 0, after: int = 0, between: str = "", size: int = 24, space: int = 2, kind: str = "single",
        sides: str = "top left bottom right", ex: str = "") -> str:
    """A paragraph of ``rows`` lines of 10 pt, the first with a letter in its fill."""
    edges = (lines(line, size, kind, sides, space) if line else "") + (
        lines(between, 16, sides="between", space=3) if between else "")
    ppr = (f'<w:pBdr>{edges}</w:pBdr>' if edges else "") + shd(fill) + (
        f'<w:spacing w:before="{before}" w:after="{after}" w:line="200" w:lineRule="exact"/><w:ind {ind}/>{ex}')
    text = "<w:t>o</w:t>" + "<w:br/>" * (rows - 1)
    return (f'<w:p><w:pPr>{ppr}</w:pPr><w:r><w:rPr><w:color w:val="{FILLS[fill] if fill else "FFFFFF"}"/></w:rPr>'
            f"{text}</w:r></w:p>")


def tc(width: int, body: str, fill: str | None = None, *, margins: tuple[int, ...] = (), ex: str = "",
       merge: str = "") -> str:
    """A cell of ``body`` alone; ``margins`` its top, left, bottom and right ones."""
    mar = "".join(f'<w:{s} w:w="{w}" w:type="dxa"/>' for s, w in zip(("top", "left", "bottom", "right"), margins))
    return (f'<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/>{merge}{shd(fill)}'
            f'{f"<w:tcMar>{mar}</w:tcMar>" if mar else ""}{ex}</w:tcPr>{body}</w:tc>')


def table(cells: list[str], *more: list[str], widths: tuple[int, ...] = (2300, 2300), height: int = 300,
          rule: str = "atLeast", **kw) -> str:
    rows = [paint.row(c, height, rule=rule if k == 0 else "atLeast") for k, c in enumerate([cells, *more])]
    return paint.table(list(widths), rows, lines("navy", 16) + lines("navy", 16, sides="insideH insideV"), **kw)


W = 2300
END = paint.para()
ALIGNED = '<w:vAlign w:val="{}"/>'
WIDE = 'w:left="-300" w:right="-300" w:firstLine="500"'
SMALL_TABLE = table([tc(W, box(rows=2) + END, "blue"), tc(W, box(fill=None) + END)])

CASES: dict[str, str] = {
    "one": SMALL_TABLE,
    "shaded_only": table([tc(W, box(None, before=100, after=100) + box(None, before=100, after=100)
                             + box(None, "green", after=60) + END, "blue"),
                          tc(W, box(None, after=40) + box(None, "green", before=120, rows=2))]),
    "equal": table([tc(W, box() + box(rows=2) + box() + END, "blue"),
                    tc(W, box(between="purple") + box(between="purple", rows=2) + box(between="purple") + END)]),
    "equal_spaced": table([tc(W, box(before=80, after=60) + box(before=80, after=60) + END, "blue"),
                           tc(W, box(between="purple", before=80, after=60) + box(between="purple", before=80, after=60)
                              + END)]),
    "different": table([tc(W, box() + box("forest", "green") + END, "blue"),
                        tc(W, box() + box(ind='w:left="300" w:right="200"') + box(fill="green",
                           ind='w:left="300" w:right="200"') + END)]),
    "indents": table([tc(W, box(ind='w:left="600" w:right="300"') + END, "blue", margins=(0, 200, 0, 200)),
                      tc(W, box(ind='w:left="400" w:right="200" w:hanging="200"') + END
                         + box(ind='w:left="200" w:right="200" w:firstLine="300"') + END)]),
    "negative": table([tc(W, box(ind='w:left="-100" w:right="-100"') + END, "blue", margins=(0, 400, 0, 400)),
                       tc(W, box(ind=WIDE) + END, "green", margins=(0, 200, 0, 200))]),
    "spacing": table([tc(W, box(before=120, after=80) + box("forest", "green", before=100, after=60)
                         + box(before=80, after=120), "blue"),
                      tc(W, box("forest", None, before=60, after=200))]),
    "margins_none": table([tc(W, box(ind='w:left="0"') + END, "blue", margins=(0, 0, 0, 0)),
                           tc(W, box(None, ind='w:left="0"') + END, margins=(0, 0, 0, 0))]),
    "margins_large": table([tc(W, box(ind='w:left="0"') + box("forest", "green", ind='w:left="0"'), "blue",
                               margins=(200, 300, 300, 400)),
                            tc(W, box(None, ind='w:left="0"'), margins=(200, 300, 300, 400))]),
    "aligned": table([tc(1500, box(), "blue"), tc(1500, box(), "green", ex=ALIGNED.format("center")),
                      tc(1500, box(before=60, after=100), "pink", ex=ALIGNED.format("bottom"))],
                     widths=(1500, 1500, 1500), height=1400),
    "exact_row": table([tc(W, box(rows=3) + END, "blue"), tc(W, box(None, rows=3) + END)],
                       [tc(W, END, "green"), tc(W, END)], height=400, rule="exact"),
    "split": table([tc(W, box(rows=8) + box(between="", rows=8) + END, "blue"),
                    tc(W, box("forest", "green", rows=3) + box(None, rows=11))]),
    "split_spaced": table([tc(W, box("forest", "green", rows=11, after=200) + box(before=300, rows=3), "blue"),
                           tc(W, box(rows=11, after=200) + box(rows=3))]),
    "merged": table([tc(W, box(rows=4) + END, "blue", merge='<w:vMerge w:val="restart"/>'), tc(W, END)],
                    [tc(W, END, merge="<w:vMerge/>"), tc(W, box() + END)]),
    "merged_split": table([tc(W, box(rows=15), "blue", merge='<w:vMerge w:val="restart"/>'), tc(W, END * 9)],
                          [tc(W, END, merge="<w:vMerge/>"), tc(W, END * 8, "green")]),
    "nested": table([tc(4600, box() + table([tc(2000, box("forest", "green") + END, "pink")], widths=(2000,))
                        + box() + END, "blue")], widths=(4600,)),
    "nested_cut": table([tc(1800, table([tc(2800, box("forest", "green") + END, "pink")], widths=(2800,)) + END, "blue"),
                         tc(2800, END, "yellow")], widths=(1800, 2800)),
    "floating": table([tc(W, box() + END, "blue"), tc(W, box(None) + END)], floating=paint.at(300, 300)),
    "beside_float": table([tc(4600, table([tc(1000, box("forest", "green", ind="") + END, "pink")], widths=(1000,),
                                          floating=paint.at(2400, 200)) + box(rows=4) + END, "blue")], widths=(4600,)),
    "header": SMALL_TABLE,
    "footer": SMALL_TABLE,
    "text_box": SMALL_TABLE.replace("2300", "1800").replace("4600", "3600"),
    "sides": table([tc(W, END + box(sides="bottom") + END + box(sides="top", space=0) + END, "blue"),
                    tc(W, box(sides="left", fill=None) + END + box(sides="right", space=6) + END)]),
    "double": table([tc(W, box(kind="double", size=12) + END, "blue"),
                     tc(W, box(kind="double", size=12, fill=None) * 2 + END)]),
    "gaps": table([tc(W, box(None, after=100) + box(None, None, before=120) + box(None, before=100) + END, "blue"),
                   tc(W, box(after=100) + box(fill="green", before=60, after=60) + box(fill=None, before=80)
                      + box(before=60) + END)]),
    "body_gaps": box(None, before=100, after=100) + box(None, "green", before=60) + box(None, None, before=80)
    + box(None, before=60) + END + box(after=100) + box(fill="green", before=60) + END,
    "body_between": box(between="purple", before=80, after=60) * 2 + box(between="purple", rows=2),
    "body_hanging": box(ind='w:left="800" w:right="200" w:hanging="400"') + END
    + box(ind='w:left="400" w:right="200" w:firstLine="300"') + END,
    "body_page_end": box(rows=11, after=300) + box(rows=4) + END,
    "body_list": (box(ind="") + box(None, ind="")).replace(
        "<w:pPr>", '<w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>') + END,
}
#: The cases over two pages.
TWO_PAGES = ("split", "split_spaced", "merged_split", "body_page_end")
#: A list's one level, its number in the hanging part, in its fill.
LIST = ('<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText '
        'w:val="%1"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="800" w:hanging="400"/></w:pPr>'
        f'<w:rPr><w:color w:val="{FILLS["yellow"]}"/></w:rPr></w:lvl></w:abstractNum>'
        '<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>')


def document(name: str, mode: int) -> bytes:
    body, part = CASES[name], None
    if name == "text_box":
        body = f"<w:p><w:pPr/>{wf.shape(1, 220, 100, text=body + END, anchor=(0, 0))}</w:p>"
    if name in ("header", "footer"):
        part = (name, "hdr" if name == "header" else "ftr", body + END)
        body = END
    elif name == "body_list":
        part = ("numbering", "numbering", LIST)
    kept, wf.SECTION = wf.SECTION, paint.SECTION.format("")
    if name in ("header", "footer"):
        wf.SECTION = wf.SECTION.replace("<w:pgSz", f'<w:{name}Reference w:type="default" r:id="rId9"/><w:pgSz')
    try:
        data = wf.package(body + ("" if body.endswith("</w:p>") else END), mode=mode)
    finally:
        wf.SECTION = kept
    return with_part(data, *part) if part else data


def with_part(data: bytes, kind: str, tag: str, content: str) -> bytes:
    """``data`` with a part of ``kind`` (a header, a footer, the numbering) as ``rId9``."""
    relation = f'<Relationship Id="rId9" Type="{REL}/{kind}" Target="{kind}1.xml"/></Relationships>'
    typed = (f'<Override PartName="/word/{kind}1.xml" ContentType="application/vnd.openxmlformats-officedocument.'
             f'wordprocessingml.{kind}+xml"/></Types>')
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w") as archive:
        for info in source.infolist():
            text = source.read(info).replace(b"</Types>", typed.encode())
            if info.filename == "word/_rels/document.xml.rels":
                text = text.replace(b"</Relationships>", relation.encode())
            archive.writestr(info, text)
        archive.writestr(zipfile.ZipInfo(f"word/{kind}1.xml", (2026, 12, 23, 12, 0, 0)),
                         f"{wf.DECL}<w:{tag} {wf.NS} {wf.DRAWING_NS}>{content}</w:{tag}>")
    return out.getvalue()


def on_screen(capture: Path, page: int) -> list:
    """The page as :func:`paint_order_probe.on_screen` reads it; the second's upper half, below
    the first on the same capture."""
    from PIL import Image

    rows = paint.pixel_rows(Image.open(capture))
    left, top, scale = paint.page_on_screen(rows)
    if page:
        height, middle = int(paint.PAGE[1] * scale), left + int(paint.PAGE[0] * scale / 2)
        white = rows[top][left + 3]
        top = next(y for y in range(top + height + 9, len(rows)) if rows[y][middle] == rows[y][left + 3] == white)
        rows = rows[:top + height // 2] + [[white] * len(rows[0])] * height
    return paint.bands(rows, left, top, scale)


def in_pdf(pdf: Path, page: int) -> list:
    import pypdfium2

    document_ = pypdfium2.PdfDocument(str(pdf))
    rows = paint.pixel_rows(document_[page].render(scale=4).to_pil())
    document_.close()
    return paint.bands(rows, 0, 0, 4)


def main() -> int:
    args = sys.argv[1:]
    if "--freeze" in args:
        FROZEN.mkdir(parents=True, exist_ok=True)
        for name in CASES:
            for mode in paint.MODES:
                (FROZEN / f"{name}-{mode}.docx").write_bytes(document(name, mode))
        return 0
    observed: dict = {"cases": {}}
    if OBSERVATIONS.exists() and args:
        observed = json.loads(OBSERVATIONS.read_text())
    observed["_about"] = (
        "Paragraphs' borders and shading in table cells: per case and compatibility mode (@2: its second page), as "
        "paint-order-word.json; a header's and a footer's as in Word's PDF. Regenerate with crates/ooxml-oracle/word/probes/cell_boxes_probe.py.")
    observed["word"] = "Word for Mac, en_US"
    observed["palette"] = paint.PALETTE
    with oracle.session(locale="en_US") as word:
        for name in args or CASES:
            for mode in paint.MODES:
                data = document(name, mode)
                pdf = word.export_pdf(data, name=f"cellboxes-{name}-{mode}")
                shown = word.capture_window(paint.SHOW_LARGE, data, name=f"cellboxes-{name}-{mode}")
                if not shown or not pdf:
                    print(name, mode, "failed:", shown.detail, pdf.detail, flush=True)
                    continue
                for page in range(2 if name in TWO_PAGES else 1):
                    key = f"{name}-{mode}" + ("@2" if page else "")
                    printed = in_pdf(pdf.path, page)
                    screen = printed if name in ("header", "footer") else on_screen(shown.path, page)
                    observed["cases"][key] = {"screen": screen, **paint.differing(screen, printed)}
                    print(key, len(screen), "bands", observed["cases"][key]["pdf_differs"], shown.path, flush=True)
    OBSERVATIONS.write_text(paint.written(observed))
    return 0


if __name__ == "__main__":
    sys.exit(main())
