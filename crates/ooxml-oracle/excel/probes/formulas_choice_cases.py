"""The made-up cases of choices, powers, multiples and the last value of a column (lane fx-f13c), which ``formulas_probe.py``
measures: a group a workbook.  Read with :mod:`formulas_common_cases`, whose sheet F they add columns to."""

from __future__ import annotations

import math
from decimal import Decimal, localcontext

from formulas_common_cases import _arguments, _each, _split

LETTERS = [chr(c) for c in range(0xC0, 0x180)]
MARKS = [chr(c) for c in (*range(33, 127), *range(0xA1, 0xC0), 0xD7, 0xF7, *map(ord, "–—‘’“”€…\u00a0\u200b\u00ad"))]
#: Columns out of order whose kinds are mixed, with blanks and errors between, and numbers below 0.
COLUMNS: dict[str, list] = {
    "AL": [5, 3, None, 8, "x", 2, None, None, 7, "y", True, 1, None, "#N/A", 4],
    "AM": ["m", 9, "c", None, False, "t", 6, "#DIV/0!", "b", None, 12, "k", True, "a", 11],
    "AN": [None, None, 40, "Total", 30, "", 20, '=""', 50, None, "n/a", 10, "x", None, None, None],
    "AO": [-3, "a1", -7, -1, None, True, -5, False, -2, "a2", -9, None, -4], "AP": ["date", "fig", "apple", None, "cherry", 3, "banana", None],
    "AQ": [(n * 37 % 101) if n % 7 else None if n % 2 else f"t{n % 10}" for n in range(1, 61)],
    "AR": [" ".join(LETTERS), " ".join(f"x{c}x" for c in LETTERS), " ".join(f"x{c}x" for c in MARKS), "ab\tcd\nef gh", "x" * 32767,
           "ΩωДд x½x x²x xªx", "2ND place's 3rd-rate o'neil MCDONALD", "x y", "iPhone 12a a1b2c3", "aaa b" * 6000],
    "AS": [4, 2, None, 6], "AT": [None, "x", True], "AU": [7, "#N/A", 3, "#DIV/0!"],
}


def _spread(count: int, low: float, high: float, digits: int = 15) -> list[str]:
    """``count`` numbers between two, in no order, each written with so many digits."""
    return [f"{low + (high - low) * (n * 0.6180339887498949 % 1):.{digits}g}".replace("e", "E") for n in range(1, count + 1)]


def _powers(count: int, low: float, high: float) -> list[str]:
    return [f"{10 ** float(p):.15g}".replace("e", "E") for p in _spread(count, low, high)]


GROUPS: dict[str, list[str]] = {
    "choose": [
        *_arguments("CHOOSE(@,10,20,30)", '0 | 1 | 2 | 2.9 | 3 | 3.9 | 4 | 0.9 | 0.99999999999999 | -1 | -0.5 | E!T1 | E!T3 | E!T8 | E!T9 | 2.99999 | 2.999999999 | "2" | "x" | "" | "2.5" | TRUE | FALSE | NA() | D!A2 | D!A3 | D!A4 | D!A5 | D!A7 | D!C1:C6 | D!D1:D6 |  | 1E+10 | 1E+300 | 255 | D!E1:E6 | D!D2 | D!D1'),
        *_split('''CHOOSE(1,1/0,5) | CHOOSE(2,1/0,5) | CHOOSE(2,foobar,5) | CHOOSE(3,1,2,) | CHOOSE(2,1,,3) | CHOOSE(2,1,)&"x" | CHOOSE(1,D!A2) | CHOOSE(1,D!A2)&"x" | ISBLANK(CHOOSE(1,D!A2)) | ISBLANK(CHOOSE(2,1,)) | CHOOSE(NA(),1/0) | CHOOSE(9,1/0) | CHOOSE(1,"a") | CHOOSE(1,TRUE)
        CHOOSE(MONTH(46027),"Jan","Feb") | CHOOSE(WEEKDAY(46027),"Su","Mo","Tu","We","Th","Fr","Sa") | CHOOSE(1,D!A7) | CHOOSE(2,D!A7,3) | CHOOSE(1+1,5,6)+1 | CHOOSE(1,D!C1:C6) | CHOOSE(1,E!C:C) | COUNTA(CHOOSE(2,1,)) | COUNT(CHOOSE(2,1,)) | COUNTA(CHOOSE(1,D!A2)) | CHOOSE(D!D1,D!D2,1)
        SUM(CHOOSE(1,"5")) | SUM(CHOOSE(1,D!A4)) | SUM(CHOOSE(1,TRUE),1) | CHOOSE(1,0.1+0.2-0.3) | CHOOSE(2,1,CHOOSE(1,7)) | IF(CHOOSE(1,FALSE),1,2) | IFERROR(CHOOSE(9,1),"no")''')],
    "choose-references": _split('''
        SUM(CHOOSE(2,D!A1:A3,D!C1:C3)) | ROW(CHOOSE(1,D!C3)) | SUM(CHOOSE(1,D!C1,D!D1):D!C4) | SUM(D!C1:CHOOSE(2,D!C2,D!C5)) | OFFSET(CHOOSE(1,D!C1,D!D1),1,0) | SUMIF(CHOOSE(1,D!C1:C6),">20") | COUNTIF(CHOOSE(2,D!C1:C6,D!D1:D6),">2") | VLOOKUP(20,CHOOSE(1,D!C1:D6),2,0)
        MATCH(20,CHOOSE(2,D!D1:D6,D!C1:C6),0) | INDEX(CHOOSE(2,D!C1:C6,D!D1:D6),3) | ROWS(CHOOSE(1,D!C1:C6)) | COLUMNS(CHOOSE(1,D!C1:D6)) | COUNTBLANK(CHOOSE(1,D!A1:A6)) | SUM(CHOOSE(D!D1:D6,1,2,3)) | COUNT(CHOOSE(1,D!A1:A6)) | SUM(CHOOSE(1,D!C1:C3),1) | AVERAGE(CHOOSE(2,1,D!C1:C6))
        MEDIAN(CHOOSE(1,D!C1:C6)) | LARGE(CHOOSE(1,D!C1:C6),2) | RANK(20,CHOOSE(1,D!C1:C6)) | SUMIFS(CHOOSE(1,D!C1:C6),D!D1:D6,">2") | SUM(CHOOSE(9,D!C1:C6)) | SUM(CHOOSE(1,1/0,D!C1:C6)) | ISBLANK(CHOOSE(1,D!A2)) | CHOOSE(1,D!C1:C3)*2 | SUM(CHOOSE(1,D!C1:C6*1)) | SUM(IF(TRUE,CHOOSE(1,D!C1:C6)))
        SUMPRODUCT(CHOOSE(1,D!C1:C6)) | SUMPRODUCT(CHOOSE(2,D!C1:C6,D!D1:D6)*1) | SUMPRODUCT(CHOOSE(2,D!C1:C6*1,D!D1:D6*1)) | SUMPRODUCT(D!C1:C3*CHOOSE(1,D!D1:D3)) | SUMPRODUCT(CHOOSE(D!D1:D3,10,20,30)) | SUMPRODUCT(CHOOSE(D!D1:D3*1,10,20,30)) | SUMPRODUCT(CHOOSE(D!D1:D6*1,10,20,30))
        SUMPRODUCT(CHOOSE(1,D!C1:C6),D!D1:D6) | SUMPRODUCT((CHOOSE(1,D!C1:C6)>20)*D!D1:D6) | SUMPRODUCT(CHOOSE(D!D2,D!C1:C6,D!D1:D6)*D!D1:D6) | VLOOKUP(20,CHOOSE({1,2},D!C1:C6,D!D1:D6),2,0) | VLOOKUP(3,CHOOSE({1,2},D!D1:D6,D!C1:C6),2,FALSE) | SUM(CHOOSE({1,2},D!C1:C6,D!D1:D6)) | SUMPRODUCT(CHOOSE({1,2},D!C1:C6,D!D1:D6))'''),
    "ifs": [
        *_arguments("_xlfn.IFS(@,1,TRUE,2)", 'TRUE | FALSE | 1 | 0 | -2 | 0.1 | "TRUE" | "false" | "x" | "" | "1" | NA() | D!A2 | D!A3 | D!A5 | D!A6 | D!A7 | D!C1:C6 |  | E!A20'),
        *_split('''_xlfn.IFS(TRUE,1) | _xlfn.IFS(FALSE,1) | _xlfn.IFS(FALSE,1,FALSE,2) | _xlfn.IFS(TRUE,1,1/0,2) | _xlfn.IFS(FALSE,1/0,TRUE,2) | _xlfn.IFS(1/0,1,TRUE,2) | _xlfn.IFS(TRUE,1/0,TRUE,2) | _xlfn.IFS(TRUE,) | _xlfn.IFS(TRUE,)&"x" | _xlfn.IFS(FALSE,1,TRUE,) | _xlfn.IFS(TRUE,1,"x",2) | _xlfn.IFS(TRUE,1,NA(),NA())
        _xlfn.IFS("x",1/0,NA(),2) | _xlfn.IFS(FALSE,1,"x",2,TRUE,3) | _xlfn.IFS(TRUE,D!A2) | _xlfn.IFS(TRUE,D!A2)&"x" | ISBLANK(_xlfn.IFS(TRUE,D!A2)) | COUNTA(_xlfn.IFS(TRUE,D!A2)) | COUNTA(_xlfn.IFS(TRUE,)) | IFS(TRUE,1) | _xlfn.IFS(D!C1>90,"A",D!C1>80,"B",D!C1>5,"C",TRUE,"F") | _xlfn.IFS(TRUE,"a") | _xlfn.IFS(TRUE,TRUE) | _xlfn.IFS(TRUE,D!A7)
        SUM(_xlfn.IFS(TRUE,D!C1:C3)) | SUM(_xlfn.IFS(TRUE,D!C1:C3),1) | COUNT(_xlfn.IFS(FALSE,1,TRUE,D!A1:A6)) | _xlfn.IFS(TRUE,D!C1:C6) | SUM(_xlfn.IFS(TRUE,"5")) | SUM(_xlfn.IFS(TRUE,D!A4)) | ROWS(_xlfn.IFS(TRUE,D!C1:C3)) | _xlfn.IFS(TRUE,0.1+0.2-0.3) | IFERROR(_xlfn.IFS(FALSE,1),"no")
        SUMPRODUCT(_xlfn.IFS(TRUE,D!C1:C6)) | SUMPRODUCT(_xlfn.IFS(D!D1:D6>2,D!C1:C6,TRUE,0)) | SUMPRODUCT(_xlfn.IFS(D!D1:D6>2,1,TRUE,0)) | SUMPRODUCT(_xlfn.IFS(TRUE,D!C1:C6*1)) | SUMPRODUCT(_xlfn.IFS(D!D2>1,D!C1:C6)*D!D1:D6) | INDEX(_xlfn.IFS(TRUE,D!C1:C6),3) | MATCH(20,_xlfn.IFS(TRUE,D!C1:C6),0)''')],
    "switch": [f"_xlfn.SWITCH({c})" for c in _split('''
        2,1,"a",2,"b" | 1,1,"a",2,"b" | 3,1,"a",2,"b" | 3,1,"a",2,"b","d" | 1,1,"a","d" | 2,1,"a","d" | 1,1,"a" | 2,1,"a" | "A","a",1,2 | "apple","app*",1,2 | "é","É",1,2 | "é","e",1,2 | 0.1+0.2,0.3,1,2 | E!C2,0.3,1,2 | E!C7,0.3,1,2 | 0.3,E!C2,1,2 | 0.3,E!C6,1,2
        D!A2,0,"zero","","empty","none" | D!A2,"","empty",0,"zero","none" | D!A2,FALSE,"no","none" | D!A2,D!A2,"blank","none" | D!A2,D!A3,1,2 | D!A3,D!A2,1,2 | D!A3,0,1,2 | 0,D!A2,1,2 | "",D!A2,1,2 | FALSE,D!A2,1,2 | TRUE,1,1,2 | 1,TRUE,1,2 | FALSE,0,1,2 | "1",1,1,2 | 1,"1",1,2 | TRUE,"TRUE",1,2
        1,1/0,5,1,6 | 1,1,5,1/0,6 | 1/0,1/0,2 | 1/0,1,2,3 | NA(),1/0,2,3 | 3,1,1/0,3,4 | 2,1,5,1/0 | 1,1,5,1/0 | 1,1,1/0,5 | 2,1,,2, | 2,1,,2,,3 | ,0,"z","n" | 0,,"z","n" | "",,"z","n" | 2,1,"a", | 1,1,,3 | D!A7,D!A7,1,2 | 1,D!A7,1,2 | 2,D!A7,1,2,3 | 2,2,3,D!A7,1
        D!C1:C6,10,1,2 | 10,D!C1:C6,1,2 | TRUE,D!C1>50,"x",D!C1>5,"y","z" | TRUE,1/0,1,2 | "x","x",D!A2 | "x","y",1,D!A2 | WEEKDAY(46027),1,"Su",2,"Mo","other" | "a ","a",1,2 | "Ω","ω",1,2 | "a","a",1,"a",2 | 1,1,TRUE | 1,1,D!A7 | 1,1,0.1+0.2-0.3 | "co-op","coop",1,2 | D!C1:C6,D!C1:C6,1,2 | D!C2,30,1,2 | 30,D!C2,1,2
        "x",D!E1:E6,1,2 | D!A5,"ABC",1,2 | D!A8,D!A5,1,2 | 5,5.00000000000001,1,2 | -0,0,1,2 | 1E+20,1E+20,1,2 | "ß","ss",1,2''')] + _split('''
        SWITCH(1,1,2) | _xlfn.SWITCH("x","x",D!A2)&"x" | ISBLANK(_xlfn.SWITCH(1,1,D!A2)) | COUNTA(_xlfn.SWITCH(1,1,D!A2)) | COUNTA(_xlfn.SWITCH(1,1,)) | COUNTA(_xlfn.SWITCH(1,2,3,)) | SUM(_xlfn.SWITCH(1,1,D!C1:C3)) | SUM(_xlfn.SWITCH(2,1,5,D!C1:C3)) | SUM(_xlfn.SWITCH(1,1,"5")) | SUM(_xlfn.SWITCH(1,1,D!A4)) | ROWS(_xlfn.SWITCH(1,1,D!C1:C3))
        SUMPRODUCT(_xlfn.SWITCH(1,1,D!C1:C6)) | SUMPRODUCT(_xlfn.SWITCH(D!D1:D6,1,10,2,20,0)) | SUMPRODUCT(_xlfn.SWITCH(D!D1:D6*1,1,10,2,20,0)) | SUMPRODUCT(_xlfn.SWITCH(1,1,D!C1:C6*1)) | SUMPRODUCT(_xlfn.SWITCH(2,D!D1:D6,5,0)) | INDEX(_xlfn.SWITCH(1,1,D!C1:C6),3) | IFERROR(_xlfn.SWITCH(3,1,2),"no") | SUMPRODUCT(_xlfn.SWITCH(2,1,5,D!C1:C6)*D!D1:D6)'''),
    "maxifs": [
        *(f"_xlfn.{f}(E!B1:B50,E!A1:A50,{w})" for f in ("MAXIFS", "MINIFS") for w in _split(r'''
        1 | "1" | "=1" | TRUE | "TRUE" | "x" | "X" | "x*" | "x~*" | "?" | "*" | "" | "=" | "<>" | "<>x" | "<>1" | ">0" | ">=1" | "<1" | "<=0" | ">x" | "<a" | "#N/A" | "<>#N/A" | NA() | 1/0 | D!A2 | D!A3 | "é" | "zz" | "<>zz" | 0 | "0" | FALSE | 46027 | ">1000" | "<-0.5" | 1.5 | "~" | E!A1:A50 | "a-1" | "1y" | "y1" | "<>*" | "<>?"''')),
        *(f"_xlfn.{f}({c})" for f in ("MAXIFS", "MINIFS") for c in _split('''
        F!Z1:Z11,F!AB1:AB11,"" | F!Z1:Z11,F!Z1:Z11,"<>zz" | F!AA1:AA5,D!D1:D5,"<>zz" | F!AA1:AA5,D!D1:D5,1 | F!AA1:AA5,D!D1:D5,">2" | F!AU1:AU4,D!D1:D4,"<4" | F!AU1:AU4,D!D1:D4,1 | F!AS1:AS4,D!D1:D4,3 | F!AS1:AS4,D!D1:D4,">2" | F!AS1:AS4,D!D1:D4,">0" | F!AT1:AT3,D!D1:D3,">0" | F!AO1:AO13,F!AO1:AO13,"<0"
        F!AO1:AO13,F!AO1:AO13,">0" | D!C1:C6,D!D1:D6,">2",D!G1:G6,"<40" | D!C1:C6,D!D1:D6,">2",D!E1:E6,"b*" | D!C1:C6,D!E1:E6,"apple",D!D1:D6,2 | D!C1:C6,D!D1:D5,">2" | D!C1:C6,D!D1:D6,">2",D!G1:G5,"<40" | D!C1:C6,D!D1:D7,">2" | D!C1:C6,D!C1:D3,">2" | D!C1:D6,D!C1:D6,">2" | D!C1:D3,D!C4:D6,">2" | D!C:C,D!D:D,">2"
        D!C1,D!D1,1 | D!C1,D!D1,2 | D!C1:C6,D!D1:D6,D!D2 | D!C1:C6,D!D1:D6,D!D1:D6 | D!C1:C6,D!D1:D6, | D!C1:C6,D!A1:A6,"" | D!C1:C6,D!A1:A6,"=" | D!C1:C6,D!D1:D5,NA() | D!C1:C6,D!D1:D6,NA() | D!C1:C6,D!D1:D6,9,D!A1:A6,NA() | D!C1:C6,D!D1:D6,D!U5 | D!C1:G1,D!C1:G1,">5" | E!C1:C11,E!C1:C11,">0" | D!T1:T20,D!T1:T20,">4" | D!A1:A8,D!C1:C8,"<>" | D!C5:C60,D!C5:C60,"" | F!Z1:Z11,F!Z1:Z11,"9"''')),
        *_split('''MAXIFS(D!C1:C6,D!D1:D6,1) | MINIFS(D!C1:C6,D!D1:D6,1) | SUMPRODUCT(_xlfn.MAXIFS(D!C1:C6,D!D1:D6,D!D1:D3)) | SUMPRODUCT(_xlfn.MAXIFS(D!C1:C6,D!D1:D6,D!D1:D3*1)) | SUMPRODUCT(_xlfn.MINIFS(D!C1:C6,D!D1:D6,">"&D!D1:D3)) | SUM(_xlfn.MAXIFS(D!C1:C6,D!D1:D6,D!D1:D3)) | _xlfn.MAXIFS(OFFSET(D!C1,0,0,6),D!D1:D6,">2") | _xlfn.MAXIFS(D!C1:C6,D!D1:D6,">2")-50''')],
    "median": [
        *(f"MEDIAN({c})" for c in _split('''
        1 | 1,2 | 1,2,3 | 3,1,2 | 1,2,3,4 | D!C1:C6 | D!C1:C6,5 | D!C1:C6,D!D1:D6 | "5",1 | "x" | "x",1 | "",1 | TRUE,5 | TRUE | D!A2 | D!A2,3 | ,3 | 3, | , | D!A4 | D!A4,3 | D!A6,3 | D!A3,3 | D!F1:F6 | F!Z1:Z11 | F!AA1:AA5 | F!AA1:AA1 | D!A7,1/0 | 1/0,D!A7 | 1/0,NA() | "x",1/0 | 1/0,"x" | D!A7,"x" | D!E1:E6 | D!E1:E6,1
        F!AU1:AU4 | F!AU3:AU4,F!AU1:AU2 | D!C:C | D!C1:D6 | D!1:1 | D!C1:C6*1 | D!C2:C2 | F!AT1:AT3 | F!AT1:AT3,2 | F!AB1:AB5 | F!AB1:AB2 | E!C1:C2 | E!C1:C3 | E!C1:C4 | E!C1:C11 | E!U1:U2 | 9.9E+307,9.9E+307 | -9.9E+307,-9.9E+307 | 9.9E+307,-9.9E+307 | 0.1,-0.1 | 0.3,-0.1 | D!T1:T2 | D!T1:T20 | D!H1:H16 | D!J1:J15 | D!J9:J10 | D!J10 | D!J10:J11
        1E+15,1 | 0.1,0.2 | 0.1,0.7 | 1.1,2.2 | 1.005,1.015 | 1E-300,3E-300 | 1E-307,2E-307 | -0.1,-0.2 | 123456789012345,123456789012344 | 3.7,-3.70000000000001 | 4,-4.00000000000001 | -4,4.00000000000001 | "1/5/2026",1 | "2.5",1 | "5%",1''')),
        *(f"MEDIAN({a},{b})" for a, b in zip(_spread(40, -10, 10), _spread(40, 5, 90, 13))),
        *_split('''SUMPRODUCT(MEDIAN(D!C1:C6*1)) | SUMPRODUCT(MEDIAN(D!C1:C6)) | SUMPRODUCT(MEDIAN(IF(D!D1:D6>2,D!C1:C6))) | SUMPRODUCT(MEDIAN(D!F1:F6&"")) | SUMPRODUCT(MEDIAN(D!D1:D6>2,3)) | SUMPRODUCT(MEDIAN(D!C1:C6*1,7)) | MEDIAN(INDEX(D!C1:C6*1,0)) | MEDIAN(3.7,-3.70000000000001)*1E+20 | MEDIAN(MEDIAN(1,2),3) | SUM(MEDIAN(D!C1:C6),1)''')],
    "small-numbers": [
        *_arguments("N(@)", '5 | "5" | "x" | "" | TRUE | FALSE | 1/0 | D!A1 | D!A2 | D!A3 | D!A4 | D!A5 | D!A6 | D!A7 | D!C1:C6 | D!C2:C6 | D!A4:A6 | D!A6:A8 | D!A7:A8 | D!A2:A8 | D!C:C | D!A1:C6 | D!C1:G1 | D!C1:C6*1 | 46027 | OFFSET(D!C1,1,0) | OFFSET(D!C1,1,0,3) | INDEX(D!C1:C6,3) | INDEX(D!C1:C6*1,0) | (D!C2:C6) | IF(TRUE,D!C2:C6) | CHOOSE(1,D!C2:C6) | IF(TRUE,)'),
        *_split('''1+N("note") | N(D!A2)&"x" | ISNUMBER(N("x")) | N(0.1+0.2-0.3) | SUMPRODUCT(N(D!D1:D6)) | SUMPRODUCT(N(D!D2:D6)) | SUMPRODUCT(N(D!D1:D6*1)) | SUMPRODUCT(N(D!D1:D6>2)) | SUMPRODUCT(N(+D!D1:D6)) | SUMPRODUCT(N(D!E1:E6="apple")) | SUMPRODUCT(N(D!E1:E6="apple"),D!D1:D6) | SUMPRODUCT(N(D!E1:E6="apple")*D!D1:D6) | SUMPRODUCT(N(D!A7:A8)) | SUM(N(D!C1:C6)) | SUM(N(D!C2:C6),1)
        SUMPRODUCT(N(D!D3)) | SUMPRODUCT(N("x")) | SUMPRODUCT(N(D!A1:A6)*1) | SUMPRODUCT(N(OFFSET(D!C1,D!D1:D3,0))) | SUMPRODUCT(N(INDIRECT("D!C"&D!D1:D3))) | SUMPRODUCT(N(D!D1:D6)*D!D1:D6) | SUMPRODUCT(N(D!E1:E6&"")) | SUMPRODUCT(N(INDEX(D!D1:D6*1,0)))
        PI() | PI()*2 | PI()/4 | -PI() | PI()^2 | PI()*10^2 | SUMPRODUCT(PI()*D!D1:D6) | ROUND(PI(),4) | PI()&"" | PI()-3.14159265358979 | (PI()-3.14159265358979)*1E+15''')],
    "power": [
        *(f"POWER({c})" for c in _split('''
        2,3 | 2,-3 | 2,0 | 0,0 | 0,-1 | 0,1 | 0,0.5 | 9,0.5 | 2,0.5 | 2,-0.5 | -4,0.5 | -2,3 | -2,2 | -2,-3 | 10,308 | 10,309 | 10,-307 | 10,-308 | 10,-400 | -10,309 | 1.0001,100000 | 1.05,30 | 1.05,360 | 1.07,10 | 0.97,-12 | 1.1,1.1 | 3,0.3 | 8,1/3 | 27,1/3 | 1.07,2.5 | 1.0525,30/12 | 1.03,-0.5 | -8,1/3 | -27,1/3 | -8,0.2 | -2,1.5 | -8,-1/3
        1,1E+10 | 2,1E+10 | 1.0000001,4000000000 | "2","3" | "2",3 | "x",2 | 2,"x" | TRUE,2 | D!A2,2 | 2,D!A2 | ,2 | 2, | D!A3,2 | D!A5,NA() | NA(),1/0 | 1/0,NA() | "x",NA() | NA(),"x" | 0,NA() | D!A7,1/0 | 1/0,D!A7 | D!C1:C6,2 | 2,D!D1:D6 | D!C:C,2 | D!C1,D!D2 | 5,1 | 0.1,2 | 0.3,3 | -1,1E+10 | -1,3''')),
        *_split('''SUMPRODUCT(POWER(D!D1:D6,2)) | SUMPRODUCT(POWER(D!D1:D6*1,2)) | SUMPRODUCT(POWER(2,D!D1:D6)) | SUMPRODUCT(POWER(D!D1:D6,D!D1:D6)) | SUM(POWER(D!D1:D6,2)) | POWER(3,2)-9 | -POWER(2,2) | POWER(0.1,2)-0.01 | (POWER(0.1,2)-0.01)*1E+20 | 100*POWER(1+0.05,-3) | POWER(POWER(2,3),2)''')],
    "ceiling": [f"{f}({v},{s})" for f in ("CEILING", "FLOOR") for v in _split('''
        2.5 | -2.5 | 0 | 1 | 1.1 | 0.3 | 0.7 | 1.15 | 2.3 | 4.35 | 1234.567 | -1234.567 | 0.1+0.2 | 1E+15 | 123456789012345 | 1E-10 | 0.0001234 | 17.2 | 99.99 | -0.3 | -7 | 6 | 8.05 | 0.6 | 1.0000000000001''')
        for s in _split("1 | 0.1 | 0.05 | 0.01 | 0.25 | 5 | 3 | 100 | 0.3 | -1 | -0.1 | -5 | 0 | 0.001 | 2.5 | 0.7")],
    "ceiling-more": [
        *(f"{f}({c})" for f in ("CEILING", "FLOOR") for c in _split('''
        "2.5",1 | "7",2 | "x",1 | 1,"x" | "",1 | TRUE,2 | D!A2,2 | 5,D!A2 | -5,D!A2 | 0,0 | -5,0 | 5, | ,5 | D!A3,1 | NA(),1/0 | 1/0,NA() | "x",NA() | NA(),"x" | 5,NA() | -5,NA() | D!A7,1/0 | D!C1:C6,7 | 7,D!C1:C6 | D!C:C,7 | D!C1,D!D3 | 1E+300,1E-300 | 1E-300,1E+300 | -1E-300,1E+300 | 9.9E+307,2E+307 | 9.9E+307,9.8E+307 | 9.9E+307,6E+307
        0,-5 | 0,5 | -0.5,1 | -0.5,-1 | 5,-1 | 5,-1E-300 | 0.5,1 | 0.3/0.1,1 | 0.7/0.1,1 | (0.1+0.2)*10,1 | E!T1,1 | E!T2,1 | E!T3,1 | E!T4,1 | E!T5,1 | E!T6,1 | E!T7,1 | E!T8,1 | E!T9,1 | E!T10,1 | E!T11,1 | E!T12,1 | E!T13,1 | E!T14,1 | E!T15,1 | E!T16,1 | E!T17,1 | E!T18,1 | E!T19,1 | E!T20,1 | E!T21,1 | E!T22,1 | E!T23,1 | E!T24,0.5 | E!T25,0.5 | E!T26,0.5 | E!T27,0.5
        E!T1,3 | E!T4,3 | E!T8,3 | E!T9,3 | E!T10,3 | E!T14,3 | E!T15,3 | E!C2,0.1 | E!C4,0.1 | E!C7,0.1 | E!C8,0.1 | E!C11,0.1 | D!T2,3.7 | D!T3,3.7 | D!T4,3.7 | D!T17,1024 | D!T19,1024 | D!J8,1 | D!J8,2 | D!J15,0.01 | 4503599627370497.5,1 | 1E+15,3 | 1E+16,3 | 1E+20,7 | 123456789.123,0.01 | 1.005,0.01 | 1.005,0.005 | 0.285,0.01 | 1/3,1/3 | 2/3,1/3 | 1,1/3 | 10,1/3 | 1/3,0.1''')),
        *(f"{f}({v},{s})" for f in ("CEILING", "FLOOR") for v, s in zip(_spread(60, 0, 1000, 6), "0.05 0.1 0.25 0.01 5 0.5 10 0.95 1.1 0.125".split() * 6)),
        *(f"{f}({n}*{s},{s})" for f in ("CEILING", "FLOOR") for s in ("0.1", "0.01", "0.05", "0.7") for n in (3, 6, 7, 9, 11, 13, 17, 19, 29, 57, 58, 115, 1001, 4099)),
        *_split('''SUMPRODUCT(CEILING(D!C1:C6,7)) | SUMPRODUCT(CEILING(D!C1:C6*1,7)) | SUMPRODUCT(FLOOR(D!C1:C6,7)) | SUMPRODUCT(FLOOR(20,D!D1:D6)) | SUM(CEILING(D!C1:C6,7)) | CEILING(0.3,0.1)-0.3 | (CEILING(0.3,0.1)-0.3)*1E+20 | FLOOR(17.2,0.1)*10 | CEILING(TIME(10,7,0),TIME(0,15,0)) | FLOOR(TIME(10,7,0),TIME(0,15,0)) | FLOOR(46027.7,1) | FLOOR(46027.7,1/24)''')],
    "proper": [
        *_each("PROPER(@)", '''"hello world" | "HELLO WORLD" | "o'neil mc-x 2nd" | "2nd" | "a1b2c3" | "" | "x" | "  two  spaces " | "a.b.c" | "JOHN SMITH-JONES" | "it's" | "it’s" | "élan vital" | "ÉLAN" | "straße" | "STRASSE" | "ßa" | "e\u0301x" | "a_b" | "a&b" | "(abc) [def]" | "a/b" | "x@y.com" | "a\u00a0b" | "ĸa" | "ŉa" | "ſa" | "ıa" | "İa" | "ĳa" | "aİb"
        5 | 1/3 | TRUE | FALSE | D!A2 | D!A3 | D!A5 | D!A7 | D!A10 | D!A11 | D!E1:E6 | D!E2 | D!C1:C6 | D!C:C | 1/0 | NA()'''),
        *(f"PROPER(F!{c}{n})" for c, count in (("AR", 10), ("W", 24)) for n in range(1, count + 1) if (c, n) != ("W", 17)), "PROPER(D!U5)", "LEN(PROPER(D!U5))", "LEN(PROPER(F!AR10))",
        *_split('''SUMPRODUCT(--EXACT(PROPER(D!E1:E4),D!E1:E4)) | SUMPRODUCT(LEN(PROPER(D!E1:E4&"x"))) | PROPER("ab"&"cd ef") | PROPER(PROPER("aB cD")) | PROPER(LOWER("ABC DEF"))''')],
}

#: The last value of a kind: every range within a column that is out of order, blanks and other kinds among its values.
HIGH = {"AL": ("9.99E+307", '"zzz"', "TRUE", "8.5"), "AM": ("9.99E+307", '"zzz"', "TRUE", "12.5"), "AN": ("9.99E+307", 'REPT("z",255)')}
WITHIN = {c: [(a, b) for a in range(1, len(COLUMNS[c]) + 1) for b in range(a + 1, len(COLUMNS[c]) + 1)] for c in COLUMNS}
GROUPS["last-match"] = [f"MATCH({w},F!{c}{a}:{c}{b})" for c, wanted in HIGH.items() for w in wanted for a, b in WITHIN[c][::1 if w[0] == "9" else 2]]
GROUPS["last-lookup"] = [f"LOOKUP({w},F!{c}{a}:{c}{b})" for c, wanted in HIGH.items() for w in wanted for a, b in WITHIN[c][::1 if w[0] == "9" else 2]]
GROUPS["last-more"] = [
    *(f"{f}({w},F!{r})" for f in ("MATCH", "LOOKUP") for w in ("9.99E+307", "1E+300", "0", '"zzz"', '"zz"', 'REPT("z",255)', "TRUE") for r in ("AO1:AO13", "AO1:AO40", "AO:AO", "AP1:AP8", "AP:AP", "AQ1:AQ60", "AQ7:AQ49", "AQ1:AQ100", "AQ:AQ", "AN:AN", "AL:AL", "AL1:AR1", "AL2:AU2", "AL3:AU3", "3:3")),
    *(f"{f}({w},E!{r}{m})" for f, m in (("MATCH", ""), ("MATCH", ",1"), ("LOOKUP", "")) for w in ("9.99E+307", '"zzz"') for r in ("A1:A50", "A:A", "C1:C17", "D1:D12", "H1:H13", "H1:H40", "I:I", "J:J", "K1:K8", "K:K", "M1:M7", "Q1:Q9", "R1:R9", "S1:S9", "V32:Z33", "V32:Z32", "V33:Z33", "1:1")),
    *(f"MATCH({w},F!AQ{a}:AQ{b})" for w in ("101", "100.5", '"t9"', '"u"') for a, b in ((1, 60), (3, 30), (5, 47), (8, 15), (13, 56), (20, 59), (1, 100))),
    *_split('''LOOKUP(9.99E+307,F!AL1:AL15,E!B1:B15) | LOOKUP("zzz",F!AM1:AM15,E!B1:B15) | LOOKUP(9.99E+307,F!AL:AL,E!B:B) | INDEX(F!AL:AL,MATCH(9.99E+307,F!AL:AL)) | INDEX(F!AL1:AL15,MATCH(1E+306,F!AL1:AL15,1)) | SUM(F!AL1:INDEX(F!AL:AL,MATCH(9.99E+307,F!AL:AL)-1)) | MATCH(9.99E+307,INDEX(F!AS1:AS4*1,0)) | MATCH(9.99E+307,F!AT1:AT3) | LOOKUP(9.99E+307,F!AT1:AT3)
    VLOOKUP(9.99E+307,F!AL1:AM15,1) | VLOOKUP(9.99E+307,F!AL1:AM15,2) | VLOOKUP("zzz",F!AL1:AM15,2) | VLOOKUP(9.99E+307,F!AO1:AO13,1,TRUE) | HLOOKUP(9.99E+307,F!AL1:AU3,2) | HLOOKUP("zzz",E!V32:Z33,2) | MATCH(9.99E+307,F!AU1:AU4) | LOOKUP(9.99E+307,F!AU1:AU4) | MATCH(9.99E+307,F!AN1:AN2) | MATCH(9.99E+307,F!AN14:AN16) | MATCH("ZZZ",F!AL:AL) | LOOKUP("ω",F!AL1:AL15)
    LOOKUP("zzz",F!X1:X13) | MATCH("zzz",F!X1:X13) | MATCH("zzz",D!A1:A14) | LOOKUP("zzz",D!A1:A14) | MATCH("zzz",F!W1:W15) | MATCH("zzz",D!L1:L23) | LOOKUP("zzz",D!L1:L23) | MATCH("zzz",D!M1:M49) | LOOKUP("zzz",D!M1:M49) | MATCH("zzz",D!K1:K95) | MATCH("zzz",D!E1:E6)''')]

#: Arguments spread over what EXP, LN and LOG10 take: whole numbers, rates, near 1, far.
EXPONENTS = [*map(str, range(-745, 711, 5)), *map(str, range(-30, 31)), *(f"{n / 100:g}" for n in range(-150, 151)), *_spread(350, -745, 710), *_spread(500, -1, 1), *_spread(300, -20, 20, 6), *_spread(200, -0.001, 0.001), *_powers(100, -20, -3),
             *_split("709.78 | 709.782712893384 | 709.782712893385 | 709.79 | -708.39 | -708.396418532264 | -708.396418532265 | -708.4 | -745.2 | 1E+10 | -1E+10")]
ARGUMENTS = [*map(str, range(1, 301)), *(f"{n / 100:g}" for n in range(1, 300)), *_spread(350, 0.5, 2), *_spread(200, 0.99, 1.01), *_powers(400, -307, 307), *_spread(300, 1, 100000, 7), *_powers(150, -6, 6)]
OTHERS = '0 | -1 | -0 | "5" | "x" | "" | TRUE | FALSE | D!A2 | D!A3 | D!A5 | D!A7 | D!C1:C6 | D!C:C | D!C1 | 1/0 | NA() | "2.5" | D!J10 | E!U1'
for _name, _values in (("EXP", EXPONENTS), ("LN", ARGUMENTS), ("LOG10", [*ARGUMENTS, *(f"1E{p:+03d}" for p in range(-307, 308))])):
    GROUPS[_name.lower()] = [*(f"{_name}({v})" for v in _values), *_each(f"{_name}(@)", OTHERS), f"SUMPRODUCT({_name}(D!D1:D6))", f"SUMPRODUCT({_name}(D!D1:D6*1))", f"SUM({_name}(D!D1:D6))"]


def _ties(name: str, values: list[str], within: float) -> list[str]:
    """Those whose exact result lies so near the middle of two doubles, in units of the last place, that a library may round
    it to either."""
    with localcontext() as context:
        context.prec = 40
        of = {"EXP": Decimal.exp, "LN": Decimal.ln, "LOG10": Decimal.log10}[name]
        exact = ((v, of(Decimal(float(v)))) for v in values)
        return [f"{name}({v})" for v, y in exact if abs(abs(y - Decimal(float(y))) / Decimal(math.ulp(float(y))) - Decimal("0.5")) < within]


GROUPS["exp-ties"] = _ties("EXP", [*_spread(20000, -1, 1), *_spread(12000, -12, 12, 12), *_spread(8000, -700, 700, 14), *_spread(8000, -0.02, 0.02)], 0.02)
GROUPS["ln-ties"] = _ties("LN", [*_spread(16000, 0.5, 2), *_spread(10000, 1, 1000, 13), *_powers(12000, -300, 300), *_spread(10000, 0.98, 1.02)], 0.02)
GROUPS["log10-ties"] = _ties("LOG10", [*_spread(16000, 0.5, 2), *_spread(10000, 1, 1000, 13), *_powers(12000, -300, 300), *_spread(4000, 0.98, 1.02)], 0.02) + [f"LOG10({v})" for v in (*_spread(400, 0.98, 1.02), *_spread(200, 0.9, 1.1), *_spread(200, 0.999, 1.001))]
#: Whole powers: every one of 10, and of others.
_WHOLE = [*(("10", k) for k in range(-308, 309)), *((b, k) for b in "2 3 7 0.1 0.5 1.5 2.5 9.9 100 1000 0.001 20 1.05 11 5".split() for k in (5, 13, 22, 23, 24, 50, 77, 101, 150, -3, -22, -23, -50, -101, -150))]
GROUPS["whole-powers"] = [f.format(b, k) for f in ("{}^{}", "POWER({},{})") for b, k in _WHOLE]


def _halfway(values: list[str]) -> list[str]:
    """Those of the numbers that lie about halfway between two doubles: how Excel reads a number shows there."""
    with localcontext() as context:
        context.prec = 90
        return [v for v in values if abs(abs(Decimal(v) - Decimal(float(v))) / Decimal(math.ulp(float(v))) - Decimal("0.5")) < Decimal("0.0006")]


GROUPS["numbers-read"] = _halfway([v for low, high, digits in ((0, 1, 15), (1, 10, 15), (10, 1000, 14), (1e3, 1e6, 15), (0, 1e-6, 15), (1e15, 1e21, 15), (1, 1000, 13), (1e21, 1e24, 14)) for v in _spread(25000, low, high, digits)])
#: What the groups above left open.
GROUPS["choice-more"] = [
    *_split('''_xlfn.SWITCH(1,1,)&"x" | _xlfn.SWITCH(2,1,"a",)&"x" | ISBLANK(_xlfn.SWITCH(1,1,)) | ISBLANK(_xlfn.IFS(TRUE,)) | ISNUMBER(_xlfn.IFS(TRUE,)) | ISNUMBER(_xlfn.SWITCH(1,1,)) | IF(TRUE,)&"x" | ROW(_xlfn.IFS(TRUE,D!C3)) | ROW(_xlfn.SWITCH(1,1,D!C3)) | SUM(_xlfn.IFS(TRUE,D!C1):D!C4) | SUM(_xlfn.SWITCH(1,1,D!C1):D!C4) | SUM(D!C1:_xlfn.SWITCH(2,1,D!C2,D!C5))
    SUMIF(_xlfn.IFS(TRUE,D!C1:C6),">20") | OFFSET(_xlfn.SWITCH(1,1,D!C1),1,0) | CHOOSE(2.99999999999999,1,2,3) | CHOOSE(1.99999999999999,1,2,3) | _xlfn.SWITCH(D!A2,"x",1,2) | _xlfn.SWITCH(E!C5,0.3,1,2) | _xlfn.SWITCH(E!C6,0.3,1,2) | _xlfn.SWITCH(E!C4,0.3,1,2) | _xlfn.SWITCH("1","1",1,2) | _xlfn.SWITCH("1","01",1,2) | _xlfn.SWITCH(D!A2,,1,2) | _xlfn.SWITCH(,D!A2,1,2)
    N(D!D1:D6*1) | N(INDEX(D!D1:D60*1,0)) | N(INDEX(D!D1:D60*1,0,1)) | N(+D!D1:D60) | N(INDEX(D!D5:D60*1,3)) | N(INDEX(D!D1:D60,0)) | N(INDEX((D!D1:D60>2)*1,0)) | SUM(N(INDEX(D!D1:D60*1,0)))
    MEDIAN(D!D1:D6,"7",D!C1:C2) | MEDIAN(D!D1:D6,TRUE) | MEDIAN(D!A7:A8,"x") | MEDIAN(1/0,D!A5) | MEDIAN(D!U1:V4) | MEDIAN(F!AQ1:AQ60) | MEDIAN(F!AQ:AQ,F!AL1:AL5) | MEDIAN(D!H1:H6) | MEDIAN(E!T1:T26)'''),
    *_each("PROPER(@)", '''"x中x" | "中x" | "xאx" | "xあx" | "x٣x" | "xⅳx" | "xªx ªx" | "ªx" | "ºx" | "ĸX" | "xĸX" | "x™x" | "x🇧🇪x" | "Ⅳ" | "ß" | "ŉ" | "x\u0345x" | "x\u0301x" | "μx" | "xμ" | "ﬁx" | "x_x"''')]
