#!/usr/bin/env python3
"""What Excel lets be written on a protected sheet (E5-1c), under en_US: one cell written
(Excel's AppleScript ``value``, as typed) or cleared per run, on made-up sheets.

* **Which cells are locked.**  Sheet ``D`` protected with Excel's defaults (``sheet="1"
  objects="1" scenarios="1"``); its cells' formats (``cellXfs``): 0 none, 1 ``protection
  locked="0"`` with ``applyProtection``, 2 the same without it, 3 none but based on a cell
  style (``xfId``) whose format is unlocked, 4 ``protection locked="1"``.  A1 (format 0,
  holds 1), B1 (1, holds 2), C1 (2), D1 (3), G1 (4); column E unlocked (``col style=1``):
  E1 holds no cell, E2 is a cell of format 0; row 10 unlocked (``customFormat="1" s="1"``):
  A10 holds no cell; row 11 has ``s="1"`` without ``customFormat``: A11 holds no cell.
  Each is written with text; B1 with a formula; A1 and B1 cleared.
* **The protection's switch.**  ``sheet="true"``, ``sheet="0"``, no ``sheet`` attribute,
  and ``sheet="1"`` with every "allow" option set: A1 and B1 written.

For each run: the outcome (``ok``: Excel saved; ``refused``: an alert refused the step,
its text; ``error``: the object model refused it), and, when saved, the cell's value
then and whether ``sheetProtection`` was kept.

    python crates/ooxml-oracle/excel/probes/protection_probe.py

writes crates/ooxml-oracle/excel/observations/protection-excel.json.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402
from set_cells_probe import X, package, saved_parts  # noqa: E402

OUT = HERE.parent / "observations" / "protection-excel.json"
LOCALE = "en_US"

#: The cell formats: (what it is, the xf).
XFS = (
    ("none", '<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>'),
    ("unlocked, applyProtection", '<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" '
                                  'applyProtection="1"><protection locked="0"/></xf>'),
    ("unlocked, no applyProtection", '<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0">'
                                     '<protection locked="0"/></xf>'),
    ("none, its cell style unlocked", '<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="1"/>'),
    ("locked=1", '<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyProtection="1">'
                 '<protection locked="1"/></xf>'),
)

#: The protection elements: (what it is, the element).
PROTECTIONS = (
    ("default", '<sheetProtection sheet="1" objects="1" scenarios="1"/>'),
    ("sheet=true", '<sheetProtection sheet="true" objects="1" scenarios="1"/>'),
    ("sheet=0", '<sheetProtection sheet="0" objects="1" scenarios="1"/>'),
    ("no sheet attribute", '<sheetProtection objects="1" scenarios="1"/>'),
    ("every option allowed", '<sheetProtection sheet="1" objects="0" scenarios="0" formatCells="0" '
                             'formatColumns="0" formatRows="0" insertColumns="0" insertRows="0" '
                             'insertHyperlinks="0" deleteColumns="0" deleteRows="0" selectLockedCells="0" '
                             'sort="0" autoFilter="0" pivotTables="0" selectUnlockedCells="0"/>'),
)

#: The runs on the default protection: (cell, step kind, text), and on the others.
DEFAULT_RUNS = (
    ("A1", "text", "x"), ("B1", "text", "x"), ("C1", "text", "x"), ("D1", "text", "x"),
    ("G1", "text", "x"), ("E1", "text", "x"), ("E2", "text", "x"), ("A10", "text", "x"),
    ("A11", "text", "x"), ("B1", "text", "=1+1"), ("A1", "clear", None), ("B1", "clear", None),
)
OTHER_RUNS = (("A1", "text", "x"), ("B1", "text", "x"))


def styles() -> str:
    return ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
            '<fonts count="1"><font><sz val="12"/><color theme="1"/><name val="Calibri"/>'
            '<family val="2"/><scheme val="minor"/></font></fonts>'
            '<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill '
            'patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/>'
            '<bottom/><diagonal/></border></borders><cellStyleXfs count="2"><xf numFmtId="0" fontId="0" '
            'fillId="0" borderId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" '
            'applyProtection="1"><protection locked="0"/></xf></cellStyleXfs>'
            f'<cellXfs count="{len(XFS)}">{"".join(x for _, x in XFS)}</cellXfs>'
            '<cellStyles count="2"><cellStyle name="Normal" xfId="0" builtinId="0"/>'
            '<cellStyle name="Open" xfId="1"/></cellStyles></styleSheet>')


def book(protection: str) -> bytes:
    rows = ('<row r="1"><c r="A1"><v>1</v></c><c r="B1" s="1"><v>2</v></c><c r="C1" s="2"/>'
            '<c r="D1" s="3"/><c r="G1" s="4"/></row>'
            '<row r="2"><c r="E2"/></row>'
            '<row r="10" s="1" customFormat="1"/>'
            '<row r="11" s="1"/>')
    sheet = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
             '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
             '<cols><col min="5" max="5" width="10" style="1" customWidth="1"/></cols>'
             f'<sheetData>{rows}</sheetData>{protection}</worksheet>')
    return package(sheet, styles())


def cell_of(path: Path, address: str) -> dict:
    parts = saved_parts(path)
    sheet = parts["xl/worksheets/sheet1.xml"]
    out: dict = {"protection_kept": sheet.find(X + "sheetProtection") is not None}
    for c in sheet.iter(X + "c"):
        if c.get("r") == address:
            v, f = c.find(X + "v"), c.find(X + "f")
            out.update({"t": c.get("t"), "v": v.text if v is not None else None,
                        "f": f.text if f is not None else None})
            break
    else:
        out["cell"] = None
    return out


def main() -> int:
    observed: dict = {
        "_about": (
            "What Excel for Mac (en_US) lets be written on a protected sheet (E5-1c): each run one cell "
            "written with text (AppleScript value, as typed) or cleared on a made-up sheet; the outcome and the "
            "cell after the save. Formats: " + "; ".join(f"{n} {d}" for n, (d, _) in enumerate(XFS))
            + ". A1 fmt 0 holds 1, B1 fmt 1 holds 2, C1 fmt 2, D1 fmt 3, G1 fmt 4; column E unlocked (E1 no cell, "
            "E2 a cell of fmt 0); row 10 customFormat s=1 (A10 no cell); row 11 s=1 without customFormat. "
            "Regenerate with python crates/ooxml-oracle/excel/probes/protection_probe.py."),
        "excel": oracle_version(),
        "locale": LOCALE,
    }
    runs = []
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        for label, element in PROTECTIONS:
            data = book(element)
            for cell, kind, text in (DEFAULT_RUNS if label == "default" else OTHER_RUNS):
                step = f"{kind}|D|{cell}" + (f"|{text}" if text is not None else "")
                got = excel.operate(data, [step], name="protection", script=oracle.WRITE_SCRIPT)
                one = {"protection": label, "cell": cell, "step": kind if text is None else f"{kind} {text}",
                       "outcome": got.outcome}
                if got.detail:
                    one["detail"] = got.detail[:200]
                if got.ok and got.saved is not None:
                    one["after"] = cell_of(got.saved, cell)
                runs.append(one)
                print(json.dumps(one), flush=True)
    observed["runs"] = runs
    inner = ",\n  ".join(json.dumps(r, ensure_ascii=False) for r in runs)
    head = ",\n".join(f" {json.dumps(k)}: {json.dumps(v, ensure_ascii=False)}" for k, v in observed.items()
                      if k != "runs")
    OUT.write_text("{\n" + head + f',\n "runs": [\n  {inner}\n ]\n}}\n', encoding="utf-8")
    print(f"wrote {OUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
