#!/usr/bin/env python3
"""Measure what Word does with a floating table (``w:tblpPr``) that reaches past the page's
foot (lane p5-w6, Phase 5 F1, after p5-w5's row split): whether and where it splits, where
its later part goes, and how the text after it and the tables after it flow -- positioned
against the text, the margin and the page (``vertAnchor``), by ``tblpY`` and by
``tblpYSpec``, ``horzAnchor`` and ``w:tblOverlap``, after a table in the flow that splits,
with text beside it, with a header row and with ``w:cantSplit``.

Each case is one made-up document (``wf_cases.py``'s A4 page, 72 pt margins: 697.9 pt of
text) written in compatibility mode 15, 14 and with no mode stated.  Filler paragraphs of
exactly 20 pt (``F01``...) bring the table to the page's foot; the paragraphs after it are
``F81``...; every cell line carries a mark (``R1A01``: row 1, cell A, its first line).
Word -- through ``oracle.py``'s machine-wide lock, started in ``en_US`` -- exports each to
PDF; every mark's page and box are read off the PDF, with every thin horizontal rule Word
draws (the tables' borders) -- ``row_split_probe.py``'s reader.

    python crates/ooxml-oracle/word/probes/float_split_probe.py [case...]
    # writes crates/ooxml-oracle/word/observations/float-split-word.json
    python crates/ooxml-oracle/word/probes/float_split_probe.py --freeze
    # writes each case's documents (no Word; mode 15, and another mode only where Word drew
    # it otherwise) to crates/ooxml-oracle/tests/data/word-probes/float_split_probe/

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import io
import json
import sys
import zipfile
from dataclasses import dataclass, field
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import row_split_probe as rs  # noqa: E402
import wf_cases as wf  # noqa: E402
from make_fixtures import DECL, NS, REL, WML, content_types, relationships, styles  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "float-split-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "float_split_probe"
MODES = rs.MODES
Para, Cell, Row = rs.Para, rs.Cell, rs.Row
tall_row, short_row = rs.tall_row, rs.short_row
LINE = rs.LINE
#: The full column (9,026 twips) in two cells: no text beside the table.
FULL = (4500, 4500)
NARROW = (2000, 2000)


@dataclass
class Table:
    """A table: its rows, its ``w:tblpPr`` (empty: in the flow), more of its tblPr, its
    columns."""
    rows: list
    tblppr: str = ""
    tblpr: str = ""
    widths: tuple = FULL

    def xml(self) -> str:
        grid = "".join(f'<w:gridCol w:w="{w}"/>' for w in self.widths)
        out = []
        for row in self.rows:
            cells = []
            for w, cell in zip(self.widths, row.cells):
                inner = "".join(b if isinstance(b, str) else b.xml() for b in cell.blocks)
                cells.append(f'<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/>{cell.tcpr}</w:tcPr>{inner}</w:tc>')
            out.append(f"<w:tr><w:trPr>{row.trpr}</w:trPr>{''.join(cells)}</w:tr>")
        return (f'<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/>{self.tblppr}<w:tblW w:w="0" w:type="auto"/>'
                f'{self.tblpr}<w:tblLook w:val="04A0"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>'
                f'{"".join(out)}</w:tbl>')


def mark(number: int, text: str = "body line") -> str:
    """A 20 pt paragraph ``F<number>``."""
    return f'<w:p><w:pPr>{LINE}</w:pPr><w:r><w:t xml:space="preserve">F{number:02d} {text}</w:t></w:r></w:p>'


def long_para(number: int, words: int) -> str:
    """A 20 pt-a-line paragraph opening ``F<number>`` of ``words`` words ``W01``... (about nine to a
    4,500-twip line)."""
    text = " ".join(f"W{k + 1:02d} text" for k in range(words))
    return f'<w:p><w:pPr>{LINE}</w:pPr><w:r><w:t xml:space="preserve">F{number:02d} {text}</w:t></w:r></w:p>'


def tblppr(vert: str = "text", y: int | None = 1, *, horz: str | None = "margin", y_spec: str | None = None,
           x: int | None = None, x_spec: str | None = None, overlap: str | None = None, left: int = 180, right: int = 180) -> str:
    """A ``w:tblpPr`` as Word writes one (``leftFromText``/``rightFromText`` 180), and a
    ``w:tblOverlap`` when given."""
    attrs = [f'w:leftFromText="{left}"', f'w:rightFromText="{right}"', f'w:vertAnchor="{vert}"']
    if horz:
        attrs.append(f'w:horzAnchor="{horz}"')
    if x_spec:
        attrs.append(f'w:tblpXSpec="{x_spec}"')
    if x is not None:
        attrs.append(f'w:tblpX="{x}"')
    if y_spec:
        attrs.append(f'w:tblpYSpec="{y_spec}"')
    if y is not None:
        attrs.append(f'w:tblpY="{y}"')
    out = f'<w:tblpPr {" ".join(attrs)}/>'
    if overlap:
        out += f'<w:tblOverlap w:val="{overlap}"/>'
    return out


def rows(first: int, count: int, tall: dict | None = None, trpr: dict | None = None) -> list:
    """``count`` rows numbered from ``first``, one line a cell; ``tall``: row -> cell A's lines."""
    tall, trpr = tall or {}, trpr or {}
    return [tall_row(r, tall.get(r, 1), 1, trpr.get(r, "")) for r in range(first, first + count)]


def at_least(first: int, count: int, twips: int) -> list:
    """Rows of one line, each at least ``twips`` high (``w:trHeight``)."""
    return [Row(short_row(r).cells, f'<w:trHeight w:val="{twips}"/>') for r in range(first, first + count)]


AFTER = [mark(81 + k) for k in range(6)]
HEADER = "<w:tblHeader/>"
CANT = "<w:cantSplit/>"


@dataclass
class Case:
    """``fillers`` 20 pt paragraphs, then ``blocks`` (tables and paragraphs' XML), then
    ``after`` (``F81``...)."""
    fillers: int
    blocks: list
    after: list = field(default_factory=lambda: list(AFTER))


def floating(rows_: list, **kw) -> Table:
    widths = kw.pop("widths", FULL)
    tblpr = kw.pop("tblpr", "")
    return Table(rows_, tblppr(**kw), tblpr, widths)


CASES: dict[str, Case] = {
    # Sanity: a floating table against the text with room for it.
    "text_fits": Case(10, [floating(rows(1, 4))]),
    # Against the text (tblpY 1, as Word writes it): too tall for the room left.
    "text_tall_middle": Case(26, [floating(rows(1, 5, {3: 8}))]),
    "text_tall_first": Case(28, [floating(rows(1, 3, {1: 8}))]),
    "text_many_rows": Case(26, [floating(rows(1, 14))]),
    # Room for its first row only, and for none of it.
    "text_first_row_only": Case(32, [floating(rows(1, 6))]),
    "text_no_row": Case(34, [floating(rows(1, 6))]),
    # tblpY 364 against the text.
    "text_offset": Case(26, [floating(rows(1, 10), y=364)]),
    # Rows of at-least heights (85 pt).
    "text_at_least": Case(24, [floating(at_least(1, 5, 1700))]),
    # Against the margin and the page.
    "margin_tall": Case(4, [floating(rows(1, 12), vert="margin", y=11000)]),
    "page_tall": Case(4, [floating(rows(1, 12), vert="page", y=12500)]),
    "page_anchor_late": Case(26, [floating(rows(1, 6), vert="page", y=2431)]),
    "margin_bottom_spec": Case(4, [floating(rows(1, 6), vert="margin", y=None, y_spec="bottom")]),
    "page_bottom_spec": Case(4, [floating(rows(1, 6), vert="page", y=None, y_spec="bottom")]),
    "page_y_past_foot": Case(4, [floating(rows(1, 4), vert="page", y=16000)]),
    # No horzAnchor; horzAnchor page.
    "text_tall_no_horz": Case(26, [floating(rows(1, 14), horz=None)]),
    "text_tall_horz_page": Case(26, [floating(rows(1, 14), horz="page", x=1440)]),
    # tblOverlap never / overlap.
    "text_tall_overlap_never": Case(26, [floating(rows(1, 14), overlap="never")]),
    "text_tall_overlap": Case(26, [floating(rows(1, 14), overlap="overlap")]),
    # A header row; a row that may not split.
    "text_tall_header": Case(26, [floating([Row(short_row(1).cells, HEADER)] + rows(2, 13))]),
    "text_cant_split": Case(28, [floating(rows(1, 3, {2: 8}, {2: CANT}))]),
    # Taller than a page.
    "text_huge": Case(10, [floating(rows(1, 50))]),
    # After a table in the flow that splits: one paragraph between, and the floating table
    # straight after it.
    "after_split_para": Case(28, [Table(rows(1, 2, {1: 8})), mark(41), floating(rows(5, 4))]),
    "after_split_float_float": Case(26, [floating(rows(1, 10)), mark(41), floating(rows(21, 4), y=19)]),
    "after_flow_table_near_foot": Case(26, [Table(rows(1, 3)), mark(41), floating(rows(5, 6), y=364)]),
    # Text beside a narrow floating table near the foot.
    "beside_narrow": Case(26, [floating(rows(1, 10), widths=NARROW)],
                          after=[long_para(81, 120), mark(82), mark(83)]),
    "beside_narrow_right": Case(26, [floating(rows(1, 10), widths=NARROW, x_spec="right")],
                                after=[long_para(81, 120), mark(82), mark(83)]),
}


def body(case: Case) -> str:
    fillers = "".join(mark(k + 1, "filler line") for k in range(case.fillers))
    blocks = "".join(b if isinstance(b, str) else b.xml() for b in case.blocks)
    return fillers + blocks + "".join(case.after)


def document(name: str, mode: str) -> bytes:
    case = CASES[name]
    compat = ("" if mode == "none" else
              '<w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" '
              f'w:val="{mode}"/>')
    settings = (f'{DECL}<w:settings xmlns:w="{rs.W}"><w:defaultTabStop w:val="708"/><w:compat>{compat}</w:compat>'
                '</w:settings>')
    parts = {
        "[Content_Types].xml": content_types({"word/document.xml": WML + ".document.main+xml",
                                              "word/styles.xml": WML + ".styles+xml",
                                              "word/settings.xml": WML + ".settings+xml"}),
        "_rels/.rels": relationships([("rId1", REL + "officeDocument", "word/document.xml", False)]),
        "word/_rels/document.xml.rels": relationships([("rId1", REL + "styles", "styles.xml", False),
                                                       ("rId2", REL + "settings", "settings.xml", False)]),
        "word/document.xml": f"{DECL}<w:document {NS}><w:body>{body(case)}{wf.SECTION}</w:body></w:document>",
        "word/styles.xml": styles(),
        "word/settings.xml": settings,
    }
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for part, data in parts.items():
            archive.writestr(zipfile.ZipInfo(part, date_time=(2026, 12, 15, 12, 0, 0)), data)
    return buffer.getvalue()


def write(observed: dict) -> None:
    head = {k: v for k, v in observed.items() if k != "cases"}
    lines = [f"  {json.dumps(k)}: {json.dumps(v, sort_keys=True)}" for k, v in sorted(head.items())]
    cases = [f"    {json.dumps(k)}: {json.dumps(v, sort_keys=True)}" for k, v in sorted(observed["cases"].items())]
    OBSERVATIONS.write_text("{\n" + ",\n".join(lines) + ',\n  "cases": {\n' + ",\n".join(cases) + "\n  }\n}\n")


def frozen_modes(observed: dict, name: str) -> list[str]:
    cases = observed["cases"]
    first = cases.get(f"{name}-{MODES[0]}", {}).get("marks", [])
    return [mode for mode in MODES
            if mode == MODES[0] or not rs.same_marks(cases.get(f"{name}-{mode}", {}).get("marks", []), first)]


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
        "_about": "What Word does with a floating table (w:tblpPr) that reaches past the page's foot: per case "
                  "and compatibility mode, the pages, each mark Word drew [mark, page, left, top] in pt from the "
                  "page's top-left (F: a body paragraph, F81 on after the tables; R<row><cell><line>: a cell "
                  "line; W: a word of a long paragraph) and each thin horizontal rule [page, top, left, right] "
                  "in pt. Regenerate with crates/ooxml-oracle/word/probes/float_split_probe.py.",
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
                result = word.export_pdf(document(name, mode), name=f"floatsplit-{name}-{mode}")
                key = f"{name}-{mode}"
                if not result:
                    print(key, "failed:", result.outcome, result.detail, flush=True)
                    observed["cases"][key] = {"failed": True}
                    continue
                marks, rules = rs.read_pdf(result.path)
                pages = 1 + max((m[1] for m in marks), default=0)
                observed["cases"][key] = {"pages": pages, "marks": marks, "rules": rules}
                print(key, "pages", pages, flush=True)
    write(observed)
    print("wrote", OBSERVATIONS)
    return 0


if __name__ == "__main__":
    sys.exit(main())
