#!/usr/bin/env python3
"""Measure where Word breaks and puts the text of a table laid out in another room than its
column (lane fid-paint): beside a drawing text wraps around, left and right of it; beside one
on a page and in its own column on the next; from one text column into a narrower one, its
header row repeated there; with a nested table, and with a drawing, in a cell.

The documents are built as ``row_split_probe.py`` builds its own (A4, 72 pt margins, 20 pt
filler paragraphs ``F01``..., every line a mark), the table as wide as its column
(``w:tblW`` 100 %) with fixed columns, its cells' text one long paragraph each of words
``W01``...: every line break shows. Each is written in compatibility mode 15 and 14; Word --
through ``oracle.py``'s machine-wide lock, started in ``en_US`` -- exports each to PDF, and
every mark's page and box and every thin horizontal rule are read off it.

    python crates/ooxml-oracle/word/probes/room_table_probe.py [case...]
    # writes crates/ooxml-oracle/word/observations/room-table-word.json
    python crates/ooxml-oracle/word/probes/room_table_probe.py --freeze
    # writes each case's documents (no Word; mode 15, and mode 14 only where Word drew it
    # otherwise) to crates/ooxml-oracle/tests/data/word-probes/room_table_probe/, which
    # tests/integration/word_observed/room_table.rs lays out

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import row_split_probe as rs  # noqa: E402
from nested_float_probe import drawing  # noqa: E402
from nested_split_probe import Inner, Outer  # noqa: E402
from row_split_probe import HEADER, Case, Cell, Para, Row  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "room-table-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "room_table_probe"
MODES = ("15", "14")
FULL = '<w:tblW w:w="5000" w:type="pct"/>'
FIXED = '<w:tblLayout w:type="fixed"/>'
#: Two text columns, the second narrower.
COLUMNS = ('<w:cols w:num="2" w:equalWidth="0"><w:col w:w="5200" w:space="426"/><w:col w:w="3400"/></w:cols>')


#: The second wider.
WIDENING = ('<w:cols w:num="2" w:equalWidth="0"><w:col w:w="3400" w:space="426"/><w:col w:w="5200"/></w:cols>')
#: Three, the narrowest between the others.
THREE = ('<w:cols w:num="3" w:equalWidth="0"><w:col w:w="3000" w:space="426"/><w:col w:w="2200" w:space="426"/>'
         '<w:col w:w="2974"/></w:cols>')
#: How a table's widths are stated: its ``w:tblW``, its layout, its cells' ``w:tcW`` (``None``: as
#: the case's widths, in twips; empty: none).
KINDS = {
    "full": (FULL, FIXED, None),
    "full_pct": (FULL, FIXED, '<w:tcW w:w="2500" w:type="pct"/>'),
    "full_auto": (FULL, "", None),
    "auto": ('<w:tblW w:w="0" w:type="auto"/>', "", ""),
    "half": ('<w:tblW w:w="2500" w:type="pct"/>', FIXED, None),
    "fits": ('<w:tblW w:w="2750" w:type="pct"/>', FIXED, None),
    "over": ('<w:tblW w:w="2850" w:type="pct"/>', FIXED, None),
    "fixed": ('<w:tblW w:w="0" w:type="auto"/>', FIXED, None),
}


def words(first: int, count: int, lead: str = "") -> Para:
    """One paragraph of ``count`` words from ``W<first>``."""
    return Para(" ".join(f"W{k:02d} text" for k in range(first, first + count)), lead=lead)


def row(first: int, count: int, trpr: str = "") -> Row:
    """A row of two cells of ``count`` words each."""
    return Row([Cell([words(first, count)]), Cell([words(first + count, count)])], trpr)


def beside(rows: list, *, at: float = 0, size: tuple = (200, 200), fillers: int = 2, kind: str = "full",
           down: float = 0, widths: tuple = (4513, 4513)) -> tuple:
    """``rows`` after a filler anchoring a drawing of ``size``, ``at`` pt from the column and
    ``down`` pt below the filler's top; the table's widths stated as ``kind`` (:data:`KINDS`)."""
    anchor = Para("F90 anchor", lead=drawing(*size, at, down)).xml()
    return Case(fillers, rows, tblpr=KINDS[kind][1], widths=widths, before=[anchor]), "", kind


def columns(rows: list, fillers: int, *, cols: str = COLUMNS, kind: str = "full",
            width: int = 2600) -> tuple:
    return Case(fillers, rows, tblpr=KINDS[kind][1], widths=(width, width)), cols, kind


CASES: dict[str, tuple] = {
    "beside": beside([row(1, 24), row(49, 6)]),
    "beside_right": beside([row(1, 24), row(49, 6)], at=251),
    "beside_then_column": beside([row(1, 12), row(25, 12), row(49, 12), row(73, 12)], size=(200, 260), fillers=24),
    "beside_pct": beside([row(1, 24), row(49, 6)], kind="full_pct"),
    "beside_full_auto": beside([row(1, 24), row(49, 6)], kind="full_auto"),
    "beside_auto": beside([row(1, 24), row(49, 6)], kind="auto"),
    "beside_fixed_split": beside([row(1, 30), row(61, 6)], kind="fixed", widths=(2300, 2300), size=(200, 120),
                                 fillers=27),
    "beside_auto_right": beside([row(1, 24), row(49, 6)], kind="auto", at=251),
    "beside_auto_short": beside([row(1, 2), row(5, 2)], kind="auto"),
    "beside_auto_short_right": beside([row(1, 2), row(5, 2)], kind="auto", at=251),
    "beside_half": beside([row(1, 12), row(25, 6)], kind="half", widths=(2256, 2256)),
    "beside_half_right": beside([row(1, 12), row(25, 6)], kind="half", widths=(2256, 2256), at=251),
    "beside_fits": beside([row(1, 12), row(25, 6)], kind="fits", widths=(2482, 2482)),
    "beside_over": beside([row(1, 12), row(25, 6)], kind="over", widths=(2572, 2572)),
    "beside_auto_split": beside([row(1, 30), row(61, 6)], kind="auto", size=(200, 120), fillers=27),
    "beside_auto_split_right": beside([row(1, 30), row(61, 6)], kind="auto", size=(200, 120), fillers=27, at=251),
    "beside_half_split": beside([row(1, 30), row(61, 6)], kind="half", widths=(2256, 2256), size=(200, 120),
                                fillers=27),
    "beside_fixed_rows": beside([row(1 + 12 * k, 6) for k in range(6)], kind="fixed", widths=(2300, 2300),
                                size=(200, 120), fillers=27),
    "beside_starts_low": beside([row(1 + 12 * k, 6) for k in range(6)], kind="auto", size=(200, 100), fillers=2,
                                down=50),
    "columns": columns([row(1, 12), row(25, 12), row(49, 12)], 26),
    "columns_header": columns([row(1, 2, HEADER), row(5, 12), row(29, 12), row(53, 12)], 24),
    "columns_auto": columns([row(1, 12), row(25, 12), row(49, 12)], 26, kind="auto"),
    "columns_fixed": columns([row(1, 12), row(25, 12), row(49, 12)], 28, kind="fixed"),
    "columns_split": columns([row(1, 36)], 26, kind="auto"),
    "columns_widening": columns([row(1, 12), row(25, 12), row(49, 12)], 26, cols=WIDENING),
    "columns_widening_auto": columns([row(1, 12), row(25, 12), row(49, 12)], 26, cols=WIDENING, kind="auto"),
    "second_full": columns([row(1, 12), row(25, 30), row(85, 6)], 41),
    "second_auto": columns([row(1, 12), row(25, 30), row(85, 6)], 41, kind="auto"),
    "second_fixed": columns([row(1, 12), row(25, 30), row(85, 6)], 41, kind="fixed"),
    "second_widening_auto": columns([row(1, 12), row(25, 30), row(85, 6)], 41, cols=WIDENING, kind="auto"),
    "columns_auto_split": columns([row(1, 36), row(73, 6)], 26, kind="auto"),
    "three_first": columns([row(1, 12), row(25, 6)], 3, cols=THREE, width=1300),
    "three_two": columns([row(1, 12), row(25, 12), row(49, 12)], 26, cols=THREE, width=1300),
    "three_through": columns([row(1 + 24 * k, 12) for k in range(4)], 26, cols=THREE, width=1300),
    "three_last": columns([row(1, 12), row(25, 6)], 75, cols=THREE, width=1300),
    "three_auto": columns([row(1 + 24 * k, 12) for k in range(4)], 26, cols=THREE, kind="auto"),
    "three_fixed": columns([row(1 + 24 * k, 12) for k in range(4)], 26, cols=THREE, kind="fixed", width=1300),
    "wide_first": columns([row(1, 12), row(25, 6)], 3),
    "wide_first_pct": columns([row(1, 12), row(25, 6)], 3, kind="full_pct"),
    "nested": beside([Row([Outer([words(1, 6), Inner([Row([Cell([words(7, 9)])]), Row([Cell([words(16, 9)])])],
                                                    widths=(3800,)), words(25, 6)]), Cell([words(31, 24)])])]),
    "cell_drawing": beside([Row([Cell([words(1, 18, lead=drawing(40, 45, 0, 0))]), Cell([words(19, 18)])]),
                            row(37, 6)]),
}


def document(name: str, mode: str) -> bytes:
    """A case's document: :func:`rs.package`'s, its tables' widths stated as the
    case's kind and its section's columns the case's."""
    case, cols, kind = CASES[name]
    width, _, cell = KINDS[kind]
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(rs.package(case, mode))) as source, zipfile.ZipFile(out, "w") as archive:
        for part in source.infolist():
            data = source.read(part)
            if part.filename == "word/document.xml":
                text = data.decode().replace('<w:tblW w:w="0" w:type="auto"/>', width)
                if cell is not None:
                    text = re.sub(r"<w:tcW [^>]*/>", cell, text)
                data = text.replace("</w:sectPr>", f"{cols}</w:sectPr>").encode()
            archive.writestr(part, data)
    return out.getvalue()


def freeze(observed: dict) -> int:
    FROZEN.mkdir(parents=True, exist_ok=True)
    for old in FROZEN.glob("*.docx"):
        old.unlink()
    for name in CASES:
        first = observed["cases"][f"{name}-{MODES[0]}"]["marks"]
        for mode in MODES:
            if mode == MODES[0] or not rs.same_marks(observed["cases"][f"{name}-{mode}"]["marks"], first):
                (FROZEN / f"{name}-{mode}.docx").write_bytes(document(name, mode))
    print("froze", FROZEN)
    return 0


def main() -> int:
    args = sys.argv[1:]
    if "--freeze" in args:
        return freeze(json.loads(OBSERVATIONS.read_text()))
    observed: dict = {
        "_about": "Where Word breaks and puts the text of a table laid out in another room than its column: per case "
                  "and compatibility mode, the pages, each mark Word drew [mark, page, left, top] in pt from the "
                  "page's top-left (F: filler, W: a word of a wrapped cell paragraph) and each thin horizontal rule "
                  "[page, top, left, right] in pt. Regenerate with "
                  "crates/ooxml-oracle/word/probes/room_table_probe.py.",
        "cases": {},
    }
    if OBSERVATIONS.exists() and args:
        observed = json.loads(OBSERVATIONS.read_text())
    with oracle.session(locale="en_US") as word:
        observed["word"] = "Word for Mac, en_US"
        for name in CASES:
            if args and name not in args:
                continue
            for mode in MODES:
                key = f"{name}-{mode}"
                result = word.export_pdf(document(name, mode), name=f"roomtable-{key}")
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
