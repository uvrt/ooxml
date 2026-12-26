#!/usr/bin/env python3
"""Which cells Excel's SUBTOTAL counts (lane fx-f13): made-up sheets whose rows a filter, a hand, an outline group or a
height of nothing hides, cells that are subtotals themselves, and every kind of value; calculated on open and read from
the file Excel saved.  A row's number is a power of two, so a sum says which rows were in it.

    caffeinate -d -i -u python crates/ooxml-oracle/excel/probes/subtotal_probe.py

writes crates/ooxml-oracle/excel/observations/subtotal-excel.json: ``parts``, the workbook's parts without its results
sheet, and ``cases``, each ``[formula, type, value]``.
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
from pathlib import Path
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import formulas_probe as common  # noqa: E402
import oracle  # noqa: E402

OUT = HERE.parent / "observations" / "subtotal-excel.json"
MAIN, OFFICE, PACKAGE = common.MAIN, common.OFFICE, common.PACKAGE
KIND = "application/vnd.openxmlformats-officedocument.spreadsheetml"
FUNCTIONS = [*range(1, 12), *range(101, 112)]
LAST = 14

#: The filter lets rows 2, 4, 5, 7 and 8 through: it hides 3 and 6.
CRITERIA = '<filterColumn colId="0"><filters>' + "".join(f'<filter val="{2 ** (r - 1)}"/>' for r in (2, 4, 5, 7, 8)) + (
    "</filters></filterColumn>")


def rows(hidden: dict[int, str], formula: str = "") -> str:
    """Rows 1 to `LAST`: a heading, then powers of two in A and C; `hidden` rows with their attributes."""
    out = []
    for row in range(1, LAST + 1):
        value = 2 ** (row - 1)
        cells = "".join(common._cell(f"{c}{row}", v) for c, v in (("A", "n" if row == 1 else value), ("C", value)))
        if row == 1:
            cells += f'<c r="E1"><f>{formula or "SUBTOTAL(9,A2:A14)"}</f></c>'
        out.append(f'<row r="{row}"{hidden.get(row, "")}>{cells}</row>')
    return "".join(out)


HID = ' hidden="1"'
AUTO = f'<autoFilter ref="A1:A9">{CRITERIA}</autoFilter>'
#: name: (before sheetData, rows, after)
SHEETS = {
    "Plain": ("", rows({}), ""),
    "Hand": ("", rows({3: HID, 6: HID}), ""),
    "Filter": ("", rows({3: HID, 6: HID}), AUTO),
    "FilterMode": ('<sheetPr filterMode="1"/>', rows({3: HID, 6: HID}), AUTO),
    "ModeOnly": ('<sheetPr filterMode="1"/>', rows({3: HID, 6: HID}), ""),
    "NoCriteria": ("", rows({3: HID, 6: HID}), '<autoFilter ref="A1:A9"/>'),
    "Outside": ("", rows({3: HID, 6: HID, 12: HID}), AUTO),
    "InsideHand": ("", rows({3: HID, 6: HID, 7: HID}), AUTO),
    "OutsideOnly": ("", rows({12: HID}), AUTO),
    "HiddenHeading": ("", rows({1: HID, 3: HID}), AUTO),
    "Table": ("", rows({3: HID, 6: HID}), ""),
    "TableOutside": ("", rows({3: HID, 12: HID}), ""),
    "Outline": ('<sheetFormatPr defaultRowHeight="15" outlineLevelRow="1"/>',
                rows({3: HID + ' outlineLevel="1"', 6: HID + ' outlineLevel="1"', 7: ' collapsed="1"'}), ""),
    "OutlineFilter": ('<sheetFormatPr defaultRowHeight="15" outlineLevelRow="1"/>',
                      rows({3: HID, 7: HID + ' outlineLevel="1"', 11: HID + ' outlineLevel="1"', 12: ' collapsed="1"'}),
                      AUTO),
    "Zero": ("", rows({3: ' ht="0" customHeight="1"', 6: ' ht="0" customHeight="1"'}), ""),
    "ZeroFilter": ("", rows({3: ' ht="0" customHeight="1"', 12: ' ht="0" customHeight="1"', 6: HID}), AUTO),
    "ZeroDefault": ('<sheetFormatPr defaultRowHeight="15" zeroHeight="1"/>', rows({2: ' ht="15" customHeight="1"'}), ""),
}
#: Cells that are subtotals, and what is near one.
NEST = [5, "=SUBTOTAL(9,A1)", "=SUBTOTAL(9,A1)+1", "=IF(TRUE,SUBTOTAL(9,A1),0)", "=IF(FALSE,SUBTOTAL(9,A1),3)",
        "=_xlfn.AGGREGATE(9,4,A1)", "=SUM(A1,A2)", '="SUBTOTAL(9,A1)"', "=A2", "=Sub", "=SUM(SUBTOTAL(9,A1),1)", 7,
        "=SUBTOTAL(9,A1)&\"\"", "=subtotal(109,A1)", "=1/0+SUBTOTAL(9,A1)"]
KINDS = [3, "abc", "5", True, None, "", "=1/4", 2.5, "=\"\"", "=TRUE", "=\"8\"", -4]
ERRORS = [1, "#N/A", 2, "#DIV/0!"]
SPREAD = [0.1, 0.2, 0.30000000000000004, 1e15, 3, 3.3, 7.7, 1.1]


def parts() -> dict[str, str]:
    """Every part but the results sheet, which is sheet 1."""
    columns = {"Nest": {"A": NEST}, "Kinds": {"A": KINDS, "B": ERRORS, "C": SPREAD}}
    sheets = {name: f"{before}<sheetData>{body}</sheetData>{after}" for name, (before, body, after) in SHEETS.items()}
    sheets.update({name: f"<sheetData>{common._rows(cells)}</sheetData>" for name, cells in columns.items()})
    sheets["Columns"] = ('<cols><col min="2" max="2" width="0" hidden="1" customWidth="1"/></cols><sheetData>'
                         + common._rows({"A": [1, 8], "B": [2, 16], "C": [4, 32]}) + "</sheetData>")
    names = ["R", *sheets]
    numbers = {name: n for n, name in enumerate(names, 1)}
    types = "".join(f'<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="{KIND}.worksheet+xml"/>'
                    for n in numbers.values())
    out = {}
    for table, (name, hides) in enumerate({"Table": True, "TableOutside": True}.items(), 1):
        types += f'<Override PartName="/xl/tables/table{table}.xml" ContentType="{KIND}.table+xml"/>'
        out[f"xl/tables/table{table}.xml"] = (
            f'{common.HEAD}<table xmlns="{MAIN}" id="{table}" name="Listed{table}" displayName="Listed{table}" ref="A1:A9">'
            f'<autoFilter ref="A1:A9">{CRITERIA}</autoFilter><tableColumns count="1"><tableColumn id="1" name="n"/>'
            "</tableColumns></table>")
        out[f"xl/worksheets/_rels/sheet{numbers[name]}.xml.rels"] = (
            f'{common.HEAD}<Relationships xmlns="{PACKAGE}/relationships"><Relationship Id="rId1" '
            f'Type="{OFFICE}/table" Target="../tables/table{table}.xml"/></Relationships>')
        sheets[name] += '<tableParts count="1"><tablePart r:id="rId1"/></tableParts>'
    out |= {f"xl/worksheets/sheet{numbers[name]}.xml":
            f'{common.HEAD}<worksheet xmlns="{MAIN}" xmlns:r="{OFFICE}">{body}</worksheet>'
            for name, body in sheets.items()}
    listed = "".join(f'<sheet name="{name}" sheetId="{n}" r:id="rId{n}"/>' for name, n in numbers.items())
    return out | {
        "[Content_Types].xml": f'{common.HEAD}<Types xmlns="{PACKAGE}/content-types"><Default Extension="rels" '
        'ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" '
        f'ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{KIND}.sheet.main+xml"/>'
        f"{types}</Types>",
        "_rels/.rels": f'{common.HEAD}<Relationships xmlns="{PACKAGE}/relationships"><Relationship Id="rId1" '
        f'Type="{OFFICE}/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": f'{common.HEAD}<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheets>{listed}</sheets>'
        '<definedNames><definedName name="Sub">SUBTOTAL(9,Nest!$A$1)</definedName></definedNames>'
        '<calcPr calcId="191029" fullCalcOnLoad="1"/></workbook>',
        "xl/_rels/workbook.xml.rels": f'{common.HEAD}<Relationships xmlns="{PACKAGE}/relationships">'
        + "".join(f'<Relationship Id="rId{n}" Type="{OFFICE}/worksheet" Target="worksheets/sheet{n}.xml"/>'
                  for n in numbers.values()) + "</Relationships>",
    }


def cases() -> list[str]:
    out = [f"SUBTOTAL({f},{name}!C2:C14)" for name in SHEETS for f in FUNCTIONS]
    out += [f"{name}!E1" for name in SHEETS]
    out += [f"SUBTOTAL({f},{name}!C{at})" for name in ("Hand", "Filter", "InsideHand", "Outside", "Zero")
            for f in (9, 109, 3, 103, 4, 104) for at in ("3", "7", "12", "3:C3", "1:C14", ":C")]
    out += [f"SUBTOTAL({f},Nest!A{n})" for f in (9, 109, 3) for n in range(1, len(NEST) + 1)]
    out += [f"SUBTOTAL({f},Nest!A1:A14)" for f in FUNCTIONS]
    out += ["SUBTOTAL(9,Nest!A1:A15)", "SUBTOTAL(3,Nest!A1:A15)", "SUBTOTAL(3,Nest!A15)", "SUM(Nest!A1:A14)"]
    out += [f"SUBTOTAL({f},Kinds!{area})" for f in FUNCTIONS
            for area in ("A1:A12", "A2:A3", "A5", "A2", "B1:B4", "C1:C8", "C1:C3", "C1", "A:A", "D1:D9", "C1:C3,Kinds!C5:C8",
                         "A1:A3,Kinds!A1:A3", "B2,Kinds!B4", "A1:C1", "B1:C2")]
    out += [f"SUBTOTAL({f},Columns!A1:C1)" for f in (9, 109, 2, 102)] + ["SUBTOTAL(109,Columns!B1)", "SUBTOTAL(109,Columns!A:C)"]
    out += [f"SUBTOTAL({f},Plain!C2:C4)" for f in (
        "0", "12", "100", "112", "-1", "-9", "9.9", "1.9", "8.99999999999999", "9.99999999999999", "11.5", "0.9", "111.9", '"9"',
        '"x"', '""', "TRUE", "FALSE", "", "NA()", "1/0", "Kinds!A5", "Kinds!A1", "Kinds!A2", "Kinds!A1:A3", "1E+10",
        "9+100", "Plain!C2:C4")]
    out += ["SUBTOTAL(9,Kinds!B1:B4,Plain!C2)", "SUBTOTAL(NA(),Kinds!B4)", "SUBTOTAL(12,Kinds!B4)", 'SUBTOTAL("x",Kinds!B4)',
            "SUBTOTAL(9,INDEX(Plain!C2:C9,0))", "SUBTOTAL(9,INDEX(Plain!C2:C9,3))", "SUBTOTAL(9,OFFSET(Plain!C2,1,0,3,1))",
            "SUBTOTAL(9,INDIRECT(\"Plain!C2:C4\"))", "SUBTOTAL(109,OFFSET(Hand!C2,1,0))", "SUBTOTAL(9,Plain!C2:INDEX(Plain!C2:C9,3))",
            "SUMPRODUCT(SUBTOTAL(9,Plain!C2:C4))", "SUMPRODUCT(SUBTOTAL(109,Hand!C2:C4)*1)",
            "SUMPRODUCT(SUBTOTAL(Kinds!A1:A3,Plain!C2:C4))", "SUMPRODUCT(SUBTOTAL(9,OFFSET(Hand!C2,ROW(Hand!C2:C9)-2,0)))",
            "SUMPRODUCT(SUBTOTAL(109,OFFSET(Hand!C2,ROW(Hand!C2:C9)-2,0)))",
            "SUMPRODUCT(SUBTOTAL(103,OFFSET(Filter!C2,ROW(Filter!C2:C9)-2,0))*(Filter!C2:C9>4))",
            "SUBTOTAL(9,Plain!C2:C4)-14", "SUBTOTAL(9,Kinds!C1:C2)-0.3", "SUBTOTAL(9,Kinds!C1:C2)=0.3",
            "IF(SUBTOTAL(3,Hand!C2:C4)=3,\"all\",\"some\")", "SUBTOTAL(1,Kinds!D1:D9)", "SUM(SUBTOTAL(9,Plain!C2:C4),1)",
            "ROW(Plain!C2)*SUBTOTAL(2,Plain!C:C)", "SUBTOTAL(9,Plain!2:4)", "SUBTOTAL(109,Hand!2:4)"]
    return out


def main() -> int:
    formulas, made = cases(), parts()
    results = "".join(f'<row r="{n}"><c r="A{n}"><f>{escape(f)}</f></c></row>' for n, f in enumerate(formulas, 1))
    sheet = f'{common.HEAD}<worksheet xmlns="{MAIN}"><sheetData>{results}</sheetData></worksheet>'
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in (made | {"xl/worksheets/sheet1.xml": sheet}).items():
            archive.writestr(name, text)
    with oracle.session() as excel:
        outcome = excel.resave(out.getvalue(), name="subtotal")
        print(outcome.outcome, outcome.detail, flush=True)
        if not outcome.ok:
            return 1
        measured = common.saved(outcome.saved, formulas)
    about = ("What Excel for Mac's SUBTOTAL makes of hidden rows, subtotals and kinds of value (en_US): the parts of a made-up "
             "workbook, whose sheet1.xml holds case n's formula in A<n>, and the cases [formula, type, value] as saved. "
             "Regenerate with python crates/ooxml-oracle/excel/probes/subtotal_probe.py.")
    text = json.dumps({"_about": about, "excel": common.oracle_version(), "parts": made, "cases": measured},
                      ensure_ascii=False, indent=1)
    text = re.sub(r"\[\n\s+(\"(?:[^\"\\]|\\.)*\"),\n\s+(\"(?:[^\"\\]|\\.)*\"),\n\s+(\"(?:[^\"\\]|\\.)*\")\n\s+\]",
                  r"[\1, \2, \3]", text)
    OUT.write_text(text + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
