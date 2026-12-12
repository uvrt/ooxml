#!/usr/bin/env python3
"""What Excel writes for an AutoFilter (round 61, r61-filter), under en_US: Excel's own
``autofilter range`` (value lists, custom comparisons, days), ``autofilter mode`` false and
``show all data`` on a made-up sheet and a made-up table, each saved and read.

The sheet ``Stock`` (A1:F9, row 10 empty, A11 holds text below the region; row 5 hidden by
hand): Item (text, one blank), Qty (numbers, one text ``n/a``), Price (``0.00``), Signed
(``m/d/yyyy`` dates, one ``m/d/yyyy h:mm`` with a time), Note (text, blanks), Done (booleans).
The table book holds the same cells as the table ``Orders`` over A1:F9.

For each run: the outcome, and when saved the ``autoFilter`` element (sheet's or table's, as
written), ``sheetPr``, the defined names, and which rows of 2..11 are hidden.

    python crates/ooxml-oracle/excel/probes/filter_probe.py
    python crates/ooxml-oracle/excel/probes/filter_probe.py --ours <folder>

writes crates/ooxml-oracle/excel/observations/filter-excel.json (and, with --ours, Excel's
re-save of the workbooks the tools tests wrote: filter-ours-excel.json).
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "filter-excel.json"
LOCALE = "en_US"
X = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"

#: The cells: one row per tuple, (Item, Qty, Price, Signed, Note, Done); None blank.
ROWS = (
    ("Lamp", 3, 1.5, 46027, "x", True),
    ("Desk", 12, 2.25, 46029, None, False),
    ("lamp", 25, 1.55, 46063, "y", True),
    ("Chair", 7, 10, 46022, "x", False),
    ("Shelf", "n/a", 0.5, 46027, None, True),
    ("Lampshade", 10, 3, 46082, "z", False),
    (None, 5, 4, None, "X", True),
    ("Desk lamp", 20, 5, 46027.5, "y", False),
)
HEADERS = ("Item", "Qty", "Price", "Signed", "Note", "Done")
#: The style of each column (cellXfs index): 0 General, 1 0.00, 2 m/d/yyyy, 3 with h:mm.
STYLES = (0, 0, 1, 2, 0, 0)


def cell(ref: str, value: object, style: int) -> str:
    s = f' s="{style}"' if style else ""
    if value is None:
        return ""
    if isinstance(value, bool):
        return f'<c r="{ref}" t="b"{s}><v>{int(value)}</v></c>'
    if isinstance(value, (int, float)):
        return f'<c r="{ref}"{s}><v>{value}</v></c>'
    return f'<c r="{ref}" t="inlineStr"{s}><is><t>{value}</t></is></c>'


def sheet_xml() -> str:
    rows = ['<row r="1">' + "".join(cell(f"{'ABCDEF'[i]}1", h, 0) for i, h in enumerate(HEADERS)) + "</row>"]
    for n, values in enumerate(ROWS, start=2):
        cells = ""
        for i, value in enumerate(values):
            style = 3 if (i == 3 and isinstance(value, float)) else STYLES[i]
            cells += cell(f"{'ABCDEF'[i]}{n}", value, style)
        hidden = ' hidden="1"' if n == 5 else ""
        rows.append(f'<row r="{n}"{hidden}>{cells}</row>')
    rows.append('<row r="11"><c r="A11" t="inlineStr"><is><t>Below</t></is></c></row>')
    return ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            f'<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><sheetData>{"".join(rows)}</sheetData>'
            '{TABLE}</worksheet>')


def styles_xml() -> str:
    xfs = ('<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>'
           '<xf numFmtId="2" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>'
           '<xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>'
           '<xf numFmtId="22" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>')
    return ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            f'<styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="12"/><color theme="1"/>'
            '<name val="Calibri"/><family val="2"/><scheme val="minor"/></font></fonts>'
            '<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill '
            'patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/>'
            '<bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" '
            f'fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="4">{xfs}</cellXfs>'
            '<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>'
            '</styleSheet>')


def book(table: bool) -> bytes:
    types = ('<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.'
             'spreadsheetml.styles+xml"/>')
    sheet = sheet_xml()
    parts = {}
    if table:
        types += ('<Override PartName="/xl/tables/table1.xml" ContentType="application/vnd.openxmlformats-'
                  'officedocument.spreadsheetml.table+xml"/>')
        sheet = sheet.replace("{TABLE}", '<tableParts count="1"><tablePart r:id="rId1"/></tableParts>')
        columns = "".join(f'<tableColumn id="{i + 1}" name="{h}"/>' for i, h in enumerate(HEADERS))
        parts["xl/tables/table1.xml"] = (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            f'<table xmlns="{MAIN}" id="1" name="Orders" displayName="Orders" ref="A1:F9">'
            '<autoFilter ref="A1:F9"/>'
            f'<tableColumns count="6">{columns}</tableColumns>'
            '<tableStyleInfo name="TableStyleMedium2" showFirstColumn="0" showLastColumn="0" '
            'showRowStripes="1" showColumnStripes="0"/></table>')
        parts["xl/worksheets/_rels/sheet1.xml.rels"] = (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
            'table" Target="../tables/table1.xml"/></Relationships>')
    else:
        sheet = sheet.replace("{TABLE}", "")
    parts.update({
        "[Content_Types].xml": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.'
            'spreadsheetml.sheet.main+xml"/>'
            '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-'
            f'officedocument.spreadsheetml.worksheet+xml"/>{types}</Types>'),
        "_rels/.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
            'officeDocument" Target="xl/workbook.xml"/></Relationships>'),
        "xl/workbook.xml": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            f'<workbook xmlns="{MAIN}" xmlns:r="{REL}">'
            '<sheets><sheet name="Stock" sheetId="1" r:id="rId1"/></sheets></workbook>'),
        "xl/_rels/workbook.xml.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
            'worksheet" Target="worksheets/sheet1.xml"/>'
            '<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
            'styles" Target="styles.xml"/></Relationships>'),
        "xl/worksheets/sheet1.xml": sheet,
        "xl/styles.xml": styles_xml(),
    })
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in parts.items():
            archive.writestr(name, text)
    return out.getvalue()


def unapplied() -> bytes:
    """The sheet book with a value filter on Item (Lamp) and no row hidden for it."""
    source = io.BytesIO(book(False))
    out = io.BytesIO()
    with zipfile.ZipFile(source) as old, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as new:
        for name in old.namelist():
            data = old.read(name).decode()
            if name == "xl/worksheets/sheet1.xml":
                data = data.replace(' hidden="1"', "").replace(
                    "<worksheet ", "<worksheet ", 1).replace(
                    "</sheetData>", '</sheetData><autoFilter ref="A1:F9"><filterColumn colId="0">'
                    '<filters><filter val="Lamp"/></filters></filterColumn></autoFilter>').replace(
                    "<sheetData>", '<sheetPr filterMode="1"/><sheetData>', 1)
            if name == "xl/workbook.xml":
                data = data.replace("</sheets>", '</sheets><definedNames><definedName name="_xlnm._FilterDatabase" '
                                    'localSheetId="0" hidden="1">Stock!$A$1:$F$9</definedName></definedNames>')
            new.writestr(name, data)
    return out.getvalue()


R = "Stock|A1:F9"
#: The runs on the sheet: (label, steps).
SHEET_RUNS = (
    ("buttons_header_row", ["filter|Stock|A1:F1||"]),
    ("buttons_one_cell", ["filter|Stock|B1||"]),
    ("buttons_range", [f"filter|{R}||"]),
    ("values_text", [f"filter|{R}|1|Lamp~Desk"]),
    ("values_header_row_target", ["filter|Stock|A1:F1|1|Lamp~Desk"]),
    ("values_text_and_blank", [f"filter|{R}|5|x~="]),
    ("values_blank_only", [f"filter|{R}|5|="]),
    ("values_numbers", [f"filter|{R}|2|12~25"]),
    ("values_shown_number", [f"filter|{R}|3|1.50"]),
    ("values_unshown_number", [f"filter|{R}|3|1.5"]),
    ("values_boolean", [f"filter|{R}|6|TRUE"]),
    ("values_date_text", [f"filter|{R}|4|1/5/2026"]),
    ("dates_days", [f"dates|{R}|4|1/5/2026~1/7/2026"]),
    ("custom_gte", [f"custom|{R}|2|>=10"]),
    ("custom_gt", [f"custom|{R}|2|>10"]),
    ("custom_lt", [f"custom|{R}|2|<10"]),
    ("custom_lte", [f"custom|{R}|2|<=10"]),
    ("custom_eq_number", [f"custom|{R}|2|=12"]),
    ("custom_ne_number", [f"custom|{R}|2|<>12"]),
    ("custom_and", [f"custom|{R}|2|>5|and|<20"]),
    ("custom_or", [f"custom|{R}|2|<5|or|>20"]),
    ("custom_contains", [f"custom|{R}|1|=*am*"]),
    ("custom_not_contains", [f"custom|{R}|1|<>*am*"]),
    ("custom_begins", [f"custom|{R}|1|=L*"]),
    ("custom_ends", [f"custom|{R}|1|=*p"]),
    ("custom_not_begins", [f"custom|{R}|1|<>L*"]),
    ("custom_eq_text", [f"custom|{R}|1|=lamp"]),
    ("custom_gt_text", [f"custom|{R}|1|>D"]),
    ("custom_price_gt", [f"custom|{R}|3|>1.5"]),
    ("custom_price_eq", [f"custom|{R}|3|=1.5"]),
    ("custom_date_gte", [f"custom|{R}|4|>=1/5/2026"]),
    ("custom_date_lt", [f"custom|{R}|4|<1/7/2026"]),
    ("custom_date_eq", [f"custom|{R}|4|=1/5/2026"]),
    ("custom_date_between", [f"custom|{R}|4|>=1/5/2026|and|<=1/31/2026"]),
    ("custom_nonblank", [f"custom|{R}|5|<>"]),
    ("custom_blank", [f"custom|{R}|5|="]),
    ("custom_bool", [f"custom|{R}|6|=TRUE"]),
    ("custom_note_case", [f"custom|{R}|5|=X"]),
    ("custom_contains_or", [f"custom|{R}|1|=*sh*|or|=*esk*"]),
    ("two_columns", [f"filter|{R}|1|Lamp~Desk~Desk lamp", f"custom|{R}|2|>=10"]),
    ("off", [f"filter|{R}|1|Lamp~Desk", "off|Stock"]),
    ("showall", [f"filter|{R}|1|Lamp~Desk", "showall|Stock"]),
    ("replaced_range", [f"filter|{R}|1|Lamp", "filter|Stock|A1:C9|2|12"]),
)
TABLE_RUNS = (
    ("table_values", [f"filter|{R}|1|Lamp~Desk"]),
    ("table_custom", [f"custom|{R}|2|>=10"]),
    ("table_dates", [f"dates|{R}|4|1/5/2026"]),
    ("table_showall", [f"filter|{R}|1|Lamp~Desk", "showall|Stock"]),
    ("table_off", [f"filter|{R}|1|Lamp~Desk", "off|Stock"]),
)


def text_of(node: ElementTree.Element | None) -> str | None:
    if node is None:
        return None
    raw = ElementTree.tostring(node, encoding="unicode")
    raw = re.sub(r' xmlns(:\w+)?="[^"]*"', "", raw)
    return re.sub(r"<(/?)ns\d+:", r"<\1", raw)


def read(path: Path) -> dict:
    with zipfile.ZipFile(path) as archive:
        names = archive.namelist()
        sheet = ElementTree.fromstring(archive.read("xl/worksheets/sheet1.xml"))
        book_root = ElementTree.fromstring(archive.read("xl/workbook.xml"))
        tables = [ElementTree.fromstring(archive.read(n)) for n in names if n.startswith("xl/tables/")]
    hidden = [int(r.get("r")) for r in sheet.iter(X + "row") if r.get("hidden") in ("1", "true")]
    names_node = book_root.find(X + "definedNames")
    out = {
        "autoFilter": text_of(sheet.find(X + "autoFilter")),
        "sheetPr": text_of(sheet.find(X + "sheetPr")),
        "definedNames": text_of(names_node),
        "hidden_rows": hidden,
    }
    if tables:
        out["table_autoFilter"] = text_of(tables[0].find(X + "autoFilter"))
    return out


def ours(folder: Path) -> int:
    """Each workbook in ``folder`` (made by the tools tests with FILTER_OUT set) opened and
    saved by Excel: the outcome (``repair`` when Excel asks to repair it) and the filter
    Excel kept, written to ``observations/filter-ours-excel.json``."""
    runs = []
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        for path in sorted(folder.glob("*.xlsx")):
            got = excel.resave(path.read_bytes(), name="filter-ours")
            one = {"file": path.name, "outcome": got.outcome}
            if got.detail:
                one["detail"] = got.detail[:200]
            if got.ok and got.saved is not None:
                one["after"] = read(got.saved)
            runs.append(one)
            print(json.dumps(one), flush=True)
    target = OUT.with_name("filter-ours-excel.json")
    target.write_text(json.dumps({
        "_about": ("Workbooks xlsx_format's AutoFilter wrote (crates/ooxml-session-sheets tests filters.rs, "
                   "FILTER_OUT set) opened and saved by Excel for Mac (en_US): whether Excel opened each without "
                   "repair, and the filter and hidden rows it kept. Regenerate with python "
                   "crates/ooxml-oracle/excel/probes/filter_probe.py --ours <folder>."),
        "excel": oracle_version(), "locale": LOCALE, "runs": runs}, indent=1, ensure_ascii=False) + "\n",
        encoding="utf-8")
    print(f"wrote {target}")
    return 0


def main() -> int:
    if len(sys.argv) == 3 and sys.argv[1] == "--ours":
        return ours(Path(sys.argv[2]))
    observed: dict = {
        "_about": (
            "What Excel for Mac (en_US) writes for AutoFilters set through its object model (round 61, "
            "r61-filter): the sheet Stock A1:F9 (Item, Qty, Price 0.00, Signed m/d/yyyy, Note, Done; row 5 "
            "hidden by hand; row 10 empty; A11 below the region), or the table Orders over it. Each run's "
            "steps as scripts/excel_filter.applescript takes them, and from the saved file the autoFilter "
            "(sheet's, table's), sheetPr, definedNames and hidden rows. Regenerate with "
            "python crates/ooxml-oracle/excel/probes/filter_probe.py."),
        "excel": oracle_version(),
        "locale": LOCALE,
        "rows": {"headers": list(HEADERS), "cells": [list(r) for r in ROWS]},
    }
    runs = []
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        for table, cases in ((False, SHEET_RUNS), (True, TABLE_RUNS)):
            data = book(table)
            for label, steps in cases:
                got = excel.operate(data, steps, name="filter", script=oracle.FILTER_SCRIPT)
                one = {"run": label, "steps": steps, "outcome": got.outcome}
                if got.detail:
                    one["detail"] = got.detail[:200]
                if got.ok and got.saved is not None:
                    one["after"] = read(got.saved)
                runs.append(one)
                print(json.dumps(one), flush=True)
        # Excel opening a file whose criteria exclude rows that are not hidden (0.1: not applied).
        got = excel.resave(unapplied(), name="filter-unapplied")
        one = {"run": "criteria_not_applied_on_open", "outcome": got.outcome}
        if got.ok and got.saved is not None:
            one["after"] = read(got.saved)
        runs.append(one)
        print(json.dumps(one), flush=True)
        # the same file, then Excel's Reapply: the rows the criteria exclude hidden (round 63,
        # R3.1: what a file xlsx_format wrote with hide_rows false shows once reapplied)
        got = excel.operate(unapplied(), ["reapply|Stock"], name="filter", script=oracle.FILTER_SCRIPT)
        one = {"run": "reapply_not_applied", "steps": ["reapply|Stock"], "outcome": got.outcome}
        if got.ok and got.saved is not None:
            one["after"] = read(got.saved)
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
