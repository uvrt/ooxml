#!/usr/bin/env python3
"""Measure where Word puts a floating table (``w:tblpPr``) nested in a table's cell (lane
fid-pr4): what it is positioned against across and down, the cell's text beside and below it,
the outer row growing to hold it, exact, at-least and ``w:cantSplit`` outer rows, merged and
vertically aligned cells, cell margins, two such tables or a drawing in one cell, and where it
is split at the page's foot with the text after it.

The documents are built as ``nested_split_probe.py`` builds its own (A4, 72 pt margins, 20 pt
filler paragraphs ``F01``..., every line a mark): outer cell lines ``R2A01``, a floating
table's lines ``N<row><cell><line>`` (a second one's rows numbered from 11), a wrapped
paragraph's words ``W01``....  Each is written in compatibility mode 15, 14 and with no mode
stated; Word -- through ``oracle.py``'s machine-wide lock, started in ``en_US`` -- exports each
to PDF, and every mark's page and box and every thin horizontal rule are read off it.

    python crates/ooxml-oracle/word/probes/nested_float_probe.py [case...]
    # writes crates/ooxml-oracle/word/observations/nested-float-word.json
    python crates/ooxml-oracle/word/probes/nested_float_probe.py --freeze
    # writes each case's documents (no Word; mode 15, and another mode only where Word drew
    # it otherwise) to crates/ooxml-oracle/tests/data/word-probes/nested_float_probe/, which
    # tests/integration/word_observed/nested_float.rs lays out

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import json
import sys
from dataclasses import dataclass
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import nested_split_probe as ns  # noqa: E402
import oracle  # noqa: E402
import row_split_probe as rs  # noqa: E402
from nested_split_probe import Inner, Outer, inner, nrow, short, text  # noqa: E402
from row_split_probe import CANT, HEADER, Case, Cell, Para, Row  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "nested-float-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "nested_float_probe"
MODES = rs.MODES
WIDTHS = (6000, 3000)
AT = {"leftFromText": 180, "rightFromText": 180, "vertAnchor": "text", "horzAnchor": "margin", "tblpY": 1}


@dataclass
class Floating(Inner):
    """A nested table with a ``w:tblpPr``."""
    at: str = ""

    def xml(self) -> str:
        return super().xml().replace("<w:tblW ", f"{self.at}<w:tblW ", 1)


def floating(count: int = 2, *, at: dict | None = None, rows: list | None = None, **kw) -> Floating:
    """A floating table of ``count`` one-line rows (or ``rows``), its ``w:tblpPr`` :data:`AT`
    with ``at``'s changes (``None`` takes one out)."""
    kw.setdefault("widths", (1900,))
    attributes = " ".join(f'w:{k}="{v}"' for k, v in {**AT, **(at or {})}.items() if v is not None)
    built = Inner(rows, **kw) if rows else inner(count, **kw)
    return Floating(built.rows, built.widths, built.tblpr, f"<w:tblpPr {attributes}/>")


def a(*numbers: int) -> list:
    """Outer row 2's cell A's lines of these numbers."""
    return [line for k in numbers for line in text(2, "A", 1, k)]


def case(cell_a: list, *, fillers: int = 4, trpr: str = "", tcpr: str = "", b: int = 1, **kw) -> Case:
    """Fillers, a short row 1, outer row 2 (cell A ``cell_a``), a short row 3."""
    kw.setdefault("widths", WIDTHS)
    return Case(fillers, [short(1), Row([Outer(cell_a, tcpr), Cell(text(2, "B", b))], trpr), short(3)], **kw)


def spaced(name: str, before: int, after: int) -> Para:
    return Para(f"{name} cell line", spacing=f'<w:spacing w:before="{before}" w:after="{after}" w:line="400" '
                                             'w:lineRule="exact"/>')


def drawing(width: float, height: float, x: float, y: float) -> str:
    """A run holding a filled rectangle text wraps around, ``x`` and ``y`` pt from its column
    and paragraph."""
    e = [round(v * 12700) for v in (width, height, x, y)]
    wp = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
    dml = "http://schemas.openxmlformats.org/drawingml/2006/main"
    wps = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape"
    return (f'<w:r><w:drawing><wp:anchor xmlns:wp="{wp}" distT="0" distB="0" distL="0" distR="0" simplePos="0" '
            'relativeHeight="10" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/>'
            f'<wp:positionH relativeFrom="column"><wp:posOffset>{e[2]}</wp:posOffset></wp:positionH>'
            f'<wp:positionV relativeFrom="paragraph"><wp:posOffset>{e[3]}</wp:posOffset></wp:positionV>'
            f'<wp:extent cx="{e[0]}" cy="{e[1]}"/><wp:effectExtent l="0" t="0" r="0" b="0"/>'
            '<wp:wrapSquare wrapText="bothSides"/><wp:docPr id="10" name="Rect 10"/><wp:cNvGraphicFramePr/>'
            f'<a:graphic xmlns:a="{dml}"><a:graphicData uri="{wps}"><wps:wsp xmlns:wps="{wps}"><wps:cNvSpPr/>'
            f'<wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{e[0]}" cy="{e[1]}"/></a:xfrm><a:prstGeom prst="rect">'
            '<a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="F4B183"/></a:solidFill></wps:spPr><wps:bodyPr/>'
            '</wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>')


WORDS = rs.wrapped
MARGINS = ns.margins(200, 300)
EXACT = '<w:trHeight w:val="{}" w:hRule="exact"/>'
AT_LEAST = '<w:trHeight w:val="{}"/>'
FIXED = '<w:tblLayout w:type="fixed"/>'


def valign(kind: str) -> str:
    return f'<w:vAlign w:val="{kind}"/>'


def merged(cell_a: list, *, fillers: int = 4) -> Case:
    """Cell A merged down rows 2 to 4, holding ``cell_a``; cell B one line a row."""
    rows = [short(1), Row([Outer(cell_a, '<w:vMerge w:val="restart"/>'), Cell(text(2, "B", 1))])]
    rows += [Row([Cell([Para("")], "<w:vMerge/>"), Cell(text(r, "B", 1))]) for r in (3, 4)]
    return Case(fillers, [*rows, short(5)], widths=WIDTHS)


CASES: dict[str, Case] = {
    # Across and down.
    "text": case([*a(1), floating(), WORDS(24), *a(2)]),
    "text_y0": case([*a(1), floating(at={"tblpY": None}), *a(2, 3, 4)]),
    "text_y300": case([*a(1), floating(at={"tblpY": 300, "tblpX": 400}), WORDS(24), *a(2)]),
    "text_up": case([*a(1, 2), floating(at={"tblpY": -500}), *a(3, 4, 5)]),
    "text_up_past": case([*a(1), floating(at={"tblpY": -2000}), *a(2, 3, 4)]),
    "x_past": case([*a(1), floating(at={"tblpX": 5000}), WORDS(24)]),
    "x_left": case([*a(1), floating(at={"tblpX": -600}), WORDS(24)]),
    "center": case([*a(1), floating(at={"tblpXSpec": "center"}), WORDS(36)]),
    "right": case([*a(1), floating(at={"tblpXSpec": "right"}), WORDS(24)]),
    "page_x": case([*a(1), floating(at={"horzAnchor": "page", "tblpX": 1000}), WORDS(36)]),
    "page_right": case([*a(1), floating(at={"horzAnchor": "page", "tblpXSpec": "right"}), WORDS(24)]),
    "page_center": case([*a(1), floating(at={"horzAnchor": "page", "tblpXSpec": "center"}), WORDS(36)]),
    "margin_y": case([*a(1), floating(at={"vertAnchor": "margin", "tblpY": 1000}), *a(2, 3)]),
    "margin_y_words": case([floating(at={"vertAnchor": "margin", "tblpY": 500}), WORDS(36)]),
    "page_y": case([*a(1), floating(at={"vertAnchor": "page", "tblpY": 1500}), *a(2, 3)]),
    "margin_top": case([*a(1), floating(at={"vertAnchor": "margin", "tblpY": None, "tblpYSpec": "top"}), *a(2, 3)]),
    "margin_bottom": case([*a(1), floating(at={"vertAnchor": "margin", "tblpY": None, "tblpYSpec": "bottom"}),
                           *a(2, 3)]),
    "page_center_y": case([*a(1), floating(at={"vertAnchor": "page", "tblpY": None, "tblpYSpec": "center"}),
                           *a(2, 3)]),
    "margin_bottom_tall": case([*a(1), floating(3, at={"vertAnchor": "margin", "tblpY": None, "tblpYSpec": "bottom"}),
                                *a(2)], b=8),
    "page_center_y_tall": case([*a(1), floating(3, at={"vertAnchor": "page", "tblpY": None, "tblpYSpec": "center"}),
                                *a(2)], b=8),
    "text_bottom": case([*a(1), floating(3, at={"tblpY": None, "tblpYSpec": "bottom"}), *a(2)], b=8),
    "zero": case([*a(1), floating(at={"vertAnchor": None, "horzAnchor": None, "tblpY": None}), *a(2, 3)]),
    "margin_zero": case([*a(1), floating(at={"vertAnchor": "margin", "tblpY": None}), *a(2, 3)]),
    # The room it takes: the row, the text kept off it.
    "alone": case([floating(3)]),
    "alone_after_text": case([*a(1), floating(3)]),
    "wide": case([*a(1), floating(widths=(5500,)), *a(2, 3)]),
    "bottom_distance": case([*a(1), floating(3, at={"topFromText": 200, "bottomFromText": 400}), *a(2)]),
    "bottom_distance_words": case([*a(1), floating(at={"topFromText": 200, "bottomFromText": 400}), WORDS(48)]),
    "spacing": case([spaced("R2A01", 0, 200), floating(), spaced("R2A02", 300, 0), *a(3, 4)]),
    "margins": case([*a(1), floating(3), *a(2)], tblpr=MARGINS),
    "margins_y": case([*a(1), floating(3, at={"vertAnchor": "margin", "tblpY": 600}), *a(2)], tblpr=MARGINS),
    "margins_page_y": case([*a(1), floating(3, at={"vertAnchor": "page", "tblpY": 600}), *a(2)], tblpr=MARGINS),
    "margins_up": case([*a(1), floating(3, at={"tblpY": -2000}), *a(2)], tblpr=MARGINS),
    "borderless": case([*a(1), floating(tblpr=ns.borders(0, "nil")), WORDS(24)]),
    # The outer row's rules, and the cell's.
    "exact": case([*a(1), floating(3), *a(2)], trpr=EXACT.format(800)),
    "exact_over": case([*a(1), floating(3), *a(2)], trpr=EXACT.format(1500)),
    "exact_center": case([*a(1), floating(2), *a(2)], trpr=EXACT.format(3000), tcpr=valign("center")),
    "exact_tall": case([*a(1), floating(3), *a(2)], trpr=EXACT.format(3000)),
    "at_least": case([*a(1), floating(3), *a(2)], trpr=AT_LEAST.format(2400)),
    "at_least_low": case([*a(1), floating(3), *a(2)], trpr=AT_LEAST.format(800)),
    "valign_center": case([*a(1), floating(3), *a(2)], tcpr=valign("center"), b=8),
    "valign_bottom": case([*a(1), floating(3), *a(2)], tcpr=valign("bottom"), b=8),
    "valign_center_y": case([*a(1), floating(3, at={"vertAnchor": "margin", "tblpY": 600}), *a(2)],
                            tcpr=valign("center"), b=8),
    "merge": merged([*a(1), floating(4), *a(2)]),
    "fixed": case([*a(1), floating(), WORDS(24)], tblpr=FIXED),
    # More than one in a cell.
    "two_apart": case([*a(1), floating(), *a(2), floating(first=11, at={"tblpX": 3000}), *a(3, 4, 5)]),
    "two_same_paragraph": case([*a(1), floating(), floating(first=11, at={"tblpX": 3000}), *a(2, 3, 4)]),
    "two_same_place": case([*a(1), floating(), *a(2), floating(first=11), *a(3, 4, 5)]),
    "with_flow_table": case([*a(1), floating(at={"tblpX": 3000}), inner(3, first=11, widths=(1900,)), *a(2)]),
    "with_drawing": case([*a(1), floating(), Para("R2A02 cell line", lead=drawing(60, 50, 190, 0)), WORDS(24)]),
    "in_floating": case([*a(1), floating(rows=[Row([Outer([floating(first=11, widths=(1200,)),
                                                           Para("N1A01 nested")])]), nrow(2)], widths=(3800,)),
                         *a(2, 3)]),
    "in_nested": case([*a(1), Inner([Row([Outer([floating(first=11), Para("N1A01 nested")])]), nrow(2)]), *a(2)]),
    # The page's foot.
    "foot": case([*a(1), floating(8), *a(2, 3)], fillers=28),
    "foot_words": case([*a(1), floating(8), WORDS(60), *a(2)], fillers=28),
    "foot_y": case([*a(1), floating(8, at={"tblpY": 500}), *a(2, 3)], fillers=28),
    "foot_y_words": case([*a(1), floating(8, at={"tblpY": 500}), WORDS(60)], fillers=28),
    "foot_none": case([*a(1), floating(4), *a(2, 3)], fillers=32),
    "foot_none_y": case([*a(1), floating(4, at={"tblpY": 500}), *a(2, 3)], fillers=31),
    "foot_margin": case([*a(1), floating(8, at={"vertAnchor": "margin", "tblpY": 1000}), *a(2, 3)], fillers=28),
    "foot_text_only": case([*a(1), floating(2), WORDS(60)], fillers=28),
    "foot_below_only": case([*a(1), floating(2, widths=(5500,)), *a(2, 3, 4, 5)], fillers=29),
    "foot_tall_row": case([*a(1), floating(3, tall={2: 8}), *a(2, 3)], fillers=28),
    "foot_cant": case([*a(1), floating(8), *a(2, 3)], fillers=28, trpr=CANT),
    "foot_header": case([*a(1), floating(8, trpr={1: HEADER}), *a(2, 3)], fillers=28),
    "foot_huge": case([*a(1), floating(44), WORDS(60)], fillers=28),
    "foot_long_text": case([*a(1), floating(8), WORDS(60), *a(*range(2, 36))], fillers=28),
    "foot_margins": case([*a(1), floating(8), *a(2, 3)], fillers=28, tblpr=MARGINS),
    "foot_spacing": case([spaced("R2A01", 0, 200), floating(8), spaced("R2A02", 300, 0), *a(3)], fillers=28),
    "foot_long_b": case([*a(1), floating(8), *a(2, 3)], fillers=28, b=9),
    "foot_two": case([*a(1), floating(8), floating(8, first=11, at={"tblpX": 3000}), *a(2, 3)], fillers=28),
    "foot_later_two": case([*a(1), floating(2), *a(2), floating(8, first=11, at={"tblpX": 3000}), *a(3, 4)],
                           fillers=28),
    "foot_at_least": case([*a(1), floating(8), *a(2, 3)], fillers=28, trpr=AT_LEAST.format(1200)),
    "foot_bottom_distance": case([*a(1), floating(8, at={"bottomFromText": 400}), *a(2, 3)], fillers=28),
    "foot_bottom_over": case([*a(1), floating(4, at={"bottomFromText": 400}), *a(2, 3)], fillers=28),
    "foot_bottom_fits": case([*a(1), floating(8, at={"bottomFromText": 100}), *a(2, 3)], fillers=28),
    "foot_margin_beside": case([*a(1), floating(8, at={"vertAnchor": "margin", "tblpY": 400}), *a(2, 3)], fillers=28),
    "foot_two_low": case([*a(1), floating(8), *a(2), floating(2, first=11, at={"tblpY": 3400}), *a(3, 4)], fillers=28),
    "foot_two_later": case([*a(1), floating(8), *a(2, 3, 4, 5, 6), floating(2, first=11, at={"tblpY": 1700}), *a(7)],
                           fillers=28),
    "foot_merge": merged([*a(1), floating(8), *a(2, 3)], fillers=28),
}


def document(name: str, mode: str) -> bytes:
    return rs.package(CASES[name], mode)


def freeze(observed: dict) -> int:
    FROZEN.mkdir(parents=True, exist_ok=True)
    for old in FROZEN.glob("*.docx"):
        old.unlink()
    for name in CASES:
        for mode in ns.frozen_modes(observed, name):
            (FROZEN / f"{name}-{mode}.docx").write_bytes(document(name, mode))
    print("froze", FROZEN)
    return 0


def main() -> int:
    args = sys.argv[1:]
    if "--freeze" in args:
        return freeze(json.loads(OBSERVATIONS.read_text()))
    only = [a for a in args if not a.startswith("-")]
    observed: dict = {
        "_about": "Where Word puts a floating table nested in a table's cell: per case and compatibility mode, the "
                  "pages, each mark Word drew [mark, page, left, top] in pt from the page's top-left (F: filler, "
                  "R<row><cell><line>: an outer cell's line, W: a word of a wrapped cell paragraph, "
                  "N<row><cell><line>: a floating table's line, rows from 11 a second one's) and each thin "
                  "horizontal rule [page, top, left, right] in pt. Regenerate with "
                  "crates/ooxml-oracle/word/probes/nested_float_probe.py.",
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
                key = f"{name}-{mode}"
                result = word.export_pdf(document(name, mode), name=f"nestedfloat-{key}")
                if not result:
                    print(key, "failed:", result.outcome, result.detail, flush=True)
                    observed["cases"][key] = {"failed": True}
                    continue
                marks, rules = rs.read_pdf(result.path)
                pages = 1 + max((m[1] for m in marks), default=0)
                observed["cases"][key] = {"pages": pages, "marks": marks, "rules": rules}
                print(key, "pages", pages, flush=True)
    rs.write(observed, OBSERVATIONS)
    print("wrote", OBSERVATIONS)
    return 0


if __name__ == "__main__":
    sys.exit(main())
