#!/usr/bin/env python3
"""What Excel for Mac (en_US) does with ``t="s"`` cells when the workbook has no shared-string
table it relates to (E5-2c, 2026-12-08): a made-up sheet D whose A1 and A2 are ``t="s"`` cells
(indexes 0 and 1) and B1 a number, in two packages: ``unrelated`` (an ``xl/sharedStrings.xml``
part with its content-type override, but no relationship from the workbook) and ``absent`` (no
such part at all).  For each: opened and read (what the cells show, ``excel_values``), a text
written into a new cell C3, and a text written over A1 (``excel_write``), each saved.  Recorded:
the outcome (a repair prompt, or not), what the cells show, and the saved package's workbook
relationships, shared strings and sheet cells.

    caffeinate -d -i -u python3 crates/ooxml-oracle/excel/probes/no_shared_strings_probe.py

writes crates/ooxml-oracle/excel/observations/no-shared-strings-excel.json.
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

OUT = HERE.parent / "observations" / "no-shared-strings-excel.json"
LOCALE = "en_US"
SML = "application/vnd.openxmlformats-officedocument.spreadsheetml."
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
SHEET = (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{MAIN}">'
         '<dimension ref="A1:B2"/><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1"><v>5</v></c>'
         '</row><row r="2"><c r="A2" t="s"><v>1</v></c></row></sheetData></worksheet>')
STRINGS = (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="{MAIN}" count="2" '
           'uniqueCount="2"><si><t>Item</t></si><si><t>Qty</t></si></sst>')


def book(strings_part: bool) -> bytes:
    override = f'<Override PartName="/xl/sharedStrings.xml" ContentType="{SML}sharedStrings+xml"/>'
    parts = {
        "[Content_Types].xml": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            f'<Override PartName="/xl/workbook.xml" ContentType="{SML}sheet.main+xml"/>'
            f'<Override PartName="/xl/worksheets/sheet1.xml" ContentType="{SML}worksheet+xml"/>'
            f'{override if strings_part else ""}</Types>'),
        "_rels/.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>'),
        "xl/workbook.xml": (
            f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{MAIN}" '
            f'xmlns:r="{REL}"><sheets><sheet name="D" sheetId="1" r:id="rId1"/></sheets></workbook>'),
        "xl/_rels/workbook.xml.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>'),
        "xl/worksheets/sheet1.xml": SHEET,
    }
    if strings_part:
        parts["xl/sharedStrings.xml"] = STRINGS
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in parts.items():
            archive.writestr(name, text)
    return out.getvalue()


def saved_facts(path: Path) -> dict:
    with zipfile.ZipFile(path) as archive:
        names = archive.namelist()
        rels = archive.read("xl/_rels/workbook.xml.rels").decode()
        sst = archive.read("xl/sharedStrings.xml").decode() if "xl/sharedStrings.xml" in names else None
        sheet = archive.read("xl/worksheets/sheet1.xml").decode()
    return {
        "related": sorted(re.findall(r'Type="[^"]*/([A-Za-z]+)"', rels)),
        "shared_strings": re.findall(r"<si>.*?</si>", sst, flags=re.S) if sst is not None else None,
        "cells": re.findall(r"<c r=.*?(?:/>|</c>)", re.search(r"<sheetData.*?</sheetData>|<sheetData/>", sheet,
                                                               flags=re.S).group(0), flags=re.S),
    }


def main() -> int:
    observed: dict = {
        "_about": (
            "What Excel for Mac (en_US, -AppleLocale for the run) does with t=\"s\" cells (D!A1 index 0, "
            "D!A2 index 1) when the workbook relates no shared-string table (E5-2c): 'unrelated' has "
            "xl/sharedStrings.xml ('Item', 'Qty') and its override but no relationship; 'absent' has no such "
            "part. Each opened and saved as it is ('open': a repair prompt or not); when it opens, also: read (what A1:B2 show), C3 written with a text, A1 written with a text; each saved. "
            "Regenerate with caffeinate -d -i -u python3 "
            "crates/ooxml-oracle/excel/probes/no_shared_strings_probe.py."),
        "excel": oracle_version(),
        "locale": LOCALE,
    }
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        for variant, strings_part in (("unrelated", True), ("absent", False)):
            data = book(strings_part)
            shown_file = oracle.ORACLE_DIR / f"no-sst-{variant}-shown.txt"
            shown_file.unlink(missing_ok=True)
            cases = {
                "read": ([f"read|D|A1:B2|{shown_file}"], oracle.VALUES_SCRIPT),
                "write_new": (["text|D|C3|Fresh"], oracle.WRITE_SCRIPT),
                "write_over": (["text|D|A1|Fresh"], oracle.WRITE_SCRIPT),
            }
            opened = excel.resave(data, name=f"no-sst-{variant}")
            observed[f"{variant}_open"] = {"outcome": opened.outcome, "detail": opened.detail}
            print(variant, "open", opened.outcome, opened.detail, flush=True)
            if not opened.ok:   # a repair prompt on open: nothing to read or write
                continue
            for case, (steps, script) in cases.items():
                got = excel.operate(data, steps, name=f"no-sst-{variant}-{case}", script=script)
                entry: dict = {"outcome": got.outcome, "detail": got.detail}
                if case == "read" and shown_file.exists():
                    entry["shown"] = [line.split("\t") for line in shown_file.read_text().splitlines() if line]
                if got.ok and got.saved is not None:
                    entry["saved"] = saved_facts(got.saved)
                observed[f"{variant}_{case}"] = entry
                print(variant, case, got.outcome, got.detail, flush=True)
    OUT.write_text(json.dumps(observed, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print("wrote", OUT)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
