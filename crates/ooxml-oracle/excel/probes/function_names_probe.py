#!/usr/bin/env python3
"""How Excel stores the name of each function it knows (`XLOOKUP` as `_xlfn.XLOOKUP`), the names
`LET` and `LAMBDA` give (`_xlpm.x`), `@` and `#`, and what a file with the text as typed gives
(lane fx-f11). The names are those Excel's own app lists (its English function table,
``strman_0408.strings``); the prefixes are what it saves for each, typed in a cell.

    caffeinate -d -i -u python crates/ooxml-oracle/excel/probes/function_names_probe.py

writes crates/ooxml-oracle/excel/observations/function-names-excel.json: ``stored``, each name
Excel stores otherwise than typed; ``same``, those it stores as typed; ``unknown``, those it takes
as no function of its own (`#NAME?`); ``refused``, those it takes in no cell; and ``texts``: each
``typed`` with what Excel ``stored`` (null: not taken), its ``area`` where it is a dynamic array's
(``cm``), its ``value``, and ``in_file``, the value where a file holds the text as typed, and
``stored_in_file``, where it holds the stored one in a cell of its own, without ``cm``.
"""

from __future__ import annotations

import hashlib
import json
import plistlib
import re
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from calculated_probe import MAIN  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402
from typed_formulas_probe import zipped  # noqa: E402

OUT = HERE.parent / "observations" / "function-names-excel.json"
NAMES = oracle.EXCEL_APP / "Contents/Resources/en.lproj/strman_0408.strings"
#: Those that ask a service, or run something: typed where they are never calculated.
AWAY = {"COPILOT", "AGENT", "PY", "TRANSLATE", "DETECTLANGUAGE", "WEBSERVICE", "STOCKHISTORY", "IMAGE", "IMPORTCSV",
        "IMPORTTEXT", "PQSOURCE", "PQEVALUATE", "CALL", "REGISTER.ID", "RTD", "HYPERLINK"}
#: Names no cell of A1s is taken for.
GIVEN = {"LET": "LET(x,A1,x)", "LAMBDA": "LAMBDA(x,x)(A1)"}
#: Cells every workbook here holds, and its names: a LAMBDA of its own, one named as a function of
#: Excel's is, and a cell with such a name.
CELLS = {"A1": 3, "A2": 1, "A3": 2, "B1": "Rug", "B2": "Lamp", "B3": "Rug"}
DEFINED = [("Twice", "", "_xlfn.LAMBDA(_xlpm.x,_xlpm.x*2)"), ("TAKE", "", "_xlfn.LAMBDA(_xlpm.x,_xlpm.x*100)"),
           ("CONCAT", "", "T!$A$1"), ("rate", "", "T!$A$2"), ("DROP2", "", "7")]
#: The last of the texts also put in a file as typed (Excel asks to repair many such files, each found
#: by halves).
LAST_IN_FILE = "IFERROR(A1,0)"
TEXTS = """
    xlookup("Lamp",B1:B3,A1:A3)
    Concat(B1:B3)
    CONCAT (B1:B3)
    CONCAT+1
    _xlfn.CONCAT(B1:B3)
    _xlfn.concat(B1:B3)
    _xlws.SORT(A1:A3)
    _xlfn.SORT(A1:A3)
    _xlfn._xlws.SORT(A1:A3)
    "XLOOKUP("&A1
    IF(A1=3,CONCAT("CONCAT(",IFS(A1>1,"x",TRUE,"y")))
    Twice(A1)
    TAKE(A1)
    TAKE(A1:A3,1)
    NOSUCH(A1)
    NOSUCH.X(A1)
    LET(x,A1,x+1)
    LET(X,A1,x+1)
    LET(Rate,A1,rate*2)+rate
    LET(x,A1,y,x*2,x+y)
    LET( x , A1 , x )
    LET(x,A1,LET(x,x+1,x)+x)
    LET(x,A1,x)+LET(y,A2,y)
    LET(x,x,x)
    LET(x,A1,"x"&x)
    LET(x,A1:A3,SUM(x))
    LET(x,A1,y,A3,SUM(x:y))
    LET(x,A1,SUM(x:A3))
    LET(x,A1,SUM(A3:x))
    LET(ab,A1,cd,A3,SUM(ab:cd))
    LET(f,LAMBDA(x,x+1),f(A1))
    LET(SUM,A1,SUM(SUM,1))
    LET(CONCAT,A1,CONCAT+1)
    LET(XLOOKUP,LAMBDA(x,x+1),XLOOKUP(A1))
    LET(a.b,A1,a.b+1)
    LET(_xlpm.x,A1,_xlpm.x+1)
    _xlfn.LET(_xlpm.x,A1,_xlpm.x+1)
    _xlfn.LET(x,A1,x+1)
    LET(x,{1,2,3},SUM(x))
    LET(x,A1,SUM({1,2;3,4})*x)
    LET(x,SORT(A1:A3),SUM(x))
    LET(x1y,A1,x1y)
    LET(R,A1,R)
    LAMBDA(x,y,x*y)(A1,A3)
    LAMBDA(x,[y],IF(ISOMITTED(y),x,x+y))(A1)
    LAMBDA([y],1)()
    LAMBDA(x,x)
    SUM(MAP(A1:A3,LAMBDA(v,v*2)))
    REDUCE(0,A1:A3,LAMBDA(a,b,a+b))
    REDUCE(0,A1:A3,SUM)
    BYROW(A1:A3,SUM)
    SUM(BYROW(A1:B3,LAMBDA(r,SUM(r))))
    SORT(A1:A3)
    UNIQUE(B1:B3)
    FILTER(A1:A3,B1:B3="Rug")
    SEQUENCE(3)
    TRANSPOSE(A1:A3)
    TEXTSPLIT("a,b",",")
    XLOOKUP("Rug",B1:B3,A1:B3)
    SUM(SORT(A1:A3))
    COUNTA(UNIQUE(B1:B3))
    INDEX(SORT(A1:A3),1)
    TEXTJOIN(",",TRUE,UNIQUE(B1:B3))
    SUM(FILTER(A1:A3,B1:B3="Rug"))
    XLOOKUP(B1:B3,B1:B3,A1:A3)
    IFS(A1:A3>1,1,TRUE,0)
    SUM(A1:A3*2)
    TEXTJOIN(",",TRUE,IF(A1:A3>1,B1:B3,""))
    MAX(IF(B1:B3="Rug",A1:A3))
    A1:A3
    A1:A3*2
    @A1:A3
    @A1:A3*2
    @A1
    SUM(@A1:A3)
    SUM(@A1:A3*A1:A3)
    A1:A3+@A1:A3
    @SORT(A1:A3)
    1+@SORT(A1:A3)
    @INDEX(A1:A3,2)
    SUM(@SORT(A1:A3))
    @Twice(A1)
    @rate
    LET(x,A1:A3,@x)
    ABS(@A1:A3)
    Z1#
    SUM(Z1#)
    T!Z1#
    SUM($Z$1#)
    SUM(Z1#*2)
    SUM(A1#)
    LET(x,Z1#,SUM(x))
    SUM(@Z1#)
    COUNTA(R!A1#)
    STDEV.S(A1:A3)
    RANK.EQ(A1,A1:A3)
    PERCENTILE.INC(A1:A3,0.5)
    NETWORKDAYS.INTL(A1,A2)
    CEILING.MATH(A1,2)
    FORECAST.LINEAR(4,A1:A3,A1:A3)
    AGGREGATE(9,6,A1:A3)
    ERF.PRECISE(1)
    SUMIFS(A1:A3,B1:B3,"Rug")
    IFERROR(A1,0)
    AVERAGE(A1:A3*2)
    MAX(A1:A3*2)
    MIN(A1:A3-5)
    COUNT(A1:A3*2)
    MEDIAN(A1:A3*2)
    PRODUCT(A1:A3+1)
    AND(A1:A3>0)
    OR(A1:A3>2)
    STDEV.S(A1:A3*2)
    CONCAT(A1:A3*2)
    TEXTJOIN(",",TRUE,A1:A3*2)
    LARGE(A1:A3*2,1)
    SUMSQ(A1:A3*2)
    SUM(--(A1:A3>1))
    SUM(-A1:A3)
    SUM(2*A1:A3)
    SUM((A1:A3)*2)
    SUM(LEN(B1:B3))
    SUM(IF(A1:A3>1,A1:A3,0))
    SUM(ROUND(A1:A3/2,0))
    SUM(1/COUNTIF(B1:B3,B1:B3))
    SUM(IFERROR(1/A1:A3,0))
    SUM(A1:A3*A1:A3)/SUM(A1:A3)
    SUMPRODUCT(A1:A3*2)
    SUMPRODUCT((B1:B3="Rug")*A1:A3)
    SUMPRODUCT(--(A1:A3>1))
    SUMPRODUCT(IF(A1:A3>1,A1:A3,0))
    INDEX(A1:A3*2,2)
    INDEX(A1:A3,MATCH(1,(B1:B3="Lamp")*1,0))
    MATCH(1,(A1:A3=1)*(B1:B3="Lamp"),0)
    XLOOKUP(1,(A1:A3=1)*(B1:B3="Lamp"),A1:A3)
    XMATCH(TRUE,A1:A3=1)
    LOOKUP(2,1/(B1:B3="Rug"),A1:A3)
    FILTER(A1:A3,(B1:B3="Rug")*(A1:A3>2))
    ROWS(FILTER(A1:A3,B1:B3="Rug"))
    SUM(UNIQUE(A1:A3*2))
    SUM(SORT(A1:A3*2))
    SUM(SORT(A1:A3)*2)
    MAX(SEQUENCE(3)*2)
    SUM(SEQUENCE(3)^2)
    TEXTJOIN(",",TRUE,SORT(UNIQUE(B1:B3)))
    TEXTJOIN(",",TRUE,FILTER(B1:B3,A1:A3>1))
    SORT(A1:A3)*2
    SORT(UNIQUE(B1:B3))
    SORTBY(B1:B3,A1:A3)
    TAKE(SORT(A1:A3),2)
    INDEX(SORT(A1:A3),3)
    INDEX(SORT(UNIQUE(B1:B3)),2)
    INDEX(FILTER(A1:A3,B1:B3="Rug"),2)
    IFERROR(INDEX(FILTER(A1:A3,B1:B3="Rug"),3),"")
    LET(x,FILTER(A1:A3,B1:B3="Rug"),SUM(x))
    LET(x,A1:A3*2,SUM(x))
    LET(x,A1:A3,SUM(x*2))
    LET(x,A1:A3,x)
    IF(A1>1,SORT(A1:A3),0)
    IFERROR(SORT(A1:A3),0)
    IF(A1:A3>1,"y","n")
    LEN(B1:B3)
    SUM(LEN(B1))
    INDEX(A1:B3,0,1)
    INDEX(A1:B3,2,0)
    SUM(INDEX(A1:B3,0,1))
    OFFSET(A1,0,0,3,1)
    CHOOSE(1,A1:A3)
    XLOOKUP("Lamp",B1:B3,A1:B3)
    SUM(XLOOKUP(B1:B2,B1:B3,A1:A3))
    SUM(SUMIFS(A1:A3,B1:B3,B1:B2))
    SUM(COUNTIF(B1:B3,{"Rug","Lamp"}))
    SUM(VLOOKUP(A1:A3,A1:B3,1,FALSE))
    HSTACK(A1:A3,B1:B3)
    VSTACK(A1:A3,A1:A3)
    CHOOSECOLS(A1:B3,1,2)
    CHOOSEROWS(A1:B3,1,2)
    TOCOL(A1:B3)
    TOROW(A1:B3)
    WRAPROWS(A1:A3,2)
    WRAPCOLS(A1:A3,2)
    EXPAND(A1:A3,4)
    DROP(A1:A3,1)
    RANDARRAY(2)
    MAKEARRAY(2,2,LAMBDA(r,c,r*c))
    MAP(A1:A3,LAMBDA(v,v*2))
    SCAN(0,A1:A3,LAMBDA(a,b,a+b))
    BYROW(A1:A3,LAMBDA(r,SUM(r)))
    BYCOL(A1:A3,LAMBDA(c,SUM(c)))
    GROUPBY(B1:B3,A1:A3,SUM)
    PIVOTBY(B1:B3,B1:B3,A1:A3,SUM)
    TRIMRANGE(A1:A9)
    REGEXEXTRACT("a1b2","[0-9]",1)
    REGEXTEST("a1","[0-9]")
    TEXTBEFORE("a-b","-")
    FREQUENCY(A1:A3,A2:A3)
    MMULT(A1:A2,A1:B1)
    MMULT(A1:A2,A2:A2)
    MUNIT(2)
    MINVERSE({1,2;3,4})
    LINEST(A1:A3)
    LOGEST(A1:A3)
    TREND(A1:A3)
    GROWTH(A1:A3)
    MODE.MULT({1,1,2,2})
    ROW(A1:A3)
    COLUMN(A1:C1)
    {1,2,3}
    SUM({1,2,3}*2)
    A1:A3&"x"
    -A1:A3
    A1:A3%
    A:A*2
    A1=A2:A3
    (A1:A3)
    rate+1
    IFS(A1>1,"x",TRUE,"y")
    IFS(A1>1,A1:A3,TRUE,0)
    SWITCH(A1,3,"x","y")
    MAXIFS(A1:A3,B1:B3,"Rug")
    DAYS(A1,A2)
    NUMBERVALUE("1.5")
    UNICHAR(65)
    XOR(TRUE,FALSE)
    ISFORMULA(A1)
    FORMULATEXT(D1)
    CONCAT(B1:B3,"-")
    AVERAGE(IF(B1:B3="Rug",A1:A3))
    SUM(IFS(A1:A3>1,1,TRUE,0))
    SUM(--ISNUMBER(MATCH(A1:A3,A1:A2,0)))
    SUM(A1:A3*{1;2;3})
    SUM(YEAR(A1:A3))
    SUM (A1:A3)
    XLOOKUP ("Lamp",B1:B3,A1:A3)
    LET (x,A1,x)
    BYROW(A1:A3,AVERAGE)
    BYROW(A1:A3,COUNT)
    BYROW(A1:A3,COUNTA)
    BYROW(A1:A3,MAX)
    BYROW(A1:A3,MIN)
    BYROW(A1:A3,PRODUCT)
    BYROW(A1:A3,MEDIAN)
    BYROW(A1:A3,CONCAT)
    BYROW(A1:A3,STDEV.S)
    BYROW(A1:A3,STDEV.P)
    BYROW(A1:A3,VAR.S)
    BYROW(A1:A3,VAR.P)
    BYROW(A1:A3,MODE.SNGL)
    BYROW(A1:A3,PERCENTOF)
    BYROW(A1:A3,ARRAYTOTEXT)
    BYROW(A1:A3,AND)
    BYROW(A1:A3,OR)
    BYROW(A1:A3,XOR)
    BYROW(A1:A3,LEN)
    BYROW(A1:A3,ROWS)
    BYROW(A1:A3,TEXTJOIN)
    BYROW(A1:A3,Twice)
    BYROW(A1:A3,sum)
    MAP(A1:A3,LEN)
    MAP(A1:A3,A1:A3,MAX)
    SCAN(0,A1:A3,SUM)
    LET(f,SUM,f(A1:A3))
    SUMIF(A1:A3,"<"&A1:A3)
    MAX((B1:B3="Rug")*A1:A3)
    VAR.S(A1:A3*2)
    SMALL(A1:A3*2,1)
    PERCENTILE.INC(A1:A3*2,0.5)
    COUNTA(A1:A3&"x")
    AVERAGE(SORT(A1:A3)*2)
    STDEV(A1:A3*2)
    MAX(ABS(A1:A3))
    MATCH("Lamp",B1:B3&"",0)
    SUM(@A1:A3)*2
    SUM(ABS(@A1:A3))
    (@A1:A3)*2
    SUM(A1,@A1:A3)
    @Z1#
    SUM(T!$Z$1#)
    TOROW(A1:A2)
    VSTACK(A1:A2,A1)
    BYCOL(A1:B2,LAMBDA(c,COUNTA(c)))
    PIVOTBY(B1:B3,,A1:A3,SUM)"""


def numbered(cells: dict) -> dict:
    return {"sheets": {"T": {**CELLS, **cells}, "R": {"A1": 1}}, "names": DEFINED}


def saved(path: Path) -> dict[str, dict]:
    """The formula cells of the first sheet Excel saved."""
    with zipfile.ZipFile(path) as archive:
        root = ElementTree.fromstring(archive.read("xl/worksheets/sheet1.xml"))
        strings = ([] if "xl/sharedStrings.xml" not in archive.namelist() else
                   ["".join(t.text or "" for t in item.iter(f"{{{MAIN}}}t"))
                    for item in ElementTree.fromstring(archive.read("xl/sharedStrings.xml"))])
    out = {}
    for cell in root.iter(f"{{{MAIN}}}c"):
        f = cell.find(f"{{{MAIN}}}f")
        if f is None:
            continue
        kind, value = cell.get("t", "n"), cell.findtext(f"{{{MAIN}}}v") or ""
        found = {"stored": f.text or "", "value": [kind, strings[int(value)] if kind == "s" else value]}
        if f.get("t") == "array":
            found["area"] = f.get("ref") if cell.get("cm") else f"{f.get('ref')} without cm"
        out[cell.get("r")] = found
    return out


def typed(excel, lines: list[str], name: str) -> dict[str, dict]:
    """The cells saved with each line's text typed; in halves where Excel does not come to an end."""
    text = "\n".join(["Z1\t=SEQUENCE(2)", *lines])  # a spill for `Z1#`
    wanted = oracle.ORACLE_DIR / f"{name}-{hashlib.sha256(text.encode()).hexdigest()[:16]}.txt"
    wanted.write_text(text, encoding="utf-8")
    try:
        done = excel.operate(zipped(numbered({})), [str(wanted)], name=name, script=oracle.TYPED_SCRIPT)
    finally:
        wanted.unlink(missing_ok=True)
    print(name, len(lines), lines[0].split("\t")[1], done.outcome, done.detail, round(done.seconds), flush=True)
    if done.ok:
        return saved(done.saved)
    if len(lines) == 1:
        print("not answered:", lines[0].split("\t")[-1], flush=True)
        return {}  # Excel shows an alert no one answers: not taken
    half = len(lines) // 2
    return typed(excel, lines[:half], name) | typed(excel, lines[half:], name)


def functions(excel) -> dict:
    listed = plistlib.loads(NAMES.read_bytes())
    names = sorted({x for k, x in listed.items() if re.fullmatch("[0-9a-f]+", k) and not x.isdigit()})
    stored, same, unknown, refused = {}, [], [], []
    for start in range(0, len(names), 20):
        lines, at = [], {}
        for n, name in enumerate(names[start:start + 20]):
            cell = f"D{n * 4 + 1}"
            at[cell] = name
            calls = [GIVEN[name]] if name in GIVEN else [f"{name}({','.join(['A1'] * k)})" for k in range(10)]
            lines.append("\t".join([cell, *(f"=IF(FALSE,{c})" if name in AWAY else f"={c}" for c in calls)]))
        found = typed(excel, lines, f"names{start}")
        for cell, name in at.items():
            told = found.get(cell)
            if told is None:
                refused.append(name)
                continue
            as_stored = re.match(r"(?:IF\(FALSE,)?([^(]*)\(", told["stored"])[1]
            if as_stored != name:
                stored[name] = as_stored
            elif told["value"] == ["e", "#NAME?"]:
                unknown.append(name)
            else:
                same.append(name)
    return {"stored": stored, "same": same, "unknown": unknown, "refused": refused}


def texts(excel) -> list[dict]:
    given = [line.strip() for line in TEXTS.strip().splitlines()]
    cells = {text: f"{'DGJ'[n % 3]}{n // 3 * 4 + 1}" for n, text in enumerate(given)}
    found = {}
    for start in range(0, len(given), 15):
        found |= typed(excel, [f"{cells[t]}\t={t}" for t in given[start:start + 15]], f"texts{start}")
    out = [{"typed": t, "cell": cells[t], **found.get(cells[t], {"stored": None})} for t in given]
    for key, of, last in (("stored_in_file", "stored", len(out)), ("in_file", "typed", given.index(LAST_IN_FILE) + 1)):
        for start in range(0, last, 10):
            put(excel, [c for c in out[start:start + 10] if c[of] is not None], key, of)
    return out


def put(excel, cases: list[dict], key: str, of: str) -> None:
    """The value of each case's text in a file; one at a time where Excel does not open them all."""
    cells = {c["cell"]: "=" + c[of] for c in cases}
    done = excel.resave(zipped(numbered(cells)), name=f"names-{key}")
    print(key, len(cases), done.outcome, done.detail, flush=True)
    if done.ok:
        found = saved(done.saved)
        for case in cases:
            told = found.get(case["cell"], {})
            case[key] = told.get("value")
            if told.get("stored") != case[of]:
                case[key + "_as"] = told.get("stored")
    elif len(cases) == 1:
        cases[0][key] = done.outcome
    else:
        put(excel, cases[:len(cases) // 2], key, of)
        put(excel, cases[len(cases) // 2:], key, of)


def main() -> int:
    with oracle.session() as excel:
        told = functions(excel)
        print({k: len(v) for k, v in told.items()}, flush=True)
        cases = texts(excel)
    about = ("How Excel for Mac (en_US) stores each function's name and the texts below, typed in a cell; see "
             "python crates/ooxml-oracle/excel/probes/function_names_probe.py, which writes this.")
    lines = ",\n".join("  " + json.dumps(c, ensure_ascii=False) for c in cases)
    head = {"_about": about, "excel": oracle_version(), "cells": CELLS, "names": {n: t for n, _, t in DEFINED}, **told}
    body = ",\n".join(f" {json.dumps(k)}: {json.dumps(v, ensure_ascii=False)}" for k, v in head.items())
    OUT.write_text(f'{{\n{body},\n "texts": [\n{lines}\n ]\n}}\n', encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
