#!/usr/bin/env python3
"""What Excel for Mac (en_US) writes when a sheet's panes are frozen (Phase 4 ph4-xf, D3, 2026-12-09).

xlsx_format's ``freeze`` names the first cell not frozen (``A2``, ``B2``, ``C4``).  0.1 wrote the
pane and a selection in each pane it made, the active cell of the last one the freeze cell.  The
question (D3): which cell is active after Excel freezes, and what selections it writes.

A made-up workbook of one sheet ``F`` (a few values, no ``sheetViews``) is opened by Excel, its
panes frozen through Excel's own commands, and saved; each saved sheet's ``sheetView`` is kept:

* ``freeze``: the cell selected, then View > Freeze Panes (frozen above and left of it), as a
  person freezes at a cell;
* ``split``: the window split after some rows and columns and frozen, the active cell left where
  the workbook had it (A1; or D5 selected first), as View > Freeze Top Row does;
* ``unfreeze``: frozen at C4, then Unfreeze Panes;
* ``given``: a sheet already frozen as xlsx_format writes it (0.1's form), opened and saved.

    caffeinate -d -i -u python3 crates/ooxml-oracle/excel/probes/layout_probe.py

writes crates/ooxml-oracle/excel/observations/layout-excel.json.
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

OUT = HERE.parent / "observations" / "layout-excel.json"
LOCALE = "en_US"
STYLES = (DECL + f'<styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>'
          '<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/>'
          '</fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>'
          '<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>'
          '<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>'
          '<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>')
DATA = ('<sheetData>' + "".join(
    f'<row r="{r}">' + "".join(f'<c r="{c}{r}"><v>{r * 10 + n}</v></c>' for n, c in enumerate("ABCDE")) + "</row>"
    for r in range(1, 7)) + "</sheetData>")
#: 0.1's freeze at C4 (xlsx_format's form).
GIVEN_VIEW = ('<sheetViews><sheetView workbookViewId="0"><pane xSplit="2" ySplit="3" topLeftCell="C4" '
              'activePane="bottomRight" state="frozen"/><selection pane="topRight" activeCell="C1" sqref="C1"/>'
              '<selection pane="bottomLeft" activeCell="A4" sqref="A4"/>'
              '<selection pane="bottomRight" activeCell="C4" sqref="C4"/></sheetView></sheetViews>')

#: name -> steps (kind|sheet|argument|).
CASES = {
    "freeze_A2": ["freeze|F|A2|"],
    "freeze_B1": ["freeze|F|B1|"],
    "freeze_B2": ["freeze|F|B2|"],
    "freeze_C4": ["freeze|F|C4|"],
    "split_rows_1_at_A1": ["split|F|1,0|"],
    "split_columns_1_at_A1": ["split|F|0,1|"],
    "split_3_2_at_A1": ["split|F|3,2|"],
    "split_rows_1_at_D5": ["select|F|D5|", "split|F|1,0|"],
    "split_3_2_at_D5": ["select|F|D5|", "split|F|3,2|"],
    "unfreeze_after_C4": ["freeze|F|C4|", "unfreeze|F||"],
}


def sheet(view: str = "") -> str:
    return (DECL + f'<worksheet xmlns="{MAIN}"><dimension ref="A1:E6"/>{view}{DATA}</worksheet>')


def views(path: Path) -> str | None:
    with zipfile.ZipFile(path) as archive:
        text = archive.read("xl/worksheets/sheet1.xml").decode("utf-8")
    found = re.search(r"<sheetViews>.*?</sheetViews>", text, re.S)
    return found.group(0) if found else None


def main() -> int:
    observed: dict = {
        "what": "a sheet's frozen panes and selections as Excel writes them after its own freeze commands "
                "(ph4-xf, D3)",
        "excel": oracle_version(),
        "locale": LOCALE,
        "input_view": None,
        "cases": {},
    }
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        data = package(sheet(), STYLES)
        for name, steps in CASES.items():
            got = excel.operate(data, steps, name=f"layout-{name}", script=oracle.VIEW_SCRIPT)
            entry: dict = {"steps": steps, "outcome": got.outcome, "detail": got.detail}
            if got.ok and got.saved is not None:
                entry["sheetViews"] = views(got.saved)
            observed["cases"][name] = entry
            print(name, got.outcome, entry.get("sheetViews"), flush=True)
        got = excel.resave(package(sheet(GIVEN_VIEW), STYLES), name="layout-given")
        entry = {"given": GIVEN_VIEW, "outcome": got.outcome, "detail": got.detail}
        if got.ok and got.saved is not None:
            entry["sheetViews"] = views(got.saved)
        observed["cases"]["given_C4"] = entry
        print("given_C4", got.outcome, entry.get("sheetViews"), flush=True)
    OUT.write_text(json.dumps(observed, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print("wrote", OUT)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
