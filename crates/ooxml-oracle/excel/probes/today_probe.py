#!/usr/bin/env python3
"""What Excel gives TODAY() and NOW(), and which saved values that rest on them it keeps when it
opens a workbook (lane fx-f4c): small made-up workbooks, one a question.

    caffeinate -d -i -u python crates/ooxml-oracle/excel/probes/today_probe.py [question ...]

writes the questions named (default: every one not measured yet) into
crates/ooxml-oracle/excel/observations/today-excel.json.  Stops after two failures.

``plain``, first: that Excel opens, calculates and answers at all.  ``resolution``, ``one_moment``,
``from_1904`` and ``in_arrays`` are calculated by Excel on open and read from the file it saved.
The ``kept_*`` questions: a workbook Excel itself calculated and saved (its own ``calcPr``,
``fileVersion`` and ``calcFeatures``, all recorded), then only ``<v>`` texts changed in it, to ones
no formula gives; opened again, what each cell shows before anything else is done says whether
Excel kept or calculated it.  ``manual`` ones run in a session of their own, after which a new
workbook's calculation mode is asked.
"""

from __future__ import annotations

import datetime
import io
import json
import re
import sys
import time
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from calculated_probe import parts  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "today-excel.json"
SHEET = "xl/worksheets/sheet1.xml"
HEAVY = "0*SUMPRODUCT(ROW($1:$300000)*ROW($1:$300000))"

#: The cells of the ``kept_*`` workbooks, sheet Calc, and the saved text each is changed to.
KEPT = {
    "D1": 2,
    "A1": "=TODAY()", "B1": "=A1+1", "B2": "=B1*2",
    "C1": "=5*D1", "C2": "=C1+1",
    "E1": "=IF(D1=2,D1,TODAY())", "E2": "=IF(D1=2,D1,A1)", "E3": "=COUNT(A1:A1)", "E4": "=Other!A1",
    "G1": '=INDIRECT("D1")', "G2": "=G1+1", "H1": "=Day+1",
}
CHANGED = {"A1": 40000, "B1": 41000, "B2": 42000, "C1": 777, "C2": 778, "E1": 101, "E2": 102, "E3": 103,
           "E4": 104, "G1": 105, "G2": 106, "H1": 107}
KEPT_BOOK = {"sheets": {"Calc": KEPT, "Other": {"A1": "=Calc!A1+2"}}, "names": [("Day", None, "TODAY()")]}
NOW_BOOK = {"sheets": {"Calc": {"D1": 2, "A1": "=NOW()", "B1": "=A1+1", "C1": "=5*D1"}}}
NOW_CHANGED = {"A1": 40000.5, "B1": 41000, "C1": 777}

CALCULATED = {
    "plain": {"sheets": {"R": {"A1": 2, "B1": "=A1*10"}}},
    "resolution": {"sheets": {"R": {
        "A1": "=NOW()", "A2": "=NOW()*86400", "A3": "=(NOW()-TODAY())*86400", "A4": "=TODAY()"}}},
    "one_moment": {"sheets": {"R": {
        "A1": "=NOW()=NOW()", "A2": "=INT(NOW())=TODAY()", "A3": f"=NOW()+{HEAVY}-NOW()",
        **{f"B{n}": "=NOW()" if n % 2 else f"=NOW()+{HEAVY}" for n in range(1, 81)},
        "A4": "=MAX(B1:B80)-MIN(B1:B80)"}}},
    "from_1904": {"date1904": True, "sheets": {"R": {
        "A1": "=TODAY()", "A2": "=NOW()", "A3": "=INT(NOW())=TODAY()", "A4": "=A1+1"}}},
    "in_arrays": {"sheets": {"R": {
        "A1": 43831, "A2": 73050, "A3": 2, "A5": "x", **{f"B{n}": "=" + f for n, f in enumerate((
            "SUMPRODUCT((A1:A3<=TODAY())*1)", "SUMPRODUCT((A1:A3<=NOW())*1)", "SUMPRODUCT((A1:A3>TODAY())*A1:A3)",
            'COUNTIF(A1:A3,"<="&TODAY())', 'SUMIF(A1:A3,"<"&NOW())', 'IF(A1<TODAY(),"late","open")', 'TODAY()&""',
            'NOW()&""', "SUM(TODAY(),1)", "MAX(A1:A3,TODAY())", "TODAY()-A1", "INT(NOW())", "SUMPRODUCT(TODAY()*1)",
            "MOD(TODAY(),7)", "ISNUMBER(NOW())", "TODAY()=NOW()"), 1)}}}},
}
#: The formulas whose ``ca="1"`` is taken off, and those given one.
MARKS = {"kept_no_marks": ([ref for ref in CHANGED if ref not in ("C1", "C2", "E2")], []),
         "kept_marks_moved": (["B1", "B2", "E3"], ["C1"])}
#: ``kept_*``: the workbook, the cells changed, and whether in manual calculation.
OPENED = {
    "kept_automatic": (KEPT_BOOK, CHANGED, False),
    # TODAY's own saved value left right: are its dependents calculated all the same?
    "kept_same_day": (KEPT_BOOK, {ref: v for ref, v in CHANGED.items() if ref != "A1"}, False),
    "kept_now": (NOW_BOOK, NOW_CHANGED, False),
    # is it the mark (``ca="1"``) Excel writes on such a formula that it goes by, or the formula?
    "kept_no_marks": (KEPT_BOOK, CHANGED, False),
    "kept_marks_moved": (KEPT_BOOK, CHANGED, False),
    "kept_manual": (KEPT_BOOK, CHANGED, True),
    "kept_now_manual": (NOW_BOOK, NOW_CHANGED, True),
}


def serial() -> float:
    """The machine's local time as Excel counts days."""
    since = datetime.datetime.now() - datetime.datetime(1899, 12, 30)
    return since / datetime.timedelta(days=1)


def packed(book: dict) -> bytes:
    """``book`` as a workbook no earlier run has given Excel: its answers are kept by content."""
    first = next(iter(book["sheets"]))
    fresh = {**book, "sheets": {**book["sheets"], first: {**book["sheets"][first], "Z99": time.time()}}}
    stream = io.BytesIO()
    with zipfile.ZipFile(stream, "w", zipfile.ZIP_DEFLATED) as archive:
        for part, text in parts(fresh).items():
            archive.writestr(part, text)
    return stream.getvalue()


def cells(data: bytes) -> dict[str, str]:
    """The first sheet's formula cells as written."""
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        sheet = archive.read(SHEET).decode()
    return {ref: whole for whole, ref in re.findall(r'(<c r="([A-Z]+\d+)"(?:[^>]*[^/])?>.*?</c>)', sheet) if "<f" in whole}


def about(data: bytes) -> dict:
    """What says who saved a workbook last, and how it is calculated."""
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        book = archive.read("xl/workbook.xml").decode()
        app = archive.read("docProps/app.xml").decode() if "docProps/app.xml" in archive.namelist() else ""
        chain = "xl/calcChain.xml" in archive.namelist()
    found = {name: re.search(rf"<{name}[ />][^>]*>", book) for name in ("fileVersion", "workbookPr", "calcPr")}
    properties = re.findall(r"<(Application|AppVersion)>(.*?)</", app)
    return {**{name: m and m.group(0) for name, m in found.items()}, "calcFeatures": "calcFeatures" in book,
            "calcChain": chain, **dict(properties)}


def changed(data: bytes, values: dict, manual: bool, off: list[str], on: list[str]) -> bytes:
    """``data`` with the saved values of ``values`` in place of its own and its marks taken
    ``off`` and put ``on``, else as it is."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as target:
        for info in source.infolist():
            text = source.read(info.filename)
            if info.filename == SHEET:
                sheet = text.decode()
                for ref, value in values.items():
                    sheet, n = re.subn(rf'(<c r="{ref}"[^>]*>.*?<v>)[^<]*(</v>)', rf"\g<1>{value}\g<2>", sheet, count=1)
                    assert n == 1, ref
                for ref in off:
                    sheet, n = re.subn(rf'(<c r="{ref}"[^>]*><f) ca="1">', r"\1>", sheet)
                    assert n == 1, ref
                for ref in on:
                    sheet, n = re.subn(rf'(<c r="{ref}"[^>]*><f)>', r'\1 ca="1">', sheet)
                    assert n == 1, ref
                text = sheet.encode()
            if manual and info.filename == "xl/workbook.xml":
                text = text.replace(b"<calcPr ", b'<calcPr calcMode="manual" ')
            target.writestr(info.filename, text)
    return out.getvalue()


class Failed(Exception):
    pass


def run(excel, name: str, data: bytes, area: str, again: int = 0, sheet: str = "R") -> dict:
    """Excel opens ``data``: what ``area`` shows then, after each of ``again`` calculations, and
    what it saves."""
    files = [oracle.ORACLE_DIR / f"today-{name}-{n}.txt" for n in range(again + 1)]
    steps = [f"{'again' if n else 'read'}|{sheet}|{area}|{file}" for n, file in enumerate(files)]
    before = serial()
    outcome = excel.operate(data, steps, name=f"today-{name}", script=oracle.VALUES_SCRIPT)
    after = serial()
    print(name, outcome.outcome, outcome.detail, f"{outcome.seconds:.1f} s", flush=True)
    if not outcome.ok:
        raise Failed(name)
    shown = [dict(line.split("\t") for line in file.read_text().splitlines() if line) for file in files]
    for file in files:
        file.unlink()
    saved = outcome.saved.read_bytes()
    return {"local_time": [before, after], "seconds": round(outcome.seconds, 2), "shown": shown if again else shown[0],
            "saved": cells(saved), "_bytes": saved}


def ask(excel, name: str) -> dict:
    if name in CALCULATED:
        area = {"plain": "A1:B1", "resolution": "A1:A4", "one_moment": "A1:A4", "from_1904": "A1:A4", "in_arrays": "B1:B16"}
        return run(excel, name, packed(CALCULATED[name]), area[name], again=20 if name == "resolution" else 0)
    book, values, manual = OPENED[name]
    made = excel.resave(packed(book), name=f"today-{name}-made")
    print(name, "made:", made.outcome, made.detail, flush=True)
    if not made.ok:
        raise Failed(name)
    own = made.saved.read_bytes()
    off, on = MARKS.get(name, ([], []))
    given = changed(own, values, manual, off, on)
    found = run(excel, name, given, "A1:H4", sheet="Calc")
    return {"made_by_excel": cells(own), "given": {"changed": values, "marks_off": off, "marks_on": on, **about(given)}, **found,
            "saved_as": about(found["_bytes"])}


def main(names: list[str]) -> int:
    kept = json.loads(OUT.read_text(encoding="utf-8"))["questions"] if OUT.exists() else {}
    names = names or [n for n in (*CALCULATED, *OPENED) if n not in kept]
    failures = 0
    automatic = [n for n in names if not n.endswith("_manual")]
    for group in (automatic, [n for n in names if n not in automatic]):
        if not group or failures > 1:
            continue
        with oracle.session() as excel:
            for name in group:
                try:
                    kept[name] = {k: v for k, v in ask(excel, name).items() if k != "_bytes"}
                except Failed:
                    failures += 1
                    if failures > 1:
                        break
        if group is not automatic:
            with oracle.session() as excel:
                found = run(excel, "after_manual", packed(CALCULATED["plain"]), "A1:B1")
                kept["after_manual"] = {k: v for k, v in found.items() if k != "_bytes"}
    text = {"_about": "What Excel for Mac gives TODAY() and NOW() (en_US), and which saved values resting on them it keeps "
            "on open. shown: each cell's value as Excel's object model gave it right after opening (then after each "
            "`calculate`), and the calculation mode; saved: the formula cells of the file Excel then wrote; local_time: "
            "the machine's own, before and after, as a serial. Regenerate with python "
            "crates/ooxml-oracle/excel/probes/today_probe.py.", "excel": oracle_version(), "questions": kept}
    OUT.write_text(json.dumps(text, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    return min(failures, 1)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
