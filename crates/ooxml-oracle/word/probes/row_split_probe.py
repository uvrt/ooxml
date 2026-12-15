#!/usr/bin/env python3
"""Measure where Word breaks a table row that reaches past the page's foot (lane p5-w5, Phase
5 F1 cause 5): which of a tall row's lines stay on the page and which go on, a first, middle
and header row (``w:tblHeader``), ``w:cantSplit`` on and off, ``w:trHeight`` exact and at
least, a nested table, a merge down (``w:vMerge``) across the foot, ``w:keepNext`` and
``w:keepLines`` on cell paragraphs, widow control inside a cell, a table that begins at the
page's foot, a row in a section of two columns, and the cells' margins at the break.

Each case is one made-up document (``cases/wf_cases.py``'s A4 page, 72 pt margins: 697.9 pt
of text) written in compatibility mode 15, 14 and with no mode stated.  Filler paragraphs of
exactly 20 pt (``F01``...) bring the table to the page's foot; every line in the table carries
a mark (``R1A01``: row 1, cell A, its first line; a long paragraph's words ``W01``...).  Word
-- through ``oracle.py``'s machine-wide lock, started in ``en_US`` -- exports each to PDF;
every mark's page and box are read off the PDF (pypdfium2), with every thin horizontal rule
Word draws (the table's borders).

    python crates/ooxml-oracle/word/probes/row_split_probe.py [case...]
    # writes crates/ooxml-oracle/word/observations/row-split-word.json
    python crates/ooxml-oracle/word/probes/row_split_probe.py --freeze
    # writes each case's documents (no Word; in mode 15, and in another mode only where Word
    # drew it otherwise) to
    # crates/ooxml-oracle/tests/data/word-probes/row_split_probe/, which the layout's test
    # (tests/integration/word_observed/row_split.rs) lays out

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
from dataclasses import dataclass, field
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import wf_cases as wf  # noqa: E402
from make_fixtures import DECL, NS, REL, W, WML, content_types, relationships, styles  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "row-split-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "row_split_probe"
#: The compatibility modes each case is written in (``none``: no ``w:compat`` mode stated).
MODES = ("15", "14", "none")
#: A mark: a filler ``F01``, a cell line ``R1A01``, a word ``W01``, a nested line ``N1A01``.
MARK = re.compile(r"(?:F\d\d|[RN]\d\d?[A-D]\d\d|W\d\d)(?!\d)")
#: Within this, in points, two marks' tops agree (the layout's test's tolerance).
SAME_TOP = 0.6
LINE = '<w:spacing w:before="0" w:after="0" w:line="400" w:lineRule="exact"/>'


@dataclass
class Para:
    """A cell paragraph: its text, the pPr beside its spacing, its spacing (``LINE`` unless
    given), runs before its text (``lead``) and after it (``tail``)."""
    text: str
    ppr: str = ""
    spacing: str = LINE
    lead: str = ""
    tail: str = ""

    def xml(self) -> str:
        text = f'<w:r><w:t xml:space="preserve">{self.text}</w:t></w:r>' if self.text else ""
        return f'<w:p><w:pPr>{self.ppr}{self.spacing}</w:pPr>{self.lead}{text}{self.tail}</w:p>'


@dataclass
class Cell:
    """A cell: its blocks (paragraphs, or a nested table's XML) and its tcPr beside its width."""
    blocks: list
    tcpr: str = ""


@dataclass
class Row:
    cells: list
    trpr: str = ""


@dataclass
class Case:
    """A case: ``fillers`` 20 pt paragraphs, then the table's rows, then a closing paragraph."""
    fillers: int
    rows: list
    tblpr: str = ""
    widths: tuple = (4500, 4500)
    columns: bool = False
    before: list = field(default_factory=list)   # paragraphs' XML between the fillers and the table
    widow_style: bool = False                    # Normal's widow control on


def lines(row: int, cell: str, count: int, words: str = "cell line", **kw) -> list:
    """``count`` one-line paragraphs ``R<row><cell>01``..."""
    return [Para(f"R{row}{cell}{k + 1:02d} {words}", **kw) for k in range(count)]


def wrapped(count: int, **kw) -> Para:
    """One paragraph of ``count`` words ``W01``..., a word and its filler per 40 pt: about
    nine to a 4500-twip cell's line."""
    return Para(" ".join(f"W{k + 1:02d} text" for k in range(count)), **kw)


def tall_row(row: int, a: int, b: int, trpr: str = "", **kw) -> Row:
    return Row([Cell(lines(row, "A", a, **kw)), Cell(lines(row, "B", b, **kw))], trpr)


def short_row(row: int) -> Row:
    return tall_row(row, 1, 1)


def nested(rows: int, tall: int = 0) -> str:
    """A nested table of ``rows`` rows of one line (``N<row>A01``); row 2 ``tall`` lines when
    given."""
    out = []
    for r in range(1, rows + 1):
        count = tall if (tall and r == 2) else 1
        text = "".join(Para(f"N{r}A{k + 1:02d} nested").xml() for k in range(count))
        out.append(f'<w:tr><w:tc><w:tcPr><w:tcW w:w="3800" w:type="dxa"/></w:tcPr>{text}</w:tc></w:tr>')
    return ('<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/>'
            '<w:tblLook w:val="04A0"/></w:tblPr><w:tblGrid><w:gridCol w:w="3800"/></w:tblGrid>'
            + "".join(out) + "</w:tbl><w:p><w:pPr>" + LINE + "</w:pPr></w:p>")


PAGE_BREAK = '<w:r><w:br w:type="page"/></w:r>'
COLUMN_BREAK = '<w:r><w:br w:type="column"/></w:r>'


def text_run(text: str) -> str:
    return f'<w:r><w:t xml:space="preserve">{text}</w:t></w:r>'


def broken_row(row: int, break_run: str, how: str) -> Row:
    """Row ``row``: cell A's first paragraph holds ``break_run`` -- three before its text
    (``lead``), one between two marks (``mid``), alone in a paragraph of its own
    (``alone``); cell B two lines."""
    first = {
        "lead": [Para(f"R{row}A01 cell line", lead=break_run * 3)],
        "mid": [Para(f"R{row}A01 cell line", tail=break_run + text_run(f"R{row}A02 cell line"))],
        "alone": [Para(f"R{row}A01 cell line"), Para("", lead=break_run), Para(f"R{row}A02 cell line")],
    }[how]
    return Row([Cell(first + [Para(f"R{row}A09 cell line")]), Cell(lines(row, "B", 2))])


KEEP = "<w:keepNext/>"
HEADER = "<w:tblHeader/>"
CANT = "<w:cantSplit/>"
AUTO = '<w:spacing w:before="0" w:after="0" w:line="240" w:lineRule="auto"/>'
WIDOW = "<w:widowControl/>"
NO_WIDOW = '<w:widowControl w:val="0"/>'


def merged_rows() -> list:
    """Rows 2-5: cell A one merge down of ten lines, cell B one line a row."""
    rows = [short_row(1)]
    for r in range(2, 6):
        if r == 2:
            a = Cell(lines(2, "A", 10), '<w:vMerge w:val="restart"/>')
        else:
            a = Cell([Para("")], "<w:vMerge/>")
        rows.append(Row([a, Cell(lines(r, "B", 1))]))
    rows.append(short_row(6))
    return rows


CASES: dict[str, Case] = {
    # A tall first row: four lines of room.
    "first_row": Case(30, [tall_row(1, 8, 3), short_row(2)]),
    "first_row_auto": Case(30, [tall_row(1, 12, 3, spacing=AUTO), short_row(2)]),
    "first_row_after": Case(30, [tall_row(1, 8, 3, spacing='<w:spacing w:before="0" w:after="200" '
                                                          'w:line="400" w:lineRule="exact"/>'), short_row(2)]),
    "middle_row": Case(26, [short_row(1), short_row(2), tall_row(3, 8, 3), short_row(4)]),
    "last_row": Case(26, [short_row(1), short_row(2), tall_row(3, 8, 3)]),
    # One cell's lines all fit; the other's go on.
    "short_cell_fits": Case(30, [tall_row(1, 8, 2), short_row(2)]),
    # Header rows.
    "header_repeat": Case(26, [Row(short_row(1).cells, HEADER), short_row(2), tall_row(3, 8, 3), short_row(4)]),
    "header_two": Case(24, [Row(short_row(1).cells, HEADER), Row(short_row(2).cells, HEADER), short_row(3),
                            tall_row(4, 8, 3), short_row(5)]),
    "header_tall": Case(30, [tall_row(1, 8, 3, HEADER), short_row(2), short_row(3)]),
    "header_then_tall": Case(30, [Row(short_row(1).cells, HEADER), tall_row(2, 8, 3), short_row(3)]),
    # cantSplit.
    "cant_split_middle": Case(26, [short_row(1), short_row(2), tall_row(3, 8, 3, CANT), short_row(4)]),
    "cant_split_first": Case(30, [tall_row(1, 8, 3, CANT), short_row(2)]),
    "cant_split_huge": Case(30, [short_row(1), tall_row(2, 40, 3, CANT), short_row(3)]),
    "cant_split_zero": Case(26, [short_row(1), short_row(2), tall_row(3, 8, 3, '<w:cantSplit w:val="0"/>'),
                                 short_row(4)]),
    # Row heights.
    "exact_height": Case(26, [short_row(1), tall_row(2, 3, 2, '<w:trHeight w:val="6000" w:hRule="exact"/>'),
                              short_row(3)]),
    "exact_height_full": Case(26, [short_row(1), tall_row(2, 14, 2, '<w:trHeight w:val="6000" w:hRule="exact"/>'),
                                   short_row(3)]),
    "at_least_height": Case(26, [short_row(1), tall_row(2, 3, 2, '<w:trHeight w:val="6000"/>'), short_row(3)]),
    "at_least_tall": Case(26, [short_row(1), tall_row(2, 8, 2, '<w:trHeight w:val="1200"/>'), short_row(3)]),
    # A nested table.
    "nested": Case(28, [short_row(1), Row([Cell([nested(8)]), Cell(lines(2, "B", 2))]), short_row(3)]),
    "nested_tall_row": Case(28, [short_row(1), Row([Cell([nested(3, tall=8)]), Cell(lines(2, "B", 2))]),
                                 short_row(3)]),
    # A merge down across the foot.
    "merge_down": Case(29, merged_rows()),
    # Keeps on cell paragraphs.
    "keep_next_cells": Case(26, [short_row(1), short_row(2), tall_row(3, 8, 3, ppr=KEEP), short_row(4)]),
    "keep_next_first_cell": Case(26, [short_row(1), short_row(2),
                                      Row([Cell([Para("R3A01 cell line", KEEP), *lines(3, "A", 8)[1:]]),
                                           Cell(lines(3, "B", 3))]), short_row(4)]),
    "keep_lines": Case(30, [short_row(1), Row([Cell([wrapped(60, ppr="<w:keepLines/>")]), Cell(lines(2, "B", 2))]),
                            short_row(3)]),
    "wrapped": Case(30, [short_row(1), Row([Cell([wrapped(60)]), Cell(lines(2, "B", 2))]), short_row(3)]),
    # Widow control inside a cell: one line of room, and all but one line of room.
    "widow_one_room": Case(32, [short_row(1), Row([Cell([wrapped(60, ppr=WIDOW)]), Cell(lines(2, "B", 1))]),
                                short_row(3)]),
    "widow_one_left": Case(26, [short_row(1), Row([Cell([wrapped(60, ppr=WIDOW)]), Cell(lines(2, "B", 1))]),
                                short_row(3)]),
    "no_widow_one_room": Case(32, [short_row(1), Row([Cell([wrapped(60, ppr=NO_WIDOW)]), Cell(lines(2, "B", 1))]),
                                   short_row(3)]),
    "no_widow_one_left": Case(26, [short_row(1), Row([Cell([wrapped(60, ppr=NO_WIDOW)]), Cell(lines(2, "B", 1))]),
                                   short_row(3)]),
    "widow_style_one_room": Case(32, [short_row(1), Row([Cell([wrapped(60)]), Cell(lines(2, "B", 1))]),
                                      short_row(3)], widow_style=True),
    # The table begins at the page's foot.
    "near_foot_none": Case(34, [tall_row(1, 3, 2), short_row(2)]),
    "near_foot_one": Case(33, [tall_row(1, 3, 2), short_row(2)]),
    # A section of two columns.
    "columns": Case(30, [tall_row(1, 8, 3), short_row(2)], widths=(2000, 2000), columns=True),
    # Cell margins at the break.
    "cell_margins": Case(30, [tall_row(1, 8, 3), short_row(2)],
                         tblpr='<w:tblCellMar><w:top w:w="200" w:type="dxa"/><w:left w:w="108" w:type="dxa"/>'
                               '<w:bottom w:w="300" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar>'),
    # Space between a cell's paragraphs at the break: the next part's first paragraph's
    # space before; paragraphs of Word's default spacing (8 pt after, 1.08 lines).
    "continued_before": Case(30, [tall_row(1, 8, 3, spacing='<w:spacing w:before="200" w:after="0" '
                                                           'w:line="400" w:lineRule="exact"/>'), short_row(2)]),
    "continued_both": Case(30, [tall_row(1, 8, 3, spacing='<w:spacing w:before="120" w:after="200" '
                                                         'w:line="400" w:lineRule="exact"/>'), short_row(2)]),
    "first_row_default": Case(30, [tall_row(1, 8, 3, spacing='<w:spacing w:after="160" w:line="259" '
                                                            'w:lineRule="auto"/>'), short_row(2)]),
    # Page and column breaks in a cell, mid-page and at the foot.
    "page_break_lead": Case(10, [short_row(1), broken_row(2, PAGE_BREAK, "lead"), short_row(3)]),
    "page_break_mid": Case(10, [short_row(1), broken_row(2, PAGE_BREAK, "mid"), short_row(3)]),
    "page_break_alone": Case(10, [short_row(1), broken_row(2, PAGE_BREAK, "alone"), short_row(3)]),
    "column_break_lead": Case(10, [short_row(1), broken_row(2, COLUMN_BREAK, "lead"), short_row(3)]),
    "page_break_header": Case(10, [Row(broken_row(1, PAGE_BREAK, "lead").cells, HEADER), *[short_row(r) for r in
                                                                                         range(2, 40)]]),
    "page_break_foot": Case(31, [short_row(1), broken_row(2, PAGE_BREAK, "mid"), short_row(3)]),
    # A list paragraph of three lines split by the foot in mode 14 (widow control by default
    # off): one line of room.
    "three_lines_one_room": Case(32, [short_row(1), Row([Cell([Para("R2A01 cell line"),
                                                              wrapped(24, ppr=WIDOW)]), Cell(lines(2, "B", 1))]),
                                      short_row(3)]),
    # One cell's first line cannot fit (space before), the other's can.
    "first_line_held": Case(33, [Row([Cell([Para("R1A01 cell line", spacing='<w:spacing w:before="400" w:after="0" '
                                                                            'w:line="400" w:lineRule="exact"/>'),
                                            *lines(1, "A", 3)[1:]]), Cell(lines(1, "B", 3))]), short_row(2)]),
}


def body(case: Case) -> str:
    fillers = "".join(
        f'<w:p><w:pPr>{LINE}</w:pPr><w:r><w:t xml:space="preserve">F{k + 1:02d} filler line</w:t></w:r></w:p>'
        for k in range(case.fillers))
    grid = "".join(f'<w:gridCol w:w="{w}"/>' for w in case.widths)
    rows = []
    for row in case.rows:
        cells = []
        for w, cell in zip(case.widths, row.cells):
            inner = "".join(b if isinstance(b, str) else b.xml() for b in cell.blocks)
            cells.append(f'<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/>{cell.tcpr}</w:tcPr>{inner}</w:tc>')
        rows.append(f"<w:tr><w:trPr>{row.trpr}</w:trPr>{''.join(cells)}</w:tr>")
    table = (f'<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/>{case.tblpr}'
             f'<w:tblLook w:val="04A0"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>{"".join(rows)}</w:tbl>')
    after = f'<w:p><w:pPr>{LINE}</w:pPr><w:r><w:t xml:space="preserve">F99 after the table</w:t></w:r></w:p>'
    return fillers + "".join(case.before) + table + after


def document(name: str, mode: str) -> bytes:
    return package(CASES[name], mode)


def package(case: Case, mode: str) -> bytes:
    """``case``'s document in compatibility mode ``mode`` (``none``: no mode stated)."""
    compat = ("" if mode == "none" else
              '<w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" '
              f'w:val="{mode}"/>')
    settings = (f'{DECL}<w:settings xmlns:w="{W}"><w:defaultTabStop w:val="708"/><w:compat>{compat}</w:compat>'
                '</w:settings>')
    cols = '<w:cols w:num="2" w:space="708"/>' if case.columns else ""
    section = wf.SECTION.replace("</w:sectPr>", f"{cols}</w:sectPr>")
    sheet = styles()
    if case.widow_style:
        sheet = sheet.replace('<w:name w:val="Normal"/><w:qFormat/>',
                              '<w:name w:val="Normal"/><w:qFormat/><w:pPr><w:widowControl/></w:pPr>')
        assert "<w:widowControl/>" in sheet
    parts = {
        "[Content_Types].xml": content_types({"word/document.xml": WML + ".document.main+xml",
                                              "word/styles.xml": WML + ".styles+xml",
                                              "word/settings.xml": WML + ".settings+xml"}),
        "_rels/.rels": relationships([("rId1", REL + "officeDocument", "word/document.xml", False)]),
        "word/_rels/document.xml.rels": relationships([("rId1", REL + "styles", "styles.xml", False),
                                                       ("rId2", REL + "settings", "settings.xml", False)]),
        "word/document.xml": f"{DECL}<w:document {NS}><w:body>{body(case)}{section}</w:body></w:document>",
        "word/styles.xml": sheet,
        "word/settings.xml": settings,
    }
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for part, data in parts.items():
            archive.writestr(zipfile.ZipInfo(part, date_time=(2026, 12, 15, 12, 0, 0)), data)
    return buffer.getvalue()


# --- reading Word's answers ------------------------------------------------------------

def read_pdf(pdf: Path) -> tuple[list, list]:
    """Every mark Word drew: ``[mark, page, left, top]`` (pt from the page's top-left), and
    every thin horizontal rule: ``[page, top, left, right]``."""
    import pypdfium2
    import pypdfium2.raw as raw

    marks, rules = [], []
    document = pypdfium2.PdfDocument(str(pdf))
    try:
        for number, page in enumerate(document):
            height = page.get_height()
            text = page.get_textpage()
            chars = []
            for index in range(text.count_chars()):
                ch = text.get_text_range(index, 1)
                left, bottom, right, top = text.get_charbox(index)
                chars.append((ch, left, height - top))
            joined = "".join(c[0] if len(c[0]) == 1 else " " for c in chars)
            for found in MARK.finditer(joined):
                if found.start() > 0 and joined[found.start() - 1].isalnum():
                    continue
                first = chars[found.start()]
                marks.append([found.group(), number, round(first[1], 2), round(first[2], 2)])
            for obj in page.get_objects(filter=[raw.FPDF_PAGEOBJ_PATH]):
                left, bottom, right, top = obj.get_bounds()
                if top - bottom <= 3 and right - left >= 20:
                    rules.append([number, round(height - top, 2), round(left, 2), round(right, 2)])
    finally:
        document.close()
    return marks, sorted(rules)


def write(observed: dict, path: Path = OBSERVATIONS) -> None:
    """The observations, one case to a line: short to review for their size."""
    head = {k: v for k, v in observed.items() if k != "cases"}
    lines = [f"  {json.dumps(k)}: {json.dumps(v, sort_keys=True)}" for k, v in sorted(head.items())]
    cases = [f"    {json.dumps(k)}: {json.dumps(v, sort_keys=True)}" for k, v in sorted(observed["cases"].items())]
    path.write_text("{\n" + ",\n".join(lines) + ',\n  "cases": {\n' + ",\n".join(cases) + "\n  }\n}\n")


def frozen_modes(observed: dict, name: str) -> list[str]:
    """The modes a case's document is frozen in: 15, and another only where Word drew its
    marks otherwise than in 15 (the test holds the rest to 15's drawing)."""
    cases = observed["cases"]
    first = cases.get(f"{name}-{MODES[0]}", {}).get("marks", [])
    return [mode for mode in MODES
            if mode == MODES[0] or not same_marks(cases.get(f"{name}-{mode}", {}).get("marks", []), first)]


def same_marks(a: list, b: list) -> bool:
    """Whether two drawings put the same marks on the same pages, each top within
    :data:`SAME_TOP` pt (what the layout's test holds the layout to)."""
    return len(a) == len(b) and all(x[0] == y[0] and x[1] == y[1] and abs(x[3] - y[3]) <= SAME_TOP
                                    for x, y in zip(a, b))


def freeze(observed: dict) -> int:
    FROZEN.mkdir(parents=True, exist_ok=True)
    for old in FROZEN.glob("*.docx"):
        old.unlink()
    for name in CASES:
        for mode in frozen_modes(observed, name):
            (FROZEN / f"{name}-{mode}.docx").write_bytes(document(name, mode))
    print("froze", FROZEN)
    return 0


def main() -> int:
    args = sys.argv[1:]
    if "--freeze" in args:
        return freeze(json.loads(OBSERVATIONS.read_text()))
    only = [a for a in args if not a.startswith("-")]
    observed: dict = {
        "_about": "Where Word breaks a table row that reaches past the page's foot: per case and compatibility "
                  "mode, the pages, each mark Word drew [mark, page, left, top] in pt from the page's top-left "
                  "(F: filler, R<row><cell><line>: a cell line, W: a word of a wrapped cell paragraph, N: a "
                  "nested table's line) and each thin horizontal rule [page, top, left, right] in pt. "
                  "Regenerate with crates/ooxml-oracle/word/probes/row_split_probe.py.",
        "cases": {},
    }
    if OBSERVATIONS.exists() and only:
        observed = json.loads(OBSERVATIONS.read_text())
    with oracle.session(locale="en_US") as word:
        observed["word"] = "Word for Mac, en_US"
        for name in CASES:
            if only and name not in only:
                continue
            for mode in MODES:
                result = word.export_pdf(document(name, mode), name=f"rowsplit-{name}-{mode}")
                key = f"{name}-{mode}"
                if not result:
                    print(key, "failed:", result.outcome, result.detail, flush=True)
                    observed["cases"][key] = {"failed": True}
                    continue
                marks, rules = read_pdf(result.path)
                pages = 1 + max((m[1] for m in marks), default=0)
                observed["cases"][key] = {"pages": pages, "marks": marks, "rules": rules}
                cells = [m for m in marks if not m[0].startswith("F")]
                split = [m[0] for m in cells if m[1] > cells[0][1]][:1] if cells else []
                print(key, "pages", pages, "first on next page:", split, flush=True)
    write(observed)
    print("wrote", OBSERVATIONS)
    return 0


if __name__ == "__main__":
    sys.exit(main())
