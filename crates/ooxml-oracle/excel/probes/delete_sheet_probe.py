#!/usr/bin/env python3
"""What Excel for Mac (en_US) writes into what refers to a sheet when the sheet is deleted, and
when it is cleared (Clear All on 1:1048576), E5-3b, 2026-12-09: a made-up workbook of sheets
Stock, Lists (a table Rates on it, a name local to it), Totals and Orders, whose Stock cells,
defined names, validation, conditional format and hyperlink refer to Lists in each form a
reference takes (a cell, a range, whole columns, runs of sheets ending at, starting at and
spanning Lists, a name local to it, a structured reference to its table, a string).  Recorded:
the outcome, and the saved package's formulas, defined names, rules and hyperlink by place,
and its part names.

    caffeinate -d -i -u python3 crates/ooxml-oracle/excel/probes/delete_sheet_probe.py

writes crates/ooxml-oracle/excel/observations/delete-sheet-excel.json.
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

OUT = HERE.parent / "observations" / "delete-sheet-excel.json"
LOCALE = "en_US"
SML = "application/vnd.openxmlformats-officedocument.spreadsheetml."
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
#: Stock's formulas, by cell: every form a reference to Lists takes.
FORMULAS = {
    "A1": "Lists!A1",
    "A2": "SUM(Lists!A1:A3)",
    "A3": "VLOOKUP(C10,Lists!$A$2:$B$5,2,FALSE)",
    "A4": "SUM(Stock:Lists!B2)",
    "A5": "SUM(Lists:Totals!B2)",
    "A6": "SUM(Stock:Totals!B2)",
    "A7": "Lists!Loc+1",
    "A8": "SUM(Rates[Tax])",
    "A9": "COUNTA(Lists!A:A)",
    "A10": "OFFSET(Lists!A1,1,1)",
    "A11": "INDIRECT(\"Lists!A1\")",
    "A12": "SUM(Lists!2:3)",
    "A13": "Rates2+Both",
}
NAMES = [
    ("Rates2", None, "Lists!$A$1:$A$3"),
    ("Both", None, "Lists!$B$2+Totals!$A$1"),
    ("Loc", "1", "Lists!$B$1"),
    ("Mine", "0", "Lists!$C$1"),
]


def _sheet(cells: str, extra: str = "") -> str:
    return f'{HEAD}<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><sheetData>{cells}</sheetData>{extra}</worksheet>'


def book(local_used: bool = True, clash: bool = False) -> bytes:
    """The workbook; without ``local_used``, Stock!A7 names no name local to Lists; with
    ``clash``, a workbook-level name Loc (Totals!$A$1) beside the one local to Lists."""
    formulas = FORMULAS if local_used else {**FORMULAS, "A7": "1+1"}
    stock_cells = "".join(f'<row r="{c[1:]}"><c r="{c}"><f>{f.replace(chr(34), "&quot;")}</f></c></row>'
                          for c, f in formulas.items())
    stock_extra = (
        '<conditionalFormatting sqref="D1"><cfRule type="expression" dxfId="0" priority="1">'
        '<formula>Lists!$A$1&gt;0</formula></cfRule></conditionalFormatting>'
        '<dataValidations count="1"><dataValidation type="list" allowBlank="1" sqref="C1">'
        '<formula1>Lists!$A$1:$A$3</formula1></dataValidation></dataValidations>'
        '<hyperlinks><hyperlink ref="E1" location="Lists!A1" display="go"/></hyperlinks>')
    lists_cells = ('<row r="1"><c r="A1" t="inlineStr"><is><t>Name</t></is></c><c r="B1" t="inlineStr">'
                   '<is><t>Tax</t></is></c></row><row r="2"><c r="A2"><v>1</v></c><c r="B2"><v>2</v></c></row>'
                   '<row r="3"><c r="A3"><v>3</v></c><c r="B3"><v>4</v></c></row>')
    names = "".join(f'<definedName name="{n}"{"" if l is None else f" localSheetId={chr(34)}{l}{chr(34)}"}>{t}</definedName>'
                    for n, l, t in NAMES + ([("Loc", None, "Totals!$A$1")] if clash else []))
    sheets = ["Stock", "Lists", "Totals", "Orders"]
    parts = {
        "[Content_Types].xml": (
            f'{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            f'<Override PartName="/xl/workbook.xml" ContentType="{SML}sheet.main+xml"/>'
            f'<Override PartName="/xl/styles.xml" ContentType="{SML}styles+xml"/>'
            f'<Override PartName="/xl/tables/table1.xml" ContentType="{SML}table+xml"/>'
            + "".join(f'<Override PartName="/xl/worksheets/sheet{i}.xml" ContentType="{SML}worksheet+xml"/>'
                      for i in range(1, 5)) + '</Types>'),
        "_rels/.rels": (
            f'{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>'),
        "xl/workbook.xml": (
            f'{HEAD}<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets>'
            + "".join(f'<sheet name="{n}" sheetId="{i}" r:id="rId{i}"/>' for i, n in enumerate(sheets, 1))
            + f'</sheets><definedNames>{names}</definedNames></workbook>'),
        "xl/_rels/workbook.xml.rels": (
            f'{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            + "".join(f'<Relationship Id="rId{i}" Type="{REL}/worksheet" Target="worksheets/sheet{i}.xml"/>'
                      for i in range(1, 5))
            + f'<Relationship Id="rId9" Type="{REL}/styles" Target="styles.xml"/></Relationships>'),
        "xl/styles.xml": (
            f'{HEAD}<styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="12"/><color theme="1"/>'
            '<name val="Calibri"/><family val="2"/><scheme val="minor"/></font></fonts><fills count="2"><fill>'
            '<patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>'
            '<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>'
            '<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>'
            '<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>'
            '<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>'
            '<dxfs count="1"><dxf><font><b/></font></dxf></dxfs></styleSheet>'),
        "xl/worksheets/sheet1.xml": _sheet(stock_cells, stock_extra),
        "xl/worksheets/sheet2.xml": _sheet(lists_cells, '<tableParts count="1"><tablePart r:id="rId1"/></tableParts>'),
        "xl/worksheets/_rels/sheet2.xml.rels": (
            f'{HEAD}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{REL}/table" Target="../tables/table1.xml"/></Relationships>'),
        "xl/tables/table1.xml": (
            f'{HEAD}<table xmlns="{MAIN}" id="1" name="Rates" displayName="Rates" ref="A1:B3">'
            '<autoFilter ref="A1:B3"/><tableColumns count="2"><tableColumn id="1" name="Name"/>'
            '<tableColumn id="2" name="Tax"/></tableColumns><tableStyleInfo name="TableStyleMedium2" '
            'showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/></table>'),
        "xl/worksheets/sheet3.xml": _sheet('<row r="1"><c r="A1"><v>7</v></c></row><row r="2"><c r="B2"><v>8</v></c></row>'),
        "xl/worksheets/sheet4.xml": _sheet(""),
    }
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in parts.items():
            archive.writestr(name, text)
    return out.getvalue()


def facts(data: bytes) -> dict:
    """The formulas of a saved package, by place, and its parts."""
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        names = sorted(archive.namelist())
        workbook = archive.read("xl/workbook.xml").decode()
        rels = archive.read("xl/_rels/workbook.xml.rels").decode()
        sheets = re.findall(r'<sheet [^>]*name="([^"]*)"[^>]*r:id="([^"]*)"', workbook)
        targets = dict(re.findall(r'Id="([^"]*)"[^>]*Target="([^"]*)"', rels)
                       + [(i, t) for t, i in re.findall(r'Target="([^"]*)"[^>]*Id="([^"]*)"', rels)])
        out: dict = {"parts": names, "sheets": [n for n, _ in sheets],
                     "names": re.findall(r"<definedName ([^>]*)>(.*?)</definedName>", workbook)}
        for name, rid in sheets:
            target = targets.get(rid, "").lstrip("/")
            part = target if target.startswith("xl/") else "xl/" + target
            text = archive.read(part).decode()
            cells = re.findall(r'<c r="([A-Z]+\d+)"[^>]*>(?:(?!</c>).)*?<f[^>]*>(.*?)</f>', text, flags=re.S)
            rules = re.findall(r"<(formula1?|formula2|xm:f)>(.*?)</\1>", text)
            links = re.findall(r'<hyperlink [^>]*location="([^"]*)"', text)
            out[name] = {"cells": cells, "rules": rules, "links": links}
    return out


def main() -> int:
    observed: dict = {
        "_about": (
            "What Excel for Mac (en_US, -AppleLocale for the run) writes into what refers to the sheet Lists "
            "when it is deleted (delete worksheet, alerts off) or cleared (clear range 1:1048576), E5-3b: "
            "Stock's formulas, the defined names, a validation, a conditional format and a hyperlink, each "
            "naming Lists (or its table Rates) in one form. 'input' is the made-up workbook's; 'delete' and "
            "'clear' what Excel saved; 'delete_local_unused' the delete with Stock!A7 naming no name local to Lists "
            "(1+1); 'delete_local_clash' with a workbook-level name Loc (Totals!$A$1) too. Cross-sheet rules and validations Excel saves in the x14 extension (xm:f). Regenerate with caffeinate -d -i -u python3 "
            "crates/ooxml-oracle/excel/probes/delete_sheet_probe.py."),
        "excel": oracle_version(),
        "locale": LOCALE,
    }
    data = book()
    observed["input"] = facts(data)
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        cases = (("delete", data, ["delete_sheet|Lists"], ["Stock", "Totals", "Orders"]),
                 ("delete_local_unused", book(False), ["delete_sheet|Lists"], ["Stock", "Totals", "Orders"]),
                 ("delete_local_clash", book(clash=True), ["delete_sheet|Lists"], ["Stock", "Totals", "Orders"]),
                 ("clear", data, ["clear_sheet|Lists"], None))
        for case, data, steps, sheets in cases:
            got = excel.operate(data, steps, name=f"sheets-{case}", script=oracle.SHEETS_SCRIPT, sheets=sheets)
            entry: dict = {"outcome": got.outcome, "detail": got.detail}
            if got.ok and got.saved is not None:
                entry["saved"] = facts(got.saved.read_bytes())
            observed[case] = entry
            print(case, got.outcome, got.detail, flush=True)
    OUT.write_text(json.dumps(observed, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print("wrote", OUT)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
