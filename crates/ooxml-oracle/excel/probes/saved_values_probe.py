#!/usr/bin/env python3
"""What Excel shows of a formula's saved value when it opens a workbook (Phase 4 E1, the
saved-value trust): for each case, a made-up workbook whose formulas' saved values (``<v>``)
are deliberately not what the formulas give (A1 is 2; B1 ``=A1*10`` saved as 999, B2
``=A1+1`` saved as 777), opened by Excel, its cells read before anything else is done
(``excel_values.applescript``), then saved.  Excel showing 999 and 777 kept the saved values;
showing 20 and 3 means it recalculated on open.  The saved file's ``<v>`` and ``calcPr`` are
recorded too.

Cases, a minimal made-up workbook: ``saved`` (``calcPr calcId`` of the Excel measured,
automatic calculation), ``absent`` (B1 and B2 with no ``<v>``), ``full_calc_on_load``
(``fullCalcOnLoad="1"``), ``manual`` (``calcMode="manual"``), ``older_engine`` (``calcId`` of
Excel 2007, 124519), ``no_calc_pr`` (no ``calcPr``), ``with_file_version`` (``saved`` with the
``fileVersion`` Excel writes), ``with_calc_features`` (``saved`` with the ``calcFeatures``
extension Excel writes after ``calcPr``) and ``with_file_version_and_calc_features`` (both).  Then the same questions of the workbook Excel saved from
``saved`` (``excel_*``), its ``<v>`` set back to 999 and 777: as Excel saved it, and each
with one thing changed (no ``fileVersion``, no calculation chain, no ``calcFeatures``, no styles, ``fullCalcOnLoad``,
``calcMode="manual"``, an older ``calcId``, no ``<v>``), and two with two things or a later
engine (X1): ``calcMode="manual"`` with an older ``calcId``, and a ``calcId`` above Excel's own.

    python crates/ooxml-oracle/excel/probes/saved_values_probe.py

writes crates/ooxml-oracle/excel/observations/saved-values-excel.json.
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

OUT = HERE.parent / "observations" / "saved-values-excel.json"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"

#: The calcId Excel for Mac 16.106 writes (read from a workbook it saved).
CURRENT = "191029"

#: What Excel 16.106 writes before ``workbookPr``, and after ``calcPr`` (read from a workbook it
#: saved).
FILE_VERSION = '<fileVersion appName="xl" lastEdited="7" lowestEdited="7" rupBuild="10208"/>'
CALC_FEATURES = (
    '<extLst><ext uri="{B58B0392-4F1F-4190-BB64-5DF3571DCE5F}" '
    'xmlns:xcalcf="http://schemas.microsoft.com/office/spreadsheetml/2018/calcfeatures">'
    '<xcalcf:calcFeatures><xcalcf:feature name="microsoft.com:RD"/>'
    '<xcalcf:feature name="microsoft.com:Single"/><xcalcf:feature name="microsoft.com:FV"/>'
    '<xcalcf:feature name="microsoft.com:CNMTM"/><xcalcf:feature name="microsoft.com:LET_WF"/>'
    '<xcalcf:feature name="microsoft.com:LAMBDA_WF"/>'
    '<xcalcf:feature name="microsoft.com:ARRAYTEXT_WF"/></xcalcf:calcFeatures></ext></extLst>')

CASES = {
    "saved": {"calc_pr": f'<calcPr calcId="{CURRENT}"/>', "values": True},
    "absent": {"calc_pr": f'<calcPr calcId="{CURRENT}"/>', "values": False},
    "full_calc_on_load": {"calc_pr": f'<calcPr calcId="{CURRENT}" fullCalcOnLoad="1"/>', "values": True},
    "manual": {"calc_pr": f'<calcPr calcId="{CURRENT}" calcMode="manual"/>', "values": True},
    "older_engine": {"calc_pr": '<calcPr calcId="124519"/>', "values": True},
    "no_calc_pr": {"calc_pr": "", "values": True},
    "with_file_version": {"calc_pr": f'<calcPr calcId="{CURRENT}"/>', "values": True,
                          "file_version": FILE_VERSION},
    "with_calc_features": {"calc_pr": f'<calcPr calcId="{CURRENT}"/>' + CALC_FEATURES, "values": True},
    "with_file_version_and_calc_features": {"calc_pr": f'<calcPr calcId="{CURRENT}"/>' + CALC_FEATURES,
                                            "values": True, "file_version": FILE_VERSION},
}

#: Changes to the workbook Excel saved from ``saved``, each a part's text replaced
#: (``(part, old, new)``; ``new`` None removes the part).
EXCEL_CASES = {
    "excel_saved": [],
    "excel_no_file_version": [("xl/workbook.xml", re.compile(r"<fileVersion[^>]*/>"), "")],
    "excel_no_calc_chain": [("xl/calcChain.xml", None, None),
                            ("xl/_rels/workbook.xml.rels", re.compile(r'<Relationship [^>]*calcChain[^>]*/>'), ""),
                            ("[Content_Types].xml", re.compile(r'<Override [^>]*calcChain[^>]*/>'), "")],
    "excel_full_calc_on_load": [("xl/workbook.xml", re.compile(r"<calcPr "), '<calcPr fullCalcOnLoad="1" ')],
    "excel_manual": [("xl/workbook.xml", re.compile(r"<calcPr "), '<calcPr calcMode="manual" ')],
    "excel_older_engine": [("xl/workbook.xml", re.compile(r'calcId="\d+"'), 'calcId="124519"')],
    "excel_no_calc_features": [("xl/workbook.xml", re.compile(r"<extLst>.*</extLst>"), "")],
    "excel_no_styles": [("xl/styles.xml", None, None),
                        ("xl/_rels/workbook.xml.rels", re.compile(r'<Relationship [^>]*styles[^>]*/>'), ""),
                        ("[Content_Types].xml", re.compile(r'<Override [^>]*styles[^>]*/>'), "")],
    "excel_absent": [("xl/worksheets/sheet1.xml", re.compile(r"<v>999</v>|<v>777</v>"), "")],
    # X1 (2026-12-02): which reason a manual workbook of an older engine is stale for, and
    # whether a calcId above Excel's own keeps the saved values ("at least" its engine's)
    "excel_manual_older_engine": [("xl/workbook.xml", re.compile(r"<calcPr "), '<calcPr calcMode="manual" '),
                                  ("xl/workbook.xml", re.compile(r'calcId="\d+"'), 'calcId="124519"')],
    "excel_newer_engine": [("xl/workbook.xml", re.compile(r'calcId="\d+"'), 'calcId="999999"')],
}


def workbook(calc_pr: str, values: bool, file_version: str = "") -> bytes:
    b1 = "<v>999</v>" if values else ""
    b2 = "<v>777</v>" if values else ""
    parts = {
        "[Content_Types].xml": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
            '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
            '</Types>'),
        "_rels/.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>'
            '</Relationships>'),
        "xl/_rels/workbook.xml.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>'
            '</Relationships>'),
        "xl/workbook.xml": (
            f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            f'<workbook xmlns="{MAIN}" xmlns:r="{REL}">{file_version}<sheets>'
            f'<sheet name="Calc" sheetId="1" r:id="rId1"/></sheets>{calc_pr}</workbook>'),
        "xl/worksheets/sheet1.xml": (
            f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            f'<worksheet xmlns="{MAIN}"><sheetData>'
            f'<row r="1"><c r="A1"><v>2</v></c><c r="B1"><f>A1*10</f>{b1}</c></row>'
            f'<row r="2"><c r="B2"><f>A1+1</f>{b2}</c></row>'
            f'</sheetData></worksheet>'),
    }
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in parts.items():
            archive.writestr(name, text)
    return out.getvalue()


def changed(data: bytes, changes) -> bytes:
    """The package ``data`` with its saved values set back to 999 and 777, and ``changes``."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as target:
        for info in source.infolist():
            text = source.read(info.filename)
            if info.filename == "xl/worksheets/sheet1.xml":
                text = text.replace(b"<v>20</v>", b"<v>999</v>").replace(b"<v>3</v>", b"<v>777</v>")
            removed = False
            for part, old, new in changes:
                if part != info.filename:
                    continue
                if old is None:
                    removed = True
                else:
                    text = old.sub(new, text.decode()).encode()
            if not removed:
                target.writestr(info.filename, text)
    return out.getvalue()


def saved_facts(path: Path) -> dict:
    with zipfile.ZipFile(path) as archive:
        sheet = archive.read("xl/worksheets/sheet1.xml").decode()
        book = archive.read("xl/workbook.xml").decode()
    cells = {}
    for ref in ("B1", "B2"):
        found = re.search(rf'<c r="{ref}"[^>]*>(.*?)</c>', sheet)
        value = re.search(r"<v>(.*?)</v>", found.group(1)) if found else None
        cells[ref] = value.group(1) if value else None
    calc = re.search(r"<calcPr[^>]*/>", book)
    return {"values": cells, "calcPr": calc.group(0) if calc else None}


def excel_version() -> str:
    plist = oracle.EXCEL_APP / "Contents" / "Info.plist"
    found = subprocess.run(["defaults", "read", str(plist), "CFBundleShortVersionString"],
                           capture_output=True, text=True)
    return found.stdout.strip()


def main() -> int:
    observed: dict = {
        "_about": (
            "What Excel for Mac shows of a formula's saved value when it opens a workbook, for "
            "the saved-value trust (Phase 4 E1; ooxml-sheets' Cache): made-up workbooks with "
            "A1 = 2, B1 =A1*10 saved as 999 and B2 =A1+1 saved as 777 (or with no saved value), "
            "each case's calcPr as given. 'shown': each cell's value as Excel's object model "
            "gave it right after the open, and the application's calculation mode; 'saved': "
            "the <v> and calcPr of the file Excel then saved. Shown 999/777: the saved values "
            "kept; 20/3: recalculated on open. Regenerate with python "
            "crates/ooxml-oracle/excel/probes/saved_values_probe.py."),
        "excel": excel_version(),
    }
    with oracle.session() as excel:
        inputs = {name: workbook(case["calc_pr"], case["values"], case.get("file_version", ""))
                  for name, case in CASES.items()}
        for name in list(inputs) + list(EXCEL_CASES):
            if name in EXCEL_CASES:
                base = observed["saved"].get("_saved_bytes")
                if base is None:
                    continue
                data = changed(base, EXCEL_CASES[name])
                case = {"calc_pr": "as Excel saved it", "values": name != "excel_absent"}
            else:
                data = inputs[name]
                case = CASES[name]
            shown_file = oracle.ORACLE_DIR / f"saved-values-{name}-shown.txt"
            outcome = excel.operate(data, [f"read|Calc|B1:B2|{shown_file}"], name=f"saved-values-{name}",
                                    script=oracle.VALUES_SCRIPT)
            entry: dict = {"calcPr": case["calc_pr"] or None, "values written": case["values"],
                           "outcome": outcome.outcome}
            if outcome.detail:
                entry["detail"] = outcome.detail
            if shown_file.exists():
                lines = [line.split("\t") for line in shown_file.read_text().splitlines() if line]
                entry["shown"] = {key: value for key, value in lines}
            if outcome.saved is not None:
                entry["saved"] = saved_facts(outcome.saved)
                if name == "saved":
                    entry["_saved_bytes"] = outcome.saved.read_bytes()
            if name in EXCEL_CASES:
                entry["calcPr"] = "as Excel saved it"
                entry["changed"] = [f"{part}: {'removed' if old is None else old.pattern + ' -> ' + new}"
                                    for part, old, new in EXCEL_CASES[name]]
            observed[name] = entry
            print(name, json.dumps({k: v for k, v in entry.items() if k != "_saved_bytes"}, ensure_ascii=False))
    observed["saved"].pop("_saved_bytes", None)
    OUT.write_text(json.dumps(observed, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"wrote {OUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
