#!/usr/bin/env python3
"""What Excel for Mac (en_US) writes when it merges and unmerges cells, protects and unprotects
a sheet, and hides rows and columns (round 61, r61-merge).

A made-up sheet ``F`` (texts in column A, numbers in B and C, three cell formats) is opened by
Excel, changed through Excel's own commands (``scripts/excel_merge.applescript``), and saved;
each saved sheet's cells, merged areas, protection, rows and columns are kept, with the saved
stylesheet's cell formats:

* **merge**: B2:C3 merged over values (B2 1, B3 2, C2 3), as Excel's Merge Cells does after its
  warning that only the upper-left value stays;
* **unmerge**: a merged B2:C3 given in the file (its cells' formats differing, or only the
  first cell present) unmerged; merged then unmerged in one run; the brief's repro (Results,
  B2:B3 merged) unmerged;
* **protect**: Protect Sheet with no password, with a password, with every allowance, and with
  selection limited to unlocked cells;
* **unprotect**: Excel's own SHA-512 protection (the saved file of ``protect_password``) and a
  legacy ``password`` hash, unprotected with the right and a wrong password;
* **hide**: a row, a column and two columns hidden; a hidden row shown again; a row of height
  0 given in the file, as Excel saves it.

    caffeinate -d -i -u python3 crates/ooxml-oracle/excel/probes/merge_probe.py [CASE...]

writes crates/ooxml-oracle/excel/observations/merge-excel.json; with case names, runs only
those and replaces their entries in it (the rest kept as measured).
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

OUT = HERE.parent / "observations" / "merge-excel.json"
LOCALE = "en_US"
STYLES = (DECL + f'<styleSheet xmlns="{MAIN}"><fonts count="3"><font><sz val="11"/><name val="Calibri"/></font>'
          '<font><b/><sz val="11"/><name val="Calibri"/></font><font><i/><sz val="11"/><name val="Calibri"/></font>'
          '</fonts><fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill '
          'patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFFF00"/>'
          '<bgColor indexed="64"/></patternFill></fill></fills><borders count="3"><border><left/><right/><top/>'
          '<bottom/><diagonal/></border><border><left style="thin"><color auto="1"/></left><right style="thin">'
          '<color auto="1"/></right><top style="thin"><color auto="1"/></top><bottom style="thin"><color auto="1"/>'
          '</bottom><diagonal/></border><border><left/><right/><top/><bottom style="thick"><color auto="1"/>'
          '</bottom><diagonal/></border></borders>'
          '<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>'
          '<cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>'
          '<xf numFmtId="0" fontId="1" fillId="2" borderId="1" xfId="0" applyFont="1" applyFill="1" '
          'applyBorder="1"/><xf numFmtId="0" fontId="2" fillId="0" borderId="2" xfId="0" applyFont="1" '
          'applyBorder="1"/></cellXfs>'
          '<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>')


def text(cell: str, value: str, style: int = 0) -> str:
    s = f' s="{style}"' if style else ""
    return f'<c r="{cell}"{s} t="inlineStr"><is><t>{value}</t></is></c>'


def number(cell: str, value: int | None, style: int = 0) -> str:
    s = f' s="{style}"' if style else ""
    return f'<c r="{cell}"{s}><v>{value}</v></c>' if value is not None else f'<c r="{cell}"{s}/>'


FULL = ('<sheetData><row r="1">' + text("A1", "Id") + text("B1", "Result") + '</row>'
        '<row r="2">' + text("A2", "A") + number("B2", 1, 1) + number("C2", 3) + '</row>'
        '<row r="3">' + text("A3", "B") + number("B3", 2, 2) + number("C3", None, 2) + '</row>'
        '<row r="4">' + text("A4", "C") + number("B4", 4) + '</row></sheetData>')
#: Only the merged area's first cell present.
FIRST_ONLY = ('<sheetData><row r="1">' + text("A1", "Id") + '</row>'
              '<row r="2">' + text("A2", "A") + number("B2", 1, 1) + '</row>'
              '<row r="3">' + text("A3", "B") + '</row></sheetData>')
#: Borders: the area's first cell boxed (thin), every other cell plain; and the other way round.
BOX_FIRST = ('<sheetData><row r="2">' + number("B2", 1, 1) + number("C2", None) + '</row>'
             '<row r="3">' + number("B3", None) + number("C3", None) + '</row></sheetData>')
BOX_LAST = ('<sheetData><row r="2">' + number("B2", 1) + number("C2", None) + '</row>'
            '<row r="3">' + number("B3", None) + number("C3", None, 1) + '</row></sheetData>')
BOX_EDGE = ('<sheetData><row r="2">' + number("B2", 1) + number("C2", None, 2) + '</row>'
            '<row r="3">' + number("B3", None) + number("C3", None) + '</row></sheetData>')
#: The brief's repro: Results with [Id, Result], [A, blank], [B, blank], B2:B3 merged.
REPRO = ('<sheetData><row r="1">' + text("A1", "Id") + text("B1", "Result") + '</row>'
         '<row r="2">' + text("A2", "A") + '</row><row r="3">' + text("A3", "B") + '</row></sheetData>')
ZERO_HEIGHT = ('<sheetData><row r="1">' + text("A1", "Id") + '</row><row r="2" ht="0" customHeight="1">'
               + text("A2", "A") + '</row><row r="3">' + text("A3", "B") + '</row></sheetData>')
HIDDEN_ROW = ('<sheetData><row r="1">' + text("A1", "Id") + '</row><row r="2" hidden="1">'
              + text("A2", "A") + '</row><row r="3">' + text("A3", "B") + '</row></sheetData>')
MERGED = '<mergeCells count="1"><mergeCell ref="B2:C3"/></mergeCells>'
EVERY = "cells,columns,rows,inscols,insrows,links,delcols,delrows,sort,filter,pivot"


def legacy_hash(password: str) -> str:
    """ECMA-376 Part 4, 14.7.1: the 16-bit hash Excel 2003 and before kept (``password``)."""
    value = 0
    for char in reversed(password):
        value = ((value >> 14) & 0x01) | ((value << 1) & 0x7FFF)
        value ^= ord(char)
    value = ((value >> 14) & 0x01) | ((value << 1) & 0x7FFF)
    value ^= len(password) ^ 0xCE4B
    return f"{value:04X}"


def sheet(data: str, after: str = "", before: str = "") -> str:
    return DECL + f'<worksheet xmlns="{MAIN}">{before}{data}{after}</worksheet>'


#: name -> (the sheet given, steps).
CASES = {
    "merge_over_values": (sheet(FULL), ["merge|F|B2:C3|"]),
    "unmerge_given": (sheet(FULL, MERGED), ["unmerge|F|B2:C3|"]),
    "unmerge_first_only": (sheet(FIRST_ONLY, MERGED), ["unmerge|F|B2:C3|"]),
    "merge_then_unmerge": (sheet(FULL), ["merge|F|B2:C3|", "unmerge|F|B2:C3|"]),
    "unmerge_repro": (sheet(REPRO, '<mergeCells count="1"><mergeCell ref="B2:B3"/></mergeCells>'),
                      ["unmerge|F|B2:B3|"]),
    "merge_title_row": (sheet(FULL), ["merge|F|A1:C1|"]),
    "merge_box_first": (sheet(BOX_FIRST), ["merge|F|B2:C3|"]),
    "merge_box_last": (sheet(BOX_LAST), ["merge|F|B2:C3|"]),
    "merge_bottom_edge_top_right": (sheet(BOX_EDGE), ["merge|F|B2:C3|"]),
    "protect_default": (sheet(FULL), ["protect|F||"]),
    "protect_password": (sheet(FULL), ["protect|F|secret|"]),
    "protect_every_allowance": (sheet(FULL), [f"protect|F|secret|{EVERY}"]),
    "protect_unlocked_only": (sheet(FULL), ["unlocked_only|F||", "protect|F||"]),
    "unprotect_legacy": (sheet(FULL, f'<sheetProtection password="{legacy_hash("secret")}" sheet="1" '
                                     'objects="1" scenarios="1"/>'), ["unprotect|F|secret|"]),
    "unprotect_legacy_wrong": (sheet(FULL, f'<sheetProtection password="{legacy_hash("secret")}" sheet="1" '
                                           'objects="1" scenarios="1"/>'), ["unprotect|F|wrong|"]),
    "unprotect_none_with_password": (sheet(FULL, '<sheetProtection sheet="1" objects="1" scenarios="1"/>'),
                                     ["unprotect|F|secret|"]),
    "hide_row": (sheet(FULL), ["hide|F|3:3|"]),
    "hide_column": (sheet(FULL), ["hide|F|B:B|"]),
    "hide_columns": (sheet(FULL), ["hide|F|C:D|"]),
    "unhide_row": (sheet(HIDDEN_ROW), ["unhide|F|2:2|"]),
}
#: Resaved as given: (the sheet).
RESAVED = {"zero_height_row": sheet(ZERO_HEIGHT)}


def parts(path: Path) -> dict:
    with zipfile.ZipFile(path) as archive:
        names = archive.namelist()
        sheet_text = archive.read("xl/worksheets/sheet1.xml").decode("utf-8")
        styles = archive.read("xl/styles.xml").decode("utf-8")
        strings = (archive.read("xl/sharedStrings.xml").decode("utf-8")
                   if "xl/sharedStrings.xml" in names else None)
    keep: dict = {}
    for tag in ("sheetData", "mergeCells", "sheetProtection", "cols", "sheetFormatPr"):
        found = (re.search(rf"<{tag}\b[^>]*?(?<!/)>.*?</{tag}>", sheet_text, re.S)
                 or re.search(rf"<{tag}\b[^>]*/>", sheet_text))
        keep[tag] = found.group(0) if found else None
    found = re.search(r"<cellXfs\b.*?</cellXfs>", styles, re.S)
    keep["cellXfs"] = found.group(0) if found else None
    found = re.search(r"<borders\b.*?</borders>", styles, re.S)
    keep["borders"] = found.group(0) if found else None
    keep["sharedStrings"] = strings
    return keep


def main(only: list[str]) -> int:
    unknown = [name for name in only if name not in CASES]
    if unknown:
        print("unknown case(s):", ", ".join(unknown), "; the cases:", ", ".join(CASES), file=sys.stderr)
        return 2
    if only:
        observed = json.loads(OUT.read_text(encoding="utf-8"))
        with oracle.session() as excel:
            excel.launch(LOCALE, "en-US")
            for name in only:
                given, steps = CASES[name]
                got = excel.operate(package(given, STYLES), steps, name=f"merge-{name}", script=oracle.MERGE_SCRIPT)
                entry = {"given": given, "steps": steps, "outcome": got.outcome, "detail": got.detail}
                if got.ok and got.saved is not None:
                    entry["saved"] = parts(got.saved)
                observed["cases"][name] = entry
                print(name, got.outcome, got.detail, flush=True)
        OUT.write_text(json.dumps(observed, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
        print("wrote", OUT)
        return 0
    observed: dict = {
        "what": "merge and unmerge, protect and unprotect, hide and unhide as Excel writes them after its own "
                "commands (round 61, r61-merge); the steps are excel_merge.applescript's",
        "excel": oracle_version(),
        "locale": LOCALE,
        "styles": STYLES,
        "cases": {},
    }
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        saved_password = None
        for name, (given, steps) in CASES.items():
            got = excel.operate(package(given, STYLES), steps, name=f"merge-{name}", script=oracle.MERGE_SCRIPT)
            entry: dict = {"given": given, "steps": steps, "outcome": got.outcome, "detail": got.detail}
            if got.ok and got.saved is not None:
                entry["saved"] = parts(got.saved)
                if name == "protect_password":
                    saved_password = got.saved.read_bytes()
            observed["cases"][name] = entry
            print(name, got.outcome, got.detail, json.dumps(entry.get("saved", {}).get("sheetProtection")),
                  flush=True)
        if saved_password is not None:
            for name, password in (("unprotect_sha512", "secret"), ("unprotect_sha512_wrong", "wrong")):
                got = excel.operate(saved_password, [f"unprotect|F|{password}|"], name=f"merge-{name}",
                                    script=oracle.MERGE_SCRIPT)
                entry = {"given": "the saved file of protect_password", "steps": [f"unprotect|F|{password}|"],
                         "outcome": got.outcome, "detail": got.detail}
                if got.ok and got.saved is not None:
                    entry["saved"] = parts(got.saved)
                observed["cases"][name] = entry
                print(name, got.outcome, got.detail, flush=True)
        for name, given in RESAVED.items():
            got = excel.resave(package(given, STYLES), name=f"merge-{name}")
            entry = {"given": given, "outcome": got.outcome, "detail": got.detail}
            if got.ok and got.saved is not None:
                entry["saved"] = parts(got.saved)
            observed["cases"][name] = entry
            print(name, got.outcome, flush=True)
    OUT.write_text(json.dumps(observed, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print("wrote", OUT)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
