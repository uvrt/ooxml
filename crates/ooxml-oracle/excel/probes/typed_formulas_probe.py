#!/usr/bin/env python3
"""How Excel stores a formula a person types with a table's own row (`[@Qty]`), and what it gives
for the same text put in a file as typed (lane fx-f10), on the made-up `Sales` table (A1:D5, a
totals row) of ``calculated_probe.py`` and a table of odd column names.

    caffeinate -d -i -u python crates/ooxml-oracle/excel/probes/typed_formulas_probe.py [again]

writes crates/ooxml-oracle/excel/observations/typed-formulas-excel.json: each case's ``typed``, its
``cell``, ``stored`` (the ``<f>`` Excel saved; null where it took no such text) and ``value``
(``[type, value]``), and for some ``in_file``, the value where a file holds the text as typed (or the
outcome where Excel did not open it).
"""

from __future__ import annotations

import io
import json
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from calculated_probe import MAIN, ODD, ODD_CELLS, SALES, TABLE, parts, values  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "typed-formulas-excel.json"

#: The text typed, by the cell it is typed in: D3 in the table's second row, F3 beside it on the
#: sheet, D5 in its totals row, R!A3 on another sheet.
CASES = {
    "T!D3": """
        [@Qty]*2
        [@[Qty]]*2
        [@[Unit '#''x']]]
        [@Unit '#''x']]
        [@qty]
        [@ Qty ]
        SUM([@[Qty]:[Unit '#''x']]])
        SUM([Qty])
        [Qty]
        COUNTA([@])
        COUNTA([])
        COUNTA([#Headers])
        SUM([[#This Row],[Qty]])
        SUM([#This Row])
        COUNTA([[#Headers],[Qty]])
        Sales[@Qty]*2
        sales[@qty]
        IF([@Item]="[@Qty]",1,[@Qty])
        SUM(INDIRECT("Sales[@Qty]"))
        [@Nope]
        [Nope]
        [@#Data]
        SUM([@[Item],[Qty]])
        SUM(Sales[[#This Row],[Qty]])
        SUM( [@Qty] , [@Qty] )
        Sales[[@Qty]]
        [[Qty]:[Unit '#''x']]]""",
    "T!F3": """
        Sales[@Qty]
        COUNTA(Sales[@])
        Sales[@[Qty]]
        SUM(Sales[@[Qty]:[Unit '#''x']]])
        Sales[@Nope]
        [@Qty]
        SUM([Qty])
        SUM(Sales[Qty])
        SUM(Sales[Nope])
        SUM(Nope[@Qty])
        SUM(Sales[@Qty]:Sales[@[Unit '#''x']]])
        Sales [@Qty]
        T!Sales[@Qty]
        COUNTA(Sales[#This Row])
        COUNTA(Sales[[#This Row]])
        XLOOKUP("Rug",A2:A4,B2:B4)
        CONCAT(A2:A4)
        IFS(B2>1,"x",TRUE,"y")
        STDEV.S(B2:B4)
        MAXIFS(B2:B4,A2:A4,"Rug")
        TEXTJOIN("-",TRUE,A2:A4)
        SUM(SORT(B2:B4))
        LET(x,B2,x+1)
        @B2:B4""",
    "T!D5": """
        [@Qty]
        SUM([Qty])""",
    "R!A3": """
        Sales[@Qty]
        [@Qty]""",
}
#: Those also put in a file as typed, a file each (one Excel does not open costs it a minute).
IN_FILE = {"[@Qty]*2", "[@[Qty]]*2", "COUNTA([@])", "SUM([Qty])", "Sales[@Qty]", "COUNTA(Sales[@])", "Sales[@[Qty]]",
           "SUM(Sales[@[Qty]:[Unit '#''x']]])", "Sales [@Qty]", "@B2:B4", "LET(x,B2,x+1)",
           'XLOOKUP("Rug",A2:A4,B2:B4)', "CONCAT(A2:A4)", 'IFS(B2>1,"x",TRUE,"y")', "STDEV.S(B2:B4)"}
#: Typed beside the table of odd names, in its one data row.
ODD_CASES = ["Odd[@[Net, gross]]", "Odd[@Net, gross]", "Odd[@a b]", "Odd[@[a b]]", "Odd[@x:y]", "Odd[@['@ home]]",
             "Odd[@'@ home]", "Odd[@it''s]", "Odd[@[it''s]]", "Odd[@Q1]", "Odd[@ünit]", "Odd[@['#no]]", "Odd[@'#no]",
             "SUM(Odd[@[Net, gross]:[a b]])", "Odd[@it's]"]
#: Beside a table whose names have the signs a formula escapes, the texts typed in its data row.
SIGNS = {"sheets": {"T": {"A1": "a@b", "B1": "n[1]", "C1": "x", "A2": 1, "B2": 2, "C2": 4}, "R": {"A1": 1}},
         "tables": [("T", "A1:C2", "Signs", ["a@b", "n[1]", "x"], 0)]}
SIGNS_CASES = ["Signs[@a@b]", "Signs[@[a@b]]", "Signs[@[a'@b]]", "Signs[@['[1']]]", "Signs[@[n'[1']]]", "SUM(Signs[a'@b])",
               "SUM(Signs[a@b])"]


def zipped(book: dict) -> bytes:
    stream = io.BytesIO()
    with zipfile.ZipFile(stream, "w", zipfile.ZIP_DEFLATED) as archive:
        for part, text in parts(book).items():
            archive.writestr(part, text)
    return stream.getvalue()


BOOKS = {"Sales": {"sheets": {"T": TABLE, "R": {"A1": 1}}, "tables": SALES},
         "Odd": {"sheets": {"T": ODD_CELLS, "R": {"A1": 1}}, "tables": ODD}, "Signs": SIGNS}


def book(name: str, at: str, formula: str) -> dict:
    """The book with the text as typed in the cell."""
    sheet, cell = at.split("!")
    given = BOOKS[name]["sheets"]
    return {**BOOKS[name], "sheets": {**given, sheet: {**given[sheet], cell: "=" + formula}}}


def stored(path: Path, at: str) -> str | None:
    """The formula Excel saved in the cell, with what its `f` element says beside it."""
    sheet, cell = at.split("!")
    with zipfile.ZipFile(path) as archive:
        root = ElementTree.fromstring(archive.read(f"xl/worksheets/sheet{1 if sheet == 'T' else 2}.xml"))
    found = root.find(f".//{{{MAIN}}}c[@r='{cell}']/{{{MAIN}}}f")
    if found is not None and found.get("t") == "shared" and not found.text:
        # filled down the table's column: one text for all, none of these with a relative cell
        found = next(f for f in root.iter(f"{{{MAIN}}}f") if f.get("si") == found.get("si") and f.text)
    if found is None:
        return None
    return (found.text or "") + (" <array>" if found.get("t") == "array" else "")


def main(again: bool) -> int:
    given = [("Sales", at, line.strip()) for at, lines in CASES.items() for line in lines.strip().splitlines()]
    given += [("Odd", "T!K2", text) for text in ODD_CASES] + [("Signs", "T!K2", text) for text in SIGNS_CASES]
    cases = [] if again or not OUT.exists() else json.loads(OUT.read_text(encoding="utf-8"))["cases"]
    known = {(c["table"], c["cell"], c["typed"]) for c in cases}
    failed = 0
    with oracle.session() as excel:
        for name, at, text in given:
            if (name, at, text) in known:
                continue
            filled = book(name, at, text)
            sheet, cell = at.split("!")
            typed = excel.operate(zipped(BOOKS[name]), [f"text|{sheet}|{cell}|={text}"], name="typed",
                                  script=oracle.WRITE_SCRIPT)
            case = {"table": name, "cell": at, "typed": text, "stored": None, "value": None}
            if typed.ok:
                case["stored"] = stored(typed.saved, at)
                case["value"] = values(typed.saved, filled).get(sheet, {}).get(cell)
            said = [typed.outcome, typed.detail]
            if text in IN_FILE and name == "Sales" and at != "R!A3":
                in_file = excel.resave(zipped(filled), name="typed-file")
                case["in_file"] = values(in_file.saved, filled).get(sheet, {}).get(cell) if in_file.ok else in_file.outcome
                said += [in_file.outcome, in_file.detail]
            print(json.dumps(case, ensure_ascii=False), *said, flush=True)
            if typed.outcome not in ("ok", "refused"):
                failed = 1      # not an answer: run it again
                continue
            cases.append(case)
    about = ("What Excel for Mac (en_US) stores of a formula typed beside or in a table, and what the same text gives in "
             "a file; ``books`` the workbooks' parts before. Regenerate with python crates/ooxml-oracle/excel/probes/typed_formulas_probe.py again.")
    lines = ",\n".join("  " + json.dumps(c, ensure_ascii=False) for c in cases)
    OUT.write_text(f'{{\n "_about": {json.dumps(about)},\n "excel": {json.dumps(oracle_version())},\n "books": {json.dumps({name: parts(b) for name, b in BOOKS.items()}, ensure_ascii=False)},\n "cases": [\n{lines}\n ]\n}}\n',
                   encoding="utf-8")
    return failed


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:] == ["again"]))
