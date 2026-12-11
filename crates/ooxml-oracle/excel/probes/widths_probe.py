#!/usr/bin/env python3
"""Column widths as Excel for Mac (en_US) stores and reads them (round 61, r61-close4).

describe gives a column's width in characters and xlsx_format takes one; both convert with the
widest digit of the workbook's default font (the Normal style's).  The question: which digit
width and which rounding Excel uses, per default font.  For each default font (the workbook's
font 0, the Normal style's), a made-up workbook of one sheet ``F``:

* columns A:M stored with the widths of :data:`STORED` (``customWidth="1"``): what Excel's
  object model reads back (``column width``, and ``width`` in points);
* columns N:U given the widths of :data:`GIVEN` through the object model: what Excel stores;
* columns W:X untouched, and the sheet's ``standard width``: the default width, with the
  sheet's ``sheetFormatPr`` as :data:`DEFAULTS` gives it (none, one without a width,
  ``baseColWidth="8"``, ``defaultColWidth``), and the ``sheetFormatPr`` Excel saves.

    caffeinate -d -i -u python3 crates/ooxml-oracle/excel/probes/widths_probe.py

writes crates/ooxml-oracle/excel/observations/widths-excel.json.
"""

from __future__ import annotations

import json
import re
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from format_probe import DECL, MAIN, package  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "widths-excel.json"
LOCALE = "en_US"
#: The default fonts measured: name, size.
FONTS = [("Calibri", 11), ("Aptos", 11), ("Arial", 10), ("Calibri", 14), ("Times New Roman", 12)]
#: Widths stored in columns A:M.
STORED = [9.140625, 9.33, 12.7109375, 8.43, 8.5, 10.0, 12.83203125, 0.5, 1.5, 2.0, 15.5, 20.7109375, 50.7109375]
#: Widths given through the object model to columns N:U.
GIVEN = [8.43, 10.0, 15.0, 20.5, 50.0, 1.0, 0.5, 2.5]
#: The sheet's sheetFormatPr per default case.
DEFAULTS = {
    "none": "",
    "row_height_only": '<sheetFormatPr defaultRowHeight="15"/>',
    "base8": '<sheetFormatPr baseColWidth="8" defaultRowHeight="15"/>',
    "default12": '<sheetFormatPr defaultColWidth="12.7109375" defaultRowHeight="15"/>',
}
LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"


def styles(name: str, size: int) -> str:
    return (DECL + f'<styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="{size}"/><name val="{name}"/>'
            '</font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill>'
            '<patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/>'
            '<bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0"'
            ' borderId="0"/></cellStyleXfs><cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"'
            ' xfId="0"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/>'
            '</cellStyles></styleSheet>')


def sheet(format_pr: str, stored: bool) -> str:
    cols = ""
    if stored:
        cols = "<cols>" + "".join(f'<col min="{n}" max="{n}" width="{w!r}" customWidth="1"/>'
                                  for n, w in enumerate(STORED, start=1)) + "</cols>"
    return (DECL + f'<worksheet xmlns="{MAIN}"><dimension ref="A1"/>{format_pr}{cols}'
            '<sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData></worksheet>')


def saved_layout(path: Path) -> dict:
    with zipfile.ZipFile(path) as archive:
        text = archive.read("xl/worksheets/sheet1.xml").decode("utf-8")
    format_pr = re.search(r"<sheetFormatPr[^>]*/>", text)
    cols = {}
    for col in re.findall(r"<col [^>]*/>", text):
        attrs = dict(re.findall(r'(\w+)="([^"]*)"', col))
        for n in range(int(attrs["min"]), int(attrs["max"]) + 1):
            cols[LETTERS[n - 1]] = {k: v for k, v in attrs.items() if k not in ("min", "max")}
    return {"sheetFormatPr": format_pr.group(0) if format_pr else None, "cols": cols}


def number(text: str) -> float:
    """A number as the script wrote it: osascript makes text of it in the Mac's own region, which
    may write a decimal comma (Excel's own reading is en_US)."""
    return float(text.replace(",", "."))


def read_back(path: Path) -> dict:
    out: dict = {}
    for line in path.read_text().splitlines():
        parts = line.split("\t")
        if parts[0] == "standard":
            out["standard"] = number(parts[1])
        elif len(parts) == 3:
            out[LETTERS[int(parts[0]) - 1]] = {"column_width": number(parts[1]), "points": number(parts[2])}
    return out


def dumped(value, depth: int = 0) -> str:
    """``value`` as JSON, a level a line down to a font's cases, each case's parts on one line."""
    if depth >= 4 or not isinstance(value, dict):
        return json.dumps(value, ensure_ascii=False)
    pad = " " * (depth + 1)
    inner = ",\n".join(f"{pad}{json.dumps(k)}: {dumped(v, depth + 1)}" for k, v in value.items())
    return "{\n" + inner + "\n" + " " * depth + "}"


def main() -> int:
    observed: dict = {
        "what": "column widths per default font: the object model's column width (characters) and width "
                "(points) read back for stored widths, the stored width Excel writes for a column width "
                "given through the object model, and the default width (r61-close4)",
        "excel": oracle_version(),
        "locale": LOCALE,
        "stored": dict(zip(LETTERS, STORED)),
        "given": dict(zip(LETTERS[13:], GIVEN)),
        "fonts": {},
    }
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        for name, size in FONTS:
            font_key = f"{name} {size}"
            entry: dict = {}
            for case, format_pr in DEFAULTS.items():
                main_case = case == "none"
                label = f"widths-{name.replace(' ', '_')}-{size}-{case}"
                shown = oracle.ORACLE_DIR / f"{label}-read.txt"
                steps = ([f"set|F|{LETTERS[13 + i]}|{w!r}" for i, w in enumerate(GIVEN)] if main_case else [])
                steps.append(f"read|F|A:X|{shown}")
                got = excel.operate(package(sheet(format_pr, main_case), styles(name, size)), steps,
                                    name=label, script=oracle.WIDTHS_SCRIPT)
                result: dict = {"sheetFormatPr_given": format_pr or None, "outcome": got.outcome,
                                "detail": got.detail}
                if got.ok and got.saved is not None:
                    result["saved"] = saved_layout(got.saved)
                if shown.exists():
                    result["read"] = read_back(shown)
                entry[case] = result
                print(font_key, case, got.outcome, flush=True)
            observed["fonts"][font_key] = entry
    OUT.write_text(dumped(observed) + "\n", encoding="utf-8")
    print("wrote", OUT)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
