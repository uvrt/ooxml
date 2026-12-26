#!/usr/bin/env python3
"""What Excel calculates for made-up formulas (lanes fx-f1 to fx-f13c): each group a workbook of its own,
sheet ``R`` holding case n's formula in A<n> and sheets ``D``, ``E`` and ``F`` the made-up cells (`COLUMNS`, `MORE`,
``COLUMNS`` of ``formulas_common_cases`` and ``formulas_choice_cases``),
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

import formulas_choice_cases as choices  # noqa: E402
import formulas_common_cases as common  # noqa: E402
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


#: Sheet E: the cells of the groups about criteria, lookups, information and dates.  Column B
#: counts in powers of two, so ``SUMIF(E!A1:A50,criterion,E!B1:B50)`` tells which rows matched.
MORE: dict[str, list] = {
    "A": [1, "1", True, "TRUE", "1.0", " 1", "01", "1e0", "100%", "x", "X", None, '=""', "#N/A", "#DIV/0!",
          '="#N/A"', 0, "0", False, "FALSE", 46027, "1/5/2026", "2026-01-05", 1.5, "1.5", "1,5", "x*", "x?", "x~", "xy",
          "*", '="=x"', ">1", " ", "x ", -1, "-1", "<>", '="="', "é", "É", "e", "a-1", "y1", "1y", "-", "$1", "(1)",
          "+1", "1:00"],
    "B": [2 ** n for n in range(50)],
    "C": [0.3, up(0.3, 1), up(0.3, 2), up(0.3, 5), up(0.3, 9), up(0.3, 18), up(0.3, 30), up(0.3, -1), up(0.3, -2),
          up(0.3, -9), up(0.3, -30), 123456789012345680, 123456789012345690, 123456789012345000, "123456789012345678",
          "123456789012345679", "123456789012345000"],
    "D": [0.1, 0.2, -0.3, 1e16, 1, -1e16, "5", True, None, "#N/A", "x", 7],
    "E": ["a", "a", "a", "b", "b", "b", "c", "c", "c", "d", "e", "f"],
    # Sorted, with equals; sorted down; unsorted, all different and with equals.
    "F": [10, 20, 20, 30, 40, 40, 50], "G": [50, 40, 40, 30, 20, 20, 10],
    "H": [7, 3, 11, 1, 9, 5, 13, 2, 8, 4, 12, 6, 10], "I": [3, 5, 5, 1, 5, 7, 5, 5, 2, 5, 9, 5, 5],
    # Mixed kinds among sorted numbers, blanks at the end and between, sorted text.
    "J": ["n", 10, "k", 20, None, 30, "#N/A", 40, True, 50, "z", None, None], "K": [10, None, None, 20, None, None, None, 30],
    "L": ["apple", "Banana", "cherry", "date", "fig"], "M": [1, 2, "a", "b", False, True, "#N/A"],
    "N": ["a*b", "a?b", "ab", "a~b", "axb", "AxB", "a~", "~", "", "a", "aab"],
    "O": ["y" * 255, "y" * 256, "y" * 255 + "z"], "P": ["10", "20", "30"],
    "Q": ["code", "k1", "k2", "k1", 5, "5", None, "k3", "K2"], "R": ["value", 1, "two", True, "#DIV/0!", None, 7, '=""', 9],
    "U": [1.7e308, 1.7e308],
    "S": ["third", "7", 3.5, None, 1, 2, 3, 4, 5],
    # Numbers a rounding function may take for the whole one beside them.
    "T": [up(3.0, k) for k in (-1, -2, -4, -8, -9, -10, -12, -16, -24, 1, 2, 4, 8, 12, 24)]
    + [up(-3.0, k) for k in (-1, -4, -12, -24, 1, 4, 12, 24)] + [up(2.5, -1), up(2.5, 1), up(2.5, -24), up(2.5, 24)],
}
#: Sheet E's rows 30 to 33: tables read across.
ACROSS = {30: [10, 20, 20, 30, 40], 31: ["a", "b", "c", "d", "e"], 32: [1, None, "#N/A", "7", True],
          33: ["x", "y", "X", "z", 5]}
for _row, _values in ACROSS.items():
    for _column, _value in zip(("V", "W", "X", "Y", "Z"), _values):
        MORE.setdefault(_column, [None] * 33)[_row - 1] = _value

CRITERIA = _lines(r"""
    1
    "1"
    "=1"
    "<>1"
    ">0"
    ">=1"
    "<1"
    "<=1"
    ">1"
    "=0"
    0
    "<>0"
    "<=0"
    ">=0"
    TRUE
    "TRUE"
    "=TRUE"
    "=true"
    "<>TRUE"
    ">TRUE"
    ">=TRUE"
    "<TRUE"
    ">FALSE"
    "<=FALSE"
    FALSE
    "x"
    "=x"
    "X"
    "<>x"
    "x*"
    "<>x*"
    "x?"
    "x~*"
    "x~?"
    "x~~"
    "x~"
    "~x"
    "~"
    "*"
    "=*"
    "?"
    "?*"
    "~*"
    "**"
    "<>*"
    "*1"
    "1*"
    "*x*"
    "<>?"
    ""
    "="
    "<>"
    " "
    "= "
    E!A12
    E!A13
    E!A12&""
    ">x"
    "<x"
    ">=x"
    "<=x"
    ">x*"
    "<=x?"
    "#N/A"
    "=#N/A"
    "<>#N/A"
    "#n/a"
    "#DIV/0!"
    ">#N/A"
    NA()
    E!A15
    "1.5"
    1.5
    "=1.5"
    ">1.5"
    "1,5"
    "1/5/2026"
    "<1/5/2026"
    ">=1/5/2026"
    46027
    "2026-01-05"
    "1:00"
    " 1"
    "= 1"
    "> 1"
    "1 "
    "+1"
    "-1"
    "<-0.5"
    "<>-1"
    "(1)"
    "$1"
    "01"
    "100%"
    ">50%"
    "1e0"
    "1E+0"
    "==x"
    "==1"
    "=="
    "=>1"
    ">>1"
    "><"
    "=<>"
    "<>="
    "<><>"
    ">"
    "<"
    ">="
    "<="
    "é"
    "É"
    "e"
    "a-1"
    ">a"
    "<a"
    "1y"
    "-"
    "=-"
    "<>-"
    ">-"
    "x "
    "TRUE*"
    "*RUE"
    "T"
    "0*"
    "=0*"
    1/0
    1=1
    -1
    "x"&"*"
""")

GROUPS.update({
    "criteria": [f"SUMIF(E!A1:A50,{c},E!B1:B50)" for c in CRITERIA],
    "criteria-numbers": [f"SUMIF(E!C1:C17,{c},E!B1:B17)" for c in _lines("""
        0.3
        "0.3"
        "=0.3"
        "<>0.3"
        ">0.3"
        ">=0.3"
        "<0.3"
        "<=0.3"
        E!C2
        E!C3
        E!C5
        E!C7
        0.1+0.2
        "="&0.1+0.2
        123456789012345678
        "123456789012345678"
        "123456789012345000"
        "123456789012345679"
        "*78"
        ">123456789012345000"
        E!C15""")],
    "criteria-sums": _lines("""
        SUMIF(E!E1:E12,"a",E!D1:D12)*1E+20
        SUMIF(E!E1:E12,"a",E!D1:D12)
        SUMIF(E!E1:E12,"b",E!D1:D12)
        SUMIFS(E!D1:D12,E!E1:E12,"a")*1E+20
        AVERAGEIF(E!E1:E12,"a",E!D1:D12)*1E+20
        AVERAGEIFS(E!D1:D12,E!E1:E12,"a")*1E+20
        SUMIF(E!E1:E12,"c",E!D1:D12)
        AVERAGEIF(E!E1:E12,"c",E!D1:D12)
        AVERAGEIFS(E!D1:D12,E!E1:E12,"c")
        SUMIFS(E!D1:D12,E!E1:E12,"c")
        SUMIF(E!E1:E12,"d",E!D1:D12)
        SUMIF(E!E1:E12,"<>d",E!D1:D12)
        SUMIF(E!E1:E12,"f",E!D1:D12)
        AVERAGEIF(E!E1:E12,"d",E!D1:D12)
        SUMIF(E!E1:E12,"zz",E!D1:D12)
        SUMIFS(E!D1:D12,E!E1:E12,"zz")
        AVERAGEIFS(E!D1:D12,E!E1:E12,"zz")
        AVERAGEIF(E!E1:E12,"e",E!D1:D12)
        SUMIF(E!D1:D12,">0")
        SUMIF(E!D1:D12,"x")
        SUMIF(E!D1:D12,"5")
        SUMIF(E!D1:D12,TRUE)
        SUMIF(E!D1:D12,"#N/A")
        AVERAGEIF(E!D1:D12,">0")
        AVERAGEIF(E!D1:D12,"5")
        SUMIF(E!E1:E12,"b",E!B1)
        SUMIF(E!E1:E12,"b",E!B1:B2)
        SUMIF(E!E1:E12,"b",E!B3:B99)
        SUMIF(E!E1:E12,"b",E!A20:C20)
        SUMIF(E!E:E,"b",E!B:B)
        SUMIF(E!E:E,"b",E!B2)
        SUMIF(E!E4:E6,"b",E!B:B)
        SUMIF(D!C1:D3,">2",D!C4:D6)
        SUMIF(D!C1:D3,">2",D!C4)
        SUMIF(D!C1:D3,">2",D!C4:C9)
        SUMIF(E!V30:Z30,">15",E!V31:Z31)
        SUMIF(E!V31:Z31,"c",E!V30:Z30)
        SUMIF(E!V31:Z31,"c",E!B1:B5)
        SUMIF(E!E1:E12,"b",E!XFD1048575)
        SUMIF(E!E1:E12,"b",E!A1048570)
        AVERAGEIF(E!E1:E12,"b",E!B1)
        AVERAGEIF(E!E1:E12,"b",E!B3:B99)
        COUNTIF(E!E:E,"a")
        COUNTIF(E!E:E,"")
        COUNTIF(E!E1:E20,"")
        COUNTIF(E!E1:E20,"=")
        COUNTIF(E!E1:E20,"<>")
        COUNTIF(E!E1:E20,"<>a")
        COUNTIF(E!E:E,"<>a")
        COUNTIF(E!1:3,"x")
        COUNTIF(D!U1:V2,"<>1")
        SUMIF(D!U1:V2,"<>1")
        SUMIF(D!U1:V2,"#N/A")
        COUNTIF(E!O1:O3,E!O1)
        COUNTIF(E!O1:O3,E!O2)
        COUNTIF(E!O1:O3,"="&E!O1)
        COUNTIF(E!O1:O3,E!O1&"*")
        SUMIFS(E!B1:B3,E!O1:O3,E!O2)
        COUNTIF(D!U5,D!U5)
        COUNTIF(E!A1,1)
        COUNTIF(E!A12,"")
        COUNTIF(IF(TRUE,E!E1:E12),"a")
        COUNTIF(INDEX(E!D1:E12,0,2),"a")
        COUNTIF(E!E1:E12,)
        COUNTIF(#REF!,1)
        COUNTIF(#REF!,1/0)
        SUMIF(E!E1:E12,"b",#REF!)
        SUMIFS(#REF!,E!E1:E12,"b")
        SUMIFS(E!B1:B12,#REF!,"b")
        SUMIFS(E!B1:B12,E!E1:E12,#REF!)"""),
    "criteria-many": _lines("""
        COUNTIFS(E!E1:E12,"a")
        COUNTIFS(E!E1:E12,"a",E!D1:D12,">0")
        COUNTIFS(E!E1:E12,"a",E!D1:D11,">0")
        COUNTIFS(E!E1:E12,"a",E!V30:Z30,">0")
        COUNTIFS(E!E1:E3,"a",E!D4:D6,">0")
        COUNTIFS(E!E1:E12,"a",E!E1:E12,"b")
        COUNTIFS(E!E:E,"a",E!D:D,">0")
        COUNTIFS(E!E1:E20,"",E!D1:D20,"")
        COUNTIFS(E!E1:E20,"=",E!D1:D20,"<>")
        COUNTIFS(E!E:E,"",E!D:D,"")
        COUNTIFS(E!E1:E12,NA(),E!D1:D12,">0")
        COUNTIFS(E!E1:E12,"d",E!D1:D12,NA())
        SUMIFS(E!B1:B12,E!E1:E12,"a",E!D1:D12,">0")
        SUMIFS(E!B1:B12,E!E1:E12,"<>a",E!D1:D12,"<>")
        SUMIFS(E!B1:B12,E!E1:E12,"?",E!D1:D12,1)
        SUMIFS(E!B1:B11,E!E1:E12,"a")
        SUMIFS(E!B1,E!E1:E12,"a")
        SUMIFS(E!D1:D12,E!E1:E12,"d")
        SUMIFS(E!D1:D12,E!E1:E12,"d",E!E1:E12,"a")
        SUMIFS(E!B1:B12,E!E1:E12,E!A12)
        SUMIFS(E!B1:B50,E!A1:A50,E!A12)
        SUMIFS(E!B1:B50,E!A1:A50,"")
        SUMIFS(E!B1:B50,E!A1:A50,"<>")
        SUMIFS(E!B1:B50,E!A1:A50,"1",E!A1:A50,"<>x")
        SUMIFS(E!B1:B50,E!A1:A50,"*1*")
        AVERAGEIFS(E!B1:B12,E!E1:E12,"a",E!D1:D12,">0")
        AVERAGEIFS(E!B1:B11,E!E1:E12,"a")
        AVERAGEIFS(E!D1:D12,E!E1:E12,"d")
        AVERAGEIFS(E!D:D,E!E:E,"b")
        SUMIFS(D!C1:D3,D!C4:D6,">5")
        SUMIFS(D!C1:D3,D!C4:C9,">5")
        SUMIFS(E!V30:Z30,E!V31:Z31,"<>c")
        SUMIFS(E!V32:Z32,E!V31:Z31,"<>c")"""),
    "match": [f"MATCH({x},E!{c}1:{c}{n},{k})" for c, n, k, probes in (
        ("F", 7, 1, (5, 10, 20, 25, 40, 45, 50, 60)), ("G", 7, -1, (5, 10, 20, 25, 40, 45, 50, 60)),
        ("F", 7, 0, (20, 25, 40)), ("H", 13, 1, [n / 2 for n in range(1, 28)]), ("H", 13, -1, range(0, 15)),
        ("H", 12, 1, range(0, 15)), ("H", 7, 1, range(0, 15)),
        ("I", 13, 1, range(0, 11)), ("I", 12, 1, range(0, 11)), ("I", 8, 1, range(0, 11)), ("I", 13, -1, range(0, 11)),
        ("G", 7, 1, (5, 10, 20, 25, 40, 45, 50, 60)), ("F", 7, -1, (5, 10, 20, 25, 40, 45, 50, 60)))
        for x in probes],
    "match-kinds": [f"MATCH({x},E!{r},{k})" for r, k, probes in (
        ("J1:J13", 1, (5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 60, '"a"', '"k"', '"m"', '"n"', '"zz"', "TRUE", "FALSE")),
        ("J1:J13", -1, (5, 10, 20, 60, '"a"', '"n"', '"zz"', "TRUE", "FALSE")),
        ("J1:J13", 0, (10, 40, '"z"', "TRUE", "NA()")),
        ("J:J", 1, (15, 25, 35, 50, 60, '"zz"', "TRUE")),
        ("K1:K8", 1, (5, 10, 15, 20, 25, 30, 35, '"a"')), ("K1:K20", 1, (5, 15, 25, 35)), ("K:K", 1, (5, 15, 25, 35)),
        ("K1:K8", -1, (5, 15, 30)), ("K1:K8", 0, ("E!K2", '""', 0)),
        ("L1:L5", 1, ('"a"', '"apple"', '"BANANA"', '"c"', '"cz"', '"zz"', '""', '"b*"', 5, "TRUE")),
        ("L1:L5", 0, ('"banana"', '"?a*"', '"*e"', '"f~ig"', '"*"', '"date "')), ("L1:L5", -1, ('"b"', '"zz"')),
        ("L:L", 1, ('"c"', '"zz"')),
        ("M1:M7", 1, (0, 1, 1.5, 2, 3, '"a"', '"az"', '"c"', "FALSE", "TRUE")), ("M1:M7", 0, ("TRUE", '"TRUE"', "NA()")),
        ("N1:N11", 0, ('"a*b"', '"a~*b"', '"a?b"', '"a~?b"', '"a~~b"', '"a~b"', '"a~"', '"~"', '"~~"', '"?"', '"a?"',
                       '"*"', '"*b"', '"a**b"', '"a?*"', '"b*"', '"<>a"', '"=a"', '""')),
        ("P1:P3", 0, (10, '"10"')), ("P1:P3", 1, (15, '"15"')),
        ("O1:O3", 0, ("E!O1", "E!O2", 'E!O1&"*"', 'E!O1&"?"')),
        ("C1:C17", 0, (0.3, "E!C2", "E!C3", "E!C4", "E!C5", "E!C6", "E!C7", "E!C9", "0.1+0.2", "123456789012345680",
                       '"123456789012345679"')),
        ("C1:C17", 1, (0.3, "E!C2", "0.2")),
        ("A1:A50", 0, ("1", '"1"', '"1.0"', "TRUE", '"true"', '"X"', "0", "E!A12", "E!A13", '"#N/A"', "NA()", "E!A14",
                       "1.5", '"1.5"', "46027", '"1/5/2026"', '" "', '"é"', '"É"', '"e"', '"x~"', '"x~~"', '"~*"', '">1"',
                       '"a-1"', '"-"', "FALSE", '"*1"', '"1*"')))
        for x in probes],
    "match-arguments": _lines("""
        MATCH(20,E!F1:F7)
        MATCH(20,E!F1:F7,)
        MATCH(20,E!F1:F7,TRUE)
        MATCH(20,E!F1:F7,FALSE)
        MATCH(20,E!F1:F7,2)
        MATCH(20,E!F1:F7,0.5)
        MATCH(20,E!F1:F7,-0.5)
        MATCH(25,E!F1:F7,0.5)
        MATCH(25,E!F1:F7,-0.5)
        MATCH(20,E!G1:G7,-5)
        MATCH(20,E!F1:F7,"0")
        MATCH(20,E!F1:F7,"x")
        MATCH(20,E!F1:F7,E!A12)
        MATCH(20,E!F1:F7,NA())
        MATCH(NA(),E!F1:F7,1/0)
        MATCH(,E!F1:F7,0)
        MATCH(E!A12,E!A1:A50,0)
        MATCH(E!A12,E!F1:F7,1)
        MATCH(20,E!V30:Z30,0)
        MATCH(25,E!V30:Z30,1)
        MATCH(20,E!V30:Z31,0)
        MATCH("c",E!V31:Z31,0)
        MATCH(1,E!A1,0)
        MATCH(2,E!A1,1)
        MATCH(1,E!A1,1)
        MATCH(1,1,0)
        MATCH(E!F1:F7,E!F1:F7,0)
        MATCH(E!F1:F20,E!F1:F7,0)
        MATCH(20,IF(TRUE,E!F1:F7),0)
        MATCH(20,INDEX(E!E1:F7,0,2),0)
        MATCH(20,#REF!,0)
        MATCH(NA(),#REF!,0)
        MATCH(0.1+0.2,E!C1:C1,0)
        MATCH(0.3,E!C2:C2,0)
        MATCH(E!C6,E!C1:C1,0)
        MATCH(E!C6,E!C1:C1,1)
        MATCH(E!C10,E!C1:C1,1)
        MATCH(E!C11,E!C1:C1,1)
        MATCH(20,E!F:F,0)
        MATCH(45,E!F:F,1)
        MATCH(45,E!F1:F9,1)
        MATCH(5,E!E:E,0)"""),
    "vlookup": _lines("""
        VLOOKUP("k1",E!Q1:S9,2,FALSE)
        VLOOKUP("K1",E!Q1:S9,2,FALSE)
        VLOOKUP("k2",E!Q1:S9,2,FALSE)
        VLOOKUP("k2",E!Q1:S9,3,FALSE)
        VLOOKUP("k3",E!Q1:S9,2,FALSE)
        VLOOKUP("k3",E!Q1:S9,2,FALSE)=""
        VLOOKUP(5,E!Q1:S9,2,FALSE)
        VLOOKUP("5",E!Q1:S9,2,FALSE)
        VLOOKUP("5",E!Q1:S9,2,FALSE)&"x"
        ISBLANK(VLOOKUP("5",E!Q1:S9,2,FALSE))
        VLOOKUP("5",E!Q1:S9,3,FALSE)
        VLOOKUP("k1",E!Q1:S9,3,FALSE)
        SUM(VLOOKUP("k1",E!Q1:S9,3,FALSE))
        SUM(VLOOKUP("k2",E!Q1:S9,2,FALSE))
        COUNTA(VLOOKUP("5",E!Q1:S9,2,FALSE))
        COUNT(VLOOKUP("k1",E!Q1:S9,3,FALSE))
        AND(VLOOKUP("k2",E!Q1:S9,2,FALSE),TRUE)
        ISTEXT(VLOOKUP("k1",E!Q1:S9,3,FALSE))
        VLOOKUP("k*",E!Q1:S9,2,FALSE)
        VLOOKUP("*3",E!Q1:S9,3,0)
        VLOOKUP("?1",E!Q1:S9,3,0)
        VLOOKUP("k~*",E!Q1:S9,2,FALSE)
        VLOOKUP("none",E!Q1:S9,2,FALSE)
        VLOOKUP("none",E!Q1:S9,9,FALSE)
        VLOOKUP("k1",E!Q1:S9,4,FALSE)
        VLOOKUP("k1",E!Q1:S9,0,FALSE)
        VLOOKUP("k1",E!Q1:S9,-1,FALSE)
        VLOOKUP("none",E!Q1:S9,0,FALSE)
        VLOOKUP("k1",E!Q1:S9,2.9,FALSE)
        VLOOKUP("k1",E!Q1:S9,0.9,FALSE)
        VLOOKUP("k1",E!Q1:S9,"2",FALSE)
        VLOOKUP("k1",E!Q1:S9,"x",FALSE)
        VLOOKUP("k1",E!Q1:S9,TRUE,FALSE)
        VLOOKUP("k1",E!Q1:S9,,FALSE)
        VLOOKUP("k1",E!Q1:S9,E!A12,FALSE)
        VLOOKUP("k1",E!Q1:S9,NA(),FALSE)
        VLOOKUP("k1",E!Q1:S9,2,)
        VLOOKUP("k1",E!Q1:S9,2,E!A12)
        VLOOKUP("k1",E!Q1:S9,2,"FALSE")
        VLOOKUP("k1",E!Q1:S9,2,"x")
        VLOOKUP("k1",E!Q1:S9,2,1/0)
        VLOOKUP(NA(),E!Q1:S9,2,1/0)
        VLOOKUP(NA(),E!Q1:S9,1/0,0)
        VLOOKUP(NA(),E!Q1:S9,2,0)
        VLOOKUP(E!A12,E!Q1:S9,2,0)
        VLOOKUP(E!A12,E!A1:B50,2,0)
        VLOOKUP("",E!Q1:S9,2,0)
        VLOOKUP(25,E!F1:G7,2)
        VLOOKUP(25,E!F1:G7,2,TRUE)
        VLOOKUP(20,E!F1:G7,2,1)
        VLOOKUP(5,E!F1:G7,2)
        VLOOKUP(99,E!F:G,2)
        VLOOKUP(99,E!F1:G20,2)
        VLOOKUP(20,E!F:G,2,0)
        VLOOKUP("bb",E!L1:M5,2)
        VLOOKUP(7.5,E!H1:I13,2)
        VLOOKUP(20,E!F1:F7,1,0)
        VLOOKUP(10,E!F1,1,0)
        VLOOKUP(E!F1:F7,E!F1:G7,2,0)
        VLOOKUP(E!F1:F99,E!F1:G7,2,0)
        VLOOKUP("k1",#REF!,2,0)
        VLOOKUP("k1",IF(TRUE,E!Q1:S9),2,0)
        VLOOKUP(TRUE,E!A1:B50,2,0)
        VLOOKUP("TRUE",E!A1:B50,2,0)
        VLOOKUP(E!C2,E!C1:D17,2,0)
        VLOOKUP(0.1+0.2,E!C1:D1,2,0)
        VLOOKUP(E!O1,E!O1:P3,2,0)
        VLOOKUP(E!O2,E!O1:P3,2,0)
        HLOOKUP(20,E!V30:Z33,2,FALSE)
        HLOOKUP(25,E!V30:Z33,2)
        HLOOKUP(25,E!V30:Z33,2,TRUE)
        HLOOKUP(40,E!V30:Z33,3,0)
        HLOOKUP(30,E!V30:Z33,3,0)
        HLOOKUP(20,E!V30:Z33,3,0)
        HLOOKUP(10,E!V30:Z33,5,0)
        HLOOKUP(10,E!V30:Z33,0,0)
        HLOOKUP(11,E!V30:Z33,0,0)
        HLOOKUP(5,E!V30:Z33,2)
        HLOOKUP("X",E!V33:Z33,1,0)
        HLOOKUP("x*",E!V33:Z33,1,0)
        HLOOKUP(NA(),E!V30:Z33,2,0)
        HLOOKUP(20,E!30:33,2,0)
        ISNA(VLOOKUP("none",E!Q1:S9,2,FALSE))
        IFERROR(VLOOKUP("none",E!Q1:S9,2,FALSE),"-")"""),
    "index": _lines("""
        INDEX(D!C1:D6,3,2)
        INDEX(D!C1:D6,3)
        INDEX(D!C1:C6,3)
        INDEX(D!C1:C6,3,1)
        INDEX(D!C1:C6,3,2)
        INDEX(D!C1:C6,1,3)
        INDEX(E!V30:Z30,3)
        INDEX(E!V30:Z30,1,3)
        INDEX(E!V30:Z30,3,1)
        INDEX(E!V30:Z30,6)
        INDEX(E!V30:Z30,0)
        INDEX(E!V30:Z30,0,3)
        INDEX(D!C1:C6,7)
        INDEX(D!C1:C6,-1)
        INDEX(D!C1:C6,2.9)
        INDEX(D!C1:C6,0.9)
        INDEX(D!C1:C6,-0.5)
        INDEX(D!C1:C6,"2")
        INDEX(D!C1:C6,"x")
        INDEX(D!C1:C6,TRUE)
        INDEX(D!C1:C6,NA())
        INDEX(D!C1:C6,)
        INDEX(D!C1:C6,,1)
        INDEX(D!C1:D6,,2)
        INDEX(D!C1:D6,2,)
        INDEX(D!C1:D6,0,0)
        INDEX(D!C1:D6,D!A2,1)
        INDEX(D!C1:D6,2,0)
        SUM(INDEX(D!C1:D6,0,1))
        SUM(INDEX(D!C1:D6,2,0))
        SUM(INDEX(D!C1:D6,0,0))
        SUM(INDEX(D!C1:D6,,2))
        SUM(INDEX(D!C1:C6,0))
        SUM(INDEX(E!V30:Z30,0))
        SUM(INDEX(D!C1:D6,0,3))
        SUM(INDEX(D!A1:A6,4))
        COUNTA(INDEX(D!A1:A6,2))
        COUNTA(INDEX(D!A1:B6,0,2))
        ISBLANK(INDEX(D!A1:A6,2))
        INDEX(D!A1:A6,2)&"x"
        INDEX(D!A1:A6,2)=""
        INDEX(D!A1:A7,7)
        INDEX(D!A1:A7,7)=1
        ISNA(INDEX(D!A1:A7,7))
        ISREF(INDEX(D!C1:C6,2))
        ROW(INDEX(D!C1:D6,4,2))
        COLUMN(INDEX(D!C1:D6,4,2))
        ROWS(INDEX(D!C1:D6,0,2))
        INDEX(D!C1:D6,2,1,1)
        INDEX(D!C1:D6,2,1,2)
        INDEX(D!C1:D6,2,1,0)
        INDEX(D!C:D,3,2)
        INDEX(D!C:C,1048576)
        INDEX(D!C:C,1048577)
        INDEX(D!1:3,2,4)
        INDEX(D!C1,1)
        INDEX(D!C1,1,1)
        INDEX(D!C1,2)
        INDEX(D!C1,0)
        INDEX(5,1)
        INDEX(5,2)
        INDEX(NA(),1)
        INDEX(#REF!,1)
        INDEX(#REF!,1/0)
        INDEX(IF(TRUE,D!C1:C6),2)
        INDEX(D!C1:D6,1/0,NA())
        INDEX(D!C1:D6,NA(),1/0)
        INDEX(D!C1:D6,9,NA())
        INDEX(D!C1:C6,MATCH(2,D!D1:D6,0))
        INDEX(D!C1:D6,MATCH(4,D!D1:D6,0),MATCH(1,D!C1:D1,0))
        INDEX(D!C1:C6,MATCH("zz",D!E1:E6,0))
        INDEX(D!C1:C6,D!D1:D6)
        INDEX(D!C1:D6,1,D!C1:C6)
        COUNTIF(INDEX(D!C1:D6,0,2),">2")
        IF(TRUE,INDEX(D!C1:C6,2))
        SUM(IF(TRUE,INDEX(D!A1:A6,4)))
        -INDEX(D!C1:C6,2)
        INDEX(E!A1:A50,2)
        INDEX(INDEX(D!C1:D6,0,2),3)
        IFERROR(INDEX(D!A1:A7,7),"e")"""),
    "information": [f"{f}({x})" for f in ("ISNUMBER", "ISTEXT", "ISBLANK", "ISERROR", "ISNA")
                    for x in ("D!A1", "D!A2", "D!A3", "D!A4", "D!A6", "D!A7", "1/0", "NA()", '""', "5", "TRUE", "D!C1:C6",
                              "D!C1:C60", "#REF!", "IF(TRUE,D!A2)", "IFERROR(D!A2,1)", "D!A1+1", '"1"+0', "D!I16", "D!A2&D!A2")]
    + _lines("""
        COUNTBLANK(D!A1:A14)
        COUNTBLANK(D!A2)
        COUNTBLANK(D!A3)
        COUNTBLANK(D!A1)
        COUNTBLANK(D!A7)
        COUNTBLANK(D!A1:F6)
        COUNTBLANK(D!A:A)
        COUNTBLANK(D!7:7)
        COUNTBLANK(D!ZZ1:ZZ9)
        COUNTBLANK(E!A34)
        COUNTBLANK(IF(TRUE,D!A1:A3))
        COUNTBLANK(INDEX(D!A1:B6,0,1))
        COUNTBLANK(#REF!)
        NA()
        NA()+1/0
        _xlfn.IFNA(NA(),"e")
        _xlfn.IFNA(1/0,"e")
        _xlfn.IFNA(D!A7,"e")
        _xlfn.IFNA(D!A2,"e")
        _xlfn.IFNA(D!A2,"e")&"x"
        _xlfn.IFNA(5,1/0)
        _xlfn.IFNA(NA(),NA())
        _xlfn.IFNA(NA(),)
        _xlfn.IFNA(,1)
        _xlfn.IFNA(D!C1:C6,1)
        _xlfn.IFNA(D!C1:C60,1)
        SUM(_xlfn.IFNA(D!A4,1))
        SUM(_xlfn.IFNA(D!C1:C6,1))
        _xlfn.IFNA(VLOOKUP("zz",D!E1:F6,2,0),"none")
        IFNA(NA(),1)
        TRUE()
        FALSE()
        TRUE()+1
        IF(TRUE(),1,2)
        AND(TRUE(),FALSE())
        ISNA(D!C1:C6)
        IF(ISERROR(1/0),"y","n")
        IF(ISNUMBER(MATCH(30,D!C1:C6,0)),"y","n")"""),
    "places": _lines("""
        ROW()
        COLUMN()
        ROW(D!C5)
        ROW(D!C5:D9)
        ROW(C5:C9)
        SUM(ROW(D!C5:C9))
        ROW(D!C:C)
        ROW(D!5:9)
        COLUMN(D!C5:E9)
        SUM(COLUMN(D!C5:E9))
        COLUMN(D!C:C)
        COLUMN(D!5:9)
        ROWS(D!C5:D9)
        COLUMNS(D!C5:D9)
        ROWS(D!C5)
        COLUMNS(D!C5)
        ROWS(D!C:D)
        COLUMNS(D!C:D)
        COLUMNS(D!5:9)
        ROWS(D!5:9)
        ROWS(5)
        COLUMNS("x")
        ROWS(D!A7)
        ROW(D!A7)
        ROWS(#REF!)
        ROW(#REF!)
        ROWS(NA())
        COLUMNS(1/0)
        ROW(IF(TRUE,D!C5))
        ROWS(IF(TRUE,D!C5:C9))
        COLUMN(INDEX(D!C1:F9,1,3))
        ROW()-ROW(D!C5)
        ROW()*2&"x"
        SUM(ROW(),1)
        COUNT(ROW())
        ROW(D!C5)+ROW(D!C6)
        INDEX(D!C1:C6,ROW(D!A2))
        IF(ROW()>5,1,2)
        MAX(ROW(D!C5:C9),1)
        ROUND(ROW(D!C5:C9),0)
        ROW(D!C39:C45)
        SUM(ROW(D!C39:C45))
        COLUMNS(D!$A1:D1)
        ROWS(D!A$1:A5)"""),
    "round-directed": [f"{f}(E!T{n}{a})" for f, a in (("INT", ""), ("TRUNC", ""), ("ROUNDUP", ",0"), ("ROUNDDOWN", ",0"))
                       for n in range(1, 28)],
    "round-directed2": [f"{f}(D!I{n},{k})" for f in ("ROUNDUP", "ROUNDDOWN", "TRUNC")
                        for n, k in [(1, 2), (2, 2), (4, 2), (5, 2), (6, 2), (7, 2), (12, 3), (12, 4), (12, -3), (13, 0), (15, 0),
                                     (17, 0), (17, -307), (17, -308)]] + _lines("""
        ROUNDUP(1.1,1)
        ROUNDUP(1.15*100,0)
        ROUNDUP(4.35*100,0)
        ROUNDDOWN(4.35*100,0)
        ROUNDDOWN(0.29*100,0)
        ROUNDUP(0.1+0.2,1)
        ROUNDDOWN(0.3-0.1,1)
        ROUNDUP(0,0)
        ROUNDUP(0.0001,0)
        ROUNDUP(-0.0001,0)
        ROUNDUP(1E-300,0)
        ROUNDUP(1E-300,2)
        ROUNDUP(5,-1)
        ROUNDUP(5,-2)
        ROUNDUP(0,-2)
        ROUNDUP(-5,-1)
        ROUNDDOWN(5,-1)
        ROUNDDOWN(-155,-1)
        ROUNDUP(3.14159,2.9)
        ROUNDDOWN(3.14159,-0.9)
        ROUNDUP(3.14159,400)
        ROUNDUP(3.14159,-400)
        ROUNDDOWN(3.14159,400)
        ROUNDUP(1/3,15)
        ROUNDUP(1/3,16)
        ROUNDUP(2/3,14)
        ROUNDDOWN(2/3,14)
        ROUNDDOWN(2/3,15)
        ROUNDDOWN(2/3,16)
        ROUNDUP(123456789.123456789,6)
        ROUNDUP(123456789.123456789,7)
        ROUNDUP(1E+15+0.3,0)
        ROUNDUP(1E+20,0)
        ROUNDUP("5",0)
        ROUNDUP("x",0)
        ROUNDUP(TRUE,0)
        ROUNDUP(D!A2,0)
        ROUNDUP(1.5,)
        ROUNDUP(NA(),1/0)
        ROUNDUP(D!C1:C60,0)
        TRUNC(1.9)
        TRUNC(-1.9)
        TRUNC(1.99,1)
        TRUNC(-1.99,1)
        TRUNC(199,-1)
        TRUNC(1.9,)
        TRUNC(4.35*100)
        TRUNC(0.29*100)
        TRUNC(1.999,"1")
        TRUNC("x")
        TRUNC(1E+300)
        TRUNC(1E-300)
        INT(1E+300)
        INT(1E-300)
        INT(-1E-300)
        INT(-1E-17)
        INT(0.99999999999999999)
        INT(1-1E-15)
        INT(1-1E-16)
        INT(-0.5)
        INT("5")
        INT("x")
        INT(TRUE)
        INT(D!A2)
        INT(NA())
        INT(46027.75)
        INT(123456789012345.67)
        INT(D!J15)
        INT(9007199254740991)
        ABS(-5)
        ABS(5)
        ABS(0)
        ABS("-5")
        ABS("x")
        ABS(TRUE)
        ABS(D!A2)
        ABS(NA())
        ABS(D!C1:C60)
        (ABS(0.1+0.2-0.3))*1E+20
        ABS(0.1+0.2-0.3)*1E+20"""),
    "modulo": [f"MOD({a},{b})" for a, b in (
        (5, 3), (-5, 3), (5, -3), (-5, -3), (0, 5), (5, 0), (0, 0), (6, 3), (-6, 3), (0.3, 0.1), (0.6, 0.2), (1, 0.1),
        (0.9, 0.3), (-0.3, 0.1), (1.1, 1), (10.5, 0.5), (5.5, 2.2), (4.4, 1.1), (1, 3.3), (7, 0.7), (46027.75, 1), (100, 0.01),
        ("1E+12", 1), ("1E+12", 7), ("1.1E+12", 1), ("1.2E+12", 1), ("1099511627775", 1), ("1099511627776", 1),
        ("1125900000000", 1), ("1125899906842", 1), ("1125899906843", 1), ("1125899906842623", 1), ("1125899906842624", 1),
        ("2251799813685248", 2), ("2251799813685247", 2), ("1E+13", 1), ("1E+13", 10), ("1E+14", 100), ("1E+15", 1000), ("1E+15", 100),
        ("1E+15", 1), ("5E+15", 5), ("6E+15", 5), ("9007199254740991", 8), ("9007199254740991", 9), ("1E+300", "1E+299"),
        ("1E+300", "1E+280"), ("1E-300", 1), ("-1E-300", 1), ("-1E-17", 1), (3, "1E+300"), (-3, "1E+300"), ("1E-10", "1E-20"),
        ("1E-10", "1E-23"), (1, "1E-300"), ('"7"', 4), ('"x"', 4), (7, '"x"'), ("TRUE", 2), ("D!A2", 3), (3, "D!A2"),
        ("NA()", "1/0"), (7, ""), ("", 7), ("D!C1:C60", 7), ("E!T1", 1), ("E!T2", 1), ("E!T9", 1), ("E!T10", 1), ("E!T15", 1),
        ("E!T1", 3), ("E!T9", 3), ("E!T10", 3), ("E!T16", 3), ("E!T20", 3), (0.7, 0.1), (0.8, 0.1), (12.3, 0.1), (8.4, 1.2),
        (2.4, 0.8), ("1/3", "1/6"), (1.15, 0.05), (-1.15, 0.05), (1000.1, 0.1), (99.99, 0.01), (123456.789, 0.001))]
    + ["(MOD(0.3,0.1)-0.1)*1E+20", "MOD(-0.1,3)", "MOD(-1E-16,3)", "(MOD(-1E-16,3)-3)*1E+20"],
    "product": _lines("""
        PRODUCT(2,3,4)
        PRODUCT(D!C1:C6)
        PRODUCT(D!A2,3)
        PRODUCT(D!A2)
        PRODUCT(D!A5,3)
        PRODUCT("5",3)
        PRODUCT("x",3)
        PRODUCT(TRUE,3)
        PRODUCT(D!A6,3)
        PRODUCT(,3)
        PRODUCT(,)
        PRODUCT(D!A1:A6)
        PRODUCT(D!A1:A7)
        PRODUCT(D!A7,1/0)
        PRODUCT(D!U1:V2,1)
        PRODUCT(D!B:B)
        PRODUCT(0.1,3)
        PRODUCT(1.1,1.1,1.1)
        PRODUCT(1E+200,1E+200,0)
        PRODUCT(1E+200,1E+200,1E-200)
        PRODUCT(1E-200,1E-200,1E+300)
        PRODUCT(1E-200,1E-200)
        PRODUCT(1/3,3,1/7)
        PRODUCT(-1,0)
        PRODUCT(D!H1:H3)
        PRODUCT(D!H1:H16)
        PRODUCT(1.05,1.07,1.0525,0.9)
        PRODUCT(E!T1:T5)"""),
})

DATES = _lines("""
    DATE(2026,1,5)
    DATE(2026,2,29)
    DATE(2024,2,29)
    DATE(2026,0,1)
    DATE(2026,-1,1)
    DATE(2026,14,31)
    DATE(2026,1,0)
    DATE(2026,1,400)
    DATE(2026,1,-400)
    DATE(1900,1,1)
    DATE(1900,2,28)
    DATE(1900,2,29)
    DATE(1900,2,30)
    DATE(1900,3,0)
    DATE(1900,3,1)
    DATE(1900,3,-1)
    DATE(1900,1,60)
    DATE(1900,1,61)
    DATE(1900,1,0)
    DATE(1900,1,-1)
    DATE(1900,0,1)
    DATE(1901,-9,1)
    DATE(1901,-10,29)
    DATE(1901,-10,30)
    DATE(1901,1,-305)
    DATE(1901,1,-306)
    DATE(1901,1,-307)
    DATE(1903,12,31)
    DATE(1904,1,0)
    DATE(1904,1,1)
    DATE(1904,1,2)
    DATE(1904,2,29)
    DATE(1905,1,-366)
    DATE(0,1,1)
    DATE(4,1,1)
    DATE(3,12,31)
    DATE(26,1,5)
    DATE(1899,12,31)
    DATE(1900,1,1.9)
    DATE(2026.9,1.9,5.9)
    DATE(2026,-0.5,1)
    DATE(2026,1,-0.5)
    DATE(-1,1,1)
    DATE(-0.5,1,1)
    DATE(9999,12,31)
    DATE(9999,12,32)
    DATE(9999,13,1)
    DATE(10000,1,1)
    DATE(10000,-1,1)
    DATE(9999,1,40000)
    DATE(2026,32767,1)
    DATE(2026,32768,1)
    DATE(2026,1,32767)
    DATE(2026,1,32768)
    DATE(2026,100000,1)
    DATE(2026,1,1000000)
    DATE(2026,1,-32768)
    DATE(2026,-1000,1)
    DATE("2026","1","5")
    DATE("x",1,1)
    DATE(2026,TRUE,1)
    DATE(2026,D!A2,1)
    DATE(2026,,1)
    DATE(,,)
    DATE(NA(),1/0,1)
    DATE(2026,1,D!C1:C60)
    DATE(2026,2,1)-1
    DATE(2100,2,29)
    DATE(2000,2,29)
    YEAR(46027)
    YEAR(46027.99)
    YEAR(0)
    YEAR(0.5)
    YEAR(1)
    YEAR(60)
    YEAR(366)
    YEAR(367)
    YEAR(-1)
    YEAR(-0.5)
    YEAR(2958465)
    YEAR(2958465.9)
    YEAR(2958466)
    YEAR(2957003)
    YEAR(2957004)
    YEAR(1E+10)
    YEAR("46027")
    YEAR("x")
    YEAR(TRUE)
    YEAR(D!A2)
    YEAR("")
    YEAR(NA())
    YEAR(D!C1:C60)
    MONTH(0)
    MONTH(1)
    MONTH(31)
    MONTH(32)
    MONTH(59)
    MONTH(60)
    MONTH(61)
    MONTH(46027)
    MONTH(46053.99999)
    MONTH(46053.9999999999)
    MONTH(-1)
    MONTH(D!A2)
    DAY(0)
    DAY(0.5)
    DAY(1)
    DAY(31)
    DAY(32)
    DAY(59)
    DAY(60)
    DAY(61)
    DAY(62)
    DAY(366)
    DAY(367)
    DAY(1461)
    DAY(1462)
    DAY(46027)
    DAY(46027.9999999)
    DAY(46027.99999999999)
    DAY(36585)
    DAY(36586)
    DAY(73109)
    DAY(-1)
    DAY(TRUE)
    EOMONTH(46027,0)
    EOMONTH(46027,1)
    EOMONTH(46027,-1)
    EOMONTH(46027,12)
    EOMONTH(46027.9,1.9)
    EOMONTH(46027,-1.9)
    EOMONTH(46027,"1")
    EOMONTH("46027",1)
    EOMONTH("x",1)
    EOMONTH(46027,"x")
    EOMONTH(TRUE,1)
    EOMONTH(46027,TRUE)
    EOMONTH(D!A6,1)
    EOMONTH(D!A2,1)
    EOMONTH(46027,D!A2)
    EOMONTH(46027,)
    EOMONTH(,1)
    EOMONTH(0,0)
    EOMONTH(0,1)
    EOMONTH(0,2)
    EOMONTH(1,0)
    EOMONTH(1,-1)
    EOMONTH(1,1)
    EOMONTH(59,0)
    EOMONTH(60,0)
    EOMONTH(60,-1)
    EOMONTH(61,-1)
    EOMONTH(61,0)
    EOMONTH(32,0)
    EOMONTH(-1,0)
    EOMONTH(-0.5,0)
    EOMONTH(46027,-1500)
    EOMONTH(46027,-1512)
    EOMONTH(46027,-1513)
    EOMONTH(46027,-1514)
    EOMONTH(46027,95687)
    EOMONTH(46027,95688)
    EOMONTH(2958465,0)
    EOMONTH(2958465,1)
    EOMONTH(2958466,0)
    EOMONTH(2958466,-1)
    EOMONTH(NA(),1/0)
    EOMONTH(46027,NA())
    EOMONTH("x",NA())
    EOMONTH(E!A21,0)
    EOMONTH(D!C1,0)
    EOMONTH(D!C1:C6,0)
    EOMONTH(D!C1:C500,0)
    EOMONTH(46027,D!C1:C6)
    EOMONTH(D!A3,1)
    EOMONTH(DATE(2026,1,31),1)+1
    EOMONTH(46027,1E+10)
    EDATE(46027,1)
    EDATE(46053,1)
    EDATE(46053,-2)
    EDATE(46053,1.9)
    EDATE(46053.9,1)
    EDATE(46027,0)
    EDATE(46081,12)
    EDATE(45351,12)
    EDATE(45351,48)
    EDATE(0,0)
    EDATE(0,1)
    EDATE(0,2)
    EDATE(1,0)
    EDATE(1,1)
    EDATE(31,1)
    EDATE(59,0)
    EDATE(59,1)
    EDATE(60,0)
    EDATE(60,1)
    EDATE(60,12)
    EDATE(61,-1)
    EDATE(88,-1)
    EDATE(89,-1)
    EDATE(90,-1)
    EDATE(91,-1)
    EDATE(32,-1)
    EDATE(32,-2)
    EDATE(1,-1)
    EDATE(-1,1)
    EDATE(TRUE,1)
    EDATE("x",1)
    EDATE("46027","1")
    EDATE(D!A2,1)
    EDATE(D!A6,1)
    EDATE(NA(),1/0)
    EDATE(2958465,0)
    EDATE(2958465,1)
    EDATE(D!C1:C6,1)
    EDATE(46027,-1513)
    YEAR(DATE(2026,3,31))&"-"&MONTH(DATE(2026,3,31))
    DATE(YEAR(46053),MONTH(46053)+1,0)
    DATE(YEAR(60),MONTH(60)+1,DAY(60))""")
GROUPS.update({"dates": DATES, "from-1904-dates": DATES})
GROUPS.update({
    "criteria-tilde": [f"SUMIF(E!N1:N11,{c},E!B1:B11)" for c in _lines("""
        "a*b"
        "a~*b"
        "a?b"
        "a~?b"
        "a~~b"
        "a~b"
        "a~"
        "~"
        "~~"
        "a?"
        "a??"
        "*b"
        "a**b"
        "a?*"
        "a~b*"
        "a~~*"
        "a~~b*"
        "~a*"
        "*~"
        "*~~"
        "?~~"
        "?~"
        "~~*"
        "a~*"
        "<>a~~b"
        "<>a~b"
        "<>a~~*"
        ">a~~"
        "=~"
        "=~~" """)] + [f"MATCH({c},E!N1:N11,0)" for c in _lines("""
        "a~~*"
        "a~b*"
        "~a*"
        "*~"
        "*~~"
        "?~~"
        "?~"
        "~~*"
        "a~*"
        "?????"
        "*a*a*b*" """)] + [f"SUMIF(E!A1:A50,{c},E!B1:B50)" for c in _lines("""
        "= x"
        " x"
        " TRUE"
        "TRUE "
        "= TRUE"
        "#N/A "
        " #N/A"
        "<> 1"
        "<>1/5/2026"
        "<>1.5"
        "<>01"
        "<>FALSE"
        "=<1"
        "< x"
        "1 0"
        "5a"
        "x1"
        "#REF!"
        "#SPILL!"
        "#x"
        "*e0"
        "*\u00e9*"
        "\u00c9*"
        "x*~?"
        "*0*0*"
        "1.*"
        "*/*/*" """)],
    "criteria-order": _lines("""
        SUMIF(D!U3:V4,"<>x")
        SUMIF(D!U3:V4,"<>x")*1E+20
        SUMIFS(D!U3:V4,D!U3:V4,"<>x")
        SUMIF(D!U1:V4,"<>1")
        SUMIF(E!A17:A24,"<>x",E!U1:U8)
        SUMIF(E!U1:U2,">0")
        SUMIFS(E!U1:U2,E!U1:U2,">0")
        AVERAGEIF(E!U1:U2,">0")
        AVERAGEIFS(E!U1:U2,E!U1:U2,">0")
        SUMIFS(E!D1:D12,E!E1:E12,"<>zz")
        SUMIF(E!D1:D9,"<>x")
        SUMIF(E!E1:E3,"a",E!D1:D3)
        SUMIF(E!F1:F7,20)
        SUMIF(E!P1:P3,"10")
        COUNTIF(E!P1:P3,">5")
        COUNTIF(E!M1:M7,">a")
        COUNTIF(E!M1:M7,">=FALSE")
        COUNTIFS(E!E1:E12,E!O2)
        COUNTIFS(E!E1:E12,E!O2,E!E1:E11,1)
        COUNTIFS(E!E1:E11,1,E!E1:E12,E!O2)
        SUMIF(#REF!,"a",E!B1:B12)
        SUMIF(#REF!,E!O2)
        AVERAGEIF(#REF!,"a")
        COUNTIF(IF(TRUE,NA()),1)
        SUMIFS(IF(TRUE,NA()),E!E1:E12,"a")
        COUNTIF(D!C1:C6,D!C1:C60)
        COUNTIF(E!A1:A50,IF(TRUE,E!A12))
        COUNTIF(E!A1:A50,IFERROR(E!A12,1))
        COUNTIF(E!A1:A50,INDEX(E!A1:A50,12))
        COUNTIF(E!A1:A50,VLOOKUP("5",E!Q1:S9,2,0))"""),
    "text-words": [f'"{t}"+0' for t in (
        "A12", "FY2024", "Q1 2025", "12 kg", "Item 5", "5th", "1d2", "2D", "Week 12", "5 m", "5 p", "5 am", "5:30 p", "May 5",
        "Mayo 5", "Marx 5", "5 June", "June", "Junes 5", "EUR 5", "5 EUR", "USD5", "kr 5", "R5", "10-20", "31-60", "0-30", "2025-01",
        "2025-13", "Jan-25", "Jan 2025", "Mon 5", "Monday 5 January 2026", "Jan. 5, 2026", "5T", "x5", "1st", "T1", "1.2.3", "A-1",
        "3 of 5", "5 days", "Sept 5", "Sep 5", "Dec", "Decem 5", "Mar 32", "5e", "e5", "1e5e", "#5", "5#", "No. 5", "~5", "5?", "5*",
        "A 5:30", "am 5", "5 a.m.", "1:2:3:4", "5,", ",5", "2025 Q1", "12/2025", "Section 1.2", "1 - 2", "Phase 2 May")],
    "match-trailing": [f"MATCH({x},E!{r},1)" for r in ("H1:H13", "H1:H14", "H1:H20", "H1:H40", "H:H", "I1:I20", "I:I")
                       for x in (2, 5, 7, 8, 9.5, 11, 12, 13)] + [f"MATCH({x},E!{r},-1)" for r in ("H1:H20", "H:H", "G:G")
                       for x in (0, 1, 7, 10, 20)],
    "match-near": [f"MATCH(E!C{n},E!{r},{k})" for r, k in (("C1:C1", 1), ("C1:C1", -1), ("C1:C11", -1), ("C8:C8", 1))
                   for n in range(1, 12)] + _lines("""
        VLOOKUP("none",E!Q1:S9,"x",0)
        VLOOKUP("none",E!Q1:S9,NA(),0)
        VLOOKUP("none",E!Q1:S9,2,"x")
        VLOOKUP("none",E!Q1:S9,2,1/0)
        VLOOKUP("k1",E!Q1:S9,NA(),1/0)
        VLOOKUP("k1",E!Q1:S9,9,1/0)
        VLOOKUP("k1",E!Q1:S9,"x",1/0)
        VLOOKUP("k1",IF(TRUE,NA()),2,0)
        VLOOKUP(1/0,IF(TRUE,NA()),2,0)
        VLOOKUP("k1",#REF!,1/0,0)
        VLOOKUP("k1",#REF!,"x",0)
        VLOOKUP("k1",5,1,0)
        VLOOKUP(5,5,1,0)
        VLOOKUP(E!O2,#REF!,1,0)
        VLOOKUP(E!O2,E!F1:F7,1)
        VLOOKUP(E!O1,E!L1:L5,1)
        VLOOKUP("k1",E!Q1:S9,2,5)
        VLOOKUP("k1",E!Q1:S9,1E+10,0)
        VLOOKUP("k1",E!Q1:S9,-1E+10,0)
        MATCH("zz",E!F1:F7,"x")
        MATCH(20,E!F1:F7,1/0)
        MATCH(20,IF(TRUE,NA()),0)
        MATCH(20,IF(TRUE,NA()),"x")
        MATCH(20,#REF!,"x")
        MATCH(20,#REF!,1/0)
        MATCH(20,E!V30:Z31,"x")
        MATCH(NA(),E!V30:Z31,0)
        MATCH(E!O2,E!F1:F7,1)
        MATCH(E!O2,E!F1:F7,0)
        MATCH(E!O2,E!V30:Z31,0)
        MATCH(5,5,0)
        INDEX(D!C1:D6,-1,9)
        INDEX(D!C1:D6,9,-1)
        INDEX(D!C1:D6,-1)
        INDEX(D!C1:D6,0)
        SUM(INDEX(D!C1:D6,0))
        INDEX(D!C1:D6,1,1,"x")
        INDEX(D!C1:D6,1,1,NA())
        INDEX(D!C1:D6,9,9,9)
        INDEX(IF(TRUE,NA()),1/0)
        INDEX(5,0)
        INDEX(5,1,1)
        INDEX(D!A2,1)
        INDEX(D!C1:C6,1E+10)
        INDEX(D!C1:C6,"2.5")
        SUM(INDEX(D!A1:A7,2,1),INDEX(D!A1:A7,4,1))"""),
    "round-directed3": [f"{f}({x},{k})" for x in ("1.005", "-2.345", "1234.5678", "99999.994", "0.07", "12345.678", "8.885", "0.123456789",
                                                  "7654321.98765", "1/7", "-200/3", "1E+15/7")
                        for k in (0, 1, 2, 3, 5, 8, -2) for f in ("ROUNDUP", "ROUNDDOWN")]
    + [f"{f}({x})" for f in ("INT", "TRUNC") for x in ("1E+16", "1E+17", "1E+20", "1E+22", "1.5E+25", "1.23456789012345E+25", "1E+100",
                                                      "D!H4", "2^60", "1E+16/3", "-1E+16/3", "-1E+100")],
    "modulo2": _lines("""
        MOD(-1.12E+12,1)
        MOD(-1.2E+12,1)
        MOD(1.2E+12,-1)
        MOD(1.12E+12,-1)
        MOD(1125899999999,1)
        MOD(1125899950000,1)
        MOD(1125899906844,1)
        MOD(1125899907000,1)
        MOD(2251799999999,2)
        MOD(2251800000000,2)
        MOD(112589999999,0.1)
        MOD(112590000000,0.1)
        MOD(1E+13,9)
        MOD(-1,3)
        MOD(46027.5,7)
        MOD(-7.5,-2)
        MOD(7.5,-2)"""),
})
MORE_DATES = [f"DATE(2026,{m},1)" for m in (12000, 20000, 30000, 31000, 31255, 31256, 31257, 32000, 32766, -1512, -1513, -24000, -24312,
                                            -32767, -32768, -32769, -100000)]
MORE_DATES += [f"DATE({y},{m},1)" for y, m in ((1900, 32767), (1900, 32768), (1950, 32167), (1950, 32168), (0, 32767), (9999, 12),
                                              (10000, 0), (10001, -20), (12000, -24012), (32767, 1), (1899, 13), (1900, 13), (5000, 100))]
MORE_DATES += [f"DATE(2026,1,{d})" for d in (32766, -32767, -32769, -100000, -46022, -46023)]
MORE_DATES += [f"{f}(46053.{x})" for f in ("DAY", "MONTH", "YEAR", "INT")
               for x in ("99998", "999985", "99999", "999991", "999993", "999994", "9999942", "9999943", "999995", "999997", "999999")]
MORE_DATES += [f"DAY({x})" for x in ("0.9999999", "59.9999999", "60.9999999", "2958465.99999", "2958465.999999", "-0.0000001",
                                     "1E+10", "46387.9999999")] + ["YEAR(46387.9999999)", "YEAR(2958465.999999)"]
MORE_DATES += [f"{f}({x},{y})" for f in ("EOMONTH", "EDATE") for x, y in (
    ("46053.9999999", 0), ("46053.9999999", 1), (46027, -0.5), (46027, 0.5), (0, -1), (31, 0), (366, -10), (46027, '""'),
    ('""', 0), ('"5%"', 0), ('"-1"', 0), (-1, "NA()"), ("NA()", '"x"'), ("#REF!", 0), ("D!A2", "D!A2"), ("IF(TRUE,D!A2)", 0),
    ("IFERROR(D!A2,1)", 0), ("INDEX(D!A1:A6,2)", 0), ("INDEX(D!C1:C6,2)", 0), ("TRUE()", 0), ("D!C1:C1", 0), ("D!A2+0", 0),
    ("VLOOKUP(5,D!A1:C2,3,0)", 0), (46027, "ROW(D!A2:A3)"), (46027, 32767), (46027, 40000), (46027, -40000), (46027, 100000),
    (0, 97199), (0, 97200), (59, 12), (60, 48), (61, -12), (1462, 0), (1462, -1), (1461, 1), (36585, 1200))]
GROUPS.update({"dates2": MORE_DATES, "from-1904-dates2": MORE_DATES})
PLAIN = [c for c in CRITERIA if any(d.isdigit() for d in c) and "E!" not in c and "/" not in c.replace("1/0", "")]
GROUPS.update({
    "criteria-plain": [f"SUMIF(E!A1:A21,{c},E!B1:B21)" for c in PLAIN if ":" not in c]
    + ["SUMIF(E!A1:A21,E!A12,E!B1:B21)", "COUNTIF(E!A1:A21,1)", "COUNTIFS(E!A1:A21,1,E!B1:B21,\">4\")", "COUNTIF(E!A1:A21,\"<>1\")",
       "COUNTIFS(E!A1:A21,\"<>1\",E!B1:B21,\"<>4\")", "COUNTIFS(E!A1:A30,\"<>x\",E!C1:C30,\"\")", "COUNTIFS(E!A1:A21,\"<>1\",E!C1:C21,\"\")"],
    "near-whole": _lines("""
        INDEX(D!C1:C6,E!T1)
        INDEX(D!C1:C6,E!T9)
        INDEX(D!C1:C6,2.99999999999)
        SUM(INDEX(D!C1:C6,-0.5))
        SUM(INDEX(D!C1:C6,-0.99999999999))
        VLOOKUP("k1",E!Q1:S9,E!T1,0)
        VLOOKUP("k1",E!Q1:S9,E!T9,0)
        ROUND(1.23456,E!T1)
        ROUNDUP(1.23456,E!T1)
        ROUNDUP(1.23456,E!T9)
        TRUNC(1.23456,E!T1)
        DATE(2026,E!T1,1)
        DATE(2026,E!T9,1)
        DATE(2026,1,E!T1)
        DATE(2026,1,E!T9)
        DATE(2026+(E!T1-3),1,1)
        EOMONTH(46027,E!T1)
        EOMONTH(46027,E!T9)
        EDATE(46027,E!T1)
        EDATE(E!T1,0)
        EDATE(E!T9,0)
        EOMONTH(31.9999999999999,0)
        MATCH(20,E!F1:F7,-1E-17)
        MATCH(20,E!F1:F7,1E-17)
        VLOOKUP(25,E!F1:G7,2,1E-17)
        VLOOKUP("k1",E!Q1:S9,-32768,0)
        VLOOKUP("k1",E!Q1:S9,-32769,0)
        VLOOKUP("k1",E!Q1:S9,-2147483649,0)
        VLOOKUP("k1",E!Q1:S9,2147483648,0)
        INDEX(D!C1:C6,-1E+10)
        INDEX(D!C1:C6,-40000)
        MOD(1125899999999.5,1)
        MOD(1125900000000.5,1)
        MOD(-1125900000000,1)
        MOD(-1125899999999,1)
        ROUNDUP(1.7E+300,-300)
        ROUNDUP(-1.7E+20,-20)
        ROUNDDOWN(1.7E+300,-300)
        ROUNDUP(1.234E-10,12)
        ROUNDUP(1.234E+15,-13)
        ROUNDUP(9.95,1)
        ROUNDUP(99.99,1)
        ROUNDUP(0.95,1)
        ROUNDUP(0.0123,3)
        "2026-01-05T10:00"+0
        "2026-01-05T10:00:00Z"+0
        "10:00Z"+0
        "5E"+0
        "5 E 3"+0
        "5 e3"+0"""),
    #: Tables that hold the cell itself: read across, since every case is in column A.
    "circles2": _lines("""
        1
        HLOOKUP(1,A1:A4,4,FALSE)
        INDEX(A1:A4,MATCH(1,A1:A2,0))
        7
        HLOOKUP(1,A1:A9,4,FALSE)
        SUMIF(D!C1:C6,20,A1:A4)
        MATCH(7,A1:A4,0)
        ROWS(A8:A9)"""),
})
#: Cells that read themselves: a book of its own, last, since Excel may ask about it.
GROUPS["circles"] = _lines("""
    ROW(A1)
    ROWS(A1:A9)
    INDEX(A1:A5,2)
    IF(FALSE,A4,1)
    INDEX(C1:C9,1)
    COLUMN(A6)
    7
    COUNTIF(A1:A3,99)""")

#: An error found before the range that holds the formula's own cell (`@`: its row) is read.  Excel shows a dialog for a
#: circle, so a book with one is not saved: that this one is says that none of these is a circle.
GROUPS["circle-errors"] = [c.replace("@", str(n)) for n, c in enumerate(_lines("""
    MATCH(NA(),A@:B@,0)
    VLOOKUP(NA(),A@:C@,2,0)
    HLOOKUP(NA(),A@:C@,1,0)
    MATCH(E!O2,A@:B@,0)
    MATCH(1,A@:B99,0)
    MATCH(1,A@:B@,NA())
    VLOOKUP(1,A@:C@,NA(),0)
    VLOOKUP(1,A@:C@,2,NA())
    INDEX(A@:B@,NA())
    INDEX(A@:B@,5)
    INDEX(A@:B@,-1)
    COUNTIF(A@:B@,E!O2)
    COUNTIFS(A@:B@,1,D!A1:A3,1)
    COUNTIFS(D!A1:A3,1,A@:B@,1)
    SUMIFS(A@:B@,D!A1:A3,1)
    SUMIF(D!A1:B1,E!O2,A@:B@)
    SUMIFS(A@:B@,D!A1:B1,E!O2)
    AVERAGEIF(A@:B@,E!O2)"""), 1)]
#: References a formula works out: INDIRECT's texts (each a string of the formula), OFFSET's numbers, `:` between operands.
GROUPS["indirect"] = [f'INDIRECT("{text}")' for text in _lines(r"""
    D!C2
    d!c2
    D!$C$2
    D!C$2
    'D'!C2
    'd'!C2
    D'!C2
    'D!C2'
    =D!C2
    +D!C2
    (D!C2)
    D!C2+0
    D! C2
    D !C2
    D!C2:C3
    D!C2 :C3
    D!C2: C3
    D!C2:D!C2
    D!C2:C2
    D!C2,D!C3
    D!C1:C3 D!C2
    D!C1:INDEX(D!C1:C6,2)
    INDEX(D!C1:C6,2)
    D!C
    D!2
    D!XFE1
    D!A1048577
    D!XFD1048576
    D!A0
    D!A01
    D!A002
    Z!A1
    D!
    !C2
    D:E!B1
    [1]D!C2
    [Book9.xlsx]D!C2
    '[Book9.xlsx]D'!C2
    #REF!
    D!#REF!
    #N/A
    12
    TRUE
    abc
    A1#
    @D!C2
    D!C2%
    D!R2C3
    R2C3
    D!C2!C2""")] + _lines(r"""
    INDIRECT("")
    INDIRECT(" ")
    INDIRECT(" D!C2")
    INDIRECT("D!C2 ")
    INDIRECT("  D!C2  ")
    INDIRECT("D!"&"C"&2)
    INDIRECT(12)
    INDIRECT(TRUE)
    INDIRECT(D!A2)
    INDIRECT(D!A3)
    INDIRECT(D!A4)
    INDIRECT(D!A7)
    INDIRECT(1/0)
    INDIRECT("D!C2",)
    INDIRECT("D!C2",TRUE)
    INDIRECT("D!C2",1)
    INDIRECT("D!C2","TRUE")
    INDIRECT("D!C2","x")
    INDIRECT("D!C2",NA())
    INDIRECT("D!C2",D!A2)
    INDIRECT("D!C2",FALSE)
    INDIRECT(,TRUE)
    INDIRECT("D!C2",5)
    INDIRECT("D!C2",-0.5)
    INDIRECT(NA(),1/0)
    INDIRECT("zz!",1/0)
    INDIRECT("D!A2")
    INDIRECT("D!A2")&"x"
    INDIRECT("D!A7")
    ISBLANK(INDIRECT("D!A2"))
    INDIRECT(D!C1:C99&"")
    INDIRECT("D!C1:C99")
    INDIRECT("D!C:C")
    INDIRECT("D!1:1")
    INDIRECT("D!C1:D99")*1
    SUM(INDIRECT("D!C1:C3"))
    SUM(INDIRECT("D!C3:C1"))
    SUM(INDIRECT("D!D3:C1"))
    SUM(INDIRECT("D!$C$1:C3"))
    SUM(INDIRECT("D!C:C"))
    SUM(INDIRECT("D!C:D"))
    SUM(INDIRECT("D!D:C"))
    SUM(INDIRECT("D!$C:C"))
    SUM(INDIRECT("D!1:1"))
    COUNT(INDIRECT("D!1:3"))
    COUNT(INDIRECT("D!3:1"))
    COUNT(INDIRECT("D!$1:$3"))
    SUM(INDIRECT("D!C1:C"))
    SUM(INDIRECT("D!C1:3"))
    SUM(INDIRECT("D!C1:D!C3"))
    SUM(INDIRECT("D!C1:C2:C3"))
    ROW(INDIRECT("D!C5"))
    ROWS(INDIRECT("D!C5:C9"))
    ROWS(INDIRECT("D!C:C"))
    COLUMNS(INDIRECT("D!2:2"))
    COLUMN(INDIRECT("xfd1"))
    ROW(INDIRECT("D!zz"))
    ROW(INDIRECT("a99"))
    SUMIF(INDIRECT("D!C1:C6"),">20",INDIRECT("D!D1:D6"))
    SUMIF(INDIRECT("D!C1:C6"),INDIRECT("D!C2"),D!D1:D6)
    SUMIFS(INDIRECT("D!D1:D6"),INDIRECT("D!C1:C6"),">20")
    COUNTIFS(INDIRECT("D!C1:C6"),">20",D!D1:D6,"<6")
    COUNTIF(INDIRECT("D!zz"),1)
    VLOOKUP(20,INDIRECT("D!C1:D6"),2,0)
    VLOOKUP(20,INDIRECT("D!zz"),2,0)
    MATCH(40,INDIRECT("D!C1:C6"),0)
    INDEX(INDIRECT("D!C1:D6"),2,2)
    INDEX(INDIRECT("D!C1:C6"),INDIRECT("D!D2"))
    IF(TRUE,INDIRECT("D!C2"))
    SUM(IF(TRUE,INDIRECT("D!C1:C3")))
    IFERROR(INDIRECT("D!zz"),"none")
    IFERROR(INDIRECT("D!C2"),"none")
    ISERROR(INDIRECT("Z!A1"))
    SUMPRODUCT(INDIRECT("D!C1:C6")*INDIRECT("D!D1:D6"))
    SUMPRODUCT(INDIRECT("D!C1:C6"),D!D1:D6)
    SUMPRODUCT((INDIRECT("D!C1:C6")>20)*1)
    SUMPRODUCT(INDIRECT("D!C"&D!D1:D3))
    SUMPRODUCT(INDIRECT("D!C"&ROW(D!A2)))
    SUMPRODUCT(SUMIF(INDIRECT("D!C"&D!D1:D3&":C6"),">20"))
    INDIRECT(INDIRECT("D!E1"))
    -INDIRECT("D!C2")%""")
GROUPS["indirect-r1c1"] = [f'INDIRECT("{text}",FALSE)' for text in _lines("""
    D!R2C3
    d!r2c3
    D!R2C3:R2C3
    D!R[1]C[2]
    D!R[-1]C3
    D!R[+1]C3
    D!R[0]C[0]
    D!RC
    D!RC3
    D!R1C
    D!R
    D!C
    D!R2
    D!C3
    D!C[2]
    D!R[1]
    D!R[-99]C3
    D!RC[-1]
    D!R0C3
    D!R1048577C1
    D!R1C16385
    D!R1048576C16384
    D!C2
    D!$C$2
    D!R 2C3
    D!R[ 1]C3
    D!R02C03
    D!R[1.5]C3
    D!R2C3:C4
    R1C1:R1C1
    Z!R1C1
    abc
    D!C3R2
    D!R[]C3
    D!R2C[]""")] + _lines("""
    INDIRECT("",FALSE)
    INDIRECT("D!R2C3",0)
    INDIRECT("D!R2C3","FALSE")
    INDIRECT("D!R2C3",)
    INDIRECT("D!R2C3",D!A2)
    SUM(INDIRECT("D!R1C3:R3C3",FALSE))
    SUM(INDIRECT("D!R3C4:R1C3",FALSE))
    SUM(INDIRECT("D!R1C3:R[-40]C4",FALSE))
    SUM(INDIRECT("D!C3",FALSE))
    SUM(INDIRECT("D!C3:C4",FALSE))
    SUM(INDIRECT("D!C4:C3",FALSE))
    COUNT(INDIRECT("D!R1:R3",FALSE))
    COUNT(INDIRECT("D!R1",FALSE))
    ROWS(INDIRECT("D!C3",FALSE))
    COLUMNS(INDIRECT("D!R",FALSE))
    ROW(INDIRECT("R",FALSE))
    ROW(INDIRECT("RC",FALSE))
    ROW(INDIRECT("R[1048576]C",FALSE))
    ROW(INDIRECT("R[-100]C",FALSE))
    COLUMN(INDIRECT("RC[-1]",FALSE))
    COLUMN(INDIRECT("RC[16383]",FALSE))
    COLUMN(INDIRECT("RC[16384]",FALSE))
    SUM(INDIRECT("D!R1C3:C3",FALSE))
    SUM(INDIRECT("D!R1C3 : R3C3",FALSE))""")
GROUPS["offset"] = _lines("""
    OFFSET(D!C1,1,0)
    OFFSET(D!C1,1,0)&"x"
    OFFSET(D!C1,1,1)
    OFFSET(D!C2,-1,0)
    OFFSET(D!C1,-1,0)
    OFFSET(D!C1,0,-3)
    OFFSET(D!C1,1048576,0)
    OFFSET(D!C1,0,16382)
    OFFSET(D!C1,1048575,0)
    OFFSET(D!C1,1.9,0)
    OFFSET(D!C2,-0.5,0)
    OFFSET(D!C2,-1.5,0)
    OFFSET(D!C3,-1.5,0)
    OFFSET(D!C1,0.99999999999999,0)
    OFFSET(D!C1,0.999999999999999,0)
    OFFSET(D!C1,"1",0)
    OFFSET(D!C1,"x",0)
    OFFSET(D!C1,TRUE,0)
    OFFSET(D!C1,,)
    OFFSET(D!C1,,1)
    OFFSET(D!C1,D!A2,0)
    OFFSET(D!C1,D!A3,0)
    OFFSET(D!C1,D!A4,0)
    OFFSET(D!C1,NA(),1/0)
    OFFSET(D!C1,1E+10,0)
    OFFSET(D!C1,-1E+10,0)
    OFFSET(D!C1:C6,0,0)
    OFFSET(D!C1:C99,0,0)
    OFFSET(D!C1:C99,0,1)
    OFFSET(D!A2,0,0)
    ISBLANK(OFFSET(D!A2,0,0))
    ISNUMBER(OFFSET(D!C1,1,0))
    SUM(OFFSET(D!C1,1,0,2,1))
    SUM(OFFSET(D!C1,0,0,3))
    SUM(OFFSET(D!C1,0,0,3,))
    SUM(OFFSET(D!C1,0,0,,2))
    SUM(OFFSET(D!C1,0,0,,))
    SUM(OFFSET(D!C1:C3,1,0))
    SUM(OFFSET(D!C1:C3,1,0,1))
    SUM(OFFSET(D!C1:C3,1,0,,2))
    SUM(OFFSET(D!C1,0,0,0,1))
    SUM(OFFSET(D!C1,0,0,1,0))
    SUM(OFFSET(D!C4,0,0,-2,1))
    SUM(OFFSET(D!C4,0,0,-2,-2))
    SUM(OFFSET(D!C4:D5,0,0,-2,-1))
    SUM(OFFSET(D!C4:D5,0,0,-1,-1))
    SUM(OFFSET(D!C1,0,0,-2,1))
    SUM(OFFSET(D!C1,0,0,2,-4))
    SUM(OFFSET(D!C1,0,0,-1,1))
    SUM(OFFSET(D!C1,0,0,2.9,1))
    SUM(OFFSET(D!C1,0,0,0.5,1))
    SUM(OFFSET(D!C1,0,0,-0.5,1))
    SUM(OFFSET(D!C4,0,0,-1.5,1))
    SUM(OFFSET(D!C1,0,0,D!A2,1))
    SUM(OFFSET(D!C1,0,0,D!A3,1))
    SUM(OFFSET(D!C1,0,0,"2",1))
    SUM(OFFSET(D!C1,0,0,TRUE,1))
    SUM(OFFSET(D!C1,0,0,FALSE,1))
    SUM(OFFSET(D!C1,0,0,NA(),1))
    SUM(OFFSET(D!C1,0,0,1048576,1))
    SUM(OFFSET(D!C1,0,0,1048577,1))
    SUM(OFFSET(D!C2,0,0,1048576,1))
    SUM(OFFSET(D!C1,0,0,1,16382))
    SUM(OFFSET(D!C1,0,0,1,16383))
    SUM(OFFSET(D!C:C,0,1))
    SUM(OFFSET(D!C:C,1,0))
    SUM(OFFSET(D!C:C,-1,0))
    SUM(OFFSET(D!C:C,0,0,3))
    SUM(OFFSET(D!1:1,1,0))
    SUM(OFFSET(D!C1,-1,0,0,1))
    ROW(OFFSET(D!C1,4,0))
    COLUMN(OFFSET(D!C1,4,1))
    ROWS(OFFSET(D!C1,0,0,7,2))
    COLUMNS(OFFSET(D!C1,0,0,7,2))
    ROWS(OFFSET(D!C:C,0,1))
    SUMIF(OFFSET(D!C1,0,0,6),">20",OFFSET(D!C1,0,1,6))
    COUNTIFS(OFFSET(D!C1,0,0,6,1),">20",D!D1:D6,"<6")
    SUMIFS(OFFSET(D!D1,0,0,6),D!C1:C6,">20")
    AVERAGE(OFFSET(D!C1,COUNT(D!C:C)-3,0,3))
    VLOOKUP(20,OFFSET(D!C1,0,0,6,2),2,0)
    MATCH(40,OFFSET(D!C1,0,0,6,1),0)
    INDEX(OFFSET(D!C1,0,0,6,2),2,2)
    OFFSET(INDEX(D!C1:C6,2),1,0)
    OFFSET(INDIRECT("D!C1"),1,0)
    OFFSET(INDIRECT("D!zz"),1,0)
    OFFSET(INDIRECT("D!zz"),NA(),0)
    OFFSET(OFFSET(D!C1,1,0),1,0)
    OFFSET(IF(TRUE,D!C1),1,0)
    OFFSET((D!C1),1,0)
    OFFSET(D!C1,MATCH(20,D!C1:C6,0)-1,1)
    IF(TRUE,OFFSET(D!C1,1,0))
    SUM(IF(TRUE,OFFSET(D!C1,0,0,3)))
    IFERROR(OFFSET(D!C1,-1,0),"off")
    OFFSET(D!C1,ROW(D!A1:A3),0)
    OFFSET(D!C1,D!D1:D99,0)
    OFFSET(D!C1,D!D1:D2,0)
    SUM(OFFSET(D!C1,D!D1:D2,0))
    SUMPRODUCT(OFFSET(D!C1,0,0,6)*D!D1:D6)
    SUMPRODUCT(OFFSET(D!C1,0,0,6),OFFSET(D!D1,0,0,6))
    SUMPRODUCT(OFFSET(D!C1,D!D1:D3,0))
    SUMPRODUCT(OFFSET(D!C1,ROW(D!A2)-1,0))
    SUMPRODUCT(OFFSET(D!C1,ROW(D!A2)-1,0,3))
    SUMPRODUCT(OFFSET(D!C1,ROW()*0+1,0,3)*1)
    SUMPRODUCT(SUMIF(OFFSET(D!C1,D!D1:D3,0),">20"))
    SUMPRODUCT(OFFSET(D!C1,1,0)*D!D1:D3)
    _xlfn.SINGLE(OFFSET(D!C1:C6,0,0))""")
GROUPS["range-operator"] = _lines("""
    SUM(D!C1:INDEX(D!C1:C6,3))
    SUM(INDEX(D!C1:C6,3):D!C1)
    SUM(INDEX(D!C1:C6,2):INDEX(D!C1:C6,4))
    SUM(INDEX(D!C1:C6,2):INDEX(D!D1:D6,4))
    SUM(D!C1:OFFSET(D!C1,2,0))
    SUM(OFFSET(D!C1,2,0):D!C1)
    SUM(OFFSET(D!C1,2,0):OFFSET(D!C1,4,1))
    SUM(D!C1:INDIRECT("D!C3"))
    SUM(INDIRECT("D!C1"):INDIRECT("D!C3"))
    SUM(INDIRECT("D!C1"):INDIRECT("E!C3"))
    SUM(D!C1:INDEX(E!C1:C6,3))
    SUM(D!C1:C2:INDEX(D!C1:C6,3))
    SUM(D!C1:C2:D4)
    SUM(D!C3:INDEX(D!C1:D6,1,2))
    SUM(D!C1:INDEX(D!C1:C6,7))
    SUM(D!C1:INDEX(D!C1:C6,0))
    SUM(D!C1:INDIRECT("D!zz"))
    SUM(INDIRECT("D!zz"):INDEX(D!C1:C6,NA()))
    D!C1:INDEX(D!C1:C6,1)
    D!C1:INDEX(D!C1:C99,99)
    D!C1:INDEX(D!C1:C6,3)*1
    ROWS(D!C1:INDEX(D!C1:C6,4))
    COUNTIF(D!C1:INDEX(D!C1:C6,4),20)
    SUMIF(D!C1:INDEX(D!C1:C6,6),">20",D!D1:INDEX(D!D1:D6,6))
    VLOOKUP(20,D!C1:INDEX(D!D1:D6,6),2,0)
    SUMPRODUCT((D!C1:INDEX(D!C1:C6,6))*D!D1:D6)
    SUMPRODUCT((D!C1:INDEX(D!C1:C6,6)>20)*1)
    SUM(IF(TRUE,D!C1):D!C3)
    SUM((D!C1):(D!C3))
    SUM(D!C1:INDEX(D!C1:C6,2):INDEX(D!C1:C6,4))
    SUM(D!C:INDEX(D!C1:D6,1,2))
    MAX(D!C1:INDEX(D!C:C,COUNT(D!C:C)))
    SUM(-D!C1:INDEX(D!C1:C6,3))
    SUM(OFFSET(D!C1:INDEX(D!C1:C6,2),1,0))""")
GROUPS["references-more"] = [f'SUM(INDIRECT("{text}",FALSE))' for text in _lines("""
    D!R1C3:C4
    D!R1C3:R3
    D!C3:R3C3
    D!R3:R1C3
    D!C3:R3
    D!R1:R3C4
    D! R2C3
    D!R2C3
    D!R2 C3
    D!R2C3:D!R3C3
    D!R[-1048575]C3
    D!R[-1048576]C3
    D!R[1048575]C3
    D!R2C[-16384]
    D!R2C3R4
    D!R2C3:
    D!:R2C3
    D!R[2C3
    'D'!R2C3:R3C[2]""")] + [f'SUM(INDIRECT("{text}"&{more}))' for text, more in (
    ("D!C2", '""'), ("D!C2", "D!K1"), ("D!C2", "E!T99"), ("D!", 'REPT(" ",300)&"C2"'), ("D!C2", 'REPT(" ",300)'), ("D!C", "2.5"),
    ("D!C", "1E+20"), ("D!$C$", "2"), ("D!C$1:C$", "3"), ("D!C1:$C", "3"), ("$D!C", "2"), ("D!$$C", "2"), ("D!C$", '""'),
    ("D!$C:$C", '""'), ("D!C:", '"C3"'), ("D! $C$1 : $C$3", '""'), ("D!  C2", '""'), ("' D'!C", "2"), ("'D '!C", "2"),
    ("'D'C", "2"), ("''!C", "2"), ("D!C1:XFE", "1"), ("D!C1:C", "1048577"), ("D!00", "2"), ("D!C1..C", "3"))] + _lines("""
    INDIRECT("D!C2"&REPT(" ",250))
    INDIRECT("D!C2"&REPT(" ",251))
    INDIRECT("D!C2"&REPT(" ",252))
    INDIRECT("D!C2"&REPT(" ",253))
    INDIRECT("D!C2 ")
    INDIRECT("D!C2"&IF(TRUE,D!A2))
    SUM(OFFSET(D!C1,0,0,1,-0.5))
    SUM(OFFSET(D!C1,0,0,-0.99999999999,1))
    ROWS(OFFSET(D!C1,0,0,-0.5,1))
    ROW(OFFSET(D!C5,0,0,-0.5,1))
    ROW(OFFSET(D!C5,0,0,-1.5,1))
    ROW(OFFSET(D!C5,0,0,-2.5,1))
    ROWS(OFFSET(D!C1048576,0,0,-0.5,1))
    ROWS(OFFSET(D!C1:C3,1048573,0,-0.5,1))
    ROWS(OFFSET(D!C5,0.9,0,1.99999999999999999,1))
    ROWS(OFFSET(D!C5,0,0,D!N2+1,1))
    ROWS(OFFSET(D!C5,0,0,E!T1,1))
    ROW(OFFSET(D!C1,E!T1,0))
    ROW(OFFSET(D!C1,E!T9,0))
    OFFSET(D!C1,1E+300,0)
    OFFSET(D!C1,2147483647,0)
    OFFSET(D!C1,2147483648,0)
    OFFSET(D!C1,4294967297,0)
    OFFSET(D!C1,-4294967295,0)
    OFFSET(D!C1,"1/5/2026",0)
    OFFSET(D!C1,1,0,1/0,NA())
    OFFSET(D!C1,"x",NA())
    OFFSET(D!C1,-5,"x")
    OFFSET(D!C1,-5,0,"x")
    OFFSET(D!C1,0,0,0,NA())
    SUMPRODUCT(IF(TRUE,OFFSET(D!C1,ROW(D!A2)-1,0)))
    SUMPRODUCT(IF(TRUE,INDIRECT("D!C"&ROW(D!A2))))
    SUMPRODUCT(INDEX(OFFSET(D!C1,0,0,6),2))
    SUMPRODUCT(INDEX(D!C1:C6,INDIRECT("D!D2")))
    SUMPRODUCT(D!D1:D3,OFFSET(D!C1,1,0,3))
    SUMPRODUCT(D!D1:D3,OFFSET(D!C1,D!D1,0,3))
    SUMPRODUCT(D!D1:D3*OFFSET(D!C1,SUM(D!D1),0,3))
    SUMPRODUCT(D!D1:D3*OFFSET(D!C1,MATCH(30,D!C1:C6,0)-1,0,3))
    SUMPRODUCT(D!D1:D3*INDIRECT("D!C"&D!D1&":C3"))
    SUMPRODUCT(ROUND(OFFSET(D!C1,0,0,3),0))
    SUMPRODUCT(ROW(OFFSET(D!C1,0,0,3)))
    SUMPRODUCT(ROW(INDIRECT("1:"&D!D3)))
    SUMPRODUCT(ROW(INDIRECT("1:"&3)))
    SUMPRODUCT(--(D!C1:INDEX(D!C1:C6,D!D3)>10))
    SUMPRODUCT(OFFSET(INDEX(D!C1:C6,D!D2),0,0,2)*1)
    SUMPRODUCT(OFFSET(INDIRECT("D!C"&ROW(D!A1)),0,0,2)*1)
    SUMPRODUCT(INDIRECT("D!C"&ROW(D!A1)):D!C3)
    SUM(OFFSET(D!C1,0,0,3)*1)
    SUM(ROUND(OFFSET(D!C1,0,0,3),0))
    COUNTBLANK(OFFSET(D!A1,0,0,6))
    AVERAGEIF(OFFSET(D!C1,0,0,6),">20")
    AVERAGEIFS(OFFSET(D!D1,0,0,6),OFFSET(D!C1,0,0,6),">20")
    HLOOKUP(10,OFFSET(D!C1,0,0,3,2),3,0)
    AND(OFFSET(D!C1,0,0,2))
    OR(INDIRECT("D!A2"))
    MOD(OFFSET(D!C1,1,0),7)
    EDATE(OFFSET(D!C1,1,0),1)
    EDATE(INDIRECT("D!C2"),1)
    ROW(D!C2:INDEX(D!C1:C6,4))
    ISBLANK(D!A2:INDEX(D!A1:A3,2))
    SUM(D!C1:IF(FALSE,D!C2,D!C3))
    SUM(D!C1:INDEX(D!C1:C6,3),D!D1)
    SUM(D!C1:(INDEX(D!C1:C6,3)))""")
#: A reference that is, or holds, the formula's own cell and is not read: none is a circle to Excel, each in a book of
#: its own.  `SUM(A1:INDEX(A2:A3,1))`, which reads its own cell, was not saved (2026-12-25): it is one.
GROUPS.update({f"own-cell-{n}": [text, "7", "8"] for n, text in enumerate(_lines("""
    OFFSET(A1,1,0)
    SUM(OFFSET(A1:A3,1,0,2))
    SUM(OFFSET(A2,0,0,2))
    INDIRECT("A2")
    OFFSET(A2,A3-8,0)
    OFFSET(INDEX(A1:A3,2),1,0)
    OFFSET(INDEX(A1:A3,1),1,0)
    ROW(OFFSET(A1,1,0))
    ROW(OFFSET(A2,-1,0))
    ROW(INDIRECT("A1"))"""), 1)})
#: SUMPRODUCT and what it makes of its arguments; a line with `=` is a whole formula.
GROUPS.update({name: [c[1:] if c[0] == "=" else f"SUMPRODUCT({c})" for c in _lines(text)] for name, text in {
    "array-kinds": """
        D!F1:F6
        D!F1:F6,D!C1:C6
        D!F1:F6*1
        D!F1:F3*1
        +D!F1:F3
        (D!F1:F3)
        D!E1:E6="apple"
        (D!E1:E6="apple"),D!D1:D6
        D!E1:E6="apple",D!E1:E6="Apple"
        5,3
        TRUE
        TRUE,2
        "3"
        "3",2
        "x"
        ""
        1>0
        (1>0)*1
        D!A2
        D!A3
        D!A4
        D!A4,2
        D!A5
        D!A6
        D!A6,3
        D!A2+0
        D!C1,3
        D!C1:C1,3
        3,D!C1
        D!C1:C3,2
        2,D!C1:C3
        D!C1:C3,
        ,D!C1:C3
        ,
        -D!F1:F3
        D!F1:F3%
        D!C1:C3&""
        --(D!C1:C3&"")
        --(D!E1:E6&"x"="applex")
        --(D!E1:E6="")
        --(D!E1:E6=0)
        --(D!F1:F6=1)
        --(D!F1:F6="1")
        --(D!F1:F6>1)
        --(D!F1:F6<=D!C1:C6)
        --(D!E1:E6<>"apple")
        --(D!A1:A6=D!A2)
        --(D!A1:A6=D!A3)
        D!D1:D6^2
        D!D1:D6/D!C1:C6
        1/D!D1:D6""",
    "array-functions": """
        ABS(D!H1:H3)
        --ISNUMBER(D!F1:F6)
        ISNUMBER(D!F1:F6)
        ISNUMBER(D!F1:F6)*D!C1:C6
        --ISTEXT(D!F1:F6)
        --ISBLANK(D!F1:F6)
        --ISERROR(D!U1:V2)
        --ISNA(D!U1:V2)
        --NOT(D!E1:E6="apple")
        --NOT(D!D1:D6)
        ROUND(D!H1:H6,1)
        ROUND(1.2345,D!D1:D3)
        ROUND(D!N1:N21*1.55,D!D1)
        INT(D!H1:H3)
        MOD(D!C1:C6,D!D1:D6)
        --(MOD(ROW(D!A1:A6),2)=0)
        TRUNC(D!H1:H3)
        TRUNC(D!H1:H3,1)
        ROUNDUP(D!H1:H3,0)
        ROUNDDOWN(D!H1:H3,0)
        ABS(D!F1:F6)
        ABS(D!F1:F3)
        YEAR(D!C1:C6)
        MONTH(D!C1:C6)
        DAY(D!C1:C6)
        DAY(D!C1:C6+1)
        DAY(D!F1:F3)
        DATE(2026,D!D1:D6,1)
        EOMONTH(D!C1:C6,0)
        EOMONTH(+D!C1:C6,0)
        EOMONTH(D!C1:C6+0,0)
        EOMONTH(D!C1,D!D1:D3)
        EOMONTH(D!C1,D!D1:D3+0)
        EDATE(D!C1:C6,1)
        EDATE(D!C1:C6+0,1)
        ROW(D!A1:A6)
        ROW(D!A3)
        ROW()
        ROW()*D!D1:D6
        ROW(D!A1:B3)
        ROW(D!A1:B3)*D!C1:D3
        ROW(D!A1:A6),D!D1:D6
        COLUMN(D!C1:F1)
        COLUMN(D!C1:F3)
        COLUMN()
        COLUMN(D!C1:D6)*D!C1:D6
        ROWS(D!A1:A6)*D!D1:D6
        COLUMNS(D!A1:C6)
        ROWS(D!D1:D6*1)
        COLUMNS(D!C1:D6*1)
        TRUE()*D!D1:D6
        NA()*D!D1:D6
        ISERROR(D!A1:A10)*D!H1:H10""",
    "array-choices": """
        IF(D!D1:D300>2,1,10)
        IF(D!D1:D300>2,D!C1:C300,1000)
        IF(D!D1:D6>2,1,10)
        IF(TRUE,D!D1:D6)
        IF(TRUE,D!D1:D6)*1
        IF(TRUE,D!D1:D6,0),D!C1:C6
        IF(TRUE,D!D1:D6*2)
        IF(TRUE,D!D1:D6>2)*1
        IF(FALSE,1,D!D1:D6*2)
        --IF(D!E1:E300="apple",1,0)
        IF(D!D1>0,(D!D1:D6>2)*1,0)
        IF(D!D1>0,D!D1:D6)*D!C1:C6
        IF(SUM(D!D1:D6*1)>0,1,2)
        IF(SUM((D!D1:D300>2)*1)>0,1,2)
        IF(AND(D!D1:D6>0),1,2)
        IF(NOT(D!D1:D300>2),1,2)
        IF(TRUE,ROW(D!A1:A6))
        IF(TRUE,ABS(D!D1:D6))
        IF(D!D1:D6,1)
        IFERROR(D!A1:A10,0)
        IFERROR(D!D1:D6,0)
        IFERROR(D!D1:D6,0)*1
        IFERROR(D!D1:D6*1,0)
        IFERROR(D!D1:D6/0,1)
        IFERROR(1/(D!D1:D6-1),0)
        IFERROR(1/(D!D1:D300-1),0)
        IFERROR(D!D1:D6/D!D1:D6,0)
        IFERROR(NA(),D!D1:D6)
        IFERROR(NA(),D!D1:D6*1)
        _xlfn.IFNA(D!U1:V2,0)
        _xlfn.IFNA(D!D1:D6*1,0)
        _xlfn.IFNA(NA(),D!D1:D6*1)
        (D!D1:D6>2)*IF(TRUE,D!C1:C6)
        (D!D1:D6>2)*IF(D!D1=1,D!C1,0)
        (D!D1:D6>2)*IFERROR(D!C1/0,7)
        IF(IF(TRUE,D!D1:D300>2),1,2)
        ABS(IF(TRUE,D!H1:H3))""",
    "array-lookups": """
        INDEX(D!C1:C6,D!D1:D3)
        INDEX(D!C1:C6,D!D1:D3*1)
        INDEX(D!C1:C300,D!D1:D300)
        INDEX(D!C1:D6,0,1)
        INDEX(D!C1:D6,0,1)*1
        INDEX(D!C1:D6,0,2),D!C1:C6
        INDEX(D!C1:D6,2,2)*D!C1:C6
        INDEX(D!C1:C6*2,2)
        INDEX((D!C1:C6>20)*1,0)
        INDEX((D!C1:C6>20)*1,0,1)
        --ISNUMBER(MATCH(D!C1:C6,D!C1:C3,0))
        MATCH(D!C1:C3,D!C1:C6,0)
        MATCH(D!C1:C6,D!C1:C3,0)
        MATCH(D!C1:C3+0,D!C1:C6,0)
        MATCH(20,D!C1:C6*1,0)
        MATCH(35,E!F1:F7*1,1)
        MATCH(20,D!C1:C6,D!D1:D2-1)
        MATCH(D!C1:C300,D!C1:C6,0)
        VLOOKUP(D!D1:D3,D!D1:G6,4,0)
        VLOOKUP(D!D1:D3*1,D!D1:G6,4,0)
        VLOOKUP(1,D!D1:G6,D!D1:D4,0)
        VLOOKUP(10,D!C1:D6,D!D1:D2*1,0)
        VLOOKUP(D!D1:D3,D!D1:G6*1,1,0)
        HLOOKUP(E!V30:W30,E!V30:Z31,1,0)
        COUNTIF(D!G1:G6,D!G1:G6)
        1/COUNTIF(D!G1:G6,D!G1:G6)
        1/COUNTIF(D!G1:G6,D!G1:G6&"")
        COUNTIF(D!E1:E6,D!E1:E6)
        COUNTIF(D!G1:G6,">"&D!G1:G6)
        --(COUNTIF(D!G1:G6,D!G1:G6)>1)
        COUNTIF(D!G1:G300,D!G1:G300)
        COUNTIFS(D!G1:G6,D!G1:G6,D!C1:C6,">10")
        COUNTIFS(D!G1:G6,D!G1:G6,D!C1:C6,D!C1:C6)
        COUNTIFS(D!G1:G6,D!G1:G6,D!C1:C6,D!C1:C2)
        SUMIF(D!G1:G6,D!G1:G6,D!D1:D6)
        SUMIF(D!G1:G6,D!G1:G2,D!D1:D6)
        SUMIFS(D!D1:D6,D!G1:G6,D!G1:G6)
        SUMIFS(D!D1:D6,D!G1:G6,D!G1:G6,D!C1:C6,">10")
        AVERAGEIF(D!G1:G6,D!G1:G6,D!D1:D6)
        AVERAGEIFS(D!D1:D6,D!G1:G6,D!G1:G6)
        COUNTBLANK(D!E1:E6)*D!D1:D6""",
    "array-aggregates": """
        MAX((D!D1:D6>2)*D!C1:C6)
        MAX((D!D1:D300>2)*D!C1:C300)
        MIN(D!D1:D6*-1)
        MAX(D!F1:F6)
        MAX(D!F1:F6&"")
        MAX(D!F1:F3*1)
        SUM((D!D1:D6>2)*D!C1:C6)
        SUM(D!D1:D6>2)
        SUM(D!F1:F6&"")
        SUM(D!D1:D6>2,5)
        AND(D!D1:D6>0)*1
        AND(D!D1:D6>1)*1
        OR(D!D1:D6>5)*1
        OR(D!F1:F6&"")
        AND(D!F1:F2*1)*1
        COUNT(D!F1:F6*1)
        COUNT(D!D1:D6>2)
        COUNT(D!F1:F6&"")
        COUNTA(D!F1:F6&"")
        COUNTA(D!F1:F6)
        COUNTA(+D!F1:F6)
        AVERAGE(D!C1:C6*1)
        AVERAGE((D!D1:D6>2)*D!C1:C6)
        PRODUCT(D!D1:D6*1)
        PRODUCT(+D!F1:F6)
        PRODUCT(D!D1:D6>0)
        SUM(+D!F1:F6)
        MAX(+D!F1:F6)
        COUNT(+D!F1:F6)
        SUM(D!D1:D6)*D!C1:C6
        D!C1:C6-AVERAGE(D!C1:C6)
        (D!C1:C6-AVERAGE(D!C1:C6))^2
        --(D!C1:C6=MAX(D!C1:C6))
        SUMPRODUCT(D!C1:C6*1)*D!D1:D6
        SUM(D!U1:V2*1)
        SUM(D!V1:V2*1,1/0)
        SUM(1/0,D!V1:V2*1)
        SUM(D!V1:V2*1,D!U2)
        SUM(D!V1:V2,D!U1:U2*1)
        =SUMPRODUCT(SUM(D!H1:H3*1))*1E+20
        SUM(D!H1:H6*1)
        =SUMPRODUCT(AVERAGE(D!H1:H3*1))*1E+20
        MAX(ISTEXT(D!F1:F6)*D!C1:C6)
        MAX(D!D1:D6,D!C1:C6*2)
        SUM(IF(TRUE,D!D1:D6))
        SUM(ROW(D!A1:A6))
        ROW(INDEX(D!C1:C6,3))
        ROWS(INDEX(D!C1:D6,0,1))*D!D1:D6""",
    "array-sizes": """
        D!C1:C3*E!V30:Z30
        D!C1:C3*D!C1:C2
        --ISNA(D!C1:C3*D!C1:C2)
        D!C1:C3,D!C1:D3
        D!C1:D3,D!C1:C3
        D!C1:C4,E!V30:Y30
        (D!C1:C3>0)*D!C1:D3
        D!C1:D3*D!C1:C1
        D!C1:D3*D!C1
        --ISNA(D!C1:D4*D!C1:D2)
        --ISNA(D!C1:E4*D!C1:D4)
        --ISNA(D!C1:E4*D!C1:D2)
        --ISNA(D!C1:D4*D!C1:C2)
        --ISNA(D!C1:E1*D!C1:D4)
        D!C1:C3*1,D!C1:C2
        D!C1:C3*1,2
        D!C1:C3,D!C1*1
        D!C1:D3+E!V30:W30
        --ISNA(ROUND(D!C1:C3,D!D1:D2))
        --ISNA(DATE(2026,D!C1:C3,D!D1:D2))
        --ISNA(VLOOKUP(D!D1:D3,D!D1:G6,D!D1:D2,0))
        --ISNA(D!C1:C4=D!C1:C2)
        --ISERROR(D!C1:C4&D!C1:C2)
        --ISNA(D!U1:U4+D!C1:C2)
        --ISNA(1/0+D!C1:C4*D!C1:C2)
        =SUMPRODUCT(D!C1:C3)*D!C1
        D!C1:D3
        D!C1:D3,D!D1:E3
        D!C1:F1*D!C1:C4""",
    "array-errors": """
        D!U1:V2
        D!U1:U2,D!V1:V2
        D!V1:V2,D!U1:U2
        D!A7,1/0
        1/0,D!A7
        D!U1:U2,D!C1:C3
        D!C1:C3,D!U1:U2
        NA(),D!C1:C3
        D!C1:C3,NA()
        D!C1:C3,D!A7
        D!C1:C3,D!C1:C2,NA()
        NA(),D!C1:C3,D!C1:C2
        D!U1:V2*1
        D!U1:U2*D!V1:V2
        D!V1:V2*D!U1:U2
        D!U1:U2*1,D!V1:V2*1
        D!V1:V2*1,D!U1:U2*1
        D!U1:U2,D!V1:V2*1
        D!U1:U2*1,D!V1:V2
        D!C1:C2,D!U1:U2,D!V1:V2
        "x",D!C1:C3
        D!C1:C2*"x",D!V1:V2
        D!V1:V2,D!C1:C2*"x"
        D!U1:U2*0
        D!V1:V2,D!C1:C2*0
        --(D!U1:U2=1)
        --(D!U1:U2="x")
        D!E1:E2*1,D!V1:V2
        #REF!,D!A7
        D!U1:U2/0
        D!U1:U2+NA()
        NA()+D!U1:U2
        D!U1:V1,D!U2:V2
        D!U2:V2,D!U1:V1""",
    "array-columns": """
        --(D!A:A="")
        (D!A:A="")*0.1
        (D!H:H="")*0.1
        (D!H:H="")*0.7
        (D!D:D>0)*0.1
        D!C:C,D!D:D
        D!C:D
        D!D:D
        --(D!D:D<5)
        1/D!D:D
        --ISERROR(1/D!D:D)
        ISERROR(1/D!D:D)*0.3
        ROW(D!A:A)
        ROW(D!A:A)*0.1
        D!3:3
        --(D!D:D=D!D1)
        D!D:D-0.1
        D!D:D+0.1,D!C:C+0.7
        (D!D:D+0.1)*(D!C:C+0.7)
        (D!D:D="")*1E+16
        (D!D:D="")*-0.1
        (D!D:D="")*0.1,D!C:C
        D!D1:D1000,D!C1:C1000
        D!D1:D1000+0.1
        D!D1:D7+0.1
        D!D1:D9+0.1
        D!D1:D15+0.1
        D!D1:D16+0.1
        D!D1:D17+0.1
        D!D1:D33+0.1
        D!D1:D64+0.1
        D!D1:E100="",D!D1:E100=""
        (D!D:D="")*0.1,(D!D:D="")*0.1
        SUM(D!D:D+0.1)
        AVERAGE(D!D:D+0.1)
        SUM((D!H:H="")*0.1)
        MAX(D!D:D-0.1)
        MIN(D!D:D-0.1)
        COUNT(D!D:D+1)
        COUNT(1/D!D:D)
        COUNTA(D!D:D&"")
        AND(D!D:D="")*1
        PRODUCT(D!D:D+1)
        PRODUCT((D!D:D="")*1.0000001+1)
        --(D!D:D=D!E:E)
        ROWS(D!D:D*1)
        D!D:D,D!D1:D6
        --ISNA(D!D:D*D!D1:D6)
        (D!D:D="")*(ROW(D!D:D)<9)*0.1""",
    "array-order": """
        =SUMPRODUCT(D!H1:H3)*1E+20
        =SUMPRODUCT(D!H1:H3*1)*1E+20
        =SUMPRODUCT(D!H1:H3,D!C1:C3/D!C1:C3)*1E+20
        D!H1:H6
        D!H1:H6*1
        D!H1:H16
        D!H1:H16,D!H1:H16
        D!H1:H16*D!H1:H16
        D!H7:H16
        D!N1:N21
        D!N1:N21,D!O1:O21,D!P1:P21
        D!O1:O21,D!P1:P21,D!N1:N21
        D!P1:P21,D!N1:N21,D!O1:O21
        D!N1:N21*D!O1:O21*D!P1:P21
        D!N1:N21*(D!O1:O21*D!P1:P21)
        D!N1:N21,D!O1:O21,D!P1:P21,D!Q1:Q21
        D!Q1:Q21,D!P1:P21,D!O1:O21,D!N1:N21
        D!N1:Q21
        D!N1:Q21,D!N1:Q21
        E!U1:U2
        E!U1:U2*10
        E!U1:U2,E!U1:U2
        E!U1,E!U1
        E!U1,10,0
        E!U1:U2,D!C1:C2,D!C1:C2*0
        E!U1:U2,D!C1:C2,D!C1:C2/1E+10
        E!U1:U2*D!C1:C2
        D!I16
        D!I16,1
        D!I16:I17,D!I17:I18
        1E-200,1E-200,1E+300
        D!C1:C2*1E-200,D!C1:C2*1E-200,D!C1:C2*1E+300
        =SUMPRODUCT(D!N1:N21-1)*1E+16
        =SUMPRODUCT(D!N1:N21-D!N1)*1E+16
        =SUMPRODUCT(D!T1:T5-D!T1)*1E+16
        =SUMPRODUCT(D!T2-D!T1)*1E+16
        =SUMPRODUCT(D!H1:H2)-0.3
        =1E+20*(SUMPRODUCT(D!H1:H2)-0.3)
        =SUMPRODUCT(D!H1:H3,D!D1:D3)*1E+20
        D!T1:T2*D!C1:C2/D!C1:C2-D!T1:T2
        =SUMPRODUCT(D!G1:G6,D!D1:D6)/SUMPRODUCT(D!D1:D6)
        =IF(SUMPRODUCT(D!D1:D6)>20,"yes","no")
        =SUMPRODUCT((D!D1:D6>2)*D!C1:C6)&"!"
        E!B1:B50
        E!B1:B50,E!B1:B50""",
    # The same shapes in a formula that is neither an array formula nor inside SUMPRODUCT.
    "array-plain": """
        =SUM((D!D1:D300>2)*1)
        =SUM((D!E1:E6="apple")*D!D1:D6)
        =MATCH(1,(D!D1:D300=1)*1,0)
        =MATCH(0,(D!D1:D300=1)*1,0)
        =MATCH(1,INDEX((D!D1:D6=2)*1,0),0)
        =MATCH(1,INDEX((D!D1:D300=2)*1,0),0)
        =SUM(INDEX((D!D1:D300>2)*1,0))
        =INDEX(D!C1:C6*1,2)
        =INDEX((D!D1:D300=2)*1,2)
        =AND(D!D1:D300>0)
        =OR(D!D1:D300>2)
        =MAX(D!C1:C300*2)
        =SUM(ROW(D!A1:A6))
        =SUM(ABS(D!D1:D300))
        =COUNT(1/D!D1:D300)
        =COUNTA(D!D1:D300=1)
        =ROWS(D!D1:D6*1)
        =ROWS(D!D1:D300*1)
        =VLOOKUP(2,D!D1:G300*1,1,0)
        =MAX(IF(D!D1:D300>2,1))
        =ABS(D!D1:D300)
        =SUM(D!D1:D300*1,5)
        =SUMIF(D!G1:G6,D!G1:G300,D!D1:D6)
        =SUM(COUNTIF(D!G1:G6,D!G1:G300))
        =SUM(IF(TRUE,D!D1:D6))
        =SUM(SUMPRODUCT(D!D1:D6),1)
        =SUMPRODUCT(D!D1:D6)+D!D1:D300
        =MAX(SUMPRODUCT(D!D1:D6*1),D!D1:D300*1)""",
}.items()})
#: What the groups above left open, a line a whole formula.
GROUPS["array-more"] = _lines("""
    SUMPRODUCT(D!A2,NA())
    SUMPRODUCT(NA(),D!A2)
    SUMPRODUCT(D!A2,D!C1:C3)
    SUMPRODUCT(5,D!A2)
    SUMPRODUCT(D!C1:C3,,NA())
    SUMPRODUCT(,1/0)
    SUMPRODUCT(1/0,,)
    SUMPRODUCT(D!C7:C8)
    SUMPRODUCT(D!C7:C8,D!C7:C8)
    SUMPRODUCT(IF(TRUE,D!A2))
    SUMPRODUCT(INDEX(D!C1:D9,8,1))
    SUMPRODUCT(IF(TRUE,D!A2),5)
    SUMPRODUCT(1E-160,1E-150,1E+100)*1E+200
    SUMPRODUCT(D!C1:C2*1E-160,D!C1:C2*1E-150,D!C1:C2*1E+100)*1E+200
    SUMPRODUCT(1E+100,1E-160,1E-150)*1E+200
    SUMPRODUCT(1E-160,1E-150)*1E+200
    SUMPRODUCT(VLOOKUP(D!D1:D300,D!D1:G300,4,0))
    SUMPRODUCT(VLOOKUP(10,D!C1:D6,1,D!D1:D300*0))
    SUMPRODUCT(VLOOKUP(10,D!C1:D300,D!D1:D300,0))
    SUMPRODUCT(HLOOKUP(10,D!C1:D6,D!D1:D4,0))
    SUM(VLOOKUP(1,D!D1:G6,D!D1:D4,0))
    VLOOKUP(1,D!D1:G6,D!D1:D4,0)
    SUM(VLOOKUP(1,D!D1:G300,D!D1:D300,0))
    COLUMNS(D!C1:D6*1)
    COLUMNS(D!C1:D300*1)
    ROWS(D!D1:D6=NA())
    ROWS(NA()*1)
    ROWS(5*1)
    ROWS(ABS(D!D1:D6))
    ROWS(IF(TRUE,D!D1:D6))
    ROWS(IF(TRUE,D!D1:D6*1))
    INDEX((D!C1:D6>1)*1,2,2)
    SUM(INDEX(D!C1:D6*1,2,0))
    SUM(INDEX(D!C1:D6*1,0,2))
    INDEX(D!C1:D6*1,9,1)
    INDEX(D!C1:D6*1,1,9)
    INDEX(D!C1:D6*1,2)
    INDEX(D!C1:C6*1,-1)
    INDEX(E!V30:Z30*1,3)
    INDEX(E!V30:Z30*1,1,3)
    INDEX(D!C1:C6*1,NA())
    INDEX(D!A6:A7*1,1)
    INDEX(D!U1:U2*1,1)
    INDEX(D!U1:U2*1,2)
    INDEX(5*1,1)
    INDEX(5*1,2)
    INDEX(5*1,1,1)
    INDEX(D!D1:D6*2,0)
    INDEX(D!D1:D300*2,0)
    INDEX(D!C1:D6*2,0,0)
    INDEX(D!D1:D300*2,0)+1
    SUM(INDEX(D!D1:D300*1,0)*2)
    ABS(INDEX(D!D1:D300*2,0))
    IF(INDEX(D!D1:D300*1,0)>3,1,2)
    SUM(IF(TRUE,INDEX(D!D1:D6*1,0)))
    MAX(INDEX((D!D1:D6>2)*D!C1:C6,0))
    SUM(INDEX((D!D1:D300>2)*D!C1:C300,0),D!C1)
    COUNTIF(D!G1:G6,INDEX(D!G1:G6*1,0))
    SUM(COUNTIF(D!G1:G6,INDEX(D!G1:G6*1,0)))
    MATCH(TRUE,INDEX(D!D1:D6>2,0),0)
    MATCH(TRUE,INDEX(D!E1:E6="zz",0),0)
    MATCH(2,INDEX(D!D1:D6*1,0),1)
    MATCH(2.5,INDEX(D!D1:D6*1,0))
    MATCH(-3,INDEX(D!D1:D6*-1,0),-1)
    MATCH("app*",INDEX(D!E1:E6&"",0),0)
    MATCH("APPLE",INDEX(D!E1:E6&"",0),0)
    MATCH(2,INDEX(D!C1:D6*1,0,0),0)
    MATCH(1,INDEX(D!V1:V2*1,0),0)
    MATCH(0.5,INDEX(1/(D!D1:D6-1),0),0)
    MATCH(20,INDEX(E!V30:Z30*1,0),0)
    MATCH(0,INDEX(D!C1:C9*1,0),0)
    MATCH(0,INDEX(+D!C1:C9,0),0)
    MATCH(1,INDEX((D!E1:E6="apple")*(D!D1:D6=2),0),0)
    MATCH(1,INDEX((D!E1:E6="apple")*(D!D1:D6=2),0,1),0)
    INDEX(D!C1:C6,MATCH(1,INDEX((D!E1:E6="apple")*(D!D1:D6=2),0),0))
    SUMPRODUCT(MATCH(TRUE,D!D1:D6>2,0))
    SUMPRODUCT(MATCH(D!D1:D3,D!D1:D6*1,0))
    SUMPRODUCT(MATCH(D!D1:D2,D!D1:D6*2,0))
    SUM(IFERROR(NA(),D!D1:D6))
    SUM(IFERROR(NA(),D!D1:D300))
    SUM(IFERROR(D!D1:D300,0))
    SUM(_xlfn.IFNA(NA(),D!D1:D6))
    SUM(_xlfn.IFNA(D!D1:D300,0))
    SUMPRODUCT(SUMIF(D!G1:G6,D!G1:G6))
    SUMPRODUCT(COUNTIF(D!G1:G6,D!G1:G6),D!D1:D6)
    SUMPRODUCT(D!D1:D6/COUNTIF(D!G1:G6,D!G1:G6))
    SUMPRODUCT((D!E1:E6<>"")/COUNTIF(D!E1:E6,D!E1:E6&""))
    SUMPRODUCT(COUNTIF(D!G1:G6,E!V30:Z30)*D!D1:D6)
    SUMPRODUCT(SUMIFS(D!D1:D6,D!G1:G6,D!G1:G3,D!C1:C6,">"&D!C1:C3))
    SUMPRODUCT(COUNTIFS(D!G1:G6,D!G1:G6,D!C1:C6,E!V30:X30))
    SUMPRODUCT(COUNTIF(D!G1:G6,D!G1:G6*1),D!D1:D6*1)
    SUMPRODUCT(AVERAGEIF(D!G1:G6,D!D1:D6,D!D1:D6))
    SUMPRODUCT(DAY(D!A1:A6))
    SUMPRODUCT(DATE(D!D1:D3,1,1),D!D1:D3)
    SUMPRODUCT(--(DAY(DATE(2026,D!D1:D6,D!C1:C6))>15))
    SUMPRODUCT(INT(D!C1:D3/7))
    SUMPRODUCT(MOD(D!C1:C6,D!D1:D6-1))
    SUMPRODUCT(--(ROUND(D!C1:C6/7,1)>5))
    SUMPRODUCT(1*AND(D!D1:D6>0,D!C1:C6>0))""")
#: Functions within functions, and in rows 1 to 6 (so with a cell of the range in their own row) what takes one cell.
GROUPS["array-nested"] = _lines("""
    SUMPRODUCT(VLOOKUP(D!D1:D300,D!D1:G6,4,0))
    SUMPRODUCT(IFERROR(D!C1:C300,0))
    SUMPRODUCT(IFERROR(NA(),D!C1:C300))
    SUMPRODUCT(_xlfn.IFNA(D!C1:C300,0))
    SUMPRODUCT(HLOOKUP(D!C1:C300,D!C1:D6,1,0))
    SUMPRODUCT(MAX(ISTEXT(D!D1:D300)*D!C1:C300),MAX(ABS(D!D1:D300)))
    SUMPRODUCT(_xlfn.IFNA(NA(),D!D1:D6))
    SUMPRODUCT(IFERROR(IF(TRUE,D!D1:D6),0))
    SUM(INDEX(D!C1:D6*1,2))
    SUMPRODUCT(INDEX(D!C1:D6*1,2))
    SUMPRODUCT(SUM(ABS(D!H1:H3)))
    SUMPRODUCT(MAX(ABS(D!D1:D6)))
    SUMPRODUCT(MAX(ABS(D!D1:D6)*D!C1:C6))
    SUMPRODUCT(MAX(ABS(D!D1:D6*1)*D!C1:C6))
    SUMPRODUCT(MAX(ISNUMBER(D!F1:F6)*D!C1:C6))
    SUMPRODUCT(MAX(ISTEXT(D!F1:F6)*1))
    SUMPRODUCT(MAX(--ISTEXT(+D!F1:F6)))
    SUMPRODUCT(MAX(--ISBLANK(D!F1:F6)))
    SUMPRODUCT(MAX(--ISERROR(D!U1:V2)))
    SUMPRODUCT(MAX(--ISNA(D!U1:V2)))
    SUMPRODUCT(SUM(--ISTEXT(D!F1:F6)))
    SUMPRODUCT(SUM(YEAR(D!C1:C6)))
    SUMPRODUCT(SUM(DATE(2026,D!D1:D6,1)))
    SUMPRODUCT(SUM(COUNTIF(D!G1:G6,D!G1:G6)))
    SUMPRODUCT(SUM(1/COUNTIF(D!G1:G6,D!G1:G6)))
    SUMPRODUCT(SUM(SUMIF(D!G1:G6,D!G1:G6,D!D1:D6)))
    SUMPRODUCT(AND(ISNUMBER(D!D1:D6))*1)
    SUMPRODUCT(COUNT(MATCH(D!C1:C6,D!C1:C3,0)))
    SUMPRODUCT(SUM(ROUND(D!H1:H6,1)))
    SUMPRODUCT(SUM(INT(D!H1:H3)))
    SUMPRODUCT(SUM(MOD(D!C1:C6,D!D1:D6)))
    SUMPRODUCT(SUM(NOT(D!D1:D6>2)*1))
    SUMPRODUCT(SUM(NOT(D!D1:D6)*1))
    SUMPRODUCT(SUM(ROW(D!A1:A6)*D!D1:D6))
    SUMPRODUCT(SUM(EOMONTH(D!C1:C6+0,0)))
    SUMPRODUCT(ROWS(ABS(D!D1:D6)))
    SUMPRODUCT(ABS(ISTEXT(D!F1:F6)*D!C1:C6))
    SUMPRODUCT(ABS(INT(D!H1:H3)))
    SUMPRODUCT(--NOT(ISTEXT(D!F1:F6)))
    SUMPRODUCT(--ISERROR(ABS(D!F1:F6)))
    SUMPRODUCT(--ISNUMBER(MATCH(ABS(D!D1:D6),D!D1:D3,0)))
    SUMPRODUCT(MATCH(2,ABS(D!D1:D6),0))
    SUMPRODUCT(COUNTIF(D!G1:G6,ABS(D!G1:G6)))
    SUMPRODUCT(INDEX(ABS(D!D1:D6),0))
    SUMPRODUCT(INDEX(ISTEXT(D!F1:F6)*1,0))
    SUMPRODUCT(MAX(INDEX(ISTEXT(D!F1:F6)*1,0)))
    SUMPRODUCT(MAX(SUMPRODUCT(ISTEXT(D!F1:F6)*1)))
    SUMPRODUCT(MAX(MIN(ABS(D!D1:D6)),3))
    SUMPRODUCT(MAX(IF(TRUE,ABS(D!D1:D300))))
    INDEX(ABS(D!D1:D6),2)
    SUM(INDEX(ABS(D!D1:D6),0))
    SUM(INDEX(ISTEXT(D!F1:F6)*1,0))
    MATCH(2,INDEX(ABS(D!D1:D6),0),0)
    ROWS(ISTEXT(D!F1:F6))
    ROWS(MAX(D!D1:D6))
    ROWS(COUNTIF(D!G1:G6,D!G1:G6))
    INDEX(COUNTIF(D!G1:G6,D!G1:G6),2)
    SUMPRODUCT(--ISNA(ROUND(D!E1:E3,D!D1:D2)))
    SUMPRODUCT(--ISNA(ROUND(D!D1:D2,D!E1:E3)))
    SUMPRODUCT(--ISNA(MOD(D!E1:E3,D!D1:D2)))
    SUMPRODUCT(--ISNA(DATE(D!E1:E3,D!D1:D2,1)))
    SUMPRODUCT(--ISNA(D!E1:E3&D!D1:D2))
    SUMPRODUCT(--ISNA(D!U1:U3*D!D1:D2))
    SUMPRODUCT(--ISNA(MATCH(D!C1:C3,D!C1:C6,D!D1:D2*0)))
    SUMPRODUCT(--ISNA(DATE(1/0,D!C1:C3,D!D1:D2)))
    SUMPRODUCT(--ISNA(EOMONTH(D!E1:E3&"",D!D1:D2*1)))
    SUMPRODUCT(--ISNA(1/(D!D1:D6-3)*D!C1:C2))
    SUMPRODUCT(--ISNA(D!C1:C2*(1/(D!D1:D6-3))))
    SUMPRODUCT(--ISNA(1/(D!D1:D6-3)=D!C1:C2))
    SUMPRODUCT(--ISNA(1/(D!D1:D6-3)&D!C1:C2))
    SUMPRODUCT(SUM(IFERROR(NA(),D!D1:D6)))
    SUMPRODUCT(SUM(IFERROR(D!D1:D6,0)))
    SUMPRODUCT(SUM(_xlfn.IFNA(NA(),D!D1:D6)))
    SUMPRODUCT(SUM(VLOOKUP(1,D!D1:G6,D!D1:D4,0)))
    SUM(INDEX(IFERROR(NA(),D!D1:D6),0))
    SUM(INDEX(VLOOKUP(1,D!D1:G6,D!D1:D4,0),0))
    SUM(INDEX(ROW(D!A1:A6),0))
    MAX(INDEX(D!D1:D6*1,0),INDEX(D!C1:C6*1,3))
    COUNTA(INDEX(+D!F1:F6,0))
    SUMPRODUCT(INDEX(+D!F1:F6,0)*1,D!C1:C6)
    SUMPRODUCT(SUM(COLUMN(D!A1:F1)))
    SUMPRODUCT(MATCH(2,ROW(D!A1:A6),0))
    SUMPRODUCT(MATCH(ROW(D!A1:A3),D!D1:D6,0))
    SUMPRODUCT(COUNTIF(D!D1:D6,ROW(D!A1:A9)))""")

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
GROUPS.update(common.GROUPS)
GROUPS.update(choices.GROUPS)
#: Sheet F.
OTHERS = {**common.COLUMNS, **choices.COLUMNS}


def _rows(columns: dict[str, list]) -> str:
    order = sorted(columns, key=lambda c: (len(c), c))
    return "".join(
        f'<row r="{n + 1}">' + "".join(_cell(f"{c}{n + 1}", columns[c][n]) for c in order if n < len(columns[c]))
        + "</row>" for n in range(max(map(len, columns.values()))))


def book(formulas: list[str], from_1904: bool = False) -> bytes:
    results = "".join(f'<row r="{n}"><c r="A{n}"><f>{escape(f)}</f></c></row>' for n, f in enumerate(formulas, 1))
    sheets = {1: results, 2: _rows(COLUMNS), 3: _rows(MORE), 4: _rows(OTHERS)}
    kind = "application/vnd.openxmlformats-officedocument.spreadsheetml"
    parts = {
        "[Content_Types].xml": f'{HEAD}<Types xmlns="{PACKAGE}/content-types"><Default Extension="rels" '
        'ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        f'<Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" '
        f'ContentType="{kind}.sheet.main+xml"/>'
        + "".join(f'<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="{kind}.worksheet+xml"/>'
                  for n in sheets) + "</Types>",
        "_rels/.rels": f'{HEAD}<Relationships xmlns="{PACKAGE}/relationships"><Relationship Id="rId1" '
        f'Type="{OFFICE}/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": f'{HEAD}<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}">{"<workbookPr date1904=\'1\'/>" * from_1904}<sheets>'
        '<sheet name="R" sheetId="1" r:id="rId1"/><sheet name="D" sheetId="2" r:id="rId2"/>'
        '<sheet name="E" sheetId="3" r:id="rId3"/><sheet name="F" sheetId="4" r:id="rId4"/></sheets>'
        '<calcPr calcId="191029" fullCalcOnLoad="1"/></workbook>',
        "xl/_rels/workbook.xml.rels": f'{HEAD}<Relationships xmlns="{PACKAGE}/relationships">'
        + "".join(f'<Relationship Id="rId{n}" Type="{OFFICE}/worksheet" Target="worksheets/sheet{n}.xml"/>'
                  for n in sheets) + "</Relationships>",
        **{f"xl/worksheets/sheet{n}.xml": f'{HEAD}<worksheet xmlns="{MAIN}"><sheetData>{rows}</sheetData></worksheet>'
           for n, rows in sheets.items()},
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
            outcome = excel.resave(book(GROUPS[name], name.startswith("from-1904")), name=f"formulas-{name}")
            print(name, outcome.outcome, outcome.detail, flush=True)
            if not outcome.ok:
                failed = 1
                break
            groups[name] = saved(outcome.saved, GROUPS[name])
    cells, more, others = ({f"{c}{n}": v for c, column in columns.items() for n, v in enumerate(column, 1) if v is not None}
                   for columns in (COLUMNS, MORE, OTHERS))
    about = ("What Excel for Mac calculates for made-up formulas (en_US): sheet D's, E's and F's cells, and each group's cases "
             "[formula, type, value] as saved, case n in A<n> of a sheet of its own. Regenerate with python "
             "crates/ooxml-oracle/excel/probes/formulas_probe.py.")
    known = {"_about": about, "excel": oracle_version(), "cells": cells, "more": more, "common": others,
             "groups": {n: groups[n] for n in [*GROUPS, *groups] if n in groups}}
    text = json.dumps(known, ensure_ascii=False, indent=1)
    text = re.sub(r"\[\n\s+(\"(?:[^\"\\]|\\.)*\"),\n\s+(\"(?:[^\"\\]|\\.)*\"),\n\s+(\"(?:[^\"\\]|\\.)*\")\n\s+\]",
                  r"[\1, \2, \3]", text)
    OUT.write_text(text + "\n", encoding="utf-8")
    return failed


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
