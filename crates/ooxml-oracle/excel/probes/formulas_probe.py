#!/usr/bin/env python3
"""What Excel calculates for made-up formulas (lane fx-f1): each group a workbook of its own,
sheet ``R`` holding case n's formula in A<n> and sheet ``D`` the made-up cells (`CELLS`),
calculated on open and read from the file Excel saved, so numbers keep their 17 digits.

    caffeinate -d -i -u python crates/ooxml-oracle/excel/probes/formulas_probe.py [group ...]

writes the groups named (default: every one not measured yet) into
crates/ooxml-oracle/excel/observations/formulas-excel.json: ``cells`` and ``groups``, each case
``[formula, type, value]``.  Stops at the first group Excel does not save, naming it.
"""

from __future__ import annotations

import io
import json
import re
import struct
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "formulas-excel.json"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
OFFICE = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PACKAGE = "http://schemas.openxmlformats.org/package/2006"
HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'


def up(base: float, ulps: int) -> float:
    """``base`` moved by ``ulps`` units in its last place."""
    return struct.unpack("<d", struct.pack("<q", struct.unpack("<q", struct.pack("<d", base))[0] + ulps))[0]


STEPS = (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 16, 18, 20, 24, 28, 32, 40, 48, 64)
BASES = {"N": 1.0, "O": 1.7, "P": 9.3, "Q": 1000.1}
WORDS = ("a-b", "ab", "a b", "aa", "a_b", "a'b", "a.b", "A-b", "co-op", "coop", "co op", "a1", "a10", "a2", "1a",
         "10", "2", "a", "", "a ", "ab-", "-ab", "b")
ACCENTED = ("é", "É", "e", "e\u0301", "ß", "SS", "ss", "ä", "Ä", "a", "ø", "Ø", "o", "œ", "OE", "oe", "æ", "AE",
            "ñ", "n", "ç", "c", "–", "—", "-", "’", "'", "“", "\"", "…", "...", "€", "\u00a0", " ", "İ", "i",
            "ı", "I", "º", "²", "2", "½", "\u00ad", "ﬁ", "fi", "Ω", "ω", "д", "Д")

#: Sheet D: f0's columns first (A, C to G), then the ones the later groups read.  Text starting
#: with ``=`` is a formula, with ``#`` an error.
COLUMNS: dict[str, list] = {
    "A": [5, None, '=""', "7", "abc", True, "#N/A", "ABC", "10%", 0.1, "1/5/2026", -2, "a*b", " 8 "],
    "C": [10, 30, 20, 50, 40, 60], "D": [1, 2, 3, 4, 5, 6], "E": ["apple", "Apple", "app?", "banana", '=""', None],
    "F": [1, "1", True, "x", None, 2], "G": [10, 20, 20, 30, 40, 40],
    "H": [0.1, 0.2, -0.3, 1e16, 1, -1e16] + [0.1] * 10,
    "I": [1.005, up(1.005, -1), up(1.005, -2), up(1.005, -3), up(1.005, -4), up(1.005, -6), up(1.005, -10),
          up(2.5, -1), up(2.5, -2), up(2.5, -8), up(2.5, -20), 1234567.8905, 0.5, 1.5, -0.5, 1e-320, 1.7e308,
          "TRUE", "false", "#DIV/0!", False],
    "J": [up(1.0, -1), up(1.0, -7), up(1.0, -8), up(1.0, -15), up(1.0, -16), up(1.0, -17), up(1.0, -20), 2**53 - 1,
          1e-17, 5e-324, up(2.0, -7), up(2.0, -8), up(2.0, -4), 1.00000000000000999, 123456789012345.67],
    # The near-zero rule's own cells: 3.7 and -3.7, 4 and 1024 moved to both sides of its limit.
    "T": [3.7, up(3.7, 7), up(3.7, 8), up(3.7, -7), up(3.7, -8), -3.7, up(-3.7, 7), up(-3.7, 8), up(-3.7, -7),
          up(-3.7, -8), 4.0, up(4.0, -7), up(4.0, -8), up(4.0, -15), up(4.0, -16), 1024.0, up(1024.0, -8),
          up(1024.0, -16), up(1024.0, 7), up(1024.0, 8)],
    # Two errors and a sum whose order shows, on a square each: the order a range is read in.
    "U": [1, "#DIV/0!", 1e16, 1, "x" * 32767], "V": ["#N/A", 1, 1, -1e16],
    "K": [chr(c) for c in range(32, 127)], "L": list(WORDS), "M": list(ACCENTED),
    "S": [chr(c) for c in [*range(0xC0, 0x180), *map(ord, "AEIOUaeiou–—‘’“”€")] if chr(c) not in "×÷"],
    **{column: [up(base, k) for k in STEPS] for column, base in BASES.items()},
}


def _rank(column: str, count: int, sign: str) -> list[str]:
    return [f"SUMPRODUCT(--(D!{column}$1:{column}${count}{sign}D!{column}{n}))" for n in range(1, count + 1)]


def _lines(text: str) -> list[str]:
    return [line.strip() for line in text.strip().splitlines() if line.strip()]


GROUPS: dict[str, list[str]] = {
    "intersection": _lines("""
        D!C1:C6*1
        D!C1:C6
        SUM(D!C1:C6*1)
        D!C1:D6*1
        -D!C1:C6
        IF(D!C1:C6>20,1,2)
        IF(TRUE,D!C1:C6)
        D!C1:C6&"x"
        D!C:C
        ROUND(D!C1:C60,0)
        D!C1:C6
        D!A1:C1
        D!B1:C1
        D!C1:C20"""),
    "sums": _lines("""
        SUM(0.1,0.2,-0.3)
        (SUM(0.1,0.2,-0.3))
        SUM(0.1,0.2,-0.3)*1E+20
        SUM(D!H1:H3)
        SUM(D!H1:H3)*1E+20
        SUM(D!H4:H6)
        SUM(1E+16,1,-1E+16)
        SUM(D!H7:H16)
        (SUM(D!H7:H16)-1)*1E+20
        (SUM(0.1,0.1,0.1,0.1,0.1,0.1,0.1,0.1,0.1,0.1)-1)*1E+20
        (0.1+0.1+0.1+0.1+0.1+0.1+0.1+0.1+0.1+0.1-1)*1E+20
        SUM(D!H1:H2,D!H3)*1E+20
        (AVERAGE(D!H7:H16)-0.1)*1E+20
        AVERAGE(0.1,0.2,-0.3)*1E+20
        SUM(D!H4,D!H5,D!H5,D!H6)
        SUM(D!H4:H5,D!H5,D!H6)
        SUM(0.1+0.2-0.3)
        SUM(0.1+0.2-0.3)*1E+20
        IF(TRUE,0.1+0.2-0.3)
        IF(TRUE,0.1+0.2-0.3)*1E+20
        (0.1+0.2-0.3)+0
        0+(0.1+0.2-0.3)
        -(0.1+0.2-0.3)
        +0.1+0.2-0.3
        0.1+0.2+-0.3
        0.1+0.2-0.3+1E-17
        D!H1+D!H2+D!H3
        0.1+0.2-0.3&""
        (0.1+0.2-0.3)&""
        MAX(0.1+0.2-0.3,-1)
        ROUND(0.1+0.2-0.3,20)
        IFERROR(0.1+0.2-0.3,1)
        0.3-0.1-0.2
        -0.3+0.1+0.2"""),
    "nearzero": [f"D!{c}{n}-{b!r}" for c, b in (("N", 1), ("O", 1.7)) for n in range(1, len(STEPS) + 1)],
    "nearzero2": [f"D!{c}{n}-{b!r}" for c, b in (("P", 9.3), ("Q", 1000.1)) for n in range(1, len(STEPS) + 1)],
    "nearequal": [f"D!{c}{n}={b!r}" for c, b in (("N", 1), ("O", 1.7)) for n in range(1, len(STEPS) + 1)],
    "nearequal2": [f"D!{c}{n}={b!r}" for c, b in (("P", 9.3), ("Q", 1000.1)) for n in range(1, len(STEPS) + 1)]
    + ["D!N4>1", "D!N10>1", "D!N4>=1", "D!N20>1", "D!N2<=1", "D!N10=D!N9", "D!N10=D!N12", "D!N12=D!N13"],
    "order": _rank("K", 95, "<"),
    "same": _rank("K", 95, "="),
    "words": _rank("L", len(WORDS), "<") + _rank("L", len(WORDS), "="),
    "accents": _rank("M", len(ACCENTED), "="),
    "arguments": _lines("""
        IF(D!A1,,2)
        IF(D!A2,1,)
        IF(FALSE,1)
        IF(D!A1,)
        IF(,1,2)
        IF(TRUE,,2)&"x"
        SUM(,1)
        SUM(,)
        COUNT(,)
        COUNT(,1)
        COUNTA(,)
        COUNTA("",D!A2,1)
        COUNTA(D!A2)
        COUNTA(1/0,D!A7)
        COUNT(1/0,D!A7)
        COUNT(D!A1:A14)
        COUNTA(D!A1:A14)
        MIN(,5)
        MAX(,-5)
        AVERAGE(,4)
        AVERAGE(D!A2)
        AVERAGE(D!C1:C6,"5",TRUE)
        AVERAGE("x")
        AVERAGE(D!A7,1)
        MIN(D!C1:C6,D!A7)
        MIN("x",1)
        MAX(TRUE)
        MIN(D!A6,5)
        MAX(D!A4,-1)
        MAX(D!A5)
        MIN(D!A2)
        COUNT("abc")
        COUNT("1/5/2026","")
        ROUND(D!A2,0)
        ROUND(,1)
        ROUND(2.5,)
        IFERROR(,1)
        IFERROR(1/0,)
        IFERROR(D!A5+1,"bad")
        SUM(D!C:C)
        COUNTA(D!B:B)
        SUM(D!6:6)"""),
    "logic": _lines("""
        AND(TRUE,)
        AND(,)
        OR(,)
        OR(FALSE,"x")
        OR("x")
        OR("TRUE",FALSE)
        AND("FALSE",TRUE)
        AND("1",TRUE)
        AND(1,2)
        AND(D!A2)
        AND(D!A2,TRUE)
        AND(D!A3,TRUE)
        AND(D!C1:C6)
        AND(D!I18,TRUE)
        OR(D!I18:I19)
        AND(D!I19,TRUE)
        OR(TRUE,1/0)
        AND(FALSE,1/0)
        AND("x",1/0)
        OR(D!A7,1/0)
        AND(D!F2:F4)
        OR(D!I21,D!A5)
        NOT(5)
        NOT("TRUE")
        NOT("false")
        NOT("1")
        NOT("")
        NOT(D!A3)
        NOT(1/0)
        NOT(D!A2)
        IF("false",1,2)
        IF("",1,2)
        IF(D!A3,1,2)
        IF(D!A4,1,2)
        IF(0.1,1,2)
        IF(D!I18,1,2)
        IF("true",1,2)
        IF(" TRUE",1,2)
        TRUE&FALSE
        TRUE+TRUE
        "TRUE"+1
        "abc"+1/0
        1/0+"abc"
        "abc"&1/0
        D!A7&(1/0)
        D!A7=1/0
        SUM("x",1/0)
        SUM(1/0,"x")
        ROUND("x",1/0)
        ROUND(1/0,"x")"""),
    "references": _lines("""
        SUM(IF(TRUE,D!A5))
        SUM(IF(TRUE,D!A4))
        SUM(IF(TRUE,D!A4),1)
        SUM(IFERROR(D!A4,0))
        SUM((D!A4))
        SUM(D!A4*1)
        SUM(-D!A4)
        SUM(+D!A4)
        COUNTA(IF(TRUE,D!A2))
        COUNTA(IFERROR(D!A2,1))
        COUNT(IF(TRUE,D!C1:C6))
        SUM(IF(TRUE,D!C1:C6))
        SUM(IFERROR(D!C1:C6,0))
        MAX(IF(TRUE,D!A2),-1)
        MAX(IFERROR(D!A2,1),-1)
        AND(IF(TRUE,D!A5),TRUE)
        IF(TRUE,D!A2)&"x"
        IF(TRUE,D!A2)=""
        IFERROR(D!A2,1)=""
        IFERROR(D!A2,1)&"x"
        (D!A2)=""
        +D!A2
        +D!A2=""
        +D!A2&"x"
        -D!A4
        +D!A4
        +D!A4&"x"
        +TRUE
        -TRUE
        --D!A6
        D!A2=D!A2
        D!A2<1
        D!A2<"a"
        D!A2<FALSE
        D!A2<TRUE
        D!A2>-1
        D!A2<>""
        D!A3&D!A2&"z"
        1=TRUE
        1<TRUE
        "a"<TRUE
        TRUE>FALSE
        TRUE="TRUE" """),
    "round": [f"ROUND(D!I{n},2)" for n in range(1, 8)] + [f"ROUND(D!I{n},0)" for n in range(8, 12)] + _lines("""
        ROUND(D!I12,3)
        ROUND(D!I13,0)
        ROUND(D!I14,0)
        ROUND(D!I15,0)
        ROUND(2.5,0.9)
        ROUND(2.45,1.9)
        ROUND(1234.5,-1.9)
        ROUND(1234.5,-4)
        ROUND(6234.5,-4)
        ROUND(-1.005,2)
        ROUND(1/3,15)
        ROUND(1/3,16)
        ROUND(1/3,17)
        ROUND(2/3,20)
        ROUND(2/3,300)
        ROUND(1234567.891,10)
        ROUND(1E+15+0.5,0)
        ROUND(123456789012345,-1)
        ROUND(1E+20,2)
        ROUND(1E-20,2)
        ROUND(-0.4,0)
        ROUND(0.1+0.2,16)
        ROUND("2.5",0)
        ROUND(TRUE,0)
        ROUND(1.115,2)
        ROUND(8.325,2)
        ROUND(1.45,1)
        ROUND(1.0049999,2)
        ROUND(5.015,2)
        ROUND(39.995,2)
        ROUND(1E+300,-299)
        ROUND(5,-400)
        ROUND(0.05,1)
        ROUND(4.35*100,0)
        ROUND(1.255*100,0)"""),
    "numbertext": _lines("""
        1.5&""
        -1.5&""
        1E+19&""
        1E+20&""
        123456789012345678901&""
        99999999999999999999&""
        1.5E+20&""
        1.5E+19&""
        1E+100&""
        1.23456789012345E+25&""
        -1E+30&""
        0.0001&""
        0.0000123&""
        0.00000123456789&""
        1E-9&""
        1E-10&""
        1.5E-10&""
        1.2345E-5&""
        1.23456789012345E-5&""
        0.000123456789012345&""
        0.0123456789012345&""
        0.1234567890123456&""
        2/3&""
        200/3&""
        (0.1+0.2)&""
        1E+15&""
        1E+15/3&""
        1E-300&""
        1E+300&""
        100&""
        D!H4&""
        D!I2&""
        1E-19&""
        1E-20&""
        1.5E-19&"" """),
    "textnumbers": _lines("""
        "5 "+0
        "+5"+0
        "-5"+0
        "- 5"+0
        "5-"+0
        "--5"+0
        "005"+0
        "5%"+0
        "-5%"+0
        "5 %"+0
        "%5"+0
        "5%%"+0
        "1e3"+0
        "1E+3"+0
        "1e-3"+0
        "1e3%"+0
        "1.5"+0
        ".5"+0
        "5."+0
        "."+0
        "-"+0
        "e5"+0
        "5a"+0
        "TRUE"+0
        "$"+0
        "abc"*2
        "1234567890123456"+0
        "January"+0
        "#N/A"+0
        "0x10"+0
        "1 000"+0"""),
    "operators": _lines("""
        1+2*3
        (1+2)*3
        8/4/2
        2-3-4
        "a"&"b"&"c"
        1&2+3
        1+2=3
        1=1=TRUE
        3>2>1
        "a"&1=1&"b"
        1<>2
        2>=2
        2<=1
        5- -3
        5--3
        5*-3
        -5*-3
        ---3
        1/3*3
        0/5
        -0
        0*-1
        1/(0*-1)
        1/3
        "a"="b"
        5>"5"
        1.5+1.5
        #N/A
        #REF!+1
        D!A1 + D!C1
        SUM( D!A1 , 2 )
        sum(1,2)
        true"""),
    "sums2": _lines("""
        SUM(0.1,0.2,-0.3,D!J9)*1E+20
        SUM(D!H1:H3,D!J9)*1E+20
        D!J1-1
        D!J2-1
        D!J3-1
        D!J4-1
        D!J5-1
        D!J6-1
        D!J7-1
        1-D!J1
        1-D!J2
        1-D!J3
        1-D!J4
        1-D!J5
        1-D!J6
        2-D!J11
        2-D!J12
        2-D!J13
        SUM(1,-D!J2)*1E+20
        SUM(1,-D!J3)*1E+20
        SUM(1,-D!J5)*1E+20
        D!J9-D!J9
        D!J9-1E-16
        ROUND(D!J8,0)
        D!J8&""
        D!J14=1.00000000000001
        D!J15&""
        ROUND(D!J15,1)
        D!J8+0
        AVERAGE(1,-D!J2)*1E+20
        AVERAGE(D!H1:H3,D!J9)*1E+20
        0.1+0.2=0.3
        IF(0.1+0.2-0.3=0,1,2)
        AND("0",TRUE)
        OR("0",FALSE)
        OR("1",FALSE)
        AND("0")
        AND("false ",TRUE)
        1.1-1-0.1
        (1.1-1)-0.1
        (0.1+0.2)-0.3
        ((0.1+0.2)-0.3)
        0.1+(0.2-0.3)+0.1"""),
    "sums3": _lines("""
        SUM(0.1,0.2,-0.3,0)*1E+20
        SUM(0.1,0.2,-0.3,D!A2)*1E+20
        SUM(0.1,0.2,-0.3,D!A5)*1E+20
        SUM(0.1,0.2,-0.3,)*1E+20
        SUM(0.1,0.2,-0.3,D!C1,-10)*1E+20
        SUM(0,0.1,0.2,-0.3)*1E+20
        SUM(-0.1,-0.2,0.3)*1E+20
        AVERAGE(0.1,0.2,-0.3,0)*1E+20
        SUM(SUM(0.1,0.2),-0.3)*1E+20
        1*SUM(0.1,0.2)-0.3
        SUM(0.1,0.2)-0.3
        IF(TRUE,0.1+0.2)-0.3
        0.1+0.2-0.3+0
        (0.1+0.2-0.3+0)*1E+20
        0+0.1+0.2-0.3
        SUM(D!6:6)-SUM(D!6:6)"""),
    "nearzero3": [f"D!T1-D!T{n}" for n in range(2, 6)] + [f"D!T{n}-D!T1" for n in range(2, 6)]
    + [f"D!T6-D!T{n}" for n in range(7, 11)] + [f"D!T{n}-D!T6" for n in range(7, 11)]
    + [f"D!T1+D!T{n}" for n in range(7, 11)] + [f"D!T{n}+D!T1" for n in range(7, 11)]
    + [f"D!T11-D!T{n}" for n in range(12, 16)] + [f"D!T{n}-D!T11" for n in range(12, 16)]
    + [f"D!T16-D!T{n}" for n in range(17, 21)] + [f"D!T{n}-D!T16" for n in range(17, 21)],
    "nearzero4": _lines("""
        D!T2-3-0.7
        D!T3-3-0.7
        D!T5-3-0.7
        5-1.3-D!T2
        5-1.3-D!T3
        1-D!T1+2.7
        10-6.3-D!T5
        D!T1-D!T3-D!T1
        D!T1*2-D!T3*2
        D!T1*2-D!T2*2
        SUM(D!T3,-D!T1)
        SUM(D!T1,-D!T3)
        SUM(D!T13,-D!T11)
        SUM(D!T11,-D!T13)
        SUM(D!T3,-3,-0.7)
        SUM(D!T1,D!T7)
        SUM(D!T1,D!T8)
        AVERAGE(D!T13,-D!T11)
        AVERAGE(D!T11,-D!T13)
        1E+300-1E+300+1
        IF(TRUE,D!T2-D!T1)
        (D!T2-D!T1)"""),
    "first-error": _lines("""
        SUM(D!A7,1/0)
        SUM(D!A7,"x")
        MIN(D!A7,1/0)
        MAX(D!A7,1/0)
        AVERAGE(D!A7,1/0)
        AND(D!A7,1/0)
        OR(D!A7,1/0)
        OR(D!U1:V2,1/0)
        SUM(D!U1:V2,1/0)
        OR(D!A7,D!U2)
        OR(D!U2,D!A7)
        OR(D!A7+0,1/0)
        OR(TRUE,D!A7,1/0)
        OR(D!A7,D!U2+0)
        AND(D!A7,1/0,D!A7+0)
        OR(IF(TRUE,D!A7),1/0)
        COUNTA(D!A7,1/0)
        SUM(IF(TRUE,D!A7),1/0)
        ROUND(D!A7,1/0)
        IF(D!A7,1/0,1)"""),
    "scan": _lines("""
        SUM(D!U1:V2)
        MAX(D!U1:V2)
        AND(D!U1:V2)
        AVERAGE(D!U1:V2)
        SUM(D!U3:V4)
        SUM(D!V1,D!U2)
        SUM(D!V4:U3)
        COUNTA(D!U5&"")
        COUNTA(D!U5&"x")
        D!U5&"x"=""
        IF(D!U5&""="",1,2)"""),
    "numbertext2": _lines("""
        -0.000123456789012345&""
        -0.00012345678901234&""
        0.00012345678901234&""
        1E-18&""
        -1E-18&""
        1E-17&""
        -1E+19&""
        -1.5E+19&""
        1.5E-18&""
        1.5E-17&""
        1.23456789012345E-4&""
        1.2345678901234E-5&""
        0.00000012345678901&""
        1.23456789012345E-9&""
        1234567890.12345&""
        -1234567890.12345&""
        99999999999999.9&""
        0.99999999999999999&""
        123456789012345&""
        1E+5&""
        D!A8&D!A1&D!A6&D!A10
        1E-5&"x" """),
    "latin": _rank("S", 207, "="),
    "percent": _lines("""
        50%
        7%
        (7%-0.07)*1E+20
        5%%
        200%*3
        -50%"""),
    "percent2": _lines("""
        "5"%
        TRUE%
        "x"%
        D!A2%
        (29%-0.29)*1E+20
        (57%-0.57)*1E+20
        1+50%
        2*50%*2"""),
    "power": _lines("""
        2^3
        -2^2
        2^3^2
        2^-1
        2^0.5
        (-8)^3"""),
    "power2": _lines("""
        0^1
        1^0
        5^0
        "2"^2
        -(2^2)
        1.05^10
        1.07^3
        1.0125^360
        10^-3
        10^15
        0.9^20
        2^50%"""),
    "power-errors": _lines("""
        0^0
        0^-1
        (-8)^(1/3)
        (-8)^0.5"""),
    "power3": _lines("""
        1.0525^-30
        1.07^-7
        1.0125^-360
        0.9^-20
        1.01^1000
        1.001^10000
        1.0001^100000
        1.00001^1000000
        1.0000001^2147483647
        1.0000001^2147483648
        1.0000001^3000000000
        (-1.05)^3
        (-2)^-3
        8^(1/3)
        27^(1/3)
        1.07^2.5
        1.0525^(30/12)
        1.03^-0.5
        100^0.5"""),
    "power4": _lines("""
        (-27)^(1/3)
        (-8)^0.2
        (-2)^(2/3)
        (-32)^0.2
        (-2)^1.5
        (-8)^(-1/3)
        0^0.5
        0^-0.5
        D!A2^D!A2
        D!A2^2
        TRUE^2
        1E+300^-2
        2^1023
        2^1024
        1.1^(0.1+0.2)
        1.1^(1+1E-15)"""),
    "constants": _lines("""
        9007199254740993
        1234567890123456
        (1.0000000000000009-1)*1E+20
        0.12345678901234567
        (0.12345678901234567-0.123456789012345)*1E+20
        123456789012345.67
        999999999999999.9
        1.00000000000000999"""),
    "math": _lines("""
        1/0
        0/0
        SQRT(-1)
        LN(0)
        SQRT(2)
        LN(2)
        LN(10)
        LOG10(1000)
        EXP(1)
        EXP(10)
        EXP(0.05)
        SIN(1)
        COS(1)
        TAN(1)
        PI()
        1/3
        2/3
        100*1.1
        0.1*3
        1/3*1/7"""),
    "math2": _lines("""
        INT(4.35*100)
        ROUNDUP(1.0000000000000001,0)
        CEILING(0.3/0.1,1)
        FLOOR(0.7/0.1,1)
        1.1-1=0.1
        (1.1-1)=0.1
        0.1+0.2>0.3
        (43.1-43.2)+0.1=0
        _xlfn.ISOWEEKNUM(46027)
        1.05^0.5
        1.1^1.1
        3^0.3
        7^-2
        1.0041^360
        1.0525^30-1
        (1+0.06/12)^-360"""),
    # No literal past 9.99999999999999E+307: Excel asked to repair a workbook whose formulas
    # held `1E+308` (2026-12-22).
    "overflow": _lines("""
        1E+300*1E+300
        -1E+300*1E+300
        D!I17*2
        D!I17+D!I17
        SUM(D!I17,D!I17)
        1E+200/1E-200
        10^400
        1E+300*1E+300/1E+300
        IFERROR(1E+300*1E+300,"e")
        AVERAGE(D!I17,D!I17)
        9.99999999999999E+307
        D!I17"""),
    "underflow": _lines("""
        1E-200*1E-200
        1E-300/1E+10
        1E-300/1E+20
        10^-310
        D!I16*1
        D!I16
        D!J10
        D!I16=0
        1/D!I16"""),
}


#: The planning lane's cases (fx-f0), a group a kind, most of them of functions later PRs add.
PLANNED: dict[str, str] = {
    "coercion": (
        '"7"+1|D!A4+1|D!A5+1|D!A2+1|D!A3+1|TRUE+1|D!A6+1|"10%"+0|D!A9+0|"1/5/2026"+0|D!A11+0|D!A14+0|"1,234"+0|'
        '"$5"+0|"(5)"+0|"1e3"+0|"1 1/2"+0|" "+0|""+0|D!A2&"x"|TRUE&""|0.1&""|1/3&""|1E+20&""|1E+21&""|0.00001&""|'
        '123456789012&""|1234567890123456789&""|-0&""|--"5"|-"abc"|+"abc"|"3"*"4"|D!A2=0|D!A2=""|D!A3=0|D!A3=""|'
        'D!A2=FALSE|D!A2=D!A3|IF("TRUE",1,2)|IF("abc",1,2)|IF(D!A2,1,2)|IF("1",1,2)|D!A2|-D!A2|D!A2&""|'
        'IF(TRUE,D!A2)|"12:30"+0|"Jan 5, 2026"+0|"5-Jan"+0'
    ),
    "aggregates": (
        'SUM(D!F1:F6)|SUM("1",TRUE,2)|SUM("x")|SUM(D!F2)|SUM(D!A1:A6)|SUM(D!A7,1)|COUNT(D!F1:F6)|'
        'COUNT("1",TRUE,"x")|COUNTA(D!A1:A6)|COUNTBLANK(D!A1:A6)|AVERAGE(D!F1:F6)|AVERAGE(D!A5)|MAX(D!A2)|'
        'MAX(D!F1:F6)|MAX("5",3)|MIN(D!A5)|PRODUCT(D!A5)|PRODUCT(D!A2,3)|SUMPRODUCT(D!F1:F6,D!D1:D6)|'
        'SUMPRODUCT((D!E1:E6="apple")*D!D1:D6)|SUMPRODUCT(--(D!E1:E6="apple"))|SUMPRODUCT(D!C1:C3,D!D1:D4)|'
        'MEDIAN(D!F1:F6)|SUM(D!C1:C3 D!C2:C5)|SUM((D!C1,D!C3))|SUM(D!C:C)|SUBTOTAL(9,D!C1:C6)|'
        'AGGREGATE(9,6,D!A1:A8)|SMALL(D!C1:C6,2)|LARGE(D!C1:C6,9)|STDEV(D!C1:C6)|MEDIAN(D!C1:C6)|RANK(20,D!G1:G6)|'
        'SUM(0.1,0.2,-0.3)|SUM(D!F1:F6*1)'
    ),
    "compare": (
        '"a"="A"|"a"<"B"|"a"<"_"|"-"<"a"|"a-b"<"aa"|"ab"<"a-c"|"1"=1|"a">1|TRUE>"z"|TRUE>99|FALSE>"a"|"">0|'
        'EXACT("a","A")|"é"="e"|"é"<"f"|"ß"="ss"|D!A7=1|1=1.000000000000001|1=1.0000000000000001|0.1+0.2=0.3|'
        '0.1+0.2-0.3=0|(0.1+0.2-0.3)=0|1.1-1=0.1|"a "="a"|"A"<"a"|"a"<"ab"|"Z"<"a"'
    ),
    "rounding": (
        '0.1+0.2-0.3|(0.1+0.2-0.3)|1*(0.5-0.4-0.1)|(0.5-0.4-0.1)|0.5-0.4-0.1|1.1-1|1-0.9-0.1|1E+16+1-1E+16|'
        '(43.1-43.2)+1|43.1-43.2+1|ROUND(2.5,0)|ROUND(-2.5,0)|ROUND(1.005,2)|ROUND(2.675,2)|ROUND(1234.5,-2)|'
        'ROUND(0.285,2)|INT(-1.5)|TRUNC(-1.5)|MOD(-3,2)|MOD(3,-2)|MOD(5,0)|MOD(1E+15,7)|MOD(0.3,0.1)|'
        'INT((0.1+0.7)*10)|1/0|0/0|0^0|(-8)^(1/3)|-2^2|2^3^2|SQRT(-1)|LN(0)|50%|5%%|200%*3|INT(4.35*100)|'
        'ROUNDUP(1.0000000000000001,0)|CEILING(0.3/0.1,1)|FLOOR(0.7/0.1,1)|EXP(1)|SIN(1)|PI()|1/3|2/3|100*1.1|'
        '9007199254740993|0.1*3'
    ),
    "dates": (
        'DATE(1900,2,29)|DATE(1900,2,28)+1|DATE(1900,1,0)|DATE(0,1,1)|DATE(1899,12,31)|DATE(2026,13,1)|'
        'DATE(2026,1,-1)|DATE(108,1,2)|DAY(60)|MONTH(60)|YEAR(0)|DAY(0)|WEEKDAY(1)|WEEKDAY(60)|WEEKDAY(46027)|'
        'WEEKDAY(46027,2)|TEXT(60,"yyyy-mm-dd")|TEXT(0,"yyyy-mm-dd")|YEAR(-1)|EOMONTH(46027,1)|EDATE(46053,1)|'
        'DATEDIF(46027,46400,"m")|DATEDIF(46027,46400,"md")|YEARFRAC(46027,46400)|YEARFRAC(46027,46400,1)|'
        'DATEVALUE("2026-01-05")|DATEVALUE("29/2/1900")|DATEVALUE("5/1/26")|TIME(25,0,0)|TIME(12,30,61)|'
        'HOUR(0.999999)|SECOND(0.5000001)|WEEKNUM(46027)|WEEKNUM(46027,21)|ISOWEEKNUM(46027)|'
        'NETWORKDAYS(46027,46058)|DATE(9999,12,32)|TEXT(46027.5,"d mmmm yyyy h:mm AM/PM")'
    ),
    "criteria": (
        'COUNTIF(D!E1:E6,"apple")|COUNTIF(D!E1:E6,"app*")|COUNTIF(D!E1:E6,"app?")|COUNTIF(D!E1:E6,"app~?")|'
        'COUNTIF(D!E1:E6,"*")|COUNTIF(D!E1:E6,"")|COUNTIF(D!E1:E6,"=")|COUNTIF(D!E1:E6,"<>")|'
        'COUNTIF(D!E1:E6,"<>apple")|COUNTIF(D!E1:E6,D!E6)|COUNTIF(D!F1:F6,1)|COUNTIF(D!F1:F6,"1")|'
        'COUNTIF(D!F1:F6,"=1")|COUNTIF(D!F1:F6,TRUE)|COUNTIF(D!F1:F6,"TRUE")|COUNTIF(D!F1:F6,">0")|'
        'COUNTIF(D!F1:F6,"<>1")|COUNTIF(D!E1:E6,">b")|COUNTIF(D!E1:E6,"<b")|COUNTIF(D!A1:A8,"#N/A")|'
        'COUNTIF(D!A1:A14,"=abc")|COUNTIF(D!A1:A14,"10%")|COUNTIF(D!A1:A14,"1/5/2026")|'
        'SUMIF(D!E1:E6,"apple",D!D1:D6)|SUMIF(D!E1:E6,"apple",D!D1)|SUMIFS(D!D1:D6,D!E1:E6,"app*",D!C1:C6,">10")|'
        'SUMIFS(D!D1:D6,D!E1:E5,"a*")|AVERAGEIF(D!C1:C6,">99")|COUNTIFS(D!C1:C6,">=20",D!C1:C6,"<=40")|'
        'SUMIF(D!A1:A8,">0")|COUNTIF(D!C1:C6,D!C1:C6)|_xlfn.MAXIFS(D!D1:D6,D!E1:E6,"zzz")'
    ),
    "lookup": (
        'MATCH(30,D!C1:C6,1)|MATCH(35,D!C1:C6,1)|MATCH(45,D!C1:C6,1)|MATCH(20,D!G1:G6,1)|MATCH(40,D!G1:G6)|'
        'MATCH(20,D!G1:G6,0)|MATCH(5,D!G1:G6,1)|MATCH(25,D!G1:G6,-1)|MATCH("app*",D!E1:E6,0)|'
        'MATCH("APPLE",D!E1:E6,0)|MATCH("app~?",D!E1:E6,0)|MATCH("",D!E1:E6,0)|MATCH(D!A2,D!E1:E6,0)|'
        'MATCH(1,D!F1:F6,0)|MATCH("1",D!F1:F6,0)|MATCH(TRUE,D!F1:F6,0)|VLOOKUP(25,D!C1:D6,2)|'
        'VLOOKUP(25,D!C1:D6,2,FALSE)|VLOOKUP(20,D!C1:D6,2,0)|VLOOKUP(20,D!C1:D6,3,0)|VLOOKUP("7",D!A1:A6,1,0)|'
        'VLOOKUP(5,D!A1:B2,2,0)|INDEX(D!C1:D6,2,2)|INDEX(D!C1:D6,7,1)|INDEX(D!C1:C6,0)|SUM(INDEX(D!C1:D6,0,1))|'
        'INDEX(D!A1:A6,2)|LOOKUP(35,D!C1:C6,D!D1:D6)|LOOKUP(2,1/(D!E1:E6="apple"),D!D1:D6)|HLOOKUP(5,D!A1:D2,3,0)|'
        '_xlfn.XLOOKUP(35,D!C1:C6,D!D1:D6)|_xlfn.XLOOKUP(35,D!C1:C6,D!D1:D6,"no",-1)|'
        '_xlfn.XLOOKUP(35,D!C1:C6,D!D1:D6,"no",1)|_xlfn.XLOOKUP("APPLE",D!E1:E6,D!D1:D6,,0,-1)|'
        '_xlfn.XLOOKUP(D!A2,D!E1:E6,D!D1:D6)|CHOOSE(2.9,1,2,3)|CHOOSE(4,1,2,3)|OFFSET(D!C1,1,0)|'
        'SUM(OFFSET(D!C1,1,0,2,1))|INDIRECT("D!C2")|INDIRECT("D!zz")|ROW(D!C5)|ROWS(D!C:C)|COLUMN(D!C5)|'
        'SUM(D!C1:INDEX(D!C1:C6,3))'
    ),
    "errors": (
        'IFERROR(1/0,"e")|IFERROR(D!A2,"e")|IFERROR(D!A7,"e")|_xlfn.IFNA(1/0,"e")|IF(1/0,1,2)|IF(TRUE,1,1/0)|'
        'AND(TRUE,D!A5)|AND(D!A5)|AND("abc",TRUE)|AND(D!F1:F6)|OR(FALSE,1/0)|1/0+D!A7|D!A7+1/0|SUM(1/0,D!A7)|'
        'ISERROR(D!A7)|ISERR(D!A7)|ISNUMBER(D!A4)|ISTEXT(D!A3)|ISBLANK(D!A3)|ISBLANK(D!A2)|ISLOGICAL(D!A6)|N("5")|'
        'N(D!A6)|T(5)|TYPE(D!A2)|ERROR.TYPE(D!A7)|D!C1:C6|D!C1:C6*1|1+D!C1:C6|FOOBAR(1)|foobar|NA()|NOT("x")|'
        'NOT(D!A2)|LEN(D!A2)|_xlfn.IFS(FALSE,1)|_xlfn.SWITCH(3,1,"a",2,"b")'
    ),
    "text": (
        'TEXT(1234.5,"#,##0.00")|TEXT(0.5,"0%")|TEXT(-5,"0;(0)")|TEXT("abc","0")|TEXT(TRUE,"0")|TEXT(D!A2,"0")|'
        'TEXT(1/3,"")|TEXT(5,"@")|VALUE("$1,234.50")|VALUE("")|VALUE("abc")|VALUE("5 %")|LEFT("abc",0)|'
        'LEFT("abc",-1)|LEFT("abc",9)|MID("abc",0,1)|MID("abc",5,1)|FIND("","abc")|FIND("B","abc")|'
        'SEARCH("B","abc")|SEARCH("a?c","xabc")|SEARCH("~?","a?c")|SUBSTITUTE("aaa","a","b",2)|'
        'SUBSTITUTE("aaa","","b")|LEN("a😀b")|LEFT("😀b",1)|UPPER("straße")|PROPER("o\'neil mc-x 2nd")|'
        'TRIM("  a   b ")|REPT("ab",2.9)|CHAR(128)|CODE("€")|CONCATENATE(1/3,"x")|'
        '_xlfn.TEXTJOIN("-",TRUE,D!E1:E6)|_xlfn.TEXTJOIN("-",FALSE,D!E1:E6)|_xlfn.CONCAT(D!C1:C3)|'
        'FIXED(1234.567,1)|DOLLAR(-5)|EXACT(D!A2,"")'
    ),
}
GROUPS.update({f"planned-{name}": text.split("|") for name, text in PLANNED.items()})


def book(formulas: list[str]) -> bytes:
    results = "".join(f'<row r="{n}"><c r="A{n}"><f>{escape(f)}</f></c></row>' for n, f in enumerate(formulas, 1))
    order = sorted(COLUMNS, key=lambda c: (len(c), c))
    rows = "".join(
        f'<row r="{n + 1}">' + "".join(_cell(f"{c}{n + 1}", COLUMNS[c][n]) for c in order if n < len(COLUMNS[c]))
        + "</row>" for n in range(max(map(len, COLUMNS.values()))))
    kind = "application/vnd.openxmlformats-officedocument.spreadsheetml"
    parts = {
        "[Content_Types].xml": f'{HEAD}<Types xmlns="{PACKAGE}/content-types"><Default Extension="rels" '
        'ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        f'<Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" '
        f'ContentType="{kind}.sheet.main+xml"/>'
        + "".join(f'<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="{kind}.worksheet+xml"/>'
                  for n in (1, 2)) + "</Types>",
        "_rels/.rels": f'{HEAD}<Relationships xmlns="{PACKAGE}/relationships"><Relationship Id="rId1" '
        f'Type="{OFFICE}/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": f'{HEAD}<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheets>'
        '<sheet name="R" sheetId="1" r:id="rId1"/><sheet name="D" sheetId="2" r:id="rId2"/></sheets>'
        '<calcPr calcId="191029" fullCalcOnLoad="1"/></workbook>',
        "xl/_rels/workbook.xml.rels": f'{HEAD}<Relationships xmlns="{PACKAGE}/relationships">'
        + "".join(f'<Relationship Id="rId{n}" Type="{OFFICE}/worksheet" Target="worksheets/sheet{n}.xml"/>'
                  for n in (1, 2)) + "</Relationships>",
        "xl/worksheets/sheet1.xml": f'{HEAD}<worksheet xmlns="{MAIN}"><sheetData>{results}</sheetData></worksheet>',
        "xl/worksheets/sheet2.xml": f'{HEAD}<worksheet xmlns="{MAIN}"><sheetData>{rows}</sheetData></worksheet>',
    }
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in parts.items():
            archive.writestr(name, text)
    return out.getvalue()


def _cell(ref: str, value) -> str:
    if value is None:
        return ""
    if isinstance(value, bool):
        return f'<c r="{ref}" t="b"><v>{int(value)}</v></c>'
    if isinstance(value, (int, float)):
        return f'<c r="{ref}"><v>{value!r}</v></c>'
    if value.startswith("#") and len(value) > 1:
        return f'<c r="{ref}" t="e"><v>{value}</v></c>'
    if value.startswith("=") and len(value) > 1:
        return f'<c r="{ref}"><f>{escape(value[1:])}</f></c>'
    return f'<c r="{ref}" t="inlineStr"><is><t xml:space="preserve">{escape(value)}</t></is></c>'


def saved(path: Path, formulas: list[str]) -> list[list]:
    """Each case as Excel saved it: ``[formula, type, value]``."""
    with zipfile.ZipFile(path) as archive:
        root = ElementTree.fromstring(archive.read("xl/worksheets/sheet1.xml"))
    found = {}
    for cell in root.iter(f"{{{MAIN}}}c"):
        value = cell.find(f"{{{MAIN}}}v")
        column, row = re.match(r"([A-Z]+)(\d+)", cell.get("r")).groups()
        if column == "A":
            found[int(row)] = [cell.get("t", "n"), "" if value is None else value.text or ""]
    return [[formula, *found.get(n, ["", ""])] for n, formula in enumerate(formulas, 1)]


def main(names: list[str]) -> int:
    known = json.loads(OUT.read_text(encoding="utf-8")) if OUT.exists() else {"groups": {}}
    groups = known["groups"]
    failed = 0
    with oracle.session() as excel:
        for name in names or [n for n in GROUPS if n not in groups]:
            outcome = excel.resave(book(GROUPS[name]), name=f"formulas-{name}")
            print(name, outcome.outcome, outcome.detail, flush=True)
            if not outcome.ok:
                failed = 1
                break
            groups[name] = saved(outcome.saved, GROUPS[name])
    cells = {f"{c}{n}": v for c, column in COLUMNS.items() for n, v in enumerate(column, 1) if v is not None}
    about = ("What Excel for Mac calculates for made-up formulas (en_US): sheet D's cells, and each group's cases "
             "[formula, type, value] as saved, case n in A<n> of a sheet of its own. Regenerate with python "
             "crates/ooxml-oracle/excel/probes/formulas_probe.py.")
    known = {"_about": about, "excel": oracle_version(), "cells": cells,
             "groups": {n: groups[n] for n in [*GROUPS, *groups] if n in groups}}
    text = json.dumps(known, ensure_ascii=False, indent=1)
    text = re.sub(r"\[\n\s+(\"(?:[^\"\\]|\\.)*\"),\n\s+(\"(?:[^\"\\]|\\.)*\"),\n\s+(\"(?:[^\"\\]|\\.)*\")\n\s+\]",
                  r"[\1, \2, \3]", text)
    OUT.write_text(text + "\n", encoding="utf-8")
    return failed


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
