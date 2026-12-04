#!/usr/bin/env python3
"""What Excel writes in its shared-string table when it saves (lane fix-sst, 2026-12-04): a
made-up workbook whose table holds items no cell uses (plain, rich and phonetic), an item
twice with the same text, items in another order than the cells first use them, rich text,
phonetic runs and an inline string; opened by Excel and saved as it is, then with a cell's
unique text cleared, a cell's text written over, and a range cleared in one step
(``excel_write.applescript``).  Recorded for each: the items Excel wrote, in order, with
their XML; ``count`` and ``uniqueCount``; every cell's type, index and text; and whether a
text no cell holds any more is left in any part of the package.

    caffeinate -d -i -u python3 crates/ooxml-oracle/excel/probes/shared_strings_probe.py

writes crates/ooxml-oracle/excel/observations/shared-strings-excel.json.
"""

from __future__ import annotations

import io
import json
import re
import subprocess
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

import oracle  # noqa: E402

OUT = HERE.parent / "observations" / "shared-strings-excel.json"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
SML = "application/vnd.openxmlformats-officedocument.spreadsheetml."

#: The table as given: index -> the item's XML.  Its count and uniqueCount deliberately wrong.
ITEMS = [
    '<si><t>Unused first</t></si>',                                               # 0 unused
    '<si><t>Alpha</t></si>',                                                      # 1 Data!A2
    '<si><t>Beta unique</t></si>',                                                # 2 Data!A1
    '<si><r><rPr><b/><sz val="11"/><rFont val="Calibri"/></rPr><t>Bold</t></r>'
    '<r><t xml:space="preserve"> tail</t></r></si>',                              # 3 Data!A3
    '<si><t>漢字</t><rPh sb="0" eb="2"><t>カンジ</t></rPh>'
    '<phoneticPr fontId="0" type="noConversion"/></si>',                          # 4 Data!A4
    '<si><r><rPr><i/><sz val="11"/><rFont val="Calibri"/></rPr><t>Unused rich</t></r></si>',  # 5
    '<si><t>Shared</t></si>',                                                     # 6 Data!A5, More!A1
    '<si><t>Alpha</t></si>',                                                      # 7 Data!A6 (same text as 1)
    '<si><t>More only</t></si>',                                                  # 8 More!A2
    '<si><t>仮名</t><rPh sb="0" eb="2"><t>カメイ</t></rPh>'
    '<phoneticPr fontId="0" type="noConversion"/></si>',                          # 9 unused phonetic
    '<si><t>Overwrite me</t></si>',                                               # 10 Data!A7
    '<si><t>Range one</t></si>',                                                  # 11 Data!B1
    '<si><t>Range two</t></si>',                                                  # 12 Data!B2
    '<si><t>Range three</t></si>',                                                # 13 Data!B3
    '<si><t xml:space="preserve">  padded </t></si>',                             # 14 Data!A8
]

DATA_CELLS = [  # (ref, xml)
    ("A1", '<c r="A1" t="s"><v>2</v></c>'), ("B1", '<c r="B1" t="s"><v>11</v></c>'),
    ("C1", '<c r="C1"><v>5</v></c>'),
    ("A2", '<c r="A2" t="s"><v>1</v></c>'), ("B2", '<c r="B2" t="s"><v>12</v></c>'),
    ("C2", '<c r="C2" t="inlineStr"><is><t>Inline text</t></is></c>'),
    ("A3", '<c r="A3" t="s"><v>3</v></c>'), ("B3", '<c r="B3" t="s"><v>13</v></c>'),
    ("A4", '<c r="A4" t="s"><v>4</v></c>'),
    ("A5", '<c r="A5" t="s"><v>6</v></c>'),
    ("A6", '<c r="A6" t="s"><v>7</v></c>'),
    ("A7", '<c r="A7" t="s"><v>10</v></c>'),
    ("A8", '<c r="A8" t="s"><v>14</v></c>'),
]
MORE_CELLS = [("A1", '<c r="A1" t="s"><v>6</v></c>'), ("A2", '<c r="A2" t="s"><v>8</v></c>')]

#: Excel's steps per case (None: opened and saved as it is).
CASES = {
    "resave": None,
    "clear_unique": ["clear|Data|A1"],
    "overwrite": ["text|Data|A7|Fresh text"],
    "clear_range": ["clear|Data|B1:B3"],
}


def sheet_xml(cells: list[tuple[str, str]], extra: str = "") -> str:
    rows: dict[int, list[str]] = {}
    for ref, xml in cells:
        rows.setdefault(int(re.sub(r"[A-Z]+", "", ref)), []).append(xml)
    body = "".join(f'<row r="{r}">{"".join(c)}</row>' for r, c in sorted(rows.items()))
    return (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            f'<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><sheetData>{body}</sheetData>{extra}</worksheet>')


def workbook() -> bytes:
    validation = ('<dataValidations count="1"><dataValidation type="list" allowBlank="1" '
                  'sqref="D1"><formula1>"Yes,No"</formula1></dataValidation></dataValidations>')
    parts = {
        "[Content_Types].xml": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            f'<Override PartName="/xl/workbook.xml" ContentType="{SML}sheet.main+xml"/>'
            f'<Override PartName="/xl/worksheets/sheet1.xml" ContentType="{SML}worksheet+xml"/>'
            f'<Override PartName="/xl/worksheets/sheet2.xml" ContentType="{SML}worksheet+xml"/>'
            f'<Override PartName="/xl/sharedStrings.xml" ContentType="{SML}sharedStrings+xml"/>'
            '</Types>'),
        "_rels/.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>'
            '</Relationships>'),
        "xl/_rels/workbook.xml.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/>'
            f'<Relationship Id="rId2" Type="{REL}/worksheet" Target="worksheets/sheet2.xml"/>'
            f'<Relationship Id="rId3" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/>'
            '</Relationships>'),
        "xl/workbook.xml": (
            f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            f'<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets>'
            f'<sheet name="Data" sheetId="1" r:id="rId1"/><sheet name="More" sheetId="2" r:id="rId2"/>'
            f'</sheets><definedNames><definedName name="Label">Data!$A$1</definedName></definedNames>'
            f'</workbook>'),
        "xl/worksheets/sheet1.xml": sheet_xml(DATA_CELLS, validation),
        "xl/worksheets/sheet2.xml": sheet_xml(MORE_CELLS),
        "xl/sharedStrings.xml": (
            f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            f'<sst xmlns="{MAIN}" count="99" uniqueCount="99">{"".join(ITEMS)}</sst>'),
    }
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in parts.items():
            archive.writestr(name, text)
    return out.getvalue()


def item_text(xml: str) -> str:
    """An item's text: its ``t`` outside phonetic runs, joined."""
    body = re.sub(r"<rPh\b.*?</rPh>", "", xml, flags=re.S)
    return "".join(re.findall(r"<t(?:\s[^>]*)?>(.*?)</t>", body, flags=re.S))


def saved_facts(path: Path, gone: list[str]) -> dict:
    with zipfile.ZipFile(path) as archive:
        names = archive.namelist()
        sst = archive.read("xl/sharedStrings.xml").decode() if "xl/sharedStrings.xml" in names else ""
        items = re.findall(r"<si>.*?</si>|<si/>", sst, flags=re.S)
        texts = [item_text(i) for i in items]
        head = re.search(r"<sst\b[^>]*>", sst)
        cells: dict = {}
        sheets = {"Data": "xl/worksheets/sheet1.xml", "More": "xl/worksheets/sheet2.xml"}
        for sheet, part in sheets.items():
            xml = archive.read(part).decode()
            for match in re.finditer(r'<c r="([A-Z]+\d+)"([^>]*?)(?:/>|>(.*?)</c>)', xml, flags=re.S):
                ref, attrs, body = match.group(1), match.group(2), match.group(3) or ""
                kind = re.search(r'\bt="(\w+)"', attrs)
                value = re.search(r"<v>(.*?)</v>", body)
                entry = {"t": kind.group(1) if kind else None,
                         "v": value.group(1) if value else None}
                if entry["t"] == "s" and value:
                    entry["text"] = texts[int(value.group(1))]
                cells[f"{sheet}!{ref}"] = entry
        left = {}
        for text in gone:
            found = [n for n in names if text.encode() in archive.read(n)]
            left[text] = found
    return {"sst_open_tag": head.group(0) if head else None, "items": items, "texts": texts,
            "cells": cells, "gone_texts_found_in": left}


def excel_version() -> str:
    plist = oracle.EXCEL_APP / "Contents" / "Info.plist"
    found = subprocess.run(["defaults", "read", str(plist), "CFBundleShortVersionString"],
                           capture_output=True, text=True)
    return found.stdout.strip()


#: What refers to a shared-string index outside a worksheet's cells: read from the standard and
#: a scan of the repository's and the BetterOffice corpus's workbooks, not from Excel.
OUTSIDE_CELLS = (
    'Nothing outside worksheet cells refers to a shared-string index: by ECMA-376 a pivot '
    'cache keeps its own sharedItems, a comment, a data validation list, a defined name, an '
    "external link's cache and a chart's strCache hold their text themselves; in the 318 "
    'repository and BetterOffice workbooks scanned (2026-12-04), no part but a worksheet '
    'holds a t="s" cell (macro sheets and shared-workbook revision logs can: none in the '
    'corpus). Here the list validation and the defined name were left as they were and Excel '
    'added no item for them.'
)

GONE = {
    "resave": ["Unused first", "Unused rich", "仮名"],
    "clear_unique": ["Beta unique"],
    "overwrite": ["Overwrite me"],
    "clear_range": ["Range one", "Range two", "Range three"],
}


def main() -> int:
    observed: dict = {
        "_about": (
            "What Excel for Mac writes in xl/sharedStrings.xml on save (lane fix-sst): a made-up "
            "workbook (sheets Data and More) whose table, count=99 uniqueCount=99, holds 15 "
            "items: 0 'Unused first', 5 a rich 'Unused rich' and 9 a phonetic '仮名' used by no "
            "cell; 1 and 7 both 'Alpha'; 3 rich text; 4 '漢字' with a phonetic run; 6 used on both "
            "sheets; 14 with xml:space; Data!C2 an inline string; Data!A1 uses item 2 before A2 "
            "uses item 1. Also a list data validation and a defined name. Each case: saved as "
            "opened ('resave'), Data!A1 cleared, Data!A7 written over, Data!B1:B3 cleared in one "
            "step. Recorded: the items and their texts in the order Excel wrote them, the sst "
            "open tag (count, uniqueCount), every cell's type/index/text, and which parts still "
            "hold a text no cell holds. Regenerate with caffeinate -d -i -u python3 "
            "crates/ooxml-oracle/excel/probes/shared_strings_probe.py."),
        "excel": excel_version(),
        "outside_cells": OUTSIDE_CELLS,
        "input_items": ITEMS,
    }
    data = workbook()
    with oracle.session() as excel:
        for name, steps in CASES.items():
            if steps is None:
                outcome = excel.resave(data, name=f"sst-{name}")
            else:
                outcome = excel.operate(data, steps, name=f"sst-{name}", script=oracle.WRITE_SCRIPT)
            entry = {"steps": steps, "outcome": outcome.outcome, "detail": outcome.detail}
            if outcome.ok and outcome.saved:
                entry["saved"] = saved_facts(outcome.saved, GONE[name])
            observed[name] = entry
            print(name, outcome.outcome, outcome.detail, flush=True)
    OUT.write_text(json.dumps(observed, ensure_ascii=False, indent=1) + "\n")
    print("wrote", OUT)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
