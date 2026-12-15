#!/usr/bin/env python3
"""Measure how Word reads a measure written as a decimal number without a unit (lane p5-w1,
probe D1): ``w:gridCol w:w="4514.5"``, ``w:tblCellMar/w:left w:w="100.0"``,
``w:ind w:hanging="0.9999999999999964"``, ``w:sz w:val="21.0"`` -- what some exporters write
where the schema asks for an integer.  Lane p5-w1's page-count study found that the layout
read such values as absent (a table's columns at no width, a two-column section's columns
at none), so documents laid out pages longer than Word's.

Each case is one made-up document (``cases/wf_cases.py``'s page and styles) written several
times: with the decimal value, and twins with the integer below it (``trunc``), the integer
nearest above it (``up``) and, where it means something, the attribute left out
(``absent``).  Word -- through ``oracle.py``'s machine-wide lock, started in ``en_US`` --
exports each to PDF; every character's box on every page is read off the PDF (pypdfium2).
The decimal document's boxes are compared with each twin's: the twin they equal (to
0.01 pt) is how Word read the value.  A case whose twins draw alike is inconclusive and
says so.  Each case accumulates the one-twip difference where it can (thirty paragraphs of
space before, six grid columns, twenty rows), so the twins draw apart by more than the
PDF's rounding.

    python crates/ooxml-oracle/word/probes/decimal_measures_probe.py
    # writes crates/ooxml-oracle/word/observations/decimal-measures-word.json
    python crates/ooxml-oracle/word/probes/decimal_measures_probe.py --freeze
    # writes each case's decimal, trunc and absent documents (no Word) to
    # crates/ooxml-oracle/tests/data/word-probes/decimal_measures_probe/, which the layout's
    # test (tests/integration/word_observed/decimal.rs) lays out

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import io
import json
import math
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import wf_cases as wf  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "decimal-measures-word.json"
TIGHT = '<w:spacing w:before="0" w:after="0" w:line="240" w:lineRule="auto"/>'
LINES = 30
#: Within this, in points, two characters' boxes are drawn alike.
SAME = 0.01


def lines(ppr: str, count: int = LINES) -> str:
    return "".join(wf.para(f"Line {k:02d} of the case", ppr) for k in range(1, count + 1))


def grid_table(grid: str, *, tblpr: str = "", trpr: str = "", rows: int = 1, cells: int = 6,
               tblw: str = '<w:tblW w:w="0" w:type="auto"/>') -> str:
    body = "".join(
        f"<w:tr><w:trPr>{trpr}</w:trPr>"
        + "".join(f'<w:tc><w:tcPr/>{wf.para(f"R{r}C{c}", TIGHT)}</w:tc>' for c in range(1, cells + 1))
        + "</w:tr>"
        for r in range(1, rows + 1))
    return (f'<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/>{tblw}{tblpr}'
            f'<w:tblLook w:val="04A0"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>{body}</w:tbl>{wf.para("")}')


def fixed(tblpr: str = "") -> str:
    return '<w:tblLayout w:type="fixed"/>' + tblpr


def cols(n: int, value: str | None) -> str:
    width = f' w:w="{value}"' if value is not None else ""
    return "".join(f"<w:gridCol{width}/>" for _ in range(n))


#: Each case: the decimal written, and how its document is made of a value (``None``: the
#: attribute left out), with the section's extra properties where the case is the section's.
CASES: dict[str, dict] = {
    "gridCol": {"value": "1000.6", "body": lambda v: grid_table(cols(6, v), tblpr=fixed())},
    "gridCol_half": {"value": "1000.5", "body": lambda v: grid_table(cols(6, v), tblpr=fixed())},
    "tblInd": {"value": "360.6", "body": lambda v: grid_table(
        cols(3, "2000"), cells=3,
        tblpr=fixed("" if v is None else f'<w:tblInd w:w="{v}" w:type="dxa"/>'))},
    "tblInd_negative": {"value": "-360.6", "body": lambda v: grid_table(
        cols(3, "2000"), cells=3,
        tblpr=fixed("" if v is None else f'<w:tblInd w:w="{v}" w:type="dxa"/>'))},
    "tblW_right": {"value": "5000.6", "body": lambda v: grid_table(
        cols(2, "2500"), cells=2, tblpr='<w:jc w:val="right"/>',
        tblw="" if v is None else f'<w:tblW w:w="{v}" w:type="dxa"/>')},
    "tblCellMar_left": {"value": "100.6", "body": lambda v: grid_table(
        cols(3, "2000"), cells=3, rows=3,
        tblpr=fixed("" if v is None else f'<w:tblCellMar><w:left w:w="{v}" w:type="dxa"/></w:tblCellMar>'))},
    "tblCellMar_top": {"value": "100.6", "body": lambda v: grid_table(
        cols(3, "2000"), cells=3, rows=20,
        tblpr=fixed("" if v is None else f'<w:tblCellMar><w:top w:w="{v}" w:type="dxa"/></w:tblCellMar>'))},
    "trHeight": {"value": "500.6", "body": lambda v: grid_table(
        cols(3, "2000"), cells=3, rows=20, tblpr=fixed(),
        trpr="" if v is None else f'<w:trHeight w:val="{v}"/>')},
    "ind_left": {"value": "720.6", "body": lambda v: lines(
        TIGHT + ("" if v is None else f'<w:ind w:left="{v}"/>'), 3)},
    "ind_left_negative": {"value": "-720.6", "body": lambda v: lines(
        TIGHT + ("" if v is None else f'<w:ind w:left="{v}"/>'), 3)},
    "ind_hanging": {"value": "360.6", "body": lambda v: wf.para(
        "Hanging " * 40, TIGHT + ('<w:ind w:left="1440"/>' if v is None
                                  else f'<w:ind w:left="1440" w:hanging="{v}"/>'))},
    "ind_hanging_tiny": {"value": "0.9999999999999964", "body": lambda v: wf.para(
        "Hanging " * 40, TIGHT + ('<w:ind w:left="1440"/>' if v is None
                                  else f'<w:ind w:left="1440" w:hanging="{v}"/>'))},
    "ind_firstLine": {"value": "360.6", "body": lambda v: wf.para(
        "First " * 40, TIGHT + ("" if v is None else f'<w:ind w:firstLine="{v}"/>'))},
    "spacing_before": {"value": "100.6", "body": lambda v: lines(
        '<w:spacing w:after="0" w:line="240" w:lineRule="auto"'
        + ("" if v is None else f' w:before="{v}"') + "/>")},
    "spacing_after": {"value": "100.6", "body": lambda v: lines(
        '<w:spacing w:before="0" w:line="240" w:lineRule="auto"'
        + ("" if v is None else f' w:after="{v}"') + "/>")},
    "spacing_line_exact": {"value": "300.6", "body": lambda v: lines(
        '<w:spacing w:before="0" w:after="0"'
        + ("" if v is None else f' w:line="{v}" w:lineRule="exact"') + "/>")},
    "spacing_line_auto": {"value": "276.6", "body": lambda v: lines(
        '<w:spacing w:before="0" w:after="0"'
        + ("" if v is None else f' w:line="{v}" w:lineRule="auto"') + "/>")},
    "sz": {"value": "21.6", "body": lambda v: wf.para(
        "Size " * 30, TIGHT, "" if v is None else f'<w:sz w:val="{v}"/><w:szCs w:val="{v}"/>')},
    "sz_whole": {"value": "21.0", "body": lambda v: wf.para(
        "Size " * 30, TIGHT, "" if v is None else f'<w:sz w:val="{v}"/><w:szCs w:val="{v}"/>')},
    "cols": {"value": "3000.6", "section": lambda v: (
        '<w:cols w:num="2" w:equalWidth="0">'
        + ("<w:col/><w:col/>" if v is None else f'<w:col w:w="{v}" w:space="{v}"/><w:col w:w="{v}"/>')
        + "</w:cols>"),
        "body": lambda v: wf.para("Left column", TIGHT)
        + '<w:p><w:r><w:br w:type="column"/></w:r><w:r><w:t>Right column</w:t></w:r></w:p>'},
}


def twins(value: str) -> dict[str, str | None]:
    """The decimal and its integer twins: below (``trunc``, toward zero), the next one away
    from zero (``up``), and left out."""
    number = float(value)
    toward = math.trunc(number)
    away = toward + (1 if number > 0 else -1) if number != toward else toward
    out = {"decimal": value, "trunc": str(toward), "up": str(away), "absent": None}
    if away == toward:
        del out["up"]
    if number < 0 and number != toward:
        # a universal measure's negative number is read with its fraction positive
        # (-2.3pt is -2 + 0.3 points: strict-sizes-word.json): the integer that reading gives
        out["fraction_positive"] = str(math.trunc(toward + (number - toward + 1) % 1))
    return out


def document(case: dict, value: str | None) -> bytes:
    data = wf.package(case["body"](value))
    if "section" not in case:
        return data
    source = zipfile.ZipFile(io.BytesIO(data))
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as out:
        for info in source.infolist():
            part = source.read(info.filename)
            if info.filename == "word/document.xml":
                part = part.replace(
                    b'w:gutter="0"/>', b'w:gutter="0"/>' + case["section"](value).encode())
            out.writestr(info, part)
    return buffer.getvalue()


def boxes(pdf: Path) -> list[list[tuple[str, float, float, float, float]]]:
    """Every character not white space on every page: what it is and its box in pt (left,
    bottom, right, top)."""
    import pypdfium2

    document = pypdfium2.PdfDocument(str(pdf))
    pages = []
    try:
        for page in document:
            text = page.get_textpage()
            chars = []
            for index in range(text.count_chars()):
                ch = text.get_text_range(index, 1)
                if not ch.strip():
                    continue
                left, bottom, right, top = text.get_charbox(index)
                chars.append((ch, round(left, 3), round(bottom, 3), round(right, 3), round(top, 3)))
            pages.append(chars)
    finally:
        document.close()
    return pages


def alike(a, b) -> bool:
    return len(a) == len(b) and all(
        len(p) == len(q) and all(x[0] == y[0] and all(abs(u - w) <= SAME for u, w in zip(x[1:], y[1:]))
                                 for x, y in zip(p, q))
        for p, q in zip(a, b))


def summary(drawn) -> dict:
    """What a reader checks a layout against: pages, and the last character's box."""
    last = drawn[-1][-1] if drawn and drawn[-1] else None
    return {"pages": len(drawn), "last": list(last) if last else None}


#: Where ``--freeze`` writes the documents the layout's test reads.
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "decimal_measures_probe"


def freeze() -> int:
    FROZEN.mkdir(parents=True, exist_ok=True)
    for name, case in CASES.items():
        for twin, value in twins(case["value"]).items():
            if twin in ("decimal", "trunc", "absent"):
                (FROZEN / f"{name}-{twin}.docx").write_bytes(document(case, value))
    print("froze", FROZEN)
    return 0


def main() -> int:
    if "--freeze" in sys.argv[1:]:
        return freeze()
    observed: dict = {
        "_about": "How Word reads a measure written as a decimal number without a unit: per case, the "
                  "decimal written, the twins (trunc: the integer toward zero; up: the next away from zero; "
                  "fraction_positive, for a negative number: its fraction read as positive; absent: the "
                  "attribute left out), which twins Word's PDF of the decimal document draws "
                  "alike (every character's box to 0.01 pt), and each document's pages and last character's "
                  "box [char, left, bottom, right, top] in pt. Regenerate with "
                  "crates/ooxml-oracle/word/probes/decimal_measures_probe.py.",
        "cases": {},
    }
    with oracle.session(locale="en_US") as word:
        observed["word"] = "Word for Mac, en_US"
        for name, case in CASES.items():
            drawn = {}
            for twin, value in twins(case["value"]).items():
                result = word.export_pdf(document(case, value), name=f"decimal-{name}-{twin}")
                if not result:
                    print(name, twin, "failed:", result.outcome, result.detail, flush=True)
                    drawn = None
                    break
                drawn[twin] = boxes(result.path)
            if drawn is None:
                observed["cases"][name] = {"value": case["value"], "failed": True}
                continue
            matches = [t for t in drawn if t != "decimal" and alike(drawn["decimal"], drawn[t])]
            apart = [t for t in drawn if t != "decimal" and not alike(drawn[t], drawn["trunc"])]
            observed["cases"][name] = {
                "value": case["value"],
                "read_as": matches,
                "twins_apart_from_trunc": apart,
                "drawn": {t: summary(d) for t, d in drawn.items()},
            }
            print(name, case["value"], "->", matches, "(apart from trunc:", apart, ")", flush=True)
    OBSERVATIONS.write_text(wf.compact_json(observed) + "\n")
    print("wrote", OBSERVATIONS)
    return 0


if __name__ == "__main__":
    sys.exit(main())
