#!/usr/bin/env python3
"""What Excel calculates in small made-up workbooks where a formula needs the workbook (lane
fx-f2a, fx-f8, fx-f9): other sheets, defined names, tables, shared formulas, dates from 1904.

    caffeinate -d -i -u python crates/ooxml-oracle/excel/probes/calculated_probe.py [book ...]

writes crates/ooxml-oracle/excel/observations/calculated-excel.json: each book's ``parts`` as
given to Excel and ``values``, what Excel saved for each formula cell, ``[type, value]``.
"""

from __future__ import annotations

import io
import json
import re
import sys
import textwrap
import zipfile
from pathlib import Path
from xml.etree import ElementTree
from xml.sax.saxutils import escape, quoteattr

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from formulas_probe import HEAD, MAIN, OFFICE, PACKAGE, _cell  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "calculated-excel.json"
STOCK = {"A1": "Item", "B1": "Qty", "C1": "Price", "A2": "Lamp", "B2": 3, "C2": 12.5, "A3": "Rug", "B3": 5, "C3": 80,
         "A4": "Vase", "B4": 0, "C4": 7.25, "A5": "Mat", "C5": 4}
TABLE = {"A1": "Item", "B1": "Qty", "C1": "Unit #'x]", "D1": "Total", "A2": "Lamp", "B2": 3, "C2": 12.5,
         "A3": "Rug", "B3": 5, "C3": 80, "A4": "Vase", "B4": 1, "C4": 7.25, "A5": "Sum", "D5": "=SUM(D2:D4)"}

SALES = [("T", "A1:D5", "Sales", ["Item", "Qty", "Unit #'x]", "Total"], 1)]


#: The quantity of the formula's own row, as a file says it.
OWN = "=Sales[[#This Row],[Qty]]"
#: A table of one row whose columns' names need more than a word; each column its place.
ODD_NAMES = ["Net, gross", "a b", "x:y", "@ home", "it's", "Q1", "Ünit", "#no"]
ODD = [("T", "A1:H2", "Odd", ODD_NAMES, 0)]
ODD_CELLS = {f"{chr(65 + n)}{row}": value for n, name in enumerate(ODD_NAMES) for row, value in ((1, (name,)), (2, 2 ** n))}


def column(letter: str, formulas: str) -> dict[str, str]:
    lines = [f.strip() for f in formulas.strip().splitlines()]
    return {f"{letter}{n}": "=" + f for n, f in enumerate(lines, 1)}


def texts(letter: str, listed: str, function: str = "COUNTA") -> dict[str, str]:
    """INDIRECT of each text, a line each, its spaces before the first word's column kept."""
    lines = textwrap.dedent(listed.strip("\n")).splitlines()
    return {f"{letter}{n}": f'={function}(INDIRECT("{line}"))' for n, line in enumerate(lines, 1)}


def shared(group: int, ref: str, first: str, formula: str, *others: str) -> dict[str, tuple]:
    return {first: (group, ref, formula), **{o: (group, None, None) for o in others}}


#: Each book: its sheets' cells, defined names (name, sheet or None, formula), tables (sheet, ref,
#: name, columns, totals) and whether its dates count from 1904.
BOOKS: dict[str, dict] = {
    "sheets": {"sheets": {
        "R": column("A", """
            Stock!B2*Stock!C2
            stock!b2+STOCK!$B$3
            'Q3 ''new'' x'!A1&"/"&'Q3 ''new'' x'!A2
            SUM(Stock!B:B)
            SUM(Stock!2:3)
            COUNT(Stock!A1:Z99)
            COUNTA(Stock!A1:C5)
            Stock!B5
            Stock!B5&"x"
            IF(Stock!B5="","empty","full")
            Stock!Z99+1
            AVERAGE(Stock!$B$2:B5)
            Stock!B1:B12
            MAX(Stock!C5:B2)
            Total!A1"""),
        "Stock": STOCK, "Q3 'new' x": {"A1": "x", "A2": 7}, "Total": {"A1": "=R!A1+R!A2", "A2": "=SUM(R!A1:A2,A1)"}}},
    "names": {"sheets": {
        "R": column("A", """
            Rate*100
            rate+Stock!Rate
            SUM(Quantities)
            Quantities
            Quantities*2
            SUM(Column)
            COUNTA(Row)
            Tax*100
            Turnover
            Beside
            Stock!Quantities
            SUM(Two)
            Gone
            Cell&"!"
            SUM(Stock!Local)"""), "Stock": {**STOCK, "E1": 0.5, "F1": "=Rate*2", "F2": "=Local"},
        "Other": {"A1": 0.25, "A2": "=Rate"}},
        "names": [("Rate", None, "Stock!$E$1"), ("Rate", "Stock", "Other!$A$1"), ("Quantities", None, "Stock!$B$2:$B$5"),
                  ("Column", None, "Stock!$B:$B"), ("Row", None, "Stock!$1:$1"), ("Tax", None, "0.21"),
                  ("Turnover", None, "SUM(Stock!$B$2:$B$4)"), ("Beside", None, "Stock!B1"),
                  ("Two", None, "Stock!$B$2,Stock!$B$3"), ("Gone", None, "#REF!"), ("Cell", None, "Stock!$A$2"),
                  ("Local", "Stock", "Stock!$C$2")]},
    "tables": {"sheets": {
        "T": {**TABLE, **{f"D{n}": "=Sales[[#This Row],[Qty]]*Sales[[#This Row],[Unit '#''x']]]" for n in (2, 3, 4)},
              "F3": "=Sales[[#This Row],[Qty]]", "F7": "=Sales[[#This Row],[Qty]]", "F4": "=Sales[Qty]"},
        "R": column("A", """
            SUM(Sales[Qty])
            SUM(Sales[qty])
            COUNTA(Sales)
            COUNTA(Sales[#Data])
            COUNTA(Sales[#All])
            COUNTA(Sales[#Headers])
            Sales[[#Headers],[Total]]
            Sales[[#Totals],[Total]]
            SUM(Sales[[Qty]:[Total]])
            SUM(Sales[[#All],[Qty]])
            SUM(Sales[[#Data],[#Totals],[Total]])
            COUNTA(Sales[[#Headers],[#Data],[Item]:[Qty]])
            SUM(Sales[Unit '#''x']])
            SUM(sales[#Totals])
            Sales[Qty]""")}, "tables": SALES},
    "shared": {"sheets": {"R": {
        **{f"A{n}": n * 1.5 for n in range(1, 7)}, **{f"B{n}": n * n for n in range(1, 7)},
        **shared(0, "C1:C6", "C1", "A1*$B$1+B2", "C2", "C3", "C4", "C5", "C6"),
        **shared(1, "D1:F2", "D1", "$A1+B$1&\"-\"&SUM($B$1:B1)", "E1", "F1", "D2", "E2", "F2"),
        **shared(2, "G4:G6", "G4", "IF(G3>0,G3+1,A4)", "G5", "G6")}, "Stock": STOCK}},
    # references a formula works out, and names whose formula does (lane fx-f8)
    "references": {"sheets": {
        "R": column("A", """
            SUM(Dyn)
            Dyn
            Dyn*1
            Dyn
            ROWS(Dyn)
            COUNTIF(Dyn,">0")
            SUMIF(Dyn,">0",Prices)
            SUMPRODUCT(Dyn*Prices)
            SUMPRODUCT(Dyn,Prices)
            VLOOKUP(5,Whole,2,0)
            MATCH(5,Dyn,0)
            INDEX(Dyn,2)
            SUM(OFFSET(Dyn,1,0))
            SUM(Dyn:Stock!C2)
            SUM(Prices)
            SUM(Upto)
            SUM(ByText)
            SUM(Nested)
            Picked
            Picked&"x"
            ByRow
            ByRow
            OwnText
            SUM(Moves)
            Moves
            SUM(Broken)
            IFERROR(SUM(Off),"off")
            SUM(Many)
            Tax*100
            tax&Word
            Yes
            Total
            SUM(Twice)
            Bad
            INDIRECT("Dyn")
            SUM(INDIRECT("Dyn"))
            INDIRECT("Rate")
            INDIRECT("rate")
            INDIRECT("Rate ")
            INDIRECT(" Rate")
            INDIRECT("Stock!Rate")
            INDIRECT("Stock!Local")
            INDIRECT("R!Rate")
            INDIRECT("'Stock'!Rate")
            INDIRECT("Local")
            SUM(INDIRECT("Quantities"))
            INDIRECT("Tax")
            INDIRECT("Beside")
            INDIRECT("Two")
            INDIRECT("Gone")
            INDIRECT("Nowhere")
            INDIRECT("Rate",FALSE)
            INDIRECT("Stock!Rate",FALSE)
            INDIRECT("Whole2")
            SUM(INDIRECT("Rate"):Stock!C5)
            OFFSET(Rate,1,-3)
            OFFSET(Quantities,1,0,1,1)
            INDIRECT("'Q3 ''new'' x'!A2")
            INDIRECT("'Q3 'new' x'!A2")
            INDIRECT("Q3 'new' x!A2")
            INDIRECT("My sheet!A1")
            INDIRECT("'My sheet'!A1")
            INDIRECT("'my SHEET'!A1")
            INDIRECT("2026!A1")
            INDIRECT("'2026'!A1")
            INDIRECT("A-b!A1")
            INDIRECT("'A-b'!A1")
            INDIRECT("Été!A1")
            INDIRECT("éTÉ!A1")
            INDIRECT("AB1!A1")
            INDIRECT("'AB1'!A1")
            INDIRECT("R2C2!A1")
            INDIRECT("x.y!A1")
            INDIRECT(Stock!A2&"!A1")
            INDIRECT(Stock!G1)
            INDIRECT(Stock!G2)
            SUM(INDIRECT(Stock!G3))
            SUM(INDIRECT(Stock!G3):Stock!B5)"""),
        "Stock": {**STOCK, "E1": 0.5, "G1": "Stock!B2", "G2": "B2", "G3": "=\"Stock!B2:B\"&4",
                  "F1": "=INDIRECT(\"B2\")", "F2": "=INDIRECT(\"Rate\")", "F3": "=INDIRECT(\"R!Rate\")", "F4": "=OwnText",
                  "F5": "=SUM(Dyn)"},
        "Other": {"A1": 0.25, "B2": 9}, "Q3 'new' x": {"A1": "x", "A2": 7}, "My sheet": {"A1": 11}, "2026": {"A1": 12},
        "A-b": {"A1": 13}, "Été": {"A1": 14}, "AB1": {"A1": 15}, "R2C2": {"A1": 16}, "x.y": {"A1": 17}, "Lamp": {"A1": 18}},
        "names": [("Dyn", None, "OFFSET(Stock!$B$2,0,0,COUNT(Stock!$B:$B),1)"), ("Prices", None, "INDEX(Stock!$B$2:$C$4,0,2)"),
                  ("Upto", None, "Stock!$B$2:INDEX(Stock!$B:$B,4)"), ("ByText", None, 'INDIRECT("Stock!B2:B4")'),
                  ("Nested", None, "OFFSET(Dyn,0,1)"), ("Picked", None, "IF(Stock!$B$2>2,Stock!$C$2,Stock!$C$3)"),
                  ("ByRow", None, "OFFSET(Stock!$A$1,ROW()-20,1)"), ("OwnText", None, 'INDIRECT("B2")'),
                  ("Moves", None, "OFFSET(Stock!B2,0,1)"), ("Off", None, "OFFSET(Stock!$B$2,-9,0)"),
                  ("Broken", None, "OFFSET(Stock!$B$2,0,0,Stock!$A$2,1)"), ("Many", None, "OFFSET(Stock!$B$1,{1,2},0)"),
                  ("Tax", None, "0.21"), ("Word", None, '"x"'), ("Yes", None, "TRUE"), ("Bad", None, "#N/A"),
                  ("Total", None, "SUM(Stock!$B$2:$B$4)"), ("Twice", None, "Stock!$B$2:$B$4*2"),
                  ("Whole", None, "OFFSET(Stock!$B$2,0,0,3,2)"), ("Whole2", None, "Stock!$1:$1"),
                  ("Rate", None, "Stock!$E$1"), ("Rate", "Stock", "Other!$A$1"), ("Quantities", None, "Stock!$B$2:$B$5"),
                  ("Beside", None, "Stock!B1"), ("Two", None, "Stock!$B$2,Stock!$B$3"), ("Gone", None, "#REF!"),
                  ("Local", "Stock", "Stock!$C$2")]},
    "references-tables": {"sheets": {"T": TABLE, "R": column("A", """
        SUM(INDIRECT("Sales[Qty]"))
        SUM(INDIRECT("sales[qty]"))
        SUM(INDIRECT("Sales"))
        COUNTA(INDIRECT("Sales[#All]"))
        COUNTA(INDIRECT("Sales[[#Headers],[Qty]]"))
        COUNTA(INDIRECT("Sales[]"))
        INDIRECT("Sales[Nope]")
        SUM(INDIRECT("Sales[Qty] "))
        SUM(INDIRECT("T!Sales[Qty]"))
        SUM(INDIRECT("Sales["&T!B1&"]"))
        SUM(OFFSET(Sales[Qty],1,0))
        SUM(Sales[Qty]:Sales[Total])""")}, "tables": SALES},
    # rows, names and INDIRECT texts of a table, and the constants a name may be (lane fx-f9)
    "tables-rows": {"sheets": {
        "T": {**TABLE, "D2": '=INDIRECT("[@Qty]")', "D3": '=SUM(INDIRECT("[Qty]"))', "D4": '=INDIRECT("[[#This Row],[Qty]]")',
              "F1": OWN, "F4": OWN, "F5": OWN, "F6": OWN, "G2": "=SUM(Sales[[#This Row],[Qty]:[Unit '#''x']]])",
              "G3": f"=SUMPRODUCT({OWN[1:]}*2)", "G4": "=COUNTA(Sales[[#This Row],[Item]:[Qty]])", "H2": f"=OFFSET({OWN[1:]},1,0)",
              "H3": "=Own", "H6": "=Own", "H4": "=SUM(Own)", "I2": "=Quantities", "I3": '=INDIRECT("[@Qty]")'},
        "R": {**{f"A{n}": OWN for n in range(1, 7)}, "B1": "=Own", "B3": "=Own", "B6": "=Own", "B4": "=SUM(Own)",
              **{f"C{n}": '=INDIRECT("Sales[[#This Row],[Qty]]")' for n in (1, 3, 5, 6)},
              **{f"D{n}": '=INDIRECT("Sales[@Qty]")' for n in (3, 6)}, "E3": '=SUM(INDIRECT("Sales[@[Qty]:[Unit \'#\'\'x\']]]"))',
              "F3": '=COUNTA(INDIRECT("Sales[@]"))', "G3": '=COUNTA(INDIRECT("Sales[[#This Row]]"))',
              "H3": '=COUNTA(INDIRECT("Sales[#This Row]"))', "I3": '=INDIRECT("[@Qty]")', "J3": '=INDIRECT("Own")',
              "K3": "=Quantities", "L3": '=INDIRECT("sales[@qty]")', "M3": '=INDIRECT("Sales[@ Qty]")'},
        "N": column("A", """
            SUM(Quantities)
            ROWS(Everything)
            SUM(Below)
            COUNTA(Heads)
            SUM(INDIRECT("Quantities"))
            COUNTA(INDIRECT("Heads"))
            COUNTA(INDIRECT("Everything"))
            SUM(INDIRECT("Below"))
            SUM(OFFSET(Quantities,0,1))
            SUM(Quantities:Everything)
            SUMPRODUCT(Sales[Qty]*Sales[Unit '#''x']])
            SUMIF(Sales[Item],"Rug",Sales[Qty])
            INDEX(Sales[Item],MATCH(5,Sales[Qty],0))
            VLOOKUP("Vase",Sales[],2,FALSE)
            Sales[[#Totals],[Qty]]
            ROW(Sales[Qty])
            COLUMNS(Sales[])""")},
        "tables": SALES, "names": [("Own", None, OWN[1:]), ("Quantities", None, "Sales[Qty]"), ("Everything", None, "Sales[]"),
                                   ("Below", None, "OFFSET(Sales[Qty],1,0)"), ("Heads", None, "Sales[#Headers]")]},
    "tables-texts": {"sheets": {"T": TABLE, "R": texts("A", """
        Sales[Qty]:Sales[Total]
        Sales[[Qty]:[Total]]
        R!Sales[Qty]
        'T'!Sales[Qty]
        Nowhere!Sales[Qty]
        Nope[Qty]
        Nope[]
        Sales[[#Totals],[Total]]
        Sales[[#Headers], [Qty]]
        Sales[[#Headers] , [Qty]]
        Sales [Qty]
         Sales[Qty]
        Sales[ Qty ]
        Sales[[ Qty ]]
        Sales[[Qty]]
        Sales[ [Qty] ]
        Sales[[#data],[qty]]
        sales[#TOTALS]
        Sales[ #Totals ]
        Sales[Unit #'x]]
        Sales[Unit '#''x']]
        Sales[Unit #''x']]
        Sales[Qty
        Sales[Qty]]
        Sales[Qty]x
        Sales[Qty] x
        Sales[[Qty],[Total]]
        Sales[[Qty]:[Nope]]
        Sales[[#Headers],[#Totals]]
        Sales[[#All],[#Data]]
        Sales[[#Data],[#Headers],[Qty]]
        Sales[[#Headers],[#Data],[Qty]]
        Sales[[#Headers],[#Data],[#Totals],[Qty]]
        Sales[[Qty],[#Data]]
        Sales[[#Data]]
        Sales[[#Data],[#Data],[Qty]]
        Sales[#Nope]
        Sales[[#Nope],[Qty]]
        Sales[Col1]
        Sales[[Item]:[Qty]:[Total]]
        Sales[Item]:Sales[Qty]
        Sales[Qty]:T!D4
        T!B2:Sales[Total]
        Sales[Qty]:D4
        [Qty]
        [Book]Sales[Qty]
        Sales[Q'ty]
        Sales[[#All]:[Qty]]""")
        | {"B1": '=COUNTA(INDIRECT("Sales[Qty]",FALSE))', "B2": '=COUNTA(INDIRECT("Sales",FALSE))',
           "B3": '=COUNTA(INDIRECT("T!Sales[Qty]",FALSE))', "B4": '=COUNTA(INDIRECT("T!Sales"))',
           "B5": '=COUNTA(INDIRECT("R!Sales"))', "B6": '=INDIRECT("Sales[Qty]")', "B7": '=INDIRECT("Nope[Qty]")',
           "B8": '=INDIRECT("Sales[Nope]")', "B9": '=INDIRECT("Sales[")', "B10": '=ROWS(INDIRECT("Sales"))'}}, "tables": SALES},
    "tables-spaces": {"sheets": {"T": TABLE, "R": {f"A{n}": f'=INDIRECT("Sales{text}")&""' for n, text in enumerate((
        "[[#Totals],[Item]]", "[[#Headers], [Qty]]", "[[#Headers] , [Qty]]", "[[#Headers],[Qty] ]", "[ [#Headers],[Qty]]",
        "[[#Headers],[Item] : [Item]]", "[[#Headers],[ Qty ]]", "[[ #Headers ],[Qty]]", "[[#Headers],[#Headers],[Qty]]",
        "[[Qty],[#Headers]]", "[[#Headers],[Qty]] ", "[@[Qty]]", "[@ [Qty]]", "[ @Qty]", "[@Qty ]", "[[#This Row],[@Qty]]",
        "[@#Data]", "[[#This Row],[#Data],[Qty]]", "[[#This Row],[#Totals],[Qty]]", "[[#This Row],[#This Row],[Qty]]",
        "[[#Headers],[@Qty]]", "[[#All],[#Headers],[Item]]", "[@[Item]:[Item]]", "[@[Item],[Item]]", "[#THIS ROW]"), 1)}},
        "tables": SALES},
    # in row 3: the table's second
    "tables-own": {"sheets": {"T": TABLE, "R": {f"{chr(65 + n)}3": f'=SUM(INDIRECT("Sales{text}"))' for n, text in enumerate((
        "[@[Qty]]", "[@ [Qty]]", "[ @Qty]", "[@Qty ]", "[[#This Row],[@Qty]]", "[@#Data]", "[[#This Row],[#Data],[Qty]]",
        "[[#This Row],[#Totals],[Qty]]", "[[#This Row],[#This Row],[Qty]]", "[[#All],[#This Row],[Qty]]", "[@[Qty],[Qty]]",
        "[#THIS ROW]", "[[#Data],[Qty]: [Qty]]", "[[#Data],[Qty] :[Qty]]", "[@[ Qty]]", "[[Qty],[#This Row]]", "[@[Qty] ]",
        "[@Q'ty]", "[@Nope]", "[[@Qty]]", "[@[@Qty]]", "[@ ]", "[ ]", "[[]]", "[@[#Data],[Qty]]"))}}, "tables": SALES},
    # refused with [@], [ Qty ], [Unit #'x]], a space before the bracket and more beside these
    "tables-file": {"sheets": {
        "T": TABLE, "R": {f"{chr(65 + n)}3": f"={function}(Sales{text})" for n, (function, text) in enumerate((
            ("COUNTA", "[[#Headers], [Item]:[Qty]]"), ("SUM", "[[Qty]]"), ("SUM", "[[#data],[qty]]"),
            ("COUNTA", "[[#Data],[#Headers],[Qty]]"), ("SUM", "[[Qty],[#Data]]"), ("SUM", "[[#Data]]"), ("SUM", "[[#This Row]]"),
            ("SUM", "[#This Row]"), ("SUM", "[[#this row],[qty]]"), ("SUM", "[[#This Row], [Qty]]")))}}, "tables": SALES},
    "tables-bare": {"sheets": {"T": {**TABLE, "D3": "=SUM([[#This Row],[Qty]])", "D4": "=SUM([Qty])"}}, "tables": SALES},
    "tables-short": {"sheets": {
        "T": {"A1": "Lamp", "B1": 3, "A2": "Rug", "B2": 5, "A3": "Vase", "B3": 1, "D1": "Item", "E1": "Qty", "D2": "Lamp",
              "E2": 3, "D3": "Rug", "E3": 5},
        "R": texts("A", "\n".join(f"{table}[{part}]" for table in ("Bare", "Plain") for part in (
            "Qty", "", "#Data", "#All", "#Headers", "#Totals", "[#Headers],[Qty]", "[#Totals],[Qty]", "[#Headers],[#Data],[Qty]",
            "[#Data],[#Totals],[Qty]", "[#All],[Qty]")))},
        "tables": [("T", "A1:B3", "Bare", ["Item", "Qty"], 0, {"headerRowCount": 0}), ("T", "D1:E3", "Plain", ["Item", "Qty"], 0)]},
    "tables-blank": {"sheets": {"T": {"A1": "Item", "B1": "Qty", "C1": "x"}, "R": column("A", """
        SUM(Sales[Qty])
        Sales[Qty]
        COUNTA(Sales[])
        ROWS(Sales[Qty])
        COUNTA(Sales[#All])
        COUNTA(INDIRECT("Sales[Item]"))""")}, "tables": [("T", "A1:B2", "Sales", ["Item", "Qty"], 0, {"insertRow": 1})]},
    "tables-odd-texts": {"sheets": {"T": ODD_CELLS, "R": texts("A", """
        Odd[Net, gross]
        Odd[[Net, gross]]
        Odd[a b]
        Odd[x:y]
        Odd[[x:y]]
        Odd[@ home]
        Odd['@ home]
        Odd[['@ home]]
        Odd[[@ home]]
        Odd[it's]
        Odd[it''s]
        Odd[Q1]
        Odd[ünit]
        ODD[ÜNIT]
        Odd['#no]
        Odd[#no]
        Odd[[Net, gross]:[a b]]""", "SUM")}, "tables": ODD},
    "tables-odd": {"sheets": {"T": ODD_CELLS, "R": {f"A{n}": f"=SUM(Odd[{inner}])" for n, inner in enumerate((
        "Net, gross", "a b", "x:y", "'@ home", "it''s", "Q1", "Ünit", "'#no", "[Net, gross]:[a b]"), 1)}}, "tables": ODD},
    "constants": {"sheets": {"R": column("A", """
        Tax*100
        Neg*2
        Percent
        Big+1
        Empty&"x"
        Empty
        Five
        Five+1
        SUM(Five)
        SUM(Yes)
        SUM(Five,Yes,Neg)
        COUNT(Five)
        COUNT(Yes)
        COUNTA(Empty)
        AVERAGE(Yes,Tax)
        MAX(Neg,Yes)
        AND(Yes)
        AND(Word)
        IF(Yes,1,2)
        IF(No,1,2)
        SUM(Word)
        ROUND(Percent,1)
        INDIRECT("Neg")
        SUMIF(Stock!B2:B5,Three,Stock!C2:C5)
        VLOOKUP(Item,Stock!A2:C5,3,FALSE)
        SUM(OFFSET(Stock!B2,0,0,Three,1))
        SUM(Dyn)
        Alias
        Bad
        IFERROR(Bad,7)
        SUMPRODUCT((Stock!B2:B5>Three)*1)
        Plus
        Twofold
        Wrapped
        Stock!Tax
        Yes
        -Neg
        Percent%
        COUNTIF(Stock!B2:B5,Yes)
        SUMPRODUCT(Tax,Three)
        SUM(List)
        List
        SUMPRODUCT(List)
        INDEX(List,2)
        SUM(List*2)
        MATCH(2,List,0)
        ROWS(Tax)"""), "Stock": {**STOCK, "F1": "=Tax"}},
        "names": [("Tax", None, "0.21"), ("Tax", "Stock", "0.5"), ("Neg", None, "-0.21"), ("Percent", None, "21%"),
                  ("Big", None, "1E3"), ("Empty", None, '""'), ("Five", None, '"5"'), ("Yes", None, "TRUE"), ("No", None, "FALSE"),
                  ("Word", None, '"x"'), ("Three", None, "3"), ("Item", None, '"Rug"'), ("Bad", None, "#N/A"),
                  ("Dyn", None, "OFFSET(Stock!$B$2,0,0,Three,1)"), ("Alias", None, "Neg"), ("Plus", None, "+5"),
                  ("Twofold", None, "--5"), ("Wrapped", None, "(5)"), ("List", None, "{1,2,3}")]},
    # each of these alone: Excel may refuse the file (it did one with a shared formula in the table's own column)
    "tables-calculated": {"sheets": {"T": {**TABLE, **{f"D{n}": OWN + "*2" for n in (2, 3, 4)}}}, "tables": [
        (*SALES[0], {"calculated": OWN[1:] + "*2"})]},
    # not here: a shared formula with a structured reference, in the table or beside it, which Excel did not open (2026-12-24)
    "tables-short-items": {"sheets": {
        "T": {"A1": "Lamp", "B1": 3, "A2": "Rug", "B2": 5, "D1": "Item", "E1": "Qty", "D2": "Lamp", "E2": 3},
        "R": column("A", """
            SUM(Bare[Qty])
            COUNTA(Bare[#Headers])
            COUNTA(Bare[[#Headers],[#Data],[Qty]])
            COUNTA(Plain[#Totals])
            COUNTA(Plain[[#Data],[#Totals],[Qty]])""")},
        "tables": [("T", "A1:B2", "Bare", ["Item", "Qty"], 0, {"headerRowCount": 0}), ("T", "D1:E2", "Plain", ["Item", "Qty"], 0)]},
    "tables-short-errors": {"sheets": {
        "T": {"A1": "Lamp", "B1": 3, "A2": "Rug", "B2": 5, "D1": "Item", "E1": "Qty", "D2": "Lamp", "E2": 3},
        "R": column("A", """
            Bare[#Headers]
            Bare[[#Headers],[Qty]]
            Plain[#Totals]
            Plain[[#Totals],[Qty]]""")},
        "tables": [("T", "A1:B2", "Bare", ["Item", "Qty"], 0, {"headerRowCount": 0}), ("T", "D1:E2", "Plain", ["Item", "Qty"], 0)]},
    "tables-mark": {"sheets": {
        "T": {"A1": "in!out", "B1": "Qty", "A2": 1, "B2": 2},
        "R": {"A1": "=SUM(Marks[in!out])", **{f"A{n}": f'=SUM(INDIRECT("{text}"))' for n, text in enumerate(
            ("Marks[in!out]", "T!Marks[in!out]", "Marks[[in!out]]"), 2)}}},
        "tables": [("T", "A1:B2", "Marks", ["in!out", "Qty"], 0)]},
    "tables-line": {"sheets": {
        "T": {"A1": "line\nbreak", "B1": "Qty", "A2": 1, "B2": 2},
        "R": {"A1": "=SUM(Lines[line\nbreak])", "A2": '=SUM(INDIRECT("Lines[line\nbreak]"))', "A3": '=SUM(INDIRECT("Lines[line break]"))'}},
        "tables": [("T", "A1:B2", "Lines", ["line\nbreak", "Qty"], 0)]},
    "tables-pad": {"sheets": {
        "T": {"A1": " pad ", "B1": "Qty", "A2": 1, "B2": 2},
        "R": {"A1": "=SUM(Pads[ pad ])", **{f"A{n}": f'=SUM(INDIRECT("Pads[{text}]"))' for n, text in enumerate(
            ("pad", " pad ", "[ pad ]", "[pad]", "@ pad ", "@[ pad ]"), 2)}}},
        "tables": [("T", "A1:B2", "Pads", [" pad ", "Qty"], 0)]},
    "tables-at": {"sheets": {"T": {**TABLE, "F3": "=Sales[@Qty]"}}, "tables": SALES},
    "tables-at-bare": {"sheets": {"T": {**TABLE, "D3": "=[@Qty]*2"}}, "tables": SALES},
    "tables-no-column": {"sheets": {"T": TABLE, "R": {"A1": "=SUM(Sales[Nope])"}}, "tables": SALES},
    "tables-no-table": {"sheets": {"T": TABLE, "R": {"A1": "=SUM(Nope[Qty])"}}, "tables": SALES},
    "deleted": {"sheets": {"R": {"A1": "=Stock!#REF!+1"}, "Stock": STOCK}},
    "tables-empty": {"sheets": {"T": TABLE, "R": {"A1": "=COUNTA(Sales[])"}}, "tables": SALES},
    "tables-reversed": {"sheets": {"T": TABLE, "R": {"A1": "=SUM(Sales[[Total]:[Qty]])"}}, "tables": SALES},
    # not here: a shared formula that names another sheet, which Excel did not open (2026-12-23)
    "off-grid": {"sheets": {"R": {
        "A1": 5, "A2": 6, "D1": 7, **shared(0, "B1:B3", "B1", "A1048576+1", "B2", "B3"),
        **shared(1, "C5:E5", "C5", "XFD1+1", "D5", "E5"), **shared(2, "C6:D6", "C6", "SUM(XFC1:XFD1)", "D6"),
        **shared(3, "D8:D9", "D8", "SUM(A1048575:A1048576)", "D9"), **shared(4, "C10:D10", "C10", "SUM(XFD:XFD)", "D10")}}},
    "from-1904": {"date1904": True, "sheets": {"R": {
        "A1": 44564, "A2": 0.5, "A3": -3, "A4": 0, **column("B", """
            A1+1
            A1+A2
            A3+1
            A1&""
            A1>A2
            MAX(A1:A4)
            ROUND(A1+A2,0)
            A1-A1-1
            AVERAGE(A1:A2)
            IF(A4,1,2)
            (A3&"")+0
            SUM(A1:A4)-A1""")}}},
}


def _any(ref: str, value) -> str:
    if not isinstance(value, tuple):
        return _cell(ref, value)
    if len(value) == 1:  # a text, whatever it starts with
        return f'<c r="{ref}" t="inlineStr"><is><t xml:space="preserve">{escape(value[0])}</t></is></c>'
    group, area, text = value
    return f'<c r="{ref}"><f t="shared" ' + (f'ref="{area}" si="{group}">{escape(text)}</f>' if text
                                             else f'si="{group}"/>') + "</c>"


def _sheet(cells: dict) -> str:
    rows: dict[int, list] = {}
    for ref, value in cells.items():
        rows.setdefault(int(re.sub(r"\D", "", ref)), []).append((ref, value))
    return "".join(f'<row r="{n}">' + "".join(_any(*cell) for cell in sorted(rows[n], key=lambda c: c[0])) + "</row>"
                   for n in sorted(rows))


def parts(book: dict) -> dict[str, str]:
    kind = "application/vnd.openxmlformats-officedocument.spreadsheetml"
    names = list(book["sheets"])
    tables = book.get("tables", [])
    out = {"[Content_Types].xml": f'{HEAD}<Types xmlns="{PACKAGE}/content-types"><Default Extension="rels" ContentType='
           '"application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType='
           f'"application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{kind}.sheet.main+xml"/>'
           + "".join(f'<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="{kind}.worksheet+xml"/>'
                     for n in range(1, len(names) + 1))
           + "".join(f'<Override PartName="/xl/tables/table{n}.xml" ContentType="{kind}.table+xml"/>'
                     for n in range(1, len(tables) + 1)) + "</Types>"}

    def rels(items: list[tuple[str, str]]) -> str:
        return (f'{HEAD}<Relationships xmlns="{PACKAGE}/relationships">' + "".join(
            f'<Relationship Id="rId{n}" Type="{OFFICE}/{t}" Target="{target}"/>' for n, (t, target) in enumerate(items, 1))
            + "</Relationships>")

    defined = "".join(f"<definedName name={quoteattr(name)}" + (f' localSheetId="{names.index(on)}"' if on else "")
                      + f">{escape(text)}</definedName>" for name, on, text in book.get("names", []))
    out["_rels/.rels"] = rels([("officeDocument", "xl/workbook.xml")])
    out["xl/_rels/workbook.xml.rels"] = rels([("worksheet", f"worksheets/sheet{n}.xml") for n in range(1, len(names) + 1)])
    out["xl/workbook.xml"] = (
        f'{HEAD}<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}">' + ('<workbookPr date1904="1"/>' if book.get("date1904") else "")
        + "<sheets>" + "".join(f'<sheet name={quoteattr(name)} sheetId="{n}" r:id="rId{n}"/>' for n, name in enumerate(names, 1))
        + "</sheets>" + (f"<definedNames>{defined}</definedNames>" if defined else "")
        + '<calcPr calcId="191029" fullCalcOnLoad="1"/></workbook>')
    for n, name in enumerate(names, 1):
        own = [m for m, table in enumerate(tables, 1) if table[0] == name]
        listed = "".join(f'<tablePart r:id="rId{k}"/>' for k in range(1, len(own) + 1))
        out[f"xl/worksheets/sheet{n}.xml"] = (
            f'{HEAD}<worksheet xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheetData>{_sheet(book["sheets"][name])}</sheetData>'
            + (f'<tableParts count="{len(own)}">{listed}</tableParts>' if own else "") + "</worksheet>")
        if own:
            out[f"xl/worksheets/_rels/sheet{n}.xml.rels"] = rels([("table", f"../tables/table{m}.xml") for m in own])
    for n, (_, ref, name, columns, totals, *more) in enumerate(tables, 1):
        options = dict(*more)
        calculated = options.pop("calculated", "")
        # Excel refuses a formula in the totals row that its column does not have too
        total = book["sheets"][names[0]].get(f"D{ref[-1]}", "")[1:] if totals else ""
        own = f' totalsRowFunction="custom"><totalsRowFormula>{escape(total)}</totalsRowFormula></tableColumn>'
        if calculated:
            own = own.replace("><", f"><calculatedColumnFormula>{escape(calculated)}</calculatedColumnFormula><", 1)
        named = [quoteattr(c.replace("\n", "_x000a_")) for c in columns]
        listed = "".join(f"<tableColumn id=\"{k}\" name={c}" + (own if totals and k == len(columns) else "/>")
                         for k, c in enumerate(named, 1))
        more = "".join(f' {k}="{v}"' for k, v in options.items())
        out[f"xl/tables/table{n}.xml"] = (
            f'{HEAD}<table xmlns="{MAIN}" id="{n}" name="{name}" displayName="{name}" ref="{ref}" '
            f'totalsRowCount="{totals}"{more}><tableColumns count="{len(columns)}">{listed}</tableColumns></table>')
    return out


def values(path: Path, book: dict) -> dict[str, dict[str, list[str]]]:
    """What Excel saved for each formula cell, by sheet."""
    out: dict[str, dict[str, list[str]]] = {}
    with zipfile.ZipFile(path) as archive:
        table = ElementTree.fromstring(archive.read("xl/sharedStrings.xml")) if "xl/sharedStrings.xml" in archive.namelist() else ()
        strings = ["".join(t.text or "" for t in item.iter(f"{{{MAIN}}}t")) for item in table]
        for n, (name, cells) in enumerate(book["sheets"].items(), 1):
            root = ElementTree.fromstring(archive.read(f"xl/worksheets/sheet{n}.xml"))
            for cell in root.iter(f"{{{MAIN}}}c"):
                given = cells.get(cell.get("r"))
                if (isinstance(given, tuple) and len(given) > 1) or (isinstance(given, str) and given.startswith("=")):
                    value, kind = cell.findtext(f"{{{MAIN}}}v") or "", cell.get("t", "n")
                    value, kind = (strings[int(value)], "str") if kind == "s" else (value, kind)
                    out.setdefault(name, {})[cell.get("r")] = [kind, value]
    return out


def main(names: list[str]) -> int:
    books = json.loads(OUT.read_text(encoding="utf-8"))["books"] if OUT.exists() else {}
    failed = 0
    with oracle.session() as excel:
        for name in names or [n for n in BOOKS if n not in books]:
            given, stream = parts(BOOKS[name]), io.BytesIO()
            with zipfile.ZipFile(stream, "w", zipfile.ZIP_DEFLATED) as archive:
                for part, text in given.items():
                    archive.writestr(part, text)
            outcome = excel.resave(stream.getvalue(), name=f"calculated-{name}")
            print(name, outcome.outcome, outcome.detail, flush=True)
            if not outcome.ok:
                failed = 1
                continue
            books[name] = {"parts": given, "values": values(outcome.saved, BOOKS[name])}
    about = ("What Excel for Mac calculates in made-up workbooks (en_US): each book's parts as given, and each formula "
             "cell's [type, value] as saved. Regenerate with python crates/ooxml-oracle/excel/probes/calculated_probe.py.")
    text = json.dumps({"_about": about, "excel": oracle_version(), "books": books}, ensure_ascii=False, indent=1)
    OUT.write_text(re.sub(r"\[\n\s+(\"(?:[^\"\\]|\\.)*\"),\n\s+(\"(?:[^\"\\]|\\.)*\")\n\s+\]", r"[\1, \2]", text) + "\n",
                   encoding="utf-8")
    return failed


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
