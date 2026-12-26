"""The made-up cases of the common functions (lanes fx-f13 and fx-f13b), which ``formulas_probe.py`` measures: text,
``XLOOKUP``, ranks, ``WEEKDAY`` and ``TEXT``; ``LOOKUP``, weeks, spans, working days and times; a group a workbook.  A line holds cases apart by `` | ``."""

from __future__ import annotations

FACE = "\U0001f600"
#: Sheet F: texts, a table to look into both ways, numbers to rank.
COLUMNS: dict[str, list] = {
    "W": ["  a   b ", "a\u00a0b ", "Hello World", f"{FACE}b", f"a{FACE}b{FACE}", "é", "e\u0301x", " ab\ncd\t ", "straße ÿŸ", 12.5,
          True, "#N/A", None, 46027, "a~b*c?d", "".join(map(chr, range(0xC0, 0x180))), "x" * 32766, "ΩωДд½²ªºﬁ", "1.5", "2026-01-05",
          "\U0001f468\u200d\U0001f469\u200d\U0001f467b", "\U0001f44d\U0001f3fdb", "\U0001f1e7\U0001f1eab", "\u2764\ufe0fb"],
    "X": [30, 10, 20, None, 20, "b", "B", "a*", True, "#N/A", 25, "", '=""'],
    "Y": [f"y{n}" for n in range(1, 14)],
    "Z": [3, 1, 4, 1, 5, None, "9", True, "x", 2, 1.5],
    "AA": [1, "#DIV/0!", 3, "#N/A", 2],
    "AB": [0.3, 0.30000000000000004, 0.1, 0.2, 0.3],
    # Days off, from Monday 5 January 2026 (46027): with a Sunday and one twice; beside text, logical values, errors.
    "AC": [46029, 46033, None, 46029, 46034.5, 46035], "AD": [46029, "x", 46030], "AE": [46029, "46030"], "AF": [46029, True],
    "AG": [46029, "#N/A"], "AH": ["2026-01-07", 46030], "AI": [46029, '=""', 46030], "AJ": [46029, -1], "AK": [46029, 46030, 46031],
}


def _split(text: str) -> list[str]:
    return [case.strip() for line in text.strip().splitlines() for case in line.split(" | ") if case.strip()]


def _each(form: str, first: str, second: str = "") -> list[str]:
    """``form`` with each of the values for its ``@``, and for its ``^`` each of the second ones."""
    made = [form.replace("@", v) for v in _split(first)]
    return [f.replace("^", v) for f in made for v in _split(second)] if second else made


COUNTS = '0 | 1 | 2 | 2.9 | E!T1 | E!T3 | E!T8 | -0.5 | -1 | "" | "2" | "x" | TRUE | NA() | D!A2 | D!A3 | 3 | 9 | 32767 | 32768 | 1E+10 | 1E+300'
TEXTS = 'F!W4 | F!W5 | F!W7 | D!A2 | D!A7 | D!A6 | D!A10 | D!C1:C6 | D!C:C | TRUE | 1/3 | 1E+21 | -0.00001 | "" | 1/0'
WRONG = '1/0,NA() | NA(),1/0 | NA(),-1 | "x",NA() | D!A7,1/0 | 1/0,D!A7'

GROUPS: dict[str, list[str]] = {
    "text-cut": [
        *_each('LEFT("abc",@)', COUNTS), *_each('RIGHT("abc",@)', COUNTS), *_each('MID("abc",@,2)', COUNTS), *_each('MID("abc",2,@)', COUNTS),
        *_each("LEFT(@,2)", TEXTS), *_each("RIGHT(@,2)", TEXTS), *_each("MID(@,2,2)", TEXTS), *_each("LEN(@)", TEXTS),
        *_each("LEFT(@)", WRONG), *_each("RIGHT(@)", WRONG), *_each("MID(@,1)", WRONG),
        *_split('''
        LEFT("abc") | RIGHT("abc") | LEFT("abc",) | RIGHT("abc",) | LEFT(,1) | LEFT(,) | MID("abc",,1) | MID("abc",1,)
        MID("abc",0,NA()) | MID("abc",-1,1/0) | MID("abc",1,-1) | MID("abc",4,1) | MID("abc",4,0) | MID("abc",32768,1) | MID("abc",1.9,1.9)
        LEN(D!U5) | LEN(F!W17) | LEN(LEFT(D!U5,40000)) | LEN(RIGHT(D!U5,32767)) | LEN(MID(D!U5,32767,9)) | LEN(F!W1) | LEN(F!W8) | LEN(F!W13)
        LEN(D!E1:E6) | LEFT("abc",D!D1:D6) | MID("abc",D!D1:D6,1) | LEFT(F!W14,3) | LEN(F!W14) | LEN(0.1+0.2) | LEN(D!A8&D!A8)''')],
    "text-pairs": [
        *(f"{g}{f}(F!W5,{n}){h}" for g, h in (("", ""), ("LEN(", ")")) for f in ("LEFT", "RIGHT") for n in range(1, 7)),
        *(f"{g}MID(F!W5,{n},{k}){h}" for g, h in (("", ""), ("LEN(", ")")) for n in range(1, 7) for k in (1, 2, 3)),
        *(f"LEN({f}(F!W{r},{n}))" for r in (7, 21, 22, 23, 24) for f in ("LEFT", "RIGHT") for n in (1, 2, 3, 4)), *(f"LEN(F!W{r})" for r in (7, 21, 22, 23, 24))],
    "text-find": [
        *(f'{f}({case})' for f in ("FIND", "SEARCH") for case in _split('''
        "b","abcb" | "B","abcb" | "b","abcb",3 | "b","abcb",4 | "b","abcb",5 | "b","abcb",0 | "b","abcb",-1 | "b","abcb",1.9 | "b","abcb",2.9
        "b","abcb",E!T1 | "","abc" | "","abc",3 | "","abc",4 | "","abc",5 | "","" | "a","" | "","",1 | "","",2 | "b","abcb",TRUE | "b","abcb","2"
        "b","abcb","x" | "b","abcb","" | "b","abcb", | "b","abcb",D!A2 | "b","abcb",NA() | NA(),1/0 | 1/0,NA() | "x","abc",NA() | "x",NA(),0
        2,1234 | 5,D!A10 | "R",TRUE | "r",TRUE | TRUE,"xTRUE" | D!A2,"abc" | "a",D!A2 | D!C1:C6,"103020" | "0",D!C1:C6 | "a?c","xabc" | "a?c","xa?c"
        "a*c","xabbc" | "*","abc" | "*","" | "?","" | "?","abc",3 | "*","abc",4 | "~?","a?c" | "~*","a*c" | "~~","a~c" | "~","a~c" | "~","abc"
        "a~","a~" | "~b","abc" | "b~","ab~" | "b*","abcb",3 | "?b","abcb",2 | "**b","abcb" | "a*","ba" | "*c","abc",2 | "é","É" | "e","é" | "É","aé"
        "b",F!W4 | "b",F!W5 | "b",F!W5,4 | "b",F!W5,5 | "''' + FACE + '''",F!W5 | "''' + FACE + '''",F!W5,3 | "?b",F!W5 | " ",F!W2 | "x",F!W7 | "e",F!W7
        "ß","STRASSE" | "ss",F!W9 | "x",D!U5,32767 | "xx",D!U5,32767 | "x",F!W17&"y" | "Y",F!W17&"y" | "b","abcb",32768 | "b","abcb",1E+10
        "?","abc",D!C:C | "o w",F!W3 | "O W",F!W3 | "ä","aÄ" | "x","abc",9 | "x","abc",-1 | "abc","abc" | "abcd","abc" | "c","abc",3 | "c","abc",4'''))],
    "text-change": [
        *(f"{f}({case})" for f in ("TRIM", "UPPER", "LOWER") for case in _split('''
        F!W1 | F!W2 | F!W3 | F!W4 | F!W6 | F!W7 | F!W8 | F!W9 | F!W10 | F!W11 | F!W12 | F!W13 | F!W16 | F!W18 | "aBc1" | "" | " " | 1/3 | TRUE | D!A2
        D!C1:C6 | D!E:E | 1/0 | D!E1:E6 | 1E+21''')), "LEN(TRIM(F!W2))", "LEN(TRIM(F!W8))", "LEN(UPPER(D!U5))",
        *(f"SUBSTITUTE({case})" for case in _split('''
        "aaa","a","b" | "aaa","a","b",1 | "aaa","a","b",3 | "aaa","a","b",4 | "aaa","a","b",0 | "aaa","a","b",-1 | "aaa","a","b",0.9 | "aaa","a","b",1.9
        "aaa","a","b",E!T1 | "aaa","a","b", | "aaa","a","b","" | "aaa","a","b","2" | "aaa","a","b",TRUE | "aaa","a","b",FALSE | "aaa","a","b",NA()
        "aaa","a","b",1E+10 | "aaa","aa","b" | "aaaa","aa","a" | "aaaa","aa","b",2 | "aaa","aa","b",2 | "aAa","a","b" | "aAa","A","b" | "abc","b","" | "abc","","x"
        "abc","","x",1 | "","a","b" | "","","b" | "abc",,"x" | "abc","b", | 12321,2,"-" | 1/3,3,"-" | TRUE,"R","-" | D!A2,"a","b" | D!C1:C6,0,"-" | D!E1:E6,"a","b"
        NA(),1/0,"b" | "a",1/0,NA() | "a","b",NA() | "abc","x",NA() | "abc","","x",0 | "abc","x","y",0 | "a~b*c","*","-" | "a*b","~*","-" | "éÉ","é","e"
        F!W5,"''' + FACE + '''","-" | F!W2," ","-" | F!W2,"\u00a0","-" | "a.b.c",".",",",2 | D!C:C,1,2''')),
        'LEN(SUBSTITUTE(D!U5,"x","yy"))', 'LEN(SUBSTITUTE(D!U5,"x","yy",1))', 'LEN(SUBSTITUTE(D!U5,"x",""))', 'LEN(SUBSTITUTE(F!W17,"x","yy",1))',
        *(f"REPLACE({case})" for case in _split('''
        "abcdef",2,3,"X" | "abcdef",1,0,"X" | "abcdef",7,1,"X" | "abcdef",9,1,"X" | "abcdef",0,1,"X" | "abcdef",-1,1,"X" | "abcdef",2,-1,"X" | "abcdef",2.9,1.9,"X"
        "abcdef",2,99,"X" | "abcdef",2,3,"" | "abcdef",2,3, | "abcdef",,3,"X" | "abcdef",2,,"X" | "abcdef","2",TRUE,5 | "abcdef","x",1,"X" | 12345,2,2,0 | TRUE,1,1,"X"
        D!A2,1,1,"X" | D!C1:C6,1,1,"X" | NA(),1/0,1,"X" | "abc",1/0,NA(),"X" | "abc",0,1,NA() | "abc",1,-1,NA() | F!W5,2,1,"X" | F!W5,2,2,"X" | F!W5,3,1,"X" | F!W5,3,2,"X"
        "abcdef",1E+10,1,"X" | "abcdef",1,1E+10,"X" | "abc",E!T1,1,"X"''')),
        "LEN(REPLACE(D!U5,1,0,\"y\"))", "LEN(REPLACE(D!U5,1,1,\"y\"))",
        *(f"REPT({case})" for case in _split('''
        "ab",3 | "ab",0 | "ab",0.9 | "ab",-0.5 | "ab",-1 | "ab",2.9 | "ab",E!T1 | "ab","2" | "ab","x" | "ab",TRUE | "ab", | ,3 | "",5 | "",1E+10 | "",40000 | "ab",D!A2
        1/3,2 | TRUE,2 | NA(),1/0 | 1/0,-1 | "a",NA() | D!C1:C6,2 | D!D1:D6,2 | D!A2,3 | "ab",1E+10 | "''' + FACE + '''",2 | "a",32768 | "ab",16384 | "",-1''')),
        'LEN(REPT("a",32767))', 'LEN(REPT("ab",16383))', "LEN(REPT(D!U5,1))",
        *(f"EXACT({case})" for case in _split('''
        "a","a" | "a","A" | "a","b" | "","" | D!A2,"" | D!A2,0 | D!A2,D!A3 | 1,"1" | 0.1+0.2,0.3 | 0.1+0.2,"0.3" | TRUE,"TRUE" | TRUE,1 | TRUE,"true" | NA(),1/0 | 1/0,NA()
        "a",NA() | "é","é" | "é",D!M4 | "e\u0301","é" | F!W2,"a b " | "a ","a" | D!C1:C6,10 | "ß","ss" | "²","2" | "Ω","Ω" | , | "a",'''))],
    "text-join": [
        *(f"{f}({case})" for f in ("CONCATENATE", "_xlfn.CONCAT") for case in _split('''
        "a","b" | "a" | 1/3,"x" | TRUE,1 | D!A2,"x" | D!A3,"x" | "a",,"b" | , | D!A2 | NA(),1/0 | 1/0,NA() | "a",D!A7 | D!C1:C6 | D!C1:C6,"x" | D!E1:E6 | D!C1:D2 | D!A1:A6 | D!A1:A8
        D!A1:A8,1/0 | 1/0,D!A1:A8 | D!U5,"x" | F!W17,"x" | F!W17,"xy" | D!C:C | D!C1:C6*1 | D!F1:F6 | D!H1:H4 | D!U1:V2 | 1E+21,-0 | D!A2:A2 | F!W6:W7 | F!W4,F!W5''')),
        *(f"_xlfn.TEXTJOIN({case})" for case in _split('''
        ",",TRUE,"a","","b" | ",",FALSE,"a","","b" | ",",TRUE,"a",,"b" | ",",FALSE,"a",,"b" | ",",1,"a","","b" | ",",0,"a","","b" | ",","TRUE","a","","b" | ",","x","a","b"
        ",","","a","","b" | ",",,"a","","b" | ",",D!A2,"a","","b" | ,TRUE,"a","b" | ,,"a","b" | "",TRUE,"a","b" | D!A2,TRUE,"a","b" | 1,TRUE,"a","b" | TRUE,TRUE,"a","b" | 1/3,TRUE,"a","b"
        ",",TRUE,D!C1:C6 | ",",TRUE,D!C1:D3 | ",",FALSE,D!E1:E6 | ",",TRUE,D!E1:E6 | ",",TRUE,D!A1:A6 | ",",FALSE,D!A1:A6 | ",",TRUE,D!A1:A8 | ",",TRUE,D!F1:F6
        D!E1:E2,TRUE,D!C1:C6 | D!E1:E6,TRUE,D!C1:C6 | D!E1:E6,FALSE,"a","b","c","d","e","f","g","h" | D!E1:E2,TRUE,"a","","b","c" | D!A1:A8,TRUE,"a","b" | D!C1:D2,TRUE,D!D1:D6
        ",",D!D1:D6,"a","b" | ",",NA(),1/0 | 1/0,NA(),"a" | ",",TRUE,1/0,NA() | ",",TRUE,D!A7,1/0 | NA(),"x","a" | ",","x",NA() | ",",TRUE,"" | ",",FALSE,"" | ",",TRUE,D!A2 | ",",FALSE,D!A2
        ",",FALSE,D!A2,D!A2 | ",",FALSE,D!C5:C8 | ",",TRUE,D!C5:C8 | ",",TRUE,D!C:C | ",",TRUE,D!D:D,D!C1 | ",",TRUE,F!W17 | ",",TRUE,F!W17,"" | ",",TRUE,F!W17,"x" | ",",FALSE,F!W17,""
        ",",TRUE,F!W17,"xx" | ",",TRUE,TRUE,FALSE,0.1+0.2 | "''' + FACE + '''",TRUE,1,2 | ", ",TRUE,IF(D!C1:C6>20,D!E1:E6,"") | ",",TRUE,D!C1:C6*1 | ",",TRUE,D!C1,D!C2:C3,"z"
        ",",TRUE,D!H1:H6 | ",",2,"a","","b" | ",",-1,"a","","b" | ",","1","a","","b" | ",","0","a","","b"'''))],
    "value": [
        *_each("VALUE(@)", '''5 | "5" | " 5 " | "-5" | "+5" | "5%" | "1e3" | "x" | " " | TRUE | "TRUE" | D!A2 | D!A3 | D!A4 | D!A5 | D!A6 | D!A7 | D!A10 | D!C1:C6 | D!C:C | 1/0 | NA() | 1/3
        1E+300 | "12345678901234567890" | "1E+400" | "- 5" | "5-" | "1.5" | "1,234" | "2026-01-05" | "12:30" | "½" | F!W19 | F!W20 | "$5" | "(5)" | "" '''),
        *_each("SQRT(@)", '''4 | 2 | 0 | -1 | -1E-300 | 1E-300 | 1.7E+307 | "4" | "x" | "" | TRUE | D!A2 | D!A3 | D!A5 | D!A7 | D!C1:C6 | D!C:C | 1/0 | 1E+15+1 | 0.1 | 3E-308 | -0
        3 | 5 | 7 | 10 | 0.01 | 0.5 | 123456.789 | 1/3 | 2/3 | 99999999999999 | 1.44 | 46027.5'''),
        *_each("SIGN(@)", '5 | -5 | 0 | -0 | 0.1+0.2-0.3 | (0.1+0.2-0.3) | 1E-300 | -1E-300 | "5" | "-5" | "x" | "" | TRUE | FALSE | D!A2 | D!A3 | D!A5 | D!A7 | D!C1:C6 | D!C:C | 1/0')],
    "rank": [
        *(f"RANK({case})" for case in _split('''
        20,D!C1:C6 | 20,D!C1:C6,0 | 20,D!C1:C6,1 | 20,D!C1:C6,2 | 20,D!C1:C6,-1 | 20,D!C1:C6,0.5 | 20,D!C1:C6,"1" | 20,D!C1:C6,"x" | 20,D!C1:C6,TRUE | 20,D!C1:C6,FALSE | 20,D!C1:C6,
        20,D!C1:C6,D!A2 | 20,D!C1:C6,NA() | 20,D!G1:G6 | 40,D!G1:G6 | 30,D!G1:G6 | 10,D!G1:G6 | 20,D!G1:G6,1 | 40,D!G1:G6,1 | 25,D!G1:G6 | 25,D!G1:G6,NA() | "20",D!C1:C6 | "x",D!C1:C6
        TRUE,F!Z1:Z11 | 1,F!Z1:Z11 | 1,F!Z1:Z11,1 | 9,F!Z1:Z11 | "9",F!Z1:Z11 | 2,F!Z1:Z11 | 0,F!Z1:Z11
        1,F!AA1:AA5 | 3,F!AA1:AA5 | 9,F!AA1:AA5 | NA(),F!AA1:AA5 | 1/0,D!A7 | 1,D!A7 | 5,D!A1 | 5,D!A2 | 0,D!A2 | 20,D!C:C | 60,D!C1:D6 | 3,D!C1:D6 | 3,D!C1:D6,1 | D!C1:C6,D!C1:C6 | D!C3,D!C1:C6
        0.3,F!AB1:AB5 | F!AB2,F!AB1:AB5 | 0.1+0.2,F!AB1:AB5 | 0.3,F!AB1:AB5,1 | F!AB2,F!AB1:AB5,1 | 0.2,F!AB1:AB5 | 0.3,F!AB2 | F!AB2,F!AB1 | 1,INDEX(D!C1:D6,0,2) | 0.3,E!C1:C11 | E!C3,E!C1:C11
        20,D!C1:C6,1/0 | 1/0,D!C1:C6,NA() | "x",D!C1:C6,NA() | "x",F!AA1:AA5 | 20,(D!C1:C3) | 1,D!E1:E6''')),
        *(f"RANK(F!Z{n},F!Z$1:Z$11{o})" for n in range(1, 12) for o in ("", ",1")),
        *(f"{f}({case})" for f in ("SMALL", "LARGE") for case in _split('''
        D!C1:C6,1 | D!C1:C6,6 | D!C1:C6,7 | D!C1:C6,0 | D!C1:C6,-1 | D!C1:C6,0.5 | D!C1:C6,1.1 | D!C1:C6,1.5 | D!C1:C6,1.9 | D!C1:C6,5.1 | D!C1:C6,6.1 | D!C1:C6,E!T1 | D!C1:C6,E!T8 | D!C1:C6,E!T10
        D!C1:C6,"2" | D!C1:C6,"x" | D!C1:C6,"" | D!C1:C6,TRUE | D!C1:C6,FALSE | D!C1:C6, | D!C1:C6,D!A2 | D!C1:C6,NA() | F!Z1:Z11,1 | F!Z1:Z11,2 | F!Z1:Z11,3 | F!Z1:Z11,7 | F!Z1:Z11,8 | F!AA1:AA5,1
        F!AA1:AA5,9 | F!AA1:AA5,1/0 | F!AA1:AA5,"x" | D!E1:E6,1 | D!A2,1 | D!A1,1 | D!A1,2 | D!A4,1 | D!A6,1 | D!A7,1 | 5,1 | "5",1 | TRUE,1 | "x",1 | 5,2 | D!C:C,2 | D!C:D,3 | D!C1:D6,3 | 1/0,NA()
        D!A7,1/0 | F!AB1:AB5,3 | F!AB1:AB5,4 | D!C1:C6,D!D1:D6 | D!C1:C6*1,2 | D!C1:C6,1E+10 | D!H4:H6,2''')),
        "SMALL(F!AB1:AB5,4)-0.3", "(SMALL(F!AB1:AB5,5)-0.3)*1E+20", "(SMALL(F!AB1:AB5,4)-0.3)*1E+20", "(LARGE(F!AB1:AB5,1)-0.3)*1E+20"],
}

DAYS = '0 | 0.5 | 1 | 7 | 59 | 60 | 61 | 46027 | 46027.99 | 46027.9999999 | 46027.999999 | -1 | -0.5 | 2958465 | 2958465.9 | 2958466 | "46027" | "x" | "" | TRUE | D!A2 | D!A3 | D!A5 | D!A7 | D!C1:C6 | D!C:C'
GROUPS["weekday"] = [
    *_each("WEEKDAY(@)", DAYS), *(f"WEEKDAY(46027,{t})" for t in (*range(-1, 19), 1.9, 2.1, 3.9, '"2"', '"x"', '""', "TRUE", "FALSE", "", "D!A2", "NA()", "E!T1", "D!D1:D6", "1E+10")),
    *(f"WEEKDAY({n},{t})" for t in (2, 3, 11, 12, 13, 14, 15, 16, 17) for n in (0, 1, 60, 46026, 46032)), "WEEKDAY(NA(),1/0)", "WEEKDAY(1/0,NA())", "WEEKDAY(-1,9)", "WEEKDAY(-1,NA())",
    'WEEKDAY("x",9)', 'WEEKDAY("x",NA())', "WEEKDAY(DATE(2026,1,5),2)", 'WEEKDAY("1/5/2026")', "WEEKDAY(D!A11)", "WEEKDAY(F!W20,2)"]
GROUPS["from-1904-weekday"] = GROUPS["weekday"]

WANTED = '30 | 10 | 20 | 25 | 15 | 5 | 99 | "b" | "B" | "a*" | "a~*" | "?" | "" | D!A2 | TRUE | FALSE | "20" | NA() | 1/0 | D!A7 | D!C1:C6 | "x"'
GROUPS["xlookup"] = [f"_xlfn.XLOOKUP({w},F!X1:X13,F!Y1:Y13,\"none\"{m})" for m in ("", ",0", ",-1", ",1", ",2") for w in _split(WANTED)] + [
    f"_xlfn.XLOOKUP({w},F!X1:X13,F!Y1:Y13,,{m},-1)" for m in ("0", "-1", "1", "2") for w in _split(WANTED)]
GROUPS["xlookup-orders"] = [
    f"_xlfn.XLOOKUP({w},{keys},D!D1:D6,\"none\",{m},{s})" for keys, wanted in (
        ("D!G1:G6", (5, 10, 15, 20, 30, 35, 40, 45)), ("E!F1:F6", (5, 20, 25, 40, 99)), ("E!G1:G6", (5, 15, 20, 25, 40, 50, 60)))
    for w in wanted for m in (0, -1, 1) for s in (1, -1, 2, -2)] + [
    f"_xlfn.XLOOKUP({w},E!L1:L4,D!D1:D4,\"none\",{m},{s})" for w in ('"cat"', '"Banana"', '"a"', '"z"', "5") for m in (0, -1, 1, 2) for s in (1, 2)]
GROUPS["xlookup-arguments"] = [
    *(f"_xlfn.XLOOKUP({case})" for case in _split('''
    20,D!C1:C6,D!D1:D6 | 99,D!C1:C6,D!D1:D6 | 99,D!C1:C6,D!D1:D6, | 99,D!C1:C6,D!D1:D6,"" | 99,D!C1:C6,D!D1:D6,D!A2 | 99,D!C1:C6,D!D1:D6,1/0 | 20,D!C1:C6,D!D1:D6,1/0 | 99,D!C1:C6,D!D1:D6,D!C1
    99,D!C1:C6,D!D1:D6,D!C1:C6 | 20,D!C1:C6,D!D1:D5 | 20,D!C1:C6,D!D1:D7 | 20,D!C1:C6,D!D1 | 99,D!C1:C6,D!D1:D5 | 20,D!C1:C6,D!D1:E6 | 20,D!C1:D6,D!D1:D6 | 20,D!C1:D6,D!C1:D6
    20,D!C1:C6,D!A8:F8 | 10,D!C1:D1,D!C2:D2 | 1,D!C1:D1,D!C2:D2 | 1,D!C1:D1,D!C1:D6 | 10,D!C1,D!D1 | 10,D!C1,D!D1:F1 | 10,10,5 | 9,10,5,"no" | "a","A","y" | 10,D!C1,5 | 10,10,D!D1 | 1/0,1/0,NA() | 20,NA(),1/0
    20,D!C1:C6,1/0 | 99,D!C1:C6,1/0 | 99,D!C1:C6,1/0,"no" | 20,D!C1:C6,D!A2:A7 | 10,D!C1:C6,D!A2:A7 | 60,D!C1:C6,D!A2:A7 | 30,D!C1:C6,D!A2:A7 | 20,D!C1:C6,D!D1:D6,,3 | 20,D!C1:C6,D!D1:D6,,-2 | 20,D!C1:C6,D!D1:D6,,0.5
    20,D!C1:C6,D!D1:D6,,1.9 | 25,D!C1:C6,D!D1:D6,,1.9 | 25,D!C1:C6,D!D1:D6,,-0.5 | 25,D!C1:C6,D!D1:D6,,-1.5 | 25,D!C1:C6,D!D1:D6,,"1" | 25,D!C1:C6,D!D1:D6,,"x" | 25,D!C1:C6,D!D1:D6,,TRUE | 25,D!C1:C6,D!D1:D6,,"" | 25,D!C1:C6,D!D1:D6,,D!A2
    20,D!C1:C6,D!D1:D6,,,0 | 20,D!C1:C6,D!D1:D6,,,3 | 20,D!C1:C6,D!D1:D6,,,-3 | 20,D!C1:C6,D!D1:D6,,,1.9 | 20,D!C1:C6,D!D1:D6,,,-1.9 | 20,D!C1:C6,D!D1:D6,,, | 20,D!C1:C6,D!D1:D6,,,"x" | 20,D!C1:C6,D!D1:D6,,,TRUE | 20,D!C1:C6,D!D1:D6,,,NA()
    99,D!C1:C6,D!D1:D6,"no",3 | 99,D!C1:C6,D!D1:D6,"no",NA() | 99,D!C1:C6,D!D1:D6,1/0,NA() | 20,D!C1:C6,D!D1:D6,"no",2,2 | "a*",D!E1:E6,D!D1:D6,"no",2,2 | "a*",D!E1:E6,D!D1:D6,"no",2,-2 | "a*",D!E1:E6,D!D1:D6,"no",2,-1
    "app?",D!E1:E6,D!D1:D6 | "app?",D!E1:E6,D!D1:D6,,2 | "app~?",D!E1:E6,D!D1:D6,,2 | "app~?",D!E1:E6,D!D1:D6 | 20,D!C:C,D!D:D | 99,D!C:C,D!D:D,"no" | D!A2,D!C:C,D!D:D,"no" | D!A2,D!C1:C9,D!D1:D9,"no" | "",D!C1:C9,D!D1:D9,"no"
    0,D!C1:C9,D!D1:D9,"no" | "",D!E1:E6,D!D1:D6,"no" | D!A3,D!E1:E6,D!D1:D6,"no" | D!A2,D!E1:E6,D!D1:D6,"no",0,-1 | 0.3,E!C1:C11,E!B1:B11 | 0.3,E!C1:C11,E!B1:B11,,0,-1 | E!C2,E!C1:C11,E!B1:B11 | E!C6,E!C1:C11,E!B1:B11
    0.3,E!C2,1,"no" | 0.3,E!C2,1,"no",-1 | 0.3,E!C2,1,"no",1 | "é",D!M1:M49,D!M1:M49,"no" | "E",D!M1:M49,D!M1:M49,"no" | "ss",D!M1:M49,D!M1:M49,"no" | "ab-",D!L1:L23,D!L1:L23,"no" | "coop",D!L1:L23,D!L1:L23,"no" | "zz",D!L1:L23,D!L1:L23,"no"
    "zz",D!L1:L23,D!L1:L23,"no",-1 | "aa",D!L1:L23,D!L1:L23,"no",1 | E!O1,E!O1:O3,E!P1:P3,"no" | E!O2,E!O1:O3,E!P1:P3,"no" | D!U5,D!U1:U5,D!V1:V5,"no" | 1,D!U1:U5,D!V1:V5 | 1,F!AA1:AA5,F!Z1:Z5 | 9,F!AA1:AA5,F!Z1:Z5,"no" | 9,F!AA1:AA5,F!Z1:Z5,"no",-1
    20,D!C1:C6*1,D!D1:D6 | 20,D!C1:C6,D!D1:D6*2 | TRUE,D!A1:A6,D!C1:C6 | 1,D!A1:A6,D!C1:C6,"no" | "TRUE",D!A1:A6,D!C1:C6,"no" | 7,D!A1:A6,D!C1:C6,"no" | "7",D!A1:A6,D!C1:C6,"no" | "ABC",D!A1:A8,D!C1:C8 | 10,D!C1:C6,D!C1:D6 | 10,D!C1:C6,D!C1:C6
    ,D!C1:C6,D!D1:D6,"no" | ,F!X1:X13,F!Y1:Y13,"no" | D!C1:C6,D!C1:C6,D!D1:D6 | D!C2,D!C1:C6,D!D1:D6''')),
    "SUM(D!D1:_xlfn.XLOOKUP(20,D!C1:C6,D!D1:D6))", "SUM(_xlfn.XLOOKUP(10,D!C1:C6,D!C1:D6))", "ROW(_xlfn.XLOOKUP(20,D!C1:C6,D!D1:D6))", "ISBLANK(_xlfn.XLOOKUP(10,D!C1:C6,D!A2:A7))",
    'ROW(_xlfn.XLOOKUP(99,D!C1:C6,D!D1:D6,D!C5))', "COUNTA(_xlfn.XLOOKUP(10,D!C1:C6,D!A2:A7))", 'SUM(_xlfn.XLOOKUP(10,D!C1:D1,D!C1:D6))', "_xlfn.XLOOKUP(10,D!C1:C6,D!A2:A7)&\"x\"",
    "OFFSET(_xlfn.XLOOKUP(20,D!C1:C6,D!D1:D6),1,0)", "SUM(_xlfn.XLOOKUP(99,D!C1:C6,D!D1:D6,D!C1:C3))", "SUMIF(_xlfn.XLOOKUP(10,D!C1:D1,D!C1:D6),\">20\")"]
GROUPS["common-arrays"] = [f"SUMPRODUCT({case})" for case in _split('''
    LEN(D!E1:E6) | --(LEFT(D!E1:E6)="a") | --(LEFT(D!E1:E6,D!D1:D6)="ap") | --(RIGHT(D!E1:E6,1)="e") | --(MID(D!E1:E6,2,1)="p") | --MID("12345",D!D1:D5,1) | --MID("12345",ROW(D!A1:A5),1) | LEN(TRIM(F!W1:W3))
    --(UPPER(D!E1:E6)="APPLE") | --EXACT(D!E1:E6,"apple") | --EXACT(D!E1:E6,D!E1:E6) | LEN(D!E1:E6)-LEN(SUBSTITUTE(D!E1:E6,"p","")) | --ISNUMBER(SEARCH("APP",D!E1:E6)) | --ISNUMBER(FIND("a",D!E1:E6))
    --ISNUMBER(SEARCH(D!E1:E3,"apple pie")) | --ISNUMBER(FIND("a",D!E1:E6,D!D1:D6)) | LEN(REPT("a",D!D1:D6)) | LEN(REPT(D!E1:E6,2)) | LEN(REPLACE(D!E1:E6,1,2,"")) | --(CONCATENATE(D!E1:E6,D!D1:D6)="apple1") | LEN(_xlfn.CONCAT(D!E1:E6))
    LEN(_xlfn.CONCAT(D!E1:E6,D!D1:D6)) | LEN(_xlfn.CONCAT(D!E1:E6&"x")) | LEN(_xlfn.TEXTJOIN(",",TRUE,D!E1:E6)) | LEN(_xlfn.TEXTJOIN(",",TRUE,D!E1:E6&"")) | LEN(_xlfn.TEXTJOIN(",",FALSE,LEFT(D!E1:E6,1))) | LEN(_xlfn.TEXTJOIN(D!E1:E2&"",TRUE,D!D1:D6))
    VALUE(D!C1:C6) | VALUE(D!C1:C6&"") | --ISERROR(VALUE(D!E1:E6)) | SQRT(D!C1:C6) | SIGN(D!C1:C6-30) | --(WEEKDAY(D!C1:C6)=1) | --(WEEKDAY(D!C1:C6,2)>5) | WEEKDAY(46027,D!D1:D3) | --(WEEKDAY(D!C1:C6+46000)=1) | --ISERROR(WEEKDAY(D!C1:C6))
    --(TEXT(D!C1:C6,"0")="20") | --(TEXT(D!C1:C6*1,"0.0")="20.0") | --(TEXT(D!C1:C6+46000,"mmm")="Dec") | LEN(TEXT(5,D!E1:E3)) | RANK(D!C1:C6,D!C1:C6) | RANK(D!C1:C6*1,D!C1:C6) | RANK(20,D!C1:C6,D!D1:D2-1) | 1/RANK(D!G1:G6,D!G1:G6)
    SMALL(D!C1:C6,D!D1:D3) | LARGE(D!C1:C6,D!D1:D3*1) | LARGE(D!C1:C6,ROW(D!A1:A3)) | LARGE(D!C1:C6*(D!D1:D6>3),1) | SMALL(D!C1:C6*2,2) | LARGE((D!E1:E6="apple")*D!C1:C6,D!D1:D2) | SMALL(D!C1:C6,D!D1:D6),D!D1:D6 | LARGE(D!C1:C6,D!D1:D300)
    _xlfn.XLOOKUP(D!C1:C3,D!C1:C6,D!D1:D6) | _xlfn.XLOOKUP(D!C1:C3*1,D!C1:C6,D!D1:D6) | _xlfn.XLOOKUP(20,D!C1:C6*1,D!D1:D6) | _xlfn.XLOOKUP(20,D!C1:C6,D!D1:D6*2) | _xlfn.XLOOKUP(10,D!C1:C6,D!C1:D6) | _xlfn.XLOOKUP(D!D1:D3,D!C1:C6,D!D1:D6,0)
    _xlfn.XLOOKUP(1,(D!C1:C6=20)*(D!D1:D6=3),D!C1:C6) | _xlfn.XLOOKUP(10,D!C1:D1,D!C1:D6),D!D1:D6 | _xlfn.XLOOKUP(D!C1:C3,D!C1:C6,D!D1:D6,0,D!D1:D3-1) | _xlfn.XLOOKUP(99,D!C1:C6,D!D1:D6,D!D1:D6) | --(_xlfn.XLOOKUP(D!C1:C6,D!C1:C6,D!E1:E6)="apple")
    MAX(LEN(D!E1:E6)) | MAX(LEN(D!E1:E6)*1) | MAX(SQRT(D!C1:C6)) | --ISNA(LEFT(D!E1:E3,D!D1:D2)) | --ISNA(RANK(D!C1:C3,D!C1:C6,D!D1:D2)) | --ISNA(SMALL(D!C1:C6,D!D1:D2)*D!C1:C3) | SUM(LEN(D!E1:E6)) | SUM(LARGE(D!C1:C6,D!D1:D2))''')] + _split('''
    SUM(LARGE(D!C1:C6,D!D1:D6)) | MAX(LEN(D!E1:E6)) | SUM(INDEX(LEN(D!E1:E6),0)) | INDEX(LEFT(D!E1:E6,2),4) | MATCH("ap",INDEX(LEFT(D!E1:E6,2),0),0) | SUM(INDEX(LARGE(D!C1:C6,D!D1:D2),0)) | SUM(INDEX(_xlfn.XLOOKUP(D!C1:C2,D!C1:C6,D!D1:D6),0))
    _xlfn.XLOOKUP(1,INDEX((D!C1:C6=20)*(D!D1:D6=3),0),D!C1:C6) | _xlfn.XLOOKUP(1,(D!C1:C6=20)*(D!D1:D6=3),D!C1:C6) | _xlfn.XLOOKUP(D!C2&"3",D!C1:C6&D!D1:D6,D!D1:D6) | _xlfn.TEXTJOIN(",",TRUE,INDEX(LEFT(D!E1:E6,1),0)) | LARGE(INDEX(D!C1:C6*1,0),2)''')

#: The values and codes of ``TEXT``: every code with every number, others with a few.
NUMBERS = ("0", "1", "-1", "2.5", "-2.5", "0.5", "0.125", "0.005", "-0.004", "1234.5", "-1234.5", "1234567.891", "0.0001234", "12345678901234", "1E+20", "46027.75", "1/3")
CODES = ("General", "0", "0.00", "#,##0", "#,##0.00", "0%", "0.0%", "0.00E+00", "##0.0E+0", "# ?/?", "0.0,,", "#,##0,", '$#,##0.00_);($#,##0.00)', "[Red]0;[Blue]-0", "[>=100]0;0.0", '0;-0;"zero";"text:"@', "@",
         "000.00", "#.##", '"x"0"y"', "0.00;-0.00;0", "\\$0.00", "d-mmm-yy", "yyyy-mm-dd hh:mm", "h:mm AM/PM", "[h]:mm:ss", "mm:ss.0", "General;-General", "00000", "#")
MOMENTS = ("0", "0.5", "1", "59.99", "60", "61", "46027", "46027.999999", "46081.0423611", "2958465.5", "2958466", "-1", "-0.25")
DATE_CODES = ("mmm", "mmmm", "mmmmm", "mmm yyyy", "mmmm d, yyyy", "dddd", "ddd", "yyyy-mm-dd", "dd/mm/yyyy", "m/d/yyyy", "yy", "yyyymmdd", "q", "h:mm", "hh:mm", "hh:mm:ss", "s", "[mm]", "[ss]", "d", "m", "MM", "YYYY-MM", "mmm-yy",
              "hh:mm:ss.000", "h AM/PM", "h A/P", "yyyy\\-mm", 'd "de" mmmm', "ss.00", "dddd, mmmm dd, yyyy", "m/d/yy h:mm", "hhmm", "e", "b", "aaa", "ddddd")
GROUPS["text-codes"] = ["TEXT({},\"{}\")".format(n, c.replace('"', '""')) for c in CODES for n in NUMBERS]
GROUPS["text-dates"] = ["TEXT({},\"{}\")".format(n, c.replace('"', '""')) for c in DATE_CODES for n in MOMENTS]
GROUPS["from-1904-text-dates"] = [c for c in GROUPS["text-dates"] if any(c.endswith(f'"{e}")') for e in ("m/d/yyyy", "dddd", "[mm]", "hh:mm:ss"))]
OTHER_CODES = '"0.00" | "@" | "General" | "" | D!A2 | D!A3 | "0;-0;""zero"";""text:""@" | """[""@""]""" | "mmm" | ";;;" | "#" | "@@" | "0;0;0"'
GROUPS["text-others"] = [
    *_each("TEXT(@,^)", '"abc" | "" | "5" | "1.5" | "10%" | "2026-01-05" | TRUE | FALSE | D!A2 | D!A3 | D!A4 | D!A5 | D!A6 | D!A7 | D!C1:C6 | 1/0', OTHER_CODES),
    *_each("TEXT(@,\"0\")", '"1,234" | "$5" | " 5 " | "-5" | "1e3" | "x5" | F!W19 | F!W20 | 0.5 | 1.5 | 2.5 | -0.5 | -0.4 | 1E+15 | 123456789012345678 | 1E+100 | 0.1+0.2 | 1.005*100')]
GROUPS["text-marks"] = [
    *_each("TEXT(5,@)", '''0 | 1 | 0.5 | TRUE | NA() | 1/0 | D!A7 | D!C1:C6 | "0.0.0" | "x" | "abc" | "n" | "0 units" | "0 ""units""" | "0x" | "\\x0" | "0-0" | "(0)" | "0/0" | "-0" | "+0" | "0 0" | "0:0" | "$0" | "€0" | "£0"
    "0*x" | "*x0" | "_x0" | "0_x" | "0;" | ";0" | "0;;" | ";" | ";;" | "0;0;0;0;0" | "[0" | "[Red" | "[Foo]0" | "[$€-413]0" | "[$-409]0" | "[$$]0" | "[$EUR] 0" | "[<1]0;[>3]""big"";""mid""" | "[=5]""five"";0" | "[<>5]0.0;0" | "[>=abc]0"
    "0""" | """" | "0\\" | "_" | "*" | "\\" | "0,0" | "0,0.0" | ",0" | "0." | ".0" | "." | "," | "%" | "0%%" | "%0" | "E+0" | "0E0" | "0E+" | "0.0E+00" | "0e+0" | "#,#" | "?" | "??" | "?.??" | "# ?/4" | "# ?/?0" | "0/4" | "[Color10]0" | "[DBNum1]0"
    "[Black]0" | "General ""x""" | "general" | "GENERAL" | "Generalx" | "x General" | "0 General" | "Standard" | "TRUE" | "yes" | "@0" | "0@" | "!0" | "&0" | "^0" | "~0" | "{0}" | "<0>" | "=0" | "'0" | "0'" | "0`" | "k0" | "0k" | "0 kg" | "0 m" | "0h" | "0 C" | "0K" | "0M"'''),
    'TEXT(NA(),1/0)', 'TEXT(1/0,NA())', 'TEXT(1/0,"zzz")', 'LEN(TEXT(1,REPT("0",255)))', 'LEN(TEXT(1,REPT("0",256)))', 'LEN(TEXT(D!U5,"@"))', 'TEXT(1234.5,"0,0.00")', 'TEXT(1234567,"#,##0.0,")', 'TEXT(0.05,"#.#%")', 'TEXT(0,"#.#")', 'TEXT(0,"#,###")',
    'TEXT(1234,"0-00-0")', 'TEXT(5551234,"000-0000")', 'TEXT(-1234.5,"#,##0;(#,##0)")', 'TEXT(-0.001,"0.00")', 'TEXT(-0.001,"0.00;(0.00)")', 'TEXT(1.5,"0 ""h"" 0")', 'TEXT(46027,"d")&"th"', 'TEXT(F!W14,"mmm d")', 'TEXT(D!C1:C60,"0")', 'TEXT(-5,"@")', 'TEXT(-5,"0;0")',
    'TEXT(1E-10,"General")', 'TEXT(123456789012,"General")', 'TEXT(1234567890.123,"General")', 'TEXT(1E+15,"General")', 'TEXT(-1/3,"General")', 'TEXT(0.00001234,"General")', 'TEXT(1E+20,"@")', 'TEXT(1/3,"@")', 'TEXT(12345678901.5,"@")']
#: What the groups above left open: counts near a whole number or past 31 bits, one cell looked in, dates with other marks.
GROUPS["common-edges"] = [
    *_each("MID(\"abcdef\",@)", '1,E!T1 | 1,E!T8 | 1,E!T9 | E!T1,1 | E!T8,1 | 0.9,1 | 2,99999 | 2,1000000 | 2,2147483647 | 2,2147483648 | 2,3000000000 | 99999,1 | 2147483647,1 | 2147483648,1 | 1,-0.5'),
    *_each("REPLACE(\"abcdef\",@,\"X\")", '1,E!T1 | 1,E!T8 | E!T8,1 | 0.9,1 | 2,1000000 | 2,2147483647 | 2,2147483648 | 1000000,1 | 2147483647,1 | 2147483648,1 | 1,-0.5'),
    *_each("@(\"c\",\"abcabc\",^)", "FIND | SEARCH", "E!T1 | E!T8 | E!T9 | 0.9 | 1E+10 | 2147483648 | 6 | 7"),
    *_each("SUBSTITUTE(\"aaaa\",\"a\",\"b\",@)", "E!T1 | E!T8 | E!T9 | 2147483647 | 2147483648 | D!A6 | D!A2 | D!C1:C6"),
    *_each("REPT(\"ab\",@)", "E!T8 | E!T10"), *_each("REPT(\"\",@)", "2147483647 | 2147483648 | 100000"),
    *_each("LEFT(\"abcdef\",@)", "E!T1 | E!T9 | -1E-10"), *_each("RIGHT(\"abcdef\",@)", "E!T1 | E!T9 | -1E-10 | 1E+10"),
    *_each("WEEKDAY(46027,@)", "1.99999999999999 | 0.99999999999999 | 17.5"),
    *_each("@(D!C1:C6,^)", "SMALL | LARGE", "1.00000000000001 | 0.99999999999999 | 6.00000000000001 | 5.99999999999999"),
    *_each("SUM(_xlfn.XLOOKUP(10,D!C1,@))", "D!D1:F1 | D!D1:D6 | D!C1:D2"),
    *_each("_xlfn.XLOOKUP(D!A2,D!C1:C6,D!D1:D6,\"no\",@)", "-1 | 1 | 2"), '_xlfn.XLOOKUP(D!A2,D!C1:C9,D!D1:D9,"no",0,-1)', 'ROW(_xlfn.XLOOKUP(D!A2,D!C1:C9,D!D1:D9,"no",0,-1))',
    'ROW(_xlfn.XLOOKUP(D!A2,D!C1:C9,D!D1:D9,"no"))', 'ROW(_xlfn.XLOOKUP(D!A2,D!C:C,D!D:D,"no",0,-1))', '_xlfn.XLOOKUP(20,D!C1:C6,D!D1:D6,"no",9,NA())', '_xlfn.XLOOKUP(20,D!C1:C6,D!D1:D6,"no",NA(),9)',
    '_xlfn.XLOOKUP(20,D!C1:D6,D!D1:D6,"no",9)', '_xlfn.XLOOKUP(20,D!C1:D6,D!D1:D6,"no",NA())', '_xlfn.XLOOKUP(20,D!C1:C6,1/0,"no",NA())',
    *_each("TEXT(46027.5,@)", '''"dd.mm.yyyy" | "d.m.yyyy" | "d.m.yy" | "dd-mm-yyyy" | "dd mmm yyyy" | "d mmmm yyyy" | "mmmm yyyy" | "mm/dd/yyyy" | "mm/yyyy" | "yyyy/mm/dd" | "ddd d mmm" | "yyyy""W""" | "yyyy-mm-ddThh:mm" | "yyyy-mm-dd hh:mm:ss" | "hh""h""mm" | "h.mm"
    "d/m/yyyy h:mm" | "mmm-yyyy" | "mmm d, yyyy" | "dddd d mmmm yyyy" | "hh:mm AM/PM" | "h:mm:ss AM/PM" | "[hh]:mm" | "[h]:mm" | "[m]" | "[s]" | "yyyy_)" | "(yyyy)" | "yyyy;@" | "[Red]yyyy" | "m""/""yy" | "mm" | "dd" | "yyyy" | "ss" | "h" | "hh" | "DD/MM/YYYY" | "Mmm" | "yyy" | "y"'''),
    *_each("TEXT(1234.567,@)", '''"#,##0.0" | "#,##0.000" | "0.0" | "0.000" | "0.0000" | "€ #,##0.00" | "€#,##0" | "$#,##0.00" | "£#,##0" | "#,##0 €" | "#,##0.00 ""EUR""" | "0.0,""k""" | "0.0,,""M""" | "+0.0;-0.0;0" | "+0%;-0%;0%" | "#,##0;-#,##0;-" | "0.##" | "#,##0.##" | "0,000" | "0000000000"
    "# ??/??" | "# ?/8" | "0.00E+0" | "#,##0_);(#,##0);""-""" | "#,##0.00;[Red]-#,##0.00" | "[>=1000]#,##0,""K"";0" | "00-00-00" | "(000) 000-0000" | "0.00%" | "#%" | "0 %" | "0.0 ""x""" | "@ ""x""" | """Q""0" | "0""."""'''),
]

# -- lane fx-f13b: LOOKUP and the other functions of dates and times --------------------------------------------------------------

LOOKED = {
    "D!C1:C6,D!D1:D6": "5 | 10 | 20 | 35 | 45 | 60 | 99", "D!G1:G6,D!D1:D6": "5 | 10 | 15 | 20 | 25 | 30 | 40 | 45", "E!F1:F7,E!B1:B7": "5 | 20 | 25 | 40 | 99",
    "E!G1:G7,E!B1:B7": "5 | 15 | 20 | 40 | 60", "E!H1:H13,E!B1:B13": "0 | 1 | 4 | 7 | 9.5 | 12 | 13 | 20", "E!I1:I13,E!B1:B13": "0 | 1 | 4 | 5 | 6 | 9 | 10",
    "E!J1:J11,E!B1:B11": '5 | 10 | 25 | 50 | 99 | "a" | "k" | "n" | "zz" | TRUE | FALSE', "E!E1:E12,E!B1:B12": '"a" | "B" | "bb" | "c" | "A" | "" | "z" | 1 | "b*" | "?"',
    "F!X1:X13,F!Y1:Y13": '30 | 20 | 99 | "b" | "a*" | TRUE | D!A2 | ""', "D!E1:E6,D!D1:D6": '"apple" | "app" | "b" | "zz" | "" | D!A2', "F!AA1:AA5,F!Z1:Z5": "0 | 1 | 2 | 3 | 9",
    "E!C1:C11,E!B1:B11": "0.3 | E!C2 | 0.2 | 1"}
GROUPS["lookup-vector"] = [f"LOOKUP({w},{pair})" for pair, wanted in LOOKED.items() for w in _split(wanted)] + [
    f"LOOKUP({w},{pair.split(',')[0]})" for pair, wanted in LOOKED.items() for w in _split(wanted)[::3]]
GROUPS["lookup-forms"] = [
    *(f"LOOKUP({case})" for case in _split("""
    20,D!C1:D6 | 45,D!C1:D6 | 5,D!C1:D6 | 20,D!C1:E6 | 2,D!C1:D1 | 10,D!C1:D2 | 10,D!C1:E2 | 1,D!D1:E2 | 3,D!C1:H2 | 10,D!C1:H1 | 3,D!D1:G4 | 3,D!D1:G3 | 3,D!D1:H4 | 3,D!D1:I4 | 1,D!A1:D8 | 5,D!A1:H1 | 20,D!G1:G1
    99,D!G1:G6,D!D1:D5 | 30,D!G1:G6,D!D1:D5 | 40,D!G1:G6,D!D1:D3 | 40,D!G1:G6,D!D1 | 10,D!G1:G6,D!D1 | 30,D!G1:G6,D!A1:F1 | 30,D!G1:G6,D!A2:F2 | 40,D!G1:G6,D!D1:E6 | 30,D!G1:G6,D!D1:E6 | 30,D!G1:G6,D!D1:I2 | 30,D!G1:G6,D!D3:D8 | 40,D!G1:G6,D!D3:D8
    1,D!D1:D2,D!C1:C6 | 2,D!C1:D1,D!C1:C2 | 10,D!A1:C1,D!C1:C3 | 30,D!G1:H6,D!D1:D6 | 30,D!C1:G6,D!D1:D6 | 40,D!G1:G6,D!XFD1 | 30,D!G1:G6,D!C1048576 | 10,D!G1:G6,D!C1048576 | 30,D!G1:G6,E!A14:A19 | 20,D!G1:G6,D!A5:A10
    20,D!G1:G6,D!A1:A6 | 10,D!G1:G6,D!A2:A7 | 20,D!G:G,D!D:D | 99,D!G:G,D!D:D | 99,D!G:G | 99,D!C:D | "zz",D!E:E,D!D:D | "zz",D!E:E | 1E+300,D!A:A | "zzz",D!A:A | TRUE,D!A:A | 9.99E+307,F!X:X | 9.99E+307,E!J1:J11 | "zzz",E!J1:J11 | 9.99E+307,F!AA1:AA5 | 9.99E+307,F!Z1:Z11
    D!A2,D!C1:C6,D!D1:D6 | ,D!C1:C6,D!D1:D6 | ,D!C1:C6 | "20",D!G1:G6,D!D1:D6 | TRUE,D!G1:G6,D!D1:D6 | "x",D!G1:G6,D!D1:D6 | 20,5 | 20,20 | 20,25 | 20,20,7 | 20,5,7 | 5,20,7 | "a","A" | "a","A","y" | 20,D!C1,5 | 5,5,D!D1:D6 | 20,20,D!A2 | 5,"5" | 5,D!A2 | 0,D!A2
    1/0,D!C1:C6 | NA(),D!C1:C6,1/0 | 1/0,NA(),D!D1:D6 | 20,NA(),1/0 | 20,1/0 | 20,D!G1:G6,1/0 | 5,D!G1:G6,1/0 | 20,D!A7 | 20,D!A7,D!D1 | D!A7,D!G1:G6 | D!C1:C6,D!G1:G6,D!D1:D6 | D!G2,D!G1:G6, | 20,,D!D1:D6 | 20, | 20,D!G1:G6*1,D!D1:D6
    2,1/(D!E1:E6="apple"),D!D1:D6 | 2,1/(D!E1:E6="banana"),D!D1:D6 | 2,1/(D!E1:E6="zz"),D!D1:D6 | 2,1/(D!E1:E6<>""),D!E1:E6 | 2,1/(D!E1:E6="apple")/(D!D1:D6<2),D!D1:D6 | 2,1/((D!E1:E6="apple")*(D!D1:D6<2)),D!C1:C6 | 1,0/(D!C1:C6>20),D!D1:D6 | 0,0/(D!C1:C6>20),D!D1:D6
    1,1/(D!C1:C6>20),D!D1:D6 | 0.5,1/(D!C1:C6>20),D!D1:D6 | 2,1/(D!E:E="apple"),D!D:D | 2,1/(D!E:E<>""),D!E:E | 2,1/(D!E1:E6="apple") | 2,1/(D!E1:E6="apple"),D!D1:D6*10 | 2,1/(D!C1:G1>1),D!C1:G1 | 2,1/(D!E1:E6="apple"),D!D1:D4 | 2,1/(D!E1:E6="apple"),D!D1 | 2,1/(D!E1:E6="banana"),D!A1:A6
    9.99E+307,--MID("ab12",3,D!D1:D2) | 9.99E+307,--LEFT("12ab",ROW(D!A1:A4)) | 9.99E+307,SEARCH(D!E1:E2,"an apple"),D!D1:D2 | 9.99E+307,SEARCH(D!E1:E4,"an apple"),D!E1:E4 | 2^15,SEARCH(D!E1:E4,"an apple"),D!D1:D4 | 9.99E+307,FIND({"a","b"},"ab") | 2,{1,2,3},{"a","b","c"} | 2.5,{1,2,3},{"a","b","c"}
    0,{1,2,3},{"a","b","c"} | 2,{1,"a";2,"b"} | 2,{1,2,3;"a","b","c"} | 85,{0,"F";60,"D";70,"C";80,"B";90,"A"} | D!U5,D!E1:E6 | "app?",D!E1:E6,D!D1:D6 | "app~?",D!E1:E6,D!D1:D6 | "ab",D!L1:L23 | "é",D!M1:M49 | "zz",D!L1:L23 | 0.3,E!C2 | 0.3,F!AB1:AB5 | E!C6,E!C1:C2
    20,D!G1:G6,F!AA1:AA6 | 30,D!G1:G6,F!AA1:AA6 | 10,D!G1:G6,D!E5:E10 | 1,D!D1:D6,D!E5:E10""")),
    "ISBLANK(LOOKUP(10,D!G1:G6,D!A2:A7))", 'LOOKUP(10,D!G1:G6,D!A2:A7)&"x"', "ISTEXT(LOOKUP(20,D!G1:G6,D!A2:A7))", "COUNT(LOOKUP(10,D!G1:G6,D!A2:A7))",
    "SUMPRODUCT(LOOKUP(D!G1:G6,D!G1:G6,D!D1:D6))", "SUMPRODUCT(LOOKUP(D!C1:C6*1,D!G1:G6,D!D1:D6))", "SUMPRODUCT(LOOKUP(D!D1:D6*10,D!G1:G6,D!D1:D6))", "SUMPRODUCT(LOOKUP(D!D1:D6*10,D!G1:G6))", "SUMPRODUCT(LOOKUP(20,D!G1:G6*1,D!D1:D6))",
    "SUMPRODUCT(LOOKUP(20,D!G1:G6,D!D1:D6*2))", "SUMPRODUCT(LOOKUP(D!C1:C6,D!G1:G6,D!D1:D6)*D!D1:D6)", "SUMPRODUCT(LOOKUP(D!C1:C6,{0,20,40},{1,2,3}))", "SUMPRODUCT(LOOKUP(D!C1:C6,{0,1;20,2;40,3}))", "SUM(LOOKUP(D!C1:C6*1,D!G1:G6,D!D1:D6))",
    "SUM(INDEX(LOOKUP(D!C1:C6*1,D!G1:G6,D!D1:D6),0))", "SUMPRODUCT(--(LOOKUP(D!E1:E4,D!E1:E4)=D!E1:E4))", "SUMPRODUCT(LOOKUP(D!D1:D2,D!D1:E6))"]

#: The first and last days of years, whose week is next year's or last year's.
TURNS = (1, 2, 366, 367, 368, 731, 732, 36525, 36526, 36527, 38352, 38353, 38718, 42369, 42370, 43830, 43831, 44196, 44197, 44561, 44562, 44926, 44927, 45291, 45292, 45657, 45658, 46022, 46023, 46026, 46027, 46387, 46388, 401404, 2958458, 2958465)
WEEK_KINDS = (1, 2, 11, 12, 13, 14, 15, 16, 17, 21)


def _arguments(form: str, values: str) -> list[str]:
    """As :func:`_each`, an argument left out among the values."""
    return [form.replace("@", v.strip()) for v in values.split("|")]


KINDS = '-1 | 0 | 3 | 4 | 9 | 10 | 18 | 20 | 22 | 1.9 | 2.1 | 21.9 | "2" | "x" | "" | TRUE | FALSE |  | D!A2 | D!A3 | NA() | D!C1:C6 | D!D1 | 1E+10 | -0.5 | E!T1'
GROUPS["weeknum"] = [*_each("WEEKNUM(@)", DAYS), *_each("_xlfn.ISOWEEKNUM(@)", DAYS), *_arguments("WEEKNUM(46027,@)", KINDS), *(f"WEEKNUM({n},{k})" for n in TURNS for k in WEEK_KINDS), *(f"_xlfn.ISOWEEKNUM({n})" for n in TURNS)]
GROUPS["from-1904-weeknum"] = [c for c in GROUPS["weeknum"] if not c.endswith(tuple(f",{k})" for k in WEEK_KINDS[2:9]))]
GROUPS["weeknum-more"] = _split("""
    WEEKNUM(NA(),1/0) | WEEKNUM(1/0,NA()) | WEEKNUM(-1,9) | WEEKNUM("x",9) | WEEKNUM(-1,NA()) | WEEKNUM(,1) | WEEKNUM("2026-01-05") | WEEKNUM("1/5/2026") | WEEKNUM(D!A11) | WEEKNUM(F!W20,2) | WEEKNUM(46027,) | ISOWEEKNUM(46027) | _xlfn.ISOWEEKNUM(D!A11)
    SUMPRODUCT(WEEKNUM(D!C1:C6)) | SUMPRODUCT(WEEKNUM(D!C1:C6*1)) | SUMPRODUCT(WEEKNUM(D!C1:C6*1,2)) | SUMPRODUCT(WEEKNUM(46027,D!D1:D2)) | SUMPRODUCT(WEEKNUM(46027,D!D1:D2*1)) | SUMPRODUCT(_xlfn.ISOWEEKNUM(D!C1:C6)) | SUMPRODUCT(_xlfn.ISOWEEKNUM(D!C1:C6*1)) | SUMPRODUCT(--(_xlfn.ISOWEEKNUM(D!C1:C6)=2))""")

#: Spans whose months are short, whose days pass one another, or that hold a leap day.
SPANS = _split("""46027,46400 | 46027,46027 | 46027,46028 | 46400,46027 | 46053,46081 | 46053,46082 | 46053,46083 | 46053,46112 | 46052,46082 | 46051,46082 | 46050,46082 | 45322,45351 | 45322,45352 | 45321,45352 | 45320,45352 | 45322,45353
    45351,45716 | 45351,45717 | 45351,45716.9 | 45350,45716 | 45351,46812 | 45292,45657 | 45292,45658 | 45292,46022 | 45657,45658 | 45657,46023 | 45716,46081 | 45716,45747 | 45747,45777 | 45747,45778 | 45808,45838 | 45808,45839 | 45838,45869 | 45900,45930 | 45930,45961
    45976,46006 | 46006,46081 | 46014,46097 | 46022,46081 | 46022,46082 | 46022,46112 | 36526,46027 | 32874,46027 | 21916,46027 | 1,46027 | 0,46027 | 59,61 | 59,60 | 60,61 | 60,425 | 31,60 | 31,61 | 0,1 | 0,31 | 0,59 | 0,0 | 1,366 | 1,367 | 366,731 | 2958465,2958465 | 1,2958465
    43889,45350 | 43890,45351 | 43890,45350 | 43891,45352 | 43831,45292 | 43466,43830 | 43496,43524 | 43524,43555 | 45337,45348 | 45348,45369 | 45366,45383""")
GROUPS["datedif"] = [f'DATEDIF({s},"{u}")' for s in SPANS for u in ("y", "m", "d", "md", "ym", "yd")]
GROUPS["from-1904-datedif"] = GROUPS["datedif"]
DAY_ARGUMENTS = '46027.9 | 46027.9999999 | -1 | -0.5 | 0.5 | 2958466 | 2958465.9 | "46027" | "x" | "" | "2026-01-05" | TRUE | D!A2 | D!A3 | D!A5 | D!A7 | D!A11 | D!C1:C6 | D!C1 | D!C:C |  | 1/0'
SPAN_FORMS = {"DATEDIF": ',"d"', "YEARFRAC": "", "NETWORKDAYS": ""}
ERRORS = 'NA(),1/0 | 1/0,NA() | "x",NA() | NA(),"x" | -1,NA() | -1,"x" | "x",-1 | D!A7,1/0 | D!C1:C6,1/0 | 1/0,D!C1:C6 | TRUE,1/0'
GROUPS["span-arguments"] = [
    *(c for name, last in SPAN_FORMS.items() for form in (f"{name}(@,46400{last})", f"{name}(46000,@{last})") for c in _arguments(form, DAY_ARGUMENTS)), *_arguments("WORKDAY(@,3)", DAY_ARGUMENTS), *_arguments("WORKDAY(46027,@)", DAY_ARGUMENTS),
    *(f"{name}({e}{last})" for name, last in {**SPAN_FORMS, "WORKDAY": ""}.items() for e in _split(ERRORS)),
    *_arguments("DATEDIF(46027,46400,@)", '"Y" | "Md" | "YD" | "x" | "" | "dm" | "yy" | " y" | "y " | "mm" | 1 | TRUE | D!A2 | D!A3 |  | NA() | D!E1:E6 | "D"'),
    *_split("""DATEDIF(46400,46027,"x") | DATEDIF(46400,46027,NA()) | DATEDIF("x",46027,"x") | DATEDIF(-1,46027,"x") | DATEDIF(1/0,46027,"x") | DATEDIF(46027.9,46028.1,"d") | DATEDIF(46027.9,46027.1,"d") | DATEDIF(46027.1,46027.9,"d") | DATEDIF(,46027,"d") | DATEDIF(46027,D!C1048576,"d")
    SUMPRODUCT(DATEDIF(D!C1:C6,46027,"d")) | SUMPRODUCT(DATEDIF(D!C1:C6*1,46027,"m")) | SUMPRODUCT(DATEDIF(1,D!C1:C6,"d")) | SUMPRODUCT(LEN(DATEDIF(46027,46400,{"y","m","d"})))
    SUMPRODUCT(YEARFRAC(D!C1:C6,46027)) | SUMPRODUCT(YEARFRAC(D!C1:C6*1,46027)) | SUMPRODUCT(YEARFRAC(D!C1:C6*1,46027,1)) | SUMPRODUCT(YEARFRAC(46027,46400,D!D1:D4*1)) | SUMPRODUCT(YEARFRAC(46027,46400,D!D1:D4)) | SUMPRODUCT(NETWORKDAYS(D!C1:C6,46027)) | SUMPRODUCT(NETWORKDAYS(D!C1:C6*1,46027))
    SUMPRODUCT(NETWORKDAYS(D!C1:C6*1,46027,F!AK1:AK3)) | SUMPRODUCT(WORKDAY(D!C1:C6,3)) | SUMPRODUCT(WORKDAY(D!C1:C6*1,3)) | SUMPRODUCT(WORKDAY(46027,D!D1:D6)) | SUMPRODUCT(WORKDAY(46027,D!D1:D6*1)) | SUMPRODUCT(WORKDAY(46027,D!D1:D6*1,F!AK1:AK3))""")]
GROUPS["yearfrac"] = [f"YEARFRAC({s},{b})" for s in SPANS for b in range(5)]
GROUPS["from-1904-yearfrac"] = GROUPS["yearfrac"][::2]
GROUPS["yearfrac-more"] = [
    *_arguments("YEARFRAC(46027,46400,@)", '-1 | 5 | 0.9 | 1.9 | 4.9 | -0.5 | "1" | "x" | "" | TRUE | FALSE |  | D!A2 | D!A3 | D!A7 | D!C1:C6 | D!D1:D6 | D!D2 | NA() | 1E+10 | E!T1'),
    *_split('YEARFRAC(46027,46400) | YEARFRAC(46400,46027) | YEARFRAC(46027,46400,9) | YEARFRAC("x",46400,9) | YEARFRAC(-1,46400,9) | YEARFRAC(-1,46400,NA()) | YEARFRAC(46027,46027,9) | YEARFRAC(46027,46027) | YEARFRAC(46027.2,46400.9,1) | YEARFRAC(1/0,1,NA()) | YEARFRAC("x",1/0,NA())'),
    *(f"YEARFRAC({b},{a},{k})" for a, b in ((45351, 45716), (45322, 45352), (45716, 46081), (45292, 46022), (43890, 45350)) for k in range(5)),
    *(f"YEARFRAC({a},{b},1)" for a in (36526, 36584, 36585, 36586, 36891, 36892, 43889, 43890, 43891, 44196, 45291, 45351) for b in (36892, 36950, 37315, 38046, 44255, 44256, 45291, 45350, 45351, 45352, 45716, 45717, 46027, 47542) if b > a)]

LENGTHS = (0, 1, 2, 3, 4, 5, 6, 7, 8, 13, 14, 30, 365, 1000)
OFF = _split("""F!AC1:AC6 | F!AC1:AC3 | F!AD1:AD3 | F!AE1:AE2 | F!AF1:AF2 | F!AG1:AG2 | F!AH1:AH2 | F!AI1:AI3 | F!AJ1:AJ2 | F!AK1:AK3 | F!AC1:AD3 | F!AC3 | F!AD2 | F!AK:AK | 46029 | 46029.7 | {46029,46030} | {46029;46030} | {46029,"x"} | {46029,TRUE} | {"46029",46030}
    "46029" | "2026-01-07" | "x" | "" | TRUE | -1 | 2958466 | 1/0 | F!AK1:AK3*1 | F!AC1:AC6*1 | F!AF1:AF2*1""")
GROUPS["networkdays"] = [
    *(f"NETWORKDAYS({s},{s + n})" for s in range(46024, 46031) for n in LENGTHS), *(f"NETWORKDAYS({s + n},{s})" for s in range(46024, 46031) for n in (1, 2, 3, 6, 9)), *(f"NETWORKDAYS({a},{b})" for a in (0, 1, 2, 7, 8) for b in (0, 1, 6, 7, 8, 59, 60, 61, 62)),
    *(f"NETWORKDAYS({s},{o})" for s in ("46027,46038", "46038,46027", "46026,46029") for o in OFF),
    *_split('NETWORKDAYS(1,2958465) | NETWORKDAYS(46027.9,46028.1) | NETWORKDAYS(46027,46058,) | NETWORKDAYS(46030,46031,F!AC1:AC6) | NETWORKDAYS(1/0,46031,F!AG1:AG2) | NETWORKDAYS("x",46031,1/0) | NETWORKDAYS(-1,46031,1/0) | NETWORKDAYS(-1,46031,"x")')]
GROUPS["workday"] = [
    *(f"WORKDAY({s},{n})" for s in range(46024, 46031) for n in (*LENGTHS, *(-n for n in LENGTHS[1:]))), *(f"WORKDAY({a},{n})" for a in (0, 1, 2, 7, 8, 59, 60, 61) for n in (-6, -5, -1, 0, 1, 5, 43, 44)),
    *(f"WORKDAY({s},{o})" for s in ("46027,1", "46027,3", "46038,-7", "46033,0", "46029,0", "46026,2") for o in OFF),
    *_split("""WORKDAY(46027,1.9) | WORKDAY(46027,-1.9) | WORKDAY(46027,-0.5) | WORKDAY(46027.9,1) | WORKDAY(46027,E!T1) | WORKDAY(2958465,1) | WORKDAY(2958464,1) | WORKDAY(2958465,0) | WORKDAY(46027,2100000) | WORKDAY(46027,-33000) | WORKDAY(46027,-32000) | WORKDAY(46027,1E+10)
    WORKDAY(46027,3,) | WORKDAY(1/0,1,F!AG1:AG2) | WORKDAY("x",1,1/0) | WORKDAY(-1,1,1/0) | WORKDAY(-1,1,"x")""")]
GROUPS["from-1904-workdays"] = [*GROUPS["networkdays"][:90:2], *GROUPS["workday"][:130:3], *_split("NETWORKDAYS(44565,44576,F!AK1:AK3) | WORKDAY(44565,3,44567) | WORKDAY(0,1) | WORKDAY(1,-1) | WORKDAY(2957003,1) | NETWORKDAYS(0,7)")]

#: Moments about a half second, a minute, an hour and a day.
CLOCKS = _split("""0 | 0.5 | 0.25 | 0.999988426 | 0.99998842 | 0.999994 | 0.9999943 | 0.999995 | 0.999999 | 0.9999999 | 1 | 1.75 | 46027.5 | 46027.999994 | 46027.999995 | 46027.999999 | 0.041666 | 0.0416666 | 0.04166666 | 0.041666666666 | 1/24 | 2/24 | 7/24 | 23/24 | 1/1440 | 59/1440 | 1/86400 | 0.4/86400
    0.49/86400 | 0.5/86400 | 0.51/86400 | 0.6/86400 | 59.4/86400 | 59.5/86400 | 59.6/86400 | 3599.4/86400 | 3599.5/86400 | 3599.6/86400 | 1.5/86400 | 2.5/86400 | 12345.5/86400 | 46027+0.5/86400 | 46027+59.5/86400 | 46027+1.5/86400 | 46027+3599.4999/86400 | 46027+3599.5/86400 | 46027+7/24 | 46027+12345.5/86400
    -0.1 | -1 | -1E-10 | 2958465.9 | 2958465.999999 | 2958466 | "0.5" | "12:30" | "1:30 PM" | "x" | "" | "2026-01-05 10:30" | TRUE | D!A2 | D!A3 | D!A5 | D!A7 | D!A10 | D!A11 | D!C1:C6 | D!C:C | 1/0 | E!A50 | 0.1+0.2 | 0.7 | 0.3 | 0.52153935185185185""")
GROUPS["clock"] = [f"{f}({c})" for f in ("HOUR", "MINUTE", "SECOND") for c in CLOCKS] + [f"SUMPRODUCT({f}({c}))" for f in ("HOUR", "MINUTE", "SECOND") for c in ("D!C1:C6/7", "E!C1:C11")]
GROUPS["from-1904-clock"] = GROUPS["clock"]
GROUPS["time"] = [
    *(f"TIME({h},{m},{s})" for h in (0, 1, 7, 12, 23, 24, 25) for m in (0, 1, 30, 59, 60, 90) for s in (0, 1, 15, 59, 60, 3601)), *(f"TIME({c})" for c in _split("""
    -1,0,0 | 1,-1,0 | 1,-60,0 | 1,-61,0 | 1,0,-1 | 0,0,-1 | 0,1,-61 | 1,0,-3600 | -1,60,0 | -1,61,0 | 24,0,-1 | 32767,0,0 | 32768,0,0 | 0,32767,0 | 0,32768,0 | 0,0,32767 | 0,0,32768 | 0,0,86400 | -32768,0,0 | 1,-32768,0 | 1E+10,0,0 | 0,1E+10,0 | 0,0,1E+10 | 32767,32767,32767
    1.9,0,0 | 0,1.9,0 | 0,0,1.9 | -0.5,0,0 | 1,-0.5,0 | 1,-1.5,0 | 1,0,-0.5 | E!T1,0,0 | 0,E!T1,0 | 0,0,E!T8 | "1",TRUE,D!A2 | "x",0,0 | 0,"x",0 | "",0,0 | ,30, | , , | D!A3,0,0 | "1:30",0,0 | NA(),1/0,0 | 1/0,NA(),0 | 0,NA(),1/0 | "x",NA(),0 | -1,NA(),0 | -1,"x",0 | D!C1:C6,0,0 | D!D1:D6,0,0 | 0,0,D!D1:D6 | D!C:C,0,0""")),
    *_split("SUMPRODUCT(TIME(D!D1:D6,0,0)) | SUMPRODUCT(TIME(D!D1:D6,D!C1:C6,0)) | SUMPRODUCT(TIME(0,0,D!C1:C6*1)) | TIME(12,30,61)*86400 | TIME(7,0,0)-7/24 | (TIME(7,0,0)-7/24)*1E+20 | TIME(23,59,59)*86400")]
GROUPS["datevalue"] = [
    *_each("DATEVALUE(@)", '''"2026-01-05" | "2026/01/05" | "2026-1-5" | " 2026-01-05 " | "2026-01-05 10:30" | "2026-01-05 10:30:15" | "2026-02-30" | "2026-13-01" | "2024-02-29" | "1900-02-29" | "1900-01-01" | "1899-12-31" | "9999-12-31" | "10000-01-01" | "soon" | "" | " " | "x5" | "5" | "46027" | "5%" | "1e3" | "-5"
    "1/5/2026" | "31/12/2026" | "Jan 5, 2026" | "10:30" | "2026-01" | "2026-01-05x" | "TRUE" | 46027 | 5 | 1.5 | TRUE | D!A2 | D!A3 | D!A4 | D!A5 | D!A6 | D!A7 | D!A11 | F!W20 | F!W14 | E!A22 | E!A23 | D!A1:A14 | D!C1:C6 | D!E1:E6 | D!C:C | 1/0 | 1/0&"x" | TEXT(46027,"yyyy-mm-dd") | TEXT(46027,"yyyy/mm/dd") | YEAR(46027)&"-1-5"
    2026&"-"&D!D1&"-"&D!C1 | LEFT("2026-01-05T10:30",10) | "2026-01-05T10:30" | "1904-01-01" | "1903-12-31" | "1904-01-02" | "$5" | "a/b/c" | "½" | "2026-01-05 25:00"'''),
    *_split("""SUMPRODUCT(DATEVALUE(D!D1:D6&"")) | SUMPRODUCT(DATEVALUE("2026-01-"&D!D1:D6)) | SUMPRODUCT(DATEVALUE(E!A23:A23)) | SUMPRODUCT(--ISERROR(DATEVALUE(D!E1:E4)))""")]
GROUPS["from-1904-datevalue"] = GROUPS["datevalue"]

#: What the groups above left open: spans from and to a leap day and others anywhere, kinds of week, half seconds, errors among days off.
FROM, TO = (44926, 44941, 44985, 44986, 45306, 45350, 45351, 45352), (45350, 45351, 45352, 45716, 45717, 45718, 46022, 46036, 46082, 46447, 46811, 46812, 46813)
ANYWHERE = [(n * 7919 % 41000 + 1, n * 7919 % 41000 + 1 + n * n * 13 % 6000) for n in range(1, 61)]
GROUPS["spans-anywhere"] = [
    *(f'DATEDIF({a},{b},"{u}")' for a in FROM for b in TO if b > a for u in ("md", "yd")), *(f'DATEDIF({a},{b},"{u}")' for a, b in ANYWHERE for u in ("m", "md", "yd")), *(f"YEARFRAC({a},{b},{k})" for a, b in ANYWHERE for k in (0, 1, 4)),
    *(f"YEARFRAC({a},{b},1)" for a, b in ((1, 800), (1, 400), (60, 426), (61, 426), (60, 800), (366, 367), (367, 800), (1, 60), (1, 61)))]
GROUPS["from-1904-spans-anywhere"] = GROUPS["spans-anywhere"][1::3]
GROUPS["dates-more"] = [
    *(f"WEEKNUM({n},{k})" for n in (46026, 46389, 46025, 46392) for k in ("22", "23", "31", "100", "1E+10", "-0.5", "-0.1", "0.5", "0.9", "1.5", "2.5", "2.9", "10.5", "20.9", "21.9", "17.9", "1", "2", "21", "E!T10", "1.99999999999999", "0.99999999999999")), *(f"WEEKNUM(0,{k})" for k in WEEK_KINDS),
    *(f"SECOND({d}+{s}.5/86400)" for d in (0, 1, 365, 46027) for s in (0, 1, 2, 3, 4, 7, 10, 29, 30, 58, 59, 60, 61, 1234, 3599, 3600, 43199, 43200, 86398, 86399)), *(f"MINUTE({d}+{s}.5/86400)" for d in (0, 1, 46027) for s in (59, 119, 3599, 43199, 86399)),
    *(f"HOUR({d}+{s}.5/86400)" for d in (0, 1, 46027) for s in (3599, 7199, 43199, 86399)), *(f"SECOND({s}/86400)" for s in range(0, 86400, 1237)),
    *(f"{f}({a},{o})" for f, a in (("NETWORKDAYS", "46027,46038"), ("WORKDAY", "46027,3")) for o in ('{-1,"x"}', '{"x",-1}', "{-1,TRUE}", "{TRUE,-1}", "F!AG1:AJ2", "F!AI1:AJ2", "INDEX(F!AK1:AK3*1,0)", "INDEX(F!AC1:AC6*1,0)", "F!AK1:AK3*1", "(F!AK1:AK3)")),
    *_split("""SUMPRODUCT(NETWORKDAYS(46027,46038,F!AK1:AK3*1)) | SUMPRODUCT(WORKDAY(46027,3,F!AK1:AK3*1)) | SUMPRODUCT(NETWORKDAYS(46027,46038,F!AK1:AK3)) | SUMPRODUCT(NETWORKDAYS(D!D1:D2+46026,46038,F!AK1:AK3*1)) | WORKDAY(46027,NA(),1/0) | NETWORKDAYS(46027,NA(),1/0) | NETWORKDAYS(46027,-1,1/0) | WORKDAY(-1,0) | WORKDAY(2958466,0)
    WORKDAY(46027,0,NA()) | WORKDAY(46027,0.5,NA()) | WORKDAY(46027,-32000,F!AK1:AK3) | WORKDAY(46027,2.99999999999999) | WORKDAY(46027,"3") | WORKDAY(46027,"-3") | TIME(600,-32768,0) | TIME(600,-32769,0) | TIME(600,0,-32768) | TIME(600,0,-32769) | TIME(-9,1000,0) | TIME(32767.9,0,0) | TIME(0,0,32767.9)
    TIME(1,2.9999999,0) | YEARFRAC(46027,46400,2.99999999999999) | YEARFRAC(46027,46400,0.99999999999999) | WEEKDAY(46027,2.99999999999999) | DATEDIF(46027.9999999,46028,"d") | DATEDIF(46026.99999999999,46028,"d") | WEEKNUM(46025.99999999999) | _xlfn.ISOWEEKNUM(46026.99999999999) | _xlfn.ISOWEEKNUM(46026.9999999) | WEEKNUM(46025.9999999)
    YEARFRAC(46026.99999999999,46400) | NETWORKDAYS(46026.99999999999,46027) | WORKDAY(46026.99999999999,1) | WORKDAY(2958465.99999999,0)"""),
    *(f"LOOKUP({case})" for case in _split("""30,D!G1:G6,5 | 10,D!G1:G6,5 | 30,D!G1:G6,{1,2,3,4,5,6} | 30,D!G1:G6,{1;2;3;4;5;6} | 30,D!G1:G6,{1,2} | 30,D!G1:G6,{1;2} | 30,D!G1:G6,{1,2;3,4;5,6;7,8} | 10,D!G1:G6,{1,2;3,4} | 30,D!G1:G6,D!D1:D3*1 | 40,D!G1:G6,D!XFD1048570:XFD1048572 | 40,D!G1:G6,D!D1048574:D1048576
    2,1/(D!E:E<>"zz"),D!D:D | 2,1/(D!E:E=""),D!D:D | 2,1/(D!E:E<>"zz") | 2,1/(D!C:C>20) | 2,1/(D!C:C>20),D!D:D | 9.99E+307,D!C:C*1 | 9.99E+307,D!C:C*1,D!D:D | -1,D!C:C*1,D!D:D | 15,D!G:G*1 | 2,1/(D!1:1=10),D!1:1 | 2,1/(D!E1:E60="apple"),D!D1:D60 | 2,1/(D!E1:E60<>""),D!E1:E60 | "zzz",D!E:E&"" | "zzz",D!E:E&"x",D!D:D""")),
    'MATCH(2,INDEX(1/(D!E:E="apple"),0))', 'MATCH(2,INDEX(1/(D!E:E="apple"),0),1)', 'MATCH(2,INDEX(1/(D!E:E=""),0))', "MATCH(9.99E+307,INDEX(D!C:C*1,0))"]
