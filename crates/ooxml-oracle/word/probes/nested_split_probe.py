#!/usr/bin/env python3
"""Measure where Word breaks a table nested in a cell at the page's foot (lane p5-w7, Phase 5
F1 R5): a nested table taller than the room left, its outer row splittable, ``w:cantSplit``
or of exact height; nested header rows (``w:tblHeader``) repeated or not; nested
``w:cantSplit``, exact and at-least rows; a tall nested row of one and two cells; two levels
of nesting; text before and after the nested table in its cell; the outer and nested
tables' cell margins and borders at the break; a section of two columns.

The documents are built as ``row_split_probe.py`` builds its own (A4, 72 pt margins, 20 pt
filler paragraphs ``F01``..., every line a mark): outer cell lines ``R2A01``, a nested
table's lines ``N<row><cell><line>`` (a second level's rows numbered from 11).  Each is
written in compatibility mode 15, 14 and with no mode stated; Word -- through ``oracle.py``'s
machine-wide lock, started in ``en_US`` -- exports each to PDF, and every mark's page and box
and every thin horizontal rule are read off it.

    python crates/ooxml-oracle/word/probes/nested_split_probe.py [case...]
    # writes crates/ooxml-oracle/word/observations/nested-split-word.json
    python crates/ooxml-oracle/word/probes/nested_split_probe.py --freeze
    # writes each case's documents (no Word; mode 15, and another mode only where Word drew
    # it otherwise) to crates/ooxml-oracle/tests/data/word-probes/nested_split_probe/, which
    # tests/integration/word_observed/nested_split.rs lays out

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import json
import sys
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import row_split_probe as rs  # noqa: E402
from row_split_probe import CANT, HEADER, LINE, Case, Cell, Para, Row  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "nested-split-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "nested_split_probe"
MODES = rs.MODES


@dataclass
class Inner:
    """A table nested in a cell: its rows (``Row`` of ``Cell``), its columns' widths, and
    its tblPr beside its style and width."""
    rows: list
    widths: tuple = (3800,)
    tblpr: str = ""

    def xml(self) -> str:
        grid = "".join(f'<w:gridCol w:w="{w}"/>' for w in self.widths)
        rows = []
        for row in self.rows:
            cells = []
            for w, cell in zip(self.widths, row.cells):
                cells.append(f'<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/>{cell.tcpr}</w:tcPr>'
                             f'{blocks(cell.blocks)}</w:tc>')
            rows.append(f"<w:tr><w:trPr>{row.trpr}</w:trPr>{''.join(cells)}</w:tr>")
        return (f'<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/>{self.tblpr}'
                f'<w:tblLook w:val="04A0"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>{"".join(rows)}</w:tbl>')


def blocks(items: list) -> str:
    """A cell's blocks' XML, an empty paragraph after a table that ends the cell."""
    out = "".join(b if isinstance(b, str) else b.xml() for b in items)
    if items and isinstance(items[-1], Inner):
        out += f"<w:p><w:pPr>{LINE}</w:pPr></w:p>"
    return out


class Outer(Cell):
    """An outer cell: its blocks are written through :func:`blocks` (a nested table's
    closing paragraph added)."""

    def __init__(self, items: list, tcpr: str = "") -> None:
        super().__init__([blocks(items)], tcpr)


def nline(row: int, cell: str, k: int) -> Para:
    return Para(f"N{row}{cell}{k:02d} nested")


def nrow(row: int, a: int = 1, b: int | None = None, trpr: str = "") -> Row:
    """Nested row ``row``: ``a`` lines in cell A, and ``b`` in cell B where given."""
    cells = [Cell([nline(row, "A", k + 1) for k in range(a)])]
    if b is not None:
        cells.append(Cell([nline(row, "B", k + 1) for k in range(b)]))
    return Row(cells, trpr)


def inner(count: int, *, first: int = 1, tall: dict | None = None, trpr: dict | None = None, **kw) -> Inner:
    """A nested table of ``count`` one-line rows numbered from ``first``; ``tall``: row ->
    its lines; ``trpr``: row -> its trPr."""
    tall, trpr = tall or {}, trpr or {}
    rows = [nrow(r, tall.get(r, 1), trpr=trpr.get(r, "")) for r in range(first, first + count)]
    return Inner(rows, **kw)


def text(row: int, cell: str, count: int, first: int = 1) -> list:
    return [Para(f"R{row}{cell}{k:02d} cell line") for k in range(first, first + count)]


def short(row: int) -> Row:
    return rs.short_row(row)


def outer(cell_a: list, *, trpr: str = "", b: int = 2) -> Row:
    """Outer row 2: cell A ``cell_a``, cell B ``b`` lines."""
    return Row([Outer(cell_a), Cell(text(2, "B", b))], trpr)


def case(cell_a: list, *, fillers: int = 28, trpr: str = "", b: int = 2, **kw) -> Case:
    """Fillers, a short row 1, outer row 2 (holding ``cell_a``), a short row 3."""
    return Case(fillers, [short(1), outer(cell_a, trpr=trpr, b=b), short(3)], **kw)


def borders(size: int, kind: str = "single") -> str:
    sides = "".join(f'<w:{s} w:val="{kind}" w:sz="{size}" w:space="0" w:color="auto"/>'
                    for s in ("top", "left", "bottom", "right", "insideH", "insideV"))
    return f"<w:tblBorders>{sides}</w:tblBorders>"


def margins(top: int, bottom: int) -> str:
    return (f'<w:tblCellMar><w:top w:w="{top}" w:type="dxa"/><w:left w:w="108" w:type="dxa"/>'
            f'<w:bottom w:w="{bottom}" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar>')


def two_levels(tall: dict | None = None) -> Inner:
    """A nested table whose first row holds a nested table of eight rows (``N11A01``...),
    its second row one line."""
    deep = inner(8, first=11, tall=tall, widths=(3000,))
    return Inner([Row([Outer([deep])]), nrow(2)])


CASES: dict[str, Case] = {
    # The nested table between its rows, and inside a tall row.
    "rows": case([inner(8)]),
    "tall_row": case([inner(3, tall={2: 8})]),
    "two_cells_tall": case([Inner([nrow(1, 1, 1), nrow(2, 8, 3), nrow(3, 1, 1)], widths=(1900, 1900))]),
    "huge": case([inner(40)]),
    # The outer row's own rules.
    "outer_cant": case([inner(8)], trpr=CANT),
    "outer_exact": case([inner(8)], trpr='<w:trHeight w:val="6000" w:hRule="exact"/>'),
    "outer_at_least": case([inner(8)], trpr='<w:trHeight w:val="5000"/>'),
    "outer_at_least_low": case([inner(8)], trpr='<w:trHeight w:val="1200"/>'),
    "text_at_least": case(text(2, "A", 8), trpr='<w:trHeight w:val="5000"/>'),
    "outer_header": Case(28, [Row(short(1).cells, HEADER), outer([inner(8)]), short(3)]),
    # The nested rows' own rules.
    "nested_header": case([inner(8, trpr={1: HEADER})]),
    "nested_header_two": case([inner(8, trpr={1: HEADER, 2: HEADER})]),
    "nested_cant_tall": case([inner(3, tall={2: 8}, trpr={2: CANT})]),
    "nested_cant_first": case([inner(3, tall={1: 8}, trpr={1: CANT})]),
    "nested_exact": case([inner(3, tall={2: 3}, trpr={2: '<w:trHeight w:val="3000" w:hRule="exact"/>'})]),
    "nested_at_least": case([inner(3, tall={2: 2}, trpr={2: '<w:trHeight w:val="3000"/>'})]),
    # Two levels.
    "two_levels": case([two_levels()]),
    "two_levels_tall": case([two_levels(tall={12: 8})]),
    # Text beside the nested table in its cell.
    "text_before": case([*text(2, "A", 2), inner(8)]),
    "text_after": case([inner(8), *text(2, "A", 2)]),
    "text_after_tall": case([inner(3), *text(2, "A", 8)]),
    "text_only_room": case([*text(2, "A", 1), inner(4)], fillers=32),
    # Little room: one nested row, none.
    "one_row_room": case([inner(4)], fillers=32),
    "no_row_room": case([inner(4)], fillers=33, b=1),
    # Margins and borders at the break.
    "outer_margins": case([inner(8)], tblpr=rs.CASES["cell_margins"].tblpr),
    "nested_margins": case([inner(8, tblpr=margins(100, 200))]),
    "nested_thick": case([inner(8, tblpr=borders(24))]),
    "nested_borderless": case([inner(8, tblpr=borders(0, "nil"))]),
    # A section of two columns.
    "columns": case([inner(8, widths=(1600,))], widths=(2000, 2000), columns=True),
}


def document(name: str, mode: str) -> bytes:
    return rs.package(CASES[name], mode)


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
        "_about": "Where Word breaks a table nested in a cell at the page's foot: per case and compatibility "
                  "mode, the pages, each mark Word drew [mark, page, left, top] in pt from the page's top-left "
                  "(F: filler, R<row><cell><line>: an outer cell's line, N<row><cell><line>: a nested table's "
                  "line, rows from 11 a second level's) and each thin horizontal rule [page, top, left, right] "
                  "in pt. Regenerate with crates/ooxml-oracle/word/probes/nested_split_probe.py.",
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
                result = word.export_pdf(document(name, mode), name=f"nestedsplit-{name}-{mode}")
                key = f"{name}-{mode}"
                if not result:
                    print(key, "failed:", result.outcome, result.detail, flush=True)
                    observed["cases"][key] = {"failed": True}
                    continue
                marks, rules = rs.read_pdf(result.path)
                pages = 1 + max((m[1] for m in marks), default=0)
                observed["cases"][key] = {"pages": pages, "marks": marks, "rules": rules}
                later = [m[0] for m in marks if m[1] > 0 and not m[0].startswith("F")][:1]
                print(key, "pages", pages, "first on a later page:", later, flush=True)
    rs.write(observed, OBSERVATIONS)
    print("wrote", OBSERVATIONS)
    return 0


if __name__ == "__main__":
    sys.exit(main())
