#!/usr/bin/env python3
"""Which table names Excel for Mac (en_US) takes, and what it does with a file whose table has
one it would not give (round 61, r61-close3; #786 found Excel repairing a table named ``T2``).

A made-up sheet ``Stock`` (Item, Qty; two rows) holds the table ``Orders`` over A1:B3. For each
name:

* **rename**: Excel gives the table the name through its object model (``display name``, as
  the Table Name box does; scripts/excel_sheets.applescript ``rename_table``) and saves: ``ok``
  with the name it saved, or the error it refused the name with;
* **file**: the same workbook with the table already named so in the file (``name`` and
  ``displayName``), opened and saved by Excel: ``ok`` with the name it kept, or ``repair``.

The names: ones that read as a cell (``T2``, ``A1``, lower case, ``$A$1``, ``XFD1048576``),
past the grid (``XFE1``, ``A1048577``), R1C1 forms (``R1C1``, ``R1``, ``C1``, ``R``, ``C``,
``RC``, ``R1C``), letters only (``AB``, ``XFD``), and safe ones (``Table1``, ``T2_``,
``_T2``, ``T2x``, ``Q3.sales``).

    caffeinate -d -i -u python3 crates/ooxml-oracle/excel/probes/table_name_probe.py

writes crates/ooxml-oracle/excel/observations/table-names-excel.json.
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "table-names-excel.json"
LOCALE = "en_US"
HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
SML = "application/vnd.openxmlformats-officedocument.spreadsheetml."
NAMES = ("T2", "A1", "a1", "$A$1", "XFD1048576", "XFE1", "A1048577", "R1C1", "R1", "C1", "R", "C", "RC",
         "R1C", "AB", "XFD", "Table1", "T2_", "_T2", "T2x", "Q3.sales")


def book(name: str) -> bytes:
    """The workbook with the table over A1:B3 named ``name``."""
    cells = ('<row r="1"><c r="A1" t="inlineStr"><is><t>Item</t></is></c><c r="B1" t="inlineStr"><is><t>Qty</t>'
             '</is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>Lamp</t></is></c><c r="B2"><v>3</v></c>'
             '</row><row r="3"><c r="A3" t="inlineStr"><is><t>Desk</t></is></c><c r="B3"><v>12</v></c></row>')
    parts = {
        "[Content_Types].xml": (
            f'{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            f'<Override PartName="/xl/workbook.xml" ContentType="{SML}sheet.main+xml"/>'
            f'<Override PartName="/xl/worksheets/sheet1.xml" ContentType="{SML}worksheet+xml"/>'
            f'<Override PartName="/xl/tables/table1.xml" ContentType="{SML}table+xml"/></Types>'),
        "_rels/.rels": (
            f'{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>'),
        "xl/workbook.xml": (
            f'{HEAD}<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets><sheet name="Stock" sheetId="1" r:id="rId1"/>'
            '</sheets></workbook>'),
        "xl/_rels/workbook.xml.rels": (
            f'{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>'),
        "xl/worksheets/sheet1.xml": (
            f'{HEAD}<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><sheetData>{cells}</sheetData>'
            '<tableParts count="1"><tablePart r:id="rId1"/></tableParts></worksheet>'),
        "xl/worksheets/_rels/sheet1.xml.rels": (
            f'{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{REL}/table" Target="../tables/table1.xml"/></Relationships>'),
        "xl/tables/table1.xml": (
            f'{HEAD}<table xmlns="{MAIN}" id="1" name="{name}" displayName="{name}" ref="A1:B3" '
            'totalsRowShown="0"><autoFilter ref="A1:B3"/><tableColumns count="2"><tableColumn id="1" name="Item"/>'
            '<tableColumn id="2" name="Qty"/></tableColumns><tableStyleInfo name="TableStyleMedium2" '
            'showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/></table>'),
    }
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for part, text in parts.items():
            archive.writestr(part, text)
    return out.getvalue()


def saved_name(path: Path) -> str | None:
    """The display name of the saved workbook's table."""
    with zipfile.ZipFile(path) as archive:
        tables = [n for n in archive.namelist() if re.fullmatch(r"xl/tables/table\d+\.xml", n)]
        if not tables:
            return None
        found = re.search(r'displayName="([^"]*)"', archive.read(tables[0]).decode("utf-8"))
    return found.group(1) if found else None


def entry(got: oracle.Outcome) -> dict:
    out: dict = {"outcome": got.outcome}
    if got.detail:
        # the AppleScript error's number only: its text is in the Mac's own language and names
        # the staged file
        found = re.match(r"error (-?\d+)", got.detail)
        out["detail"] = f"error {found.group(1)}: Excel refused the display name" if found else got.detail
    if got.ok and got.saved is not None:
        out["saved_name"] = saved_name(got.saved)
    return out


def main() -> int:
    cases: dict = {}
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        for name in NAMES:
            safe = re.sub(r"[^A-Za-z0-9]", "_", name)
            renamed = excel.operate(book("Orders"), [f"rename_table|Stock|Orders|{name}"],
                                    name=f"tablename-rename-{safe}", script=oracle.SHEETS_SCRIPT)
            filed = excel.resave(book(name), name=f"tablename-file-{safe}", preflight=False)
            cases[name] = {"rename": entry(renamed), "file": entry(filed)}
            print(name, json.dumps(cases[name]), flush=True)
    OUT.write_text(json.dumps({
        "probe": "excel/probes/table_name_probe.py (round 61, r61-close3)",
        "excel": oracle_version(), "locale": LOCALE, "cases": cases,
    }, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print("wrote", OUT)
    return 0


if __name__ == "__main__":
    sys.exit(main())
