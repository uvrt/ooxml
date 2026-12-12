#!/usr/bin/env python3
"""What Excel for Mac (en_US) makes of inserting, deleting and moving whole rows and columns
(round 61, lane r61-rows, 2026-12-10): a made-up workbook whose sheet Grid holds every kind of
thing that refers to cells -- formulas (plain, shared, array), merged areas, a data validation,
a conditional format, a hyperlink, an autofilter, a table with a calculated column, column
widths, row heights and styles, notes with their VML shapes, drawing anchors (twoCell,
oneCell, absolute), a frozen pane -- and whose sheet Refs refers to Grid's cells in each form
a reference takes (a cell, a range, whole columns and rows, mixed anchors, a 3-D run, a
defined name, a structured reference, a string for INDIRECT). Each case is one or more of
Excel's own steps (``scripts/excel_structure.applescript``, through ``oracle.Session.operate``);
recorded: its outcome and the saved package's facts (:func:`facts`).

    caffeinate -d -i -u python3 crates/ooxml-oracle/excel/probes/structure_probe.py
        [--only case,case | --roundtrip DIR]

writes crates/ooxml-oracle/excel/observations/structure-excel.json, and the made-up workbooks to
crates/ooxml-sheets/tests/data/structure/ for the Rust tests that replay each case.
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "structure-excel.json"
#: Where the made-up workbooks are kept for the Rust tests that replay the cases.
INPUTS = HERE.parents[2] / "ooxml-sheets" / "tests" / "data" / "structure"
LOCALE = "en_US"
SML = "application/vnd.openxmlformats-officedocument.spreadsheetml."
DML = "application/vnd.openxmlformats-officedocument.drawing+xml"
VML = "application/vnd.openxmlformats-officedocument.vmlDrawing"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PKG = "http://schemas.openxmlformats.org/package/2006/relationships"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
XDR = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'

#: Refs' formulas, by cell: every form a reference to Grid's cells takes.
REFS = {
    "A1": "Grid!B2",
    "A2": "Grid!$B$2",
    "A3": "SUM(Grid!B2:D4)",
    "A4": "SUM(Grid!$B$2:$D$4)",
    "A5": "SUM(Grid!B:B)",
    "A6": "SUM(Grid!B:D)",
    "A7": "SUM(Grid!2:2)",
    "A8": "SUM(Grid!2:4)",
    "A9": "SUM(Grid!B2:B1048576)",
    "A10": "SUM(Grid!A2:XFD2)",
    "A11": "Grid!$B2+Grid!B$3",
    "A12": "SUM(Grid!B3:C3)",
    "A13": "SUM(Grid!C2:C4)",
    "A14": "SUM(Grid!D4)",
    "A15": "SUM(Grid!B5:D5)",
    "A16": "SUM(Grid:Tail!B2)",
    "A17": "INDIRECT(\"Grid!B3\")",
    "A18": "OFFSET(Grid!B2,1,1)",
    "A19": "SUM(Rng)",
    "A20": "SUM(Tbl[Score])",
    "A21": "COUNTA(Tbl[#All])",
    "A22": "SUM(Tbl[[Id]:[Score]])",
    "A23": "SUM(Grid!B11:B14)",
    "A24": "SUM(Grid!C11:C14)",
    "A25": "SUM(Grid!$C$11:$C$14)",
    "A26": "SUM(Grid!B10:D14)",
    "A27": "SUM((Grid!B2,Grid!D4))",
    "A28": "Rel",
    "A29": "SUM(Grid!A7:A9)",
    "A30": "SUM(Grid!H30:I31)",
    "A31": "SUM(Grid!E1:E20)",
    "A32": "SUM(Grid!C:C)",
    "A33": "SUM(Grid!A1:F1)",
}
NAMES = [
    ("Rng", None, "Grid!$B$2:$D$4"),
    ("Rel", None, "Grid!B3"),
    ("Cell", None, "Grid!$C$3"),
    ("Gone", None, "Grid!$C$3:$C$3"),
    ("Col", None, "Grid!$C:$C"),
    ("_xlnm.Print_Area", "0", "Grid!$A$1:$F$20"),
    ("_xlnm.Print_Titles", "0", "Grid!$1:$1"),
    ("_xlnm._FilterDatabase", "0", "Grid!$A$16:$C$19"),
]


def _esc(text: str) -> str:
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;").replace('"', "&quot;")


def _c(ref: str, value=None, formula: str | None = None, extra: str = "", style: int | None = None) -> str:
    s = "" if style is None else f' s="{style}"'
    if isinstance(value, str) and formula is None:
        return f'<c r="{ref}"{s} t="inlineStr"><is><t>{_esc(value)}</t></is></c>'
    f = "" if formula is None else f"<f{extra}>{_esc(formula)}</f>"
    v = "" if value is None else f"<v>{value}</v>"
    return f'<c r="{ref}"{s}>{f}{v}</c>'


def _grid_rows() -> str:
    rows: dict[int, list[str]] = {}
    attrs: dict[int, str] = {3: ' ht="30" customHeight="1"', 4: ' s="1" customFormat="1"'}

    def put(ref: str, cell: str) -> None:
        rows.setdefault(int(re.sub(r"[A-Z]", "", ref)), []).append(cell)

    put("A1", _c("A1", "Head"))
    put("B1", _c("B1", "Link"))
    for r in (2, 3, 4, 5):
        for col, base in (("B", 1), ("C", 10), ("D", 100)):
            put(f"{col}{r}", _c(f"{col}{r}", base * r))
    put("F2", _c("F2", 4, "B2*2"))
    put("F3", _c("F3", 0, "SUM(B2:D4)"))
    put("F4", _c("F4", 0, "B4+C4", ' t="shared" ref="F4:F6" si="0"'))
    put("F5", _c("F5", 0, "", ' t="shared" si="0"').replace("></f>", "/>"))
    put("F6", _c("F6", 0, "", ' t="shared" si="0"').replace("></f>", "/>"))
    put("B6", _c("B6", "Merged row"))
    put("A7", _c("A7", "Merged column"))
    put("B10", _c("B10", "Id"))
    put("C10", _c("C10", "Score"))
    put("D10", _c("D10", "Note"))
    for i, r in enumerate(range(11, 15)):
        put(f"B{r}", _c(f"B{r}", f"C-{i + 1}"))
        put(f"C{r}", _c(f"C{r}", i + 2))
        put(f"D{r}", _c(f"D{r}", 0, "Tbl[[#This Row],[Score]]*2"))
    put("A16", _c("A16", "Key"))
    put("B16", _c("B16", "Val"))
    put("C16", _c("C16", "Mark"))
    for r in range(17, 20):
        put(f"A{r}", _c(f"A{r}", r))
        put(f"B{r}", _c(f"B{r}", r * 2))
        put(f"C{r}", _c(f"C{r}", "x"))
    put("H1", _c("H1", 3))
    for r in (2, 3, 4):
        put(f"H{r}", _c(f"H{r}", f"opt{r}"))
    put("H30", _c("H30", 2, "B2:C3*1", ' t="array" ref="H30:I31"'))
    for ref in ("I30", "H31", "I31"):
        put(ref, _c(ref, 0))
    out = []
    for r in sorted(rows):
        cells = sorted(rows[r], key=lambda c: _col(re.search(r'r="([A-Z]+)', c).group(1)))
        out.append(f'<row r="{r}"{attrs.get(r, "")}>{"".join(cells)}</row>')
    for r in sorted(set(attrs) - set(rows)):
        out.append(f'<row r="{r}"{attrs[r]}/>')
    return "".join(sorted(out, key=lambda x: int(re.match(r'<row r="(\d+)"', x).group(1))))


def _col(letters: str) -> int:
    n = 0
    for ch in letters:
        n = n * 26 + ord(ch) - 64
    return n


def _grid_sheet() -> str:
    return (
        f'{HEAD}<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><dimension ref="A1:I31"/>'
        '<sheetViews><sheetView tabSelected="1" workbookViewId="0"><pane xSplit="1" ySplit="1" '
        'topLeftCell="B2" activePane="bottomRight" state="frozen"/><selection pane="topRight"/>'
        '<selection pane="bottomLeft"/><selection pane="bottomRight" activeCell="C3" sqref="C3"/>'
        '</sheetView></sheetViews><sheetFormatPr defaultRowHeight="16"/>'
        '<cols><col min="2" max="2" width="20" customWidth="1"/><col min="3" max="3" width="15" '
        'style="1" customWidth="1"/><col min="4" max="5" width="12" customWidth="1"/></cols>'
        f'<sheetData>{_grid_rows()}</sheetData>'
        '<autoFilter ref="A16:C19"/>'
        '<mergeCells count="2"><mergeCell ref="B6:D6"/><mergeCell ref="A7:A9"/></mergeCells>'
        '<conditionalFormatting sqref="B2:D4"><cfRule type="expression" dxfId="0" priority="1">'
        '<formula>B2&gt;$H$1</formula></cfRule></conditionalFormatting>'
        '<dataValidations count="1"><dataValidation type="list" allowBlank="1" sqref="C2:C4">'
        '<formula1>$H$2:$H$4</formula1></dataValidation></dataValidations>'
        '<hyperlinks><hyperlink ref="B1" location="Grid!D4" display="Link"/></hyperlinks>'
        '<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>'
        '<drawing r:id="rId2"/><legacyDrawing r:id="rId3"/>'
        '<tableParts count="1"><tablePart r:id="rId1"/></tableParts></worksheet>')


def _vml_shape(i: int, row: int, col: int) -> str:
    anchor = f"{col + 1}, 15, {row - 1}, 10, {col + 3}, 15, {row + 3}, 4"
    return (
        f'<v:shape id="_x0000_s{1024 + i}" type="#_x0000_t202" style="position:absolute;'
        'margin-left:80pt;margin-top:2pt;width:108pt;height:59.25pt;z-index:1;visibility:hidden" '
        'fillcolor="#ffffe1" o:insetmode="auto"><v:fill color2="#ffffe1"/><v:shadow on="t" '
        'color="black" obscured="t"/><v:path o:connecttype="none"/><v:textbox '
        'style="mso-direction-alt:auto"><div style="text-align:left"/></v:textbox>'
        '<x:ClientData ObjectType="Note"><x:MoveWithCells/><x:SizeWithCells/>'
        f'<x:Anchor>{anchor}</x:Anchor><x:AutoFill>False</x:AutoFill><x:Row>{row}</x:Row>'
        f'<x:Column>{col}</x:Column></x:ClientData></v:shape>')


def _vml() -> str:
    return (
        '<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" '
        'xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit"><o:idmap '
        'v:ext="edit" data="1"/></o:shapelayout><v:shapetype id="_x0000_t202" coordsize="21600,21600" '
        'o:spt="202" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/><v:path '
        'gradientshapeok="t" o:connecttype="rect"/></v:shapetype>'
        + _vml_shape(1, 2, 2) + _vml_shape(2, 11, 3) + _vml_shape(3, 7, 4) + "</xml>")


def _comments() -> str:
    def one(ref: str, text: str) -> str:
        return f'<comment ref="{ref}" authorId="0"><text><r><t>{text}</t></r></text></comment>'
    return (f'{HEAD}<comments xmlns="{MAIN}"><authors><author>Probe</author></authors><commentList>'
            + one("C3", "note one") + one("D12", "note two") + one("E8", "note three")
            + "</commentList></comments>")


def _shape(i: int, name: str) -> str:
    return (
        f'<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="{i + 1}" name="{name}"/><xdr:cNvSpPr/>'
        '</xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp>'
        '<xdr:clientData/>')


def _marker(tag: str, col: int, row: int) -> str:
    return (f"<xdr:{tag}><xdr:col>{col}</xdr:col><xdr:colOff>12700</xdr:colOff><xdr:row>{row}</xdr:row>"
            f"<xdr:rowOff>12700</xdr:rowOff></xdr:{tag}>")


def _drawing() -> str:
    return (
        f'{HEAD}<xdr:wsDr xmlns:xdr="{XDR}" xmlns:a="{A}">'
        # C5:E8, move and size
        f'<xdr:twoCellAnchor>{_marker("from", 2, 4)}{_marker("to", 4, 7)}{_shape(1, "Sized")}</xdr:twoCellAnchor>'
        # B15:D17, move but don't size
        f'<xdr:twoCellAnchor editAs="oneCell">{_marker("from", 1, 14)}{_marker("to", 3, 16)}'
        f'{_shape(2, "Moved")}</xdr:twoCellAnchor>'
        # one cell at E2
        f'<xdr:oneCellAnchor>{_marker("from", 4, 1)}<xdr:ext cx="914400" cy="457200"/>{_shape(3, "One")}'
        '</xdr:oneCellAnchor>'
        # absolute, and a twoCellAnchor that neither moves nor sizes
        '<xdr:absoluteAnchor><xdr:pos x="5000000" y="2000000"/><xdr:ext cx="914400" cy="457200"/>'
        f'{_shape(4, "Absolute")}</xdr:absoluteAnchor>'
        f'<xdr:twoCellAnchor editAs="absolute">{_marker("from", 6, 4)}{_marker("to", 7, 7)}'
        f'{_shape(5, "Fixed")}</xdr:twoCellAnchor>'
        '</xdr:wsDr>')


def _table() -> str:
    return (
        f'{HEAD}<table xmlns="{MAIN}" id="1" name="Tbl" displayName="Tbl" ref="B10:D14">'
        '<autoFilter ref="B10:D14"/><tableColumns count="3"><tableColumn id="1" name="Id"/>'
        '<tableColumn id="2" name="Score"/><tableColumn id="3" name="Note"><calculatedColumnFormula>'
        'Tbl[[#This Row],[Score]]*2</calculatedColumnFormula></tableColumn></tableColumns>'
        '<tableStyleInfo name="TableStyleMedium2" showFirstColumn="0" showLastColumn="0" '
        'showRowStripes="1" showColumnStripes="0"/></table>')


def _simple(cells: str, extra: str = "") -> str:
    return f'{HEAD}<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><sheetData>{cells}</sheetData>{extra}</worksheet>'


def _package(sheets: list[tuple[str, str]], names: list[tuple[str, str | None, str]], extra: dict[str, str],
             overrides: list[tuple[str, str]], sheet_rels: dict[int, str]) -> bytes:
    defined = "".join(
        f'<definedName name="{n}"{"" if l is None else f" localSheetId={chr(34)}{l}{chr(34)}"}'
        f'{" hidden=" + chr(34) + "1" + chr(34) if n == "_xlnm._FilterDatabase" else ""}>{_esc(t)}</definedName>'
        for n, l, t in names)
    parts = {
        "[Content_Types].xml": (
            f'{HEAD}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            f'<Default Extension="vml" ContentType="{VML}"/>'
            f'<Override PartName="/xl/workbook.xml" ContentType="{SML}sheet.main+xml"/>'
            f'<Override PartName="/xl/styles.xml" ContentType="{SML}styles+xml"/>'
            + "".join(f'<Override PartName="{p}" ContentType="{t}"/>' for p, t in overrides)
            + "".join(f'<Override PartName="/xl/worksheets/sheet{i}.xml" ContentType="{SML}worksheet+xml"/>'
                      for i in range(1, len(sheets) + 1)) + '</Types>'),
        "_rels/.rels": (
            f'{HEAD}<Relationships xmlns="{PKG}">'
            f'<Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>'),
        "xl/workbook.xml": (
            f'{HEAD}<workbook xmlns="{MAIN}" xmlns:r="{REL}"><bookViews><workbookView/></bookViews><sheets>'
            + "".join(f'<sheet name="{n}" sheetId="{i}" r:id="rId{i}"/>' for i, (n, _) in enumerate(sheets, 1))
            + "</sheets>" + (f"<definedNames>{defined}</definedNames>" if defined else "")
            + '<calcPr calcId="191029"/></workbook>'),
        "xl/_rels/workbook.xml.rels": (
            f'{HEAD}<Relationships xmlns="{PKG}">'
            + "".join(f'<Relationship Id="rId{i}" Type="{REL}/worksheet" Target="worksheets/sheet{i}.xml"/>'
                      for i in range(1, len(sheets) + 1))
            + f'<Relationship Id="rId99" Type="{REL}/styles" Target="styles.xml"/></Relationships>'),
        "xl/styles.xml": (
            f'{HEAD}<styleSheet xmlns="{MAIN}"><fonts count="1"><font><sz val="12"/><color theme="1"/>'
            '<name val="Calibri"/><family val="2"/><scheme val="minor"/></font></fonts><fills count="3"><fill>'
            '<patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill>'
            '<fill><patternFill patternType="solid"><fgColor rgb="FFFFFF00"/><bgColor indexed="64"/>'
            '</patternFill></fill></fills>'
            '<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>'
            '<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>'
            '<cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>'
            '<xf numFmtId="0" fontId="0" fillId="2" borderId="0" xfId="0" applyFill="1"/></cellXfs>'
            '<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>'
            '<dxfs count="1"><dxf><font><b/></font></dxf></dxfs></styleSheet>'),
    }
    for i, (_, xml) in enumerate(sheets, 1):
        parts[f"xl/worksheets/sheet{i}.xml"] = xml
    for i, rels in sheet_rels.items():
        parts[f"xl/worksheets/_rels/sheet{i}.xml.rels"] = f'{HEAD}<Relationships xmlns="{PKG}">{rels}</Relationships>'
    parts.update(extra)
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in parts.items():
            # a fixed time: the same workbook is the same bytes, which the oracle caches by
            archive.writestr(zipfile.ZipInfo(name, date_time=(2026, 12, 10, 0, 0, 0)), text,
                             compress_type=zipfile.ZIP_DEFLATED)
    return out.getvalue()


def book() -> bytes:
    """The made-up workbook: Grid (sheet 1), Refs, Tail."""
    refs = "".join(f'<row r="{c[1:]}">{_c(c, 0, f)}</row>' for c, f in REFS.items())
    tail = '<row r="2"><c r="B2"><v>5</v></c></row>'
    grid_rels = (
        f'<Relationship Id="rId1" Type="{REL}/table" Target="../tables/table1.xml"/>'
        f'<Relationship Id="rId2" Type="{REL}/drawing" Target="../drawings/drawing1.xml"/>'
        f'<Relationship Id="rId3" Type="{REL}/vmlDrawing" Target="../drawings/vmlDrawing1.vml"/>'
        f'<Relationship Id="rId4" Type="{REL}/comments" Target="../comments1.xml"/>')
    return _package(
        [("Grid", _grid_sheet()), ("Refs", _simple(refs)), ("Tail", _simple(tail))],
        NAMES,
        {"xl/tables/table1.xml": _table(), "xl/drawings/drawing1.xml": _drawing(),
         "xl/drawings/vmlDrawing1.vml": _vml(), "xl/comments1.xml": _comments()},
        [("/xl/tables/table1.xml", f"{SML}table+xml"), ("/xl/drawings/drawing1.xml", DML),
         ("/xl/comments1.xml", f"{SML}comments+xml")],
        {1: grid_rels})


def repro() -> bytes:
    """The brief's repro: Controls!A1:C3 Id, Note, Score; Summary!A1 averages the scores."""
    controls = (f'<row r="1">{_c("A1", "Id")}{_c("B1", "Note")}{_c("C1", "Score")}</row>'
                f'<row r="2">{_c("A2", "C-1")}{_c("B2", "first")}{_c("C2", 3)}</row>'
                f'<row r="3">{_c("A3", "C-2")}{_c("B3", "second")}{_c("C3", 4)}</row>')
    summary = f'<row r="1">{_c("A1", 3.5, "AVERAGE(Controls!C2:C3)")}</row>'
    return _package([("Controls", _simple(controls)), ("Summary", _simple(summary))], [], {}, [], {})


def extras() -> bytes:
    """A second workbook: sheet Data with styled cells (row 1, column A), names relative along
    one axis, and a table Pairs (D5:E8; not T2, a cell's address, which Excel repairs) with a
    value beside its first data row (A6)."""
    rows = (f'<row r="1">{_c("A1", "a", style=1)}{_c("B1", "b", style=1)}{_c("C1", "c")}</row>'
            f'<row r="2">{_c("A2", 1, style=1)}{_c("B2", 2)}</row>'
            f'<row r="3">{_c("A3", 3, style=1)}{_c("B3", 4)}</row>'
            f'<row r="5">{_c("D5", "K")}{_c("E5", "V")}</row>'
            f'<row r="6">{_c("A6", "beside")}{_c("D6", "k1")}{_c("E6", 1)}</row>'
            f'<row r="7">{_c("D7", "k2")}{_c("E7", 2)}</row>'
            f'<row r="8">{_c("D8", "k3")}{_c("E8", 3)}</row>'
            f'<row r="9">{_c("A9", 0, "SUM(Mixed1,Mixed2,Mixed3,Mixed4)")}</row>')
    table = (f'{HEAD}<table xmlns="{MAIN}" id="1" name="Pairs" displayName="Pairs" ref="D5:E8">'
             '<autoFilter ref="D5:E8"/><tableColumns count="2"><tableColumn id="1" name="K"/>'
             '<tableColumn id="2" name="V"/></tableColumns><tableStyleInfo name="TableStyleMedium2" '
             'showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/></table>')
    return _package(
        [("Data", _simple(rows, '<tableParts count="1"><tablePart r:id="rId1"/></tableParts>'))],
        [("Mixed1", None, "Data!$B3"), ("Mixed2", None, "Data!B$3"), ("Mixed3", None, "Data!$B$2:B3"),
         ("Mixed4", None, "Data!$A$1:$B$3")],
        {"xl/tables/table1.xml": table}, [("/xl/tables/table1.xml", f"{SML}table+xml")],
        {1: f'<Relationship Id="rId1" Type="{REL}/table" Target="../tables/table1.xml"/>'})


#: Look's formulas, by cell: references to Plan's cells around the moved lines (round 61,
#: r61-rows2).
LOOK = {
    "A1": "Plan!C3",
    "A2": "SUM(Plan!C2:C6)",
    "A3": "SUM(Plan!B2:D6)",
    "A4": "SUM(Plan!C:C)",
    "A5": "SUM(Plan!B:D)",
    "A6": "SUM(Plan!A2:G2)",
    "A7": "SUM(Plan!$E$4)",
    "A8": "SUM(Plan!D2:F2)",
    "A9": "SUM(Plan!3:3)",
    "A10": "SUM(Plan!2:4)",
    "A11": "SUM(Plan!3:6)",
    "A12": "SUM(Jobs[Pts])",
    "A13": "SUM(Plan!M16:M18)",
    "A14": "SUM(Plan!L15:N18)",
    "A15": "Plan!$C2+Plan!C$2",
    "A16": "SUM(Plan!A1:A6)",
    "A17": "SUM(Plan!C2:E2)",
    "A18": "SUM(Plan!B5:G6)",
}
MOVE_NAMES = [
    ("Pts", None, "Plan!$C$2:$C$6"),
    ("Whole", None, "Plan!$A$1:$G$6"),
    ("Rel", None, "Plan!C3"),
    ("Due", None, "Plan!$E:$E"),
    ("_xlnm.Print_Area", "0", "Plan!$A$1:$G$6"),
    ("_xlnm._FilterDatabase", "0", "Plan!$A$1:$G$6"),
]


def _plan_sheet() -> str:
    rows: dict[int, list[str]] = {}

    def put(ref: str, value=None, formula: str | None = None, extra: str = "", style: int | None = None):
        rows.setdefault(int(re.sub(r"[A-Z]", "", ref)), []).append(_c(ref, value, formula, extra, style))

    for col, head in zip("ABCDEFG", ("Id", "Owner", "Score", "Note", "Due", "Flag", "Twice")):
        put(f"{col}1", head)
    for r in range(2, 7):
        put(f"A{r}", f"P-{r - 1}")
        put(f"B{r}", f"own{r}")
        put(f"C{r}", r * 3)
        put(f"D{r}", f"note{r}")
        put(f"E{r}", r * 10)
        put(f"F{r}", "y" if r % 2 else "n")
    put("G2", 12, "C2*2")
    put("G3", 18, "C3*2", ' t="shared" ref="G3:G5" si="0"')
    for r in (4, 5):
        rows[r].append(_c(f"G{r}", r * 6, "", ' t="shared" si="0"').replace("></f>", "/>"))
    put("G6", 0, "SUM(C2:C6)")
    put("I1", 4)
    put("I2", 6, "C2:D3*1", ' t="array" ref="I2:J3"')
    for ref in ("J2", "I3", "J3"):
        put(ref, 0)
    put("K1", 20)
    put("K2", 40)
    put("K3", 60)
    put("E8", "Merged", style=1)
    put("L15", "Ids")
    put("M15", "Pts")
    put("N15", "Memo")
    for i, r in enumerate(range(16, 19)):
        put(f"L{r}", f"J-{i + 1}")
        put(f"M{r}", i + 5)
        put(f"N{r}", 0, "Jobs[[#This Row],[Pts]]+1")
    put("A20", "Tall", style=1)
    out = []
    attrs = {4: ' ht="28" customHeight="1"', 6: ' s="1" customFormat="1"'}
    for r in sorted(set(rows) | set(attrs)):
        cells = sorted(rows.get(r, []), key=lambda c: _col(re.search(r'r="([A-Z]+)', c).group(1)))
        out.append(f'<row r="{r}"{attrs.get(r, "")}>{"".join(cells)}</row>')
    widths = "".join(f'<col min="{i}" max="{i}" width="{8 + i}" customWidth="1"/>' for i in range(1, 8))
    return (
        f'{HEAD}<worksheet xmlns="{MAIN}" xmlns:r="{REL}"><dimension ref="A1:N20"/>'
        '<sheetViews><sheetView tabSelected="1" workbookViewId="0"><pane xSplit="1" ySplit="1" '
        'topLeftCell="B2" activePane="bottomRight" state="frozen"/><selection pane="topRight"/>'
        '<selection pane="bottomLeft"/><selection pane="bottomRight" activeCell="C3" sqref="C3"/>'
        '</sheetView></sheetViews><sheetFormatPr defaultRowHeight="16"/>'
        f'<cols>{widths}</cols><sheetData>{"".join(out)}</sheetData>'
        '<autoFilter ref="A1:G6"/>'
        '<mergeCells count="2"><mergeCell ref="E8:F8"/><mergeCell ref="A20:A21"/></mergeCells>'
        '<conditionalFormatting sqref="C2:C6"><cfRule type="expression" dxfId="0" priority="1">'
        '<formula>C2&gt;$I$1*3</formula></cfRule></conditionalFormatting>'
        '<dataValidations count="1"><dataValidation type="list" allowBlank="1" sqref="E2:E6">'
        '<formula1>$K$1:$K$3</formula1></dataValidation></dataValidations>'
        '<hyperlinks><hyperlink ref="B1" location="Plan!C4" display="Owner"/></hyperlinks>'
        '<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>'
        '<drawing r:id="rId2"/><legacyDrawing r:id="rId3"/>'
        '<tableParts count="1"><tablePart r:id="rId1"/></tableParts></worksheet>')


def moves() -> bytes:
    """The move workbook: Plan (sheet 1) laid out as a client's sheet (headers in row 1, an
    autofilter, a frozen pane, widths per column, a merge E8:F8 and A20:A21, an array I2:J3, a
    shared group, a table Jobs L15:N18 with a calculated column, a note, two pictures) and
    Look, whose formulas refer to Plan around the moved lines."""
    look = "".join(f'<row r="{c[1:]}">{_c(c, 0, f)}</row>' for c, f in LOOK.items())
    table = (f'{HEAD}<table xmlns="{MAIN}" id="1" name="Jobs" displayName="Jobs" ref="L15:N18">'
             '<autoFilter ref="L15:N18"/><tableColumns count="3"><tableColumn id="1" name="Ids"/>'
             '<tableColumn id="2" name="Pts"/><tableColumn id="3" name="Memo"><calculatedColumnFormula>'
             'Jobs[[#This Row],[Pts]]+1</calculatedColumnFormula></tableColumn></tableColumns>'
             '<tableStyleInfo name="TableStyleMedium2" showFirstColumn="0" showLastColumn="0" '
             'showRowStripes="1" showColumnStripes="0"/></table>')
    comments = (f'{HEAD}<comments xmlns="{MAIN}"><authors><author>Probe</author></authors><commentList>'
                '<comment ref="C3" authorId="0"><text><r><t>check</t></r></text></comment>'
                '</commentList></comments>')
    vml = _vml().split("<v:shape ")[0] + _vml_shape(1, 2, 2) + "</xml>"
    drawing = (f'{HEAD}<xdr:wsDr xmlns:xdr="{XDR}" xmlns:a="{A}">'
               # C10:D12, inside columns C:D and rows 10:12
               f'<xdr:twoCellAnchor>{_marker("from", 2, 9)}{_marker("to", 3, 11)}{_shape(1, "Inside")}'
               '</xdr:twoCellAnchor>'
               # B10:F13, across
               f'<xdr:twoCellAnchor>{_marker("from", 1, 9)}{_marker("to", 5, 12)}{_shape(2, "Across")}'
               '</xdr:twoCellAnchor></xdr:wsDr>')
    rels = (f'<Relationship Id="rId1" Type="{REL}/table" Target="../tables/table1.xml"/>'
            f'<Relationship Id="rId2" Type="{REL}/drawing" Target="../drawings/drawing1.xml"/>'
            f'<Relationship Id="rId3" Type="{REL}/vmlDrawing" Target="../drawings/vmlDrawing1.vml"/>'
            f'<Relationship Id="rId4" Type="{REL}/comments" Target="../comments1.xml"/>')
    return _package(
        [("Plan", _plan_sheet()), ("Look", _simple(look))], MOVE_NAMES,
        {"xl/tables/table1.xml": table, "xl/drawings/drawing1.xml": drawing,
         "xl/drawings/vmlDrawing1.vml": vml, "xl/comments1.xml": comments},
        [("/xl/tables/table1.xml", f"{SML}table+xml"), ("/xl/drawings/drawing1.xml", DML),
         ("/xl/comments1.xml", f"{SML}comments+xml")],
        {1: rels})


def returned() -> bytes:
    """The move lane's repro: a client returns Controls with its columns in its own order
    (Note, Id, Owner, Score); the template's order is Id, Score, Note, Owner. Summary refers
    to the scores and the owners, a name to the scores, a validation lists the owners."""
    heads = ("Note", "Id", "Owner", "Score")
    rows = [f'<row r="1">{"".join(_c(f"{c}1", h, style=1) for c, h in zip("ABCD", heads))}</row>']
    for r in range(2, 5):
        cells = [_c(f"A{r}", f"remark {r}"), _c(f"B{r}", f"C-{r - 1}"), _c(f"C{r}", f"owner{r % 2}"),
                 _c(f"D{r}", r + 1)]
        rows.append(f'<row r="{r}">{"".join(cells)}</row>')
    controls = _simple(
        "".join(rows),
        '<dataValidations count="1"><dataValidation type="list" allowBlank="1" sqref="C2:C4">'
        '<formula1>"owner0,owner1"</formula1></dataValidation></dataValidations>',
    ).replace("<sheetData>", '<cols><col min="1" max="1" width="30" customWidth="1"/>'
              '<col min="4" max="4" width="9" customWidth="1"/></cols><sheetData>')
    summary = (f'<row r="1">{_c("A1", 4, "AVERAGE(Controls!D2:D4)")}</row>'
               f'<row r="2">{_c("A2", 3, "COUNTA(Controls!C2:C4)")}</row>'
               f'<row r="3">{_c("A3", 0, "SUM(Scores)")}</row>'
               f'<row r="4">{_c("A4", 0, "COUNTA(Controls!A1:D4)")}</row>')
    return _package([("Controls", controls), ("Summary", _simple(summary))],
                    [("Scores", None, "Controls!$D$2:$D$4")], {}, [], {})


#: The repro's steps, Excel's own: Id before Note, then Score before Note.
RETURNED_STEPS = ["move|Controls|B:B|A:A", "move|Controls|D:D|B:B"]


#: The move workbook's cases, on Plan: Excel's Cut and Insert Cut Cells.  The form with the
#: destination selected first and the insert given its shift showed an alert for every case
#: (2026-12-11, screen locked), so the bare form is the one measured; its -50 is Excel refusing
#: to cut part of a merged area (plan_move_column_F_before_B, as Grid's B, C, D and row 8).
MOVE_CASES = [
    ("plan_move_column_C_before_A", ["move|C:C|A:A"]),
    ("plan_move_column_B_before_F", ["move|B:B|F:F"]),
    ("plan_move_columns_B_C_before_G", ["move|B:C|G:G"]),
    ("plan_move_columns_E_F_before_B", ["move|E:F|B:B"]),
    ("plan_move_column_A_before_H", ["move|A:A|H:H"]),
    ("plan_move_column_D_before_C", ["move|D:D|C:C"]),
    ("plan_move_column_C_before_E", ["move|C:C|E:E"]),
    ("plan_move_column_C_before_D", ["move|C:C|D:D"]),
    ("plan_move_column_K_before_A", ["move|K:K|A:A"]),
    ("plan_move_columns_I_J_before_B", ["move|I:J|B:B"]),
    ("plan_move_columns_B_D_before_G", ["move|B:D|G:G"]),
    ("plan_move_column_C_before_C", ["move|C:C|C:C"]),
    ("plan_move_columns_B_D_before_C", ["move|B:D|C:C"]),
    ("plan_move_column_B_before_E", ["move|B:B|E:E"]),
    ("plan_move_column_M_before_L", ["move|M:M|L:L"]),
    ("plan_move_column_N_before_M", ["move|N:N|M:M"]),
    ("plan_move_column_M_before_P", ["move|M:M|P:P"]),
    ("plan_move_column_P_before_M", ["move|P:P|M:M"]),
    ("plan_move_columns_L_N_before_B", ["move|L:N|B:B"]),
    ("plan_move_columns_M_N_before_L", ["move|M:N|L:L"]),
    # refusals expected: a merge, an array or a table cut through
    ("plan_move_column_F_before_B", ["move|F:F|B:B"]),
    ("plan_move_column_J_before_B", ["move|J:J|B:B"]),
    ("plan_move_column_B_before_J", ["move|B:B|J:J"]),
    ("plan_move_column_F_before_A", ["move|F:F|A:A"]),
    # rows
    ("plan_move_row_3_before_6", ["move|3:3|6:6"]),
    ("plan_move_rows_2_3_before_7", ["move|2:3|7:7"]),
    ("plan_move_row_6_before_2", ["move|6:6|2:2"]),
    ("plan_move_row_4_before_1", ["move|4:4|1:1"]),
    ("plan_move_row_1_before_4", ["move|1:1|4:4"]),
    ("plan_move_row_17_before_16", ["move|17:17|16:16"]),
    ("plan_move_row_17_before_20", ["move|17:17|20:20"]),
    ("plan_move_row_10_before_17", ["move|10:10|17:17"]),
    ("plan_move_rows_10_12_before_2", ["move|10:12|2:2"]),
    ("plan_move_row_15_before_13", ["move|15:15|13:13"]),
    ("plan_move_row_3_before_5", ["move|3:3|5:5"]),
    ("plan_move_row_21_before_24", ["move|21:21|24:24"]),
    ("plan_move_row_22_before_21", ["move|22:22|21:21"]),
    ("plan_move_row_15_before_17", ["move|15:15|17:17"]),
    ("plan_move_row_2_before_3", ["move|2:2|3:3"]),
]

#: Grid's move case whose run ended with Excel quitting (-609), done again.
GRID_MOVE_AGAIN = [
    ("move_row_5_before_2", ["move|5:5|2:2"]),
]


#: The second workbook's cases, on Data.
EXTRA_CASES = [
    ("extra_insert_row_2", ["insert_rows|2:2"]),
    ("extra_insert_row_3", ["insert_rows|3:3"]),
    ("extra_insert_column_B", ["insert_columns|B:B"]),
    ("extra_insert_column_C", ["insert_columns|C:C"]),
    ("extra_delete_rows_6_8", ["delete_rows|6:8"]),
    ("extra_delete_row_3", ["delete_rows|3:3"]),
    ("extra_delete_column_B", ["delete_columns|B:B"]),
]


# -- facts --------------------------------------------------------------------------------------


def _q(tag: str, ns: str = MAIN) -> str:
    return f"{{{ns}}}{tag}"


def _resolve(base: str, target: str) -> str:
    if target.startswith("/"):
        return target.lstrip("/")
    parts = base.split("/")[:-1]
    for piece in target.split("/"):
        if piece == "..":
            parts.pop()
        elif piece != ".":
            parts.append(piece)
    return "/".join(parts)


def _rels(z: zipfile.ZipFile, part: str) -> dict[str, tuple[str, str]]:
    folder, _, base = part.rpartition("/")
    name = f"{folder}/_rels/{base}.rels"
    if name not in z.namelist():
        return {}
    root = ElementTree.fromstring(z.read(name))
    return {r.get("Id"): (r.get("Type").rsplit("/", 1)[-1], _resolve(part, r.get("Target")))
            for r in root if r.get("TargetMode") != "External"}


def _cell_facts(sheet: ElementTree.Element, strings: list[str]) -> dict:
    cells = {}
    for c in sheet.iter(_q("c")):
        f = c.find(_q("f"))
        v = c.find(_q("v"))
        entry: dict = {}
        if f is not None:
            entry["f"] = f.text or ""
            entry.update({k: f.get(k) for k in ("t", "ref", "si") if f.get(k) is not None})
        if c.get("t") == "s" and v is not None:
            entry["v"] = strings[int(v.text)]
        elif c.get("t") == "inlineStr":
            entry["v"] = "".join(t.text or "" for t in c.iter(_q("t")))
        elif v is not None and f is None:
            entry["v"] = v.text
        if c.get("s") not in (None, "0"):
            entry["s"] = c.get("s")
        if entry:
            cells[c.get("r")] = entry
    return cells


def _sheet_facts(z: zipfile.ZipFile, part: str, strings: list[str]) -> dict:
    root = ElementTree.fromstring(z.read(part))
    out: dict = {"cells": _cell_facts(root, strings)}
    dim = root.find(_q("dimension"))
    out["dimension"] = None if dim is None else dim.get("ref")
    out["cols"] = [{k: c.get(k) for k in ("min", "max", "width", "style", "customWidth", "hidden") if c.get(k)}
                   for c in root.iter(_q("col"))]
    out["rows"] = {r.get("r"): {k: r.get(k) for k in ("ht", "customHeight", "s", "customFormat", "hidden")
                                if r.get(k)}
                   for r in root.iter(_q("row")) if any(r.get(k) for k in ("ht", "s", "hidden"))}
    out["merges"] = [m.get("ref") for m in root.iter(_q("mergeCell"))]
    out["validations"] = [[d.get("sqref")] + [(d.find(_q(n)).text if d.find(_q(n)) is not None else None)
                                              for n in ("formula1", "formula2")]
                          for d in root.iter(_q("dataValidation"))]
    out["conditional"] = [[c.get("sqref")] + [f.text for f in c.iter(_q("formula"))]
                          for c in root.iter(_q("conditionalFormatting"))]
    xm = "http://schemas.microsoft.com/office/excel/2006/main"
    out["x14"] = [[e.text for e in x.iter(_q("f", xm))] + [s.text for s in x.iter(_q("sqref", xm))]
                  for x in root.iter(_q("ext")) if list(x.iter(_q("sqref", xm)))]
    out["hyperlinks"] = [[h.get("ref"), h.get("location")] for h in root.iter(_q("hyperlink"))]
    af = root.find(_q("autoFilter"))
    out["autofilter"] = None if af is None else af.get("ref")
    out["panes"] = [{k: p.get(k) for k in ("xSplit", "ySplit", "topLeftCell", "state") if p.get(k)}
                    for p in root.iter(_q("pane"))]
    out["selections"] = [[s.get("pane"), s.get("activeCell"), s.get("sqref")] for s in root.iter(_q("selection"))]
    rels = _rels(z, part)
    for kind, target in rels.values():
        if kind == "table":
            t = ElementTree.fromstring(z.read(target))
            taf = t.find(_q("autoFilter"))
            out.setdefault("tables", []).append({
                "name": t.get("name"), "ref": t.get("ref"),
                "autofilter": None if taf is None else taf.get("ref"),
                "columns": [[c.get("id"), c.get("name"),
                             (c.find(_q("calculatedColumnFormula")).text
                              if c.find(_q("calculatedColumnFormula")) is not None else None)]
                            for c in t.iter(_q("tableColumn"))]})
        elif kind == "comments":
            c = ElementTree.fromstring(z.read(target))
            out["comments"] = [[m.get("ref"), "".join(t.text or "" for t in m.iter(_q("t")))]
                               for m in c.iter(_q("comment"))]
        elif kind == "vmlDrawing":
            text = z.read(target).decode("utf-8", "replace")
            out["notes"] = [[(re.search(r"<x:Row>(\d+)</x:Row>", s) or [None, None])[1],
                             (re.search(r"<x:Column>(\d+)</x:Column>", s) or [None, None])[1],
                             (re.search(r"<x:Anchor>\s*([^<]*?)\s*</x:Anchor>", s) or [None, None])[1],
                             "MoveWithCells" in s, "SizeWithCells" in s]
                            for s in re.findall(r"<v:shape .*?</v:shape>", text, flags=re.S)]
        elif kind == "drawing":
            d = ElementTree.fromstring(z.read(target))
            anchors = []
            for a in d:
                kind_ = a.tag.split("}")[1]
                name = next((p.get("name") for p in a.iter(_q("cNvPr", XDR))), None)
                marks = {}
                for tag in ("from", "to"):
                    m = a.find(_q(tag, XDR))
                    if m is not None:
                        marks[tag] = [int(m.find(_q(k, XDR)).text) for k in ("col", "colOff", "row", "rowOff")]
                ext = a.find(_q("ext", XDR))
                pos = a.find(_q("pos", XDR))
                anchors.append({"kind": kind_, "name": name, "editAs": a.get("editAs"), **marks,
                                **({"ext": [ext.get("cx"), ext.get("cy")]} if ext is not None else {}),
                                **({"pos": [pos.get("x"), pos.get("y")]} if pos is not None else {})})
            out["drawing"] = anchors
    return out


def facts(data: bytes) -> dict:
    """A package's facts: sheets by name (their cells, lines, rules and objects) and names."""
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        wb = ElementTree.fromstring(z.read("xl/workbook.xml"))
        rels = _rels(z, "xl/workbook.xml")
        strings: list[str] = []
        for kind, target in rels.values():
            if kind == "sharedStrings":
                sst = ElementTree.fromstring(z.read(target))
                strings = ["".join(t.text or "" for t in si.iter(_q("t"))) for si in sst.iter(_q("si"))]
        out: dict = {"names": [[n.get("name"), n.get("localSheetId"), n.text]
                               for n in wb.iter(_q("definedName"))]}
        for s in wb.iter(_q("sheet")):
            out[s.get("name")] = _sheet_facts(z, rels[s.get(f"{{{REL}}}id")][1], strings)
    return out


#: Each case: its name and Excel's steps on Grid (``kind|range|destination``).
CASES = [
    # rows inserted
    ("insert_row_1", ["insert_rows|1:1"]),
    ("insert_row_2", ["insert_rows|2:2"]),
    ("insert_row_3", ["insert_rows|3:3"]),
    ("insert_rows_4_5", ["insert_rows|4:5"]),
    ("insert_row_5", ["insert_rows|5:5"]),
    ("insert_row_6", ["insert_rows|6:6"]),
    ("insert_row_8", ["insert_rows|8:8"]),
    ("insert_row_10", ["insert_rows|10:10"]),
    ("insert_row_11", ["insert_rows|11:11"]),
    ("insert_row_12", ["insert_rows|12:12"]),
    ("insert_row_15", ["insert_rows|15:15"]),
    ("insert_row_17", ["insert_rows|17:17"]),
    ("insert_row_31", ["insert_rows|31:31"]),
    ("insert_row_last", ["insert_rows|1048576:1048576"]),
    # rows deleted
    ("delete_row_1", ["delete_rows|1:1"]),
    ("delete_row_2", ["delete_rows|2:2"]),
    ("delete_row_3", ["delete_rows|3:3"]),
    ("delete_row_4", ["delete_rows|4:4"]),
    ("delete_rows_2_4", ["delete_rows|2:4"]),
    ("delete_rows_1_5", ["delete_rows|1:5"]),
    ("delete_row_6", ["delete_rows|6:6"]),
    ("delete_rows_5_8", ["delete_rows|5:8"]),
    ("delete_row_8", ["delete_rows|8:8"]),
    ("delete_rows_7_8", ["delete_rows|7:8"]),
    ("delete_rows_7_9", ["delete_rows|7:9"]),
    # a merged area's first row deleted (round 63, R3.5: Excel drops its value)
    ("delete_row_7", ["delete_rows|7:7"]),
    ("delete_rows_6_7", ["delete_rows|6:7"]),
    ("delete_row_10", ["delete_rows|10:10"]),
    ("delete_row_12", ["delete_rows|12:12"]),
    ("delete_rows_11_14", ["delete_rows|11:14"]),
    ("delete_rows_10_14", ["delete_rows|10:14"]),
    ("delete_row_17", ["delete_rows|17:17"]),
    ("delete_row_16", ["delete_rows|16:16"]),
    ("delete_rows_16_19", ["delete_rows|16:19"]),
    ("delete_row_30", ["delete_rows|30:30"]),
    ("delete_rows_30_31", ["delete_rows|30:31"]),
    ("delete_rows_3_and_12", ["delete_rows|12:12", "delete_rows|3:3"]),
    # columns inserted
    ("insert_column_A", ["insert_columns|A:A"]),
    ("insert_column_B", ["insert_columns|B:B"]),
    ("insert_column_C", ["insert_columns|C:C"]),
    ("insert_columns_D_E", ["insert_columns|D:E"]),
    ("insert_column_E", ["insert_columns|E:E"]),
    ("insert_column_I", ["insert_columns|I:I"]),
    # columns deleted
    ("delete_column_A", ["delete_columns|A:A"]),
    ("delete_column_B", ["delete_columns|B:B"]),
    ("delete_column_C", ["delete_columns|C:C"]),
    ("delete_column_D", ["delete_columns|D:D"]),
    ("delete_columns_B_D", ["delete_columns|B:D"]),
    ("delete_columns_A_E", ["delete_columns|A:E"]),
    ("delete_columns_C_D", ["delete_columns|C:D"]),
    ("delete_column_E", ["delete_columns|E:E"]),
    ("delete_column_H", ["delete_columns|H:H"]),
    ("delete_columns_H_I", ["delete_columns|H:I"]),
    ("delete_columns_B_and_D", ["delete_columns|D:D", "delete_columns|B:B"]),
    # moves (Cut, Insert Cut Cells): for the move lane
    ("move_column_E_before_B", ["move|E:E|B:B"]),
    ("move_column_B_before_F", ["move|B:B|F:F"]),
    ("move_columns_B_C_before_F", ["move|B:C|F:F"]),
    ("move_column_D_before_B", ["move|D:D|B:B"]),
    ("move_column_C_before_B", ["move|C:C|B:B"]),
    ("move_column_A_before_G", ["move|A:A|G:G"]),
    ("move_row_2_before_6", ["move|2:2|6:6"]),
    ("move_row_5_before_2", ["move|5:5|2:2"]),
    ("move_rows_3_4_before_2", ["move|3:4|2:2"]),
    ("move_row_8_before_2", ["move|8:8|2:2"]),
    ("move_row_12_before_11", ["move|12:12|11:11"]),
    ("move_row_20_before_12", ["move|20:20|12:12"]),
]


def write_inputs() -> None:
    """The made-up workbooks, written for the Rust tests (grid.xlsx, extra.xlsx, repro.xlsx)."""
    INPUTS.mkdir(parents=True, exist_ok=True)
    for name, data in (("grid", book()), ("extra", extras()), ("repro", repro()), ("moves", moves()), ("returned", returned())):
        (INPUTS / f"{name}.xlsx").write_bytes(data)


def roundtrip(folder: Path) -> int:
    """Each workbook in ``folder`` (restructure's outputs, written by the Rust test with
    STRUCTURE_OUT set) opened and saved by Excel: whether it opens without a repair, recorded
    in observations/structure-roundtrip-excel.json."""
    out = OUT.with_name("structure-roundtrip-excel.json")
    seen = {}
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        for path in sorted(folder.glob("*.xlsx")):
            got = excel.resave(path.read_bytes(), name=f"structure-rt-{path.stem}")
            seen[path.stem] = {"outcome": got.outcome, "detail": got.detail}
            print(path.stem, got.outcome, got.detail, flush=True)
    out.write_text(json.dumps({"_about": "restructure's output for every case it does, opened and saved "
                               "by Excel for Mac (en_US): ok is no repair prompt", "excel": oracle_version(),
                               "cases": seen}, indent=1, sort_keys=True) + "\n")
    return 0 if all(v["outcome"] == "ok" for v in seen.values()) else 1


def run_case(excel: "oracle.Session", case: str, steps: list[str]) -> dict:
    """One case's steps done by Excel on its workbook (Grid's, or Data's for an extra_* case),
    and what it saved."""
    if case.startswith("plan_"):
        data, full = moves(), [f"{s.split('|')[0]}|Plan|{'|'.join(s.split('|')[1:])}" for s in steps]
    elif case.startswith("extra_"):
        data, full = extras(), [f"{s.split('|')[0]}|Data|{s.split('|')[1]}|" for s in steps]
    else:
        data = book()
        full = [f"{s.split('|')[0]}|Grid|{'|'.join(s.split('|')[1:])}" + ("|" if s.count("|") == 1 else "")
                for s in steps]
    got = excel.operate(data, full, name=f"structure-{case}")
    entry: dict = {"steps": steps, "outcome": got.outcome, "detail": got.detail}
    if got.ok and got.saved is not None:
        entry["saved"] = facts(got.saved.read_bytes())
    print(case, got.outcome, got.detail, flush=True)
    return entry


def again(names: list[str]) -> int:
    """The named cases done again, their entries replaced in the observations (a case whose
    Excel quit mid-run, -609, is measured again without the whole run)."""
    observed = json.loads(OUT.read_text(encoding="utf-8"))
    known = dict(CASES + EXTRA_CASES + MOVE_CASES + GRID_MOVE_AGAIN)
    unknown = [n for n in names if n not in known]
    if unknown:
        print("no such case:", ", ".join(unknown), file=sys.stderr)
        return 2
    write_inputs()
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        if any(n.startswith("extra_") for n in names):
            # the extra cases are compared with what Excel saves of their workbook unchanged
            extra = extras()
            observed["extra_input"] = facts(extra)
            got = excel.resave(extra, name="structure-extra-input")
            observed.pop("extra_input_saved", None)
            if got.ok and got.saved is not None:
                observed["extra_input_saved"] = facts(got.saved.read_bytes())
            print("extra input", got.outcome, got.detail, flush=True)
        for name in names:
            observed["cases"][name] = run_case(excel, name, known[name])
    OUT.write_text(json.dumps(observed, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print("wrote", OUT)
    return 0


def measure_moves() -> int:
    """The move cases (round 61, r61-rows2): the move workbook's input and its cases, and
    Grid's cases again by the menu path, added to the observations."""
    observed = json.loads(OUT.read_text(encoding="utf-8"))
    write_inputs()
    data = moves()
    observed["move_input"] = facts(data)
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        got = excel.resave(data, name="structure-move-input")
        observed.pop("move_input_saved", None)
        if got.ok and got.saved is not None:
            observed["move_input_saved"] = facts(got.saved.read_bytes())
        print("move input", got.outcome, got.detail, flush=True)
        back = returned()
        observed["returned_input"] = facts(back)
        got = excel.operate(back, RETURNED_STEPS, name="structure-returned")
        observed["returned"] = {"steps": RETURNED_STEPS, "outcome": got.outcome, "detail": got.detail,
                                **({"saved": facts(got.saved.read_bytes())} if got.ok and got.saved else {})}
        print("returned", got.outcome, got.detail, flush=True)
        for case, steps in MOVE_CASES + GRID_MOVE_AGAIN:
            observed["cases"][case] = run_case(excel, case, steps)
            OUT.write_text(json.dumps(observed, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    OUT.write_text(json.dumps(observed, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print("wrote", OUT)
    return 0


def main() -> int:
    if sys.argv[1:] == ["--moves"]:
        return measure_moves()
    if len(sys.argv) == 3 and sys.argv[1] == "--roundtrip":
        return roundtrip(Path(sys.argv[2]))
    if len(sys.argv) == 3 and sys.argv[1] == "--only":
        return again(sys.argv[2].split(","))
    write_inputs()
    observed: dict = {
        "_about": (
            "What Excel for Mac (en_US, -AppleLocale for the run) makes of inserting, deleting and moving "
            "whole rows and columns of the sheet Grid (round 61, r61-rows): 'input' is the made-up workbook's "
            "facts (sheets Grid, Refs, Tail; Refs refers to Grid's cells in each form), 'input_saved' what Excel "
            "saves of it unchanged (its own normalising, to compare cases with), each case's 'steps' "
            "Excel's own steps (insert into / delete range with a shift, cut + insert for a move), its "
            "'outcome' (refused: Excel's alert, its text the detail) and 'saved' the facts of what Excel saved. "
            "'extra_input' a second workbook (sheet Data: styled cells, names relative along one axis, a table Pairs with a value beside its first data row) whose cases are named extra_*; 'repro' is the brief's Controls/Summary workbook with column B of Controls deleted. Regenerate "
            "with caffeinate -d -i -u python3 crates/ooxml-oracle/excel/probes/structure_probe.py."),
        "excel": oracle_version(),
        "locale": LOCALE,
    }
    data = book()
    observed["input"] = facts(data)
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        got = excel.resave(data, name="structure-input")
        observed["input_resave"] = got.outcome
        if got.ok and got.saved is not None:
            observed["input_saved"] = facts(got.saved.read_bytes())
        print("input", got.outcome, got.detail, flush=True)
        cases: dict = {}
        for case, steps in CASES:
            cases[case] = run_case(excel, case, steps)
        extra = extras()
        observed["extra_input"] = facts(extra)
        got = excel.resave(extra, name="structure-extra-input")
        if got.ok and got.saved is not None:
            observed["extra_input_saved"] = facts(got.saved.read_bytes())
        print("extra input", got.outcome, got.detail, flush=True)
        for case, steps in EXTRA_CASES:
            cases[case] = run_case(excel, case, steps)
        observed["cases"] = cases
        small = repro()
        observed["repro_input"] = facts(small)
        got = excel.operate(small, ["delete_columns|Controls|B:B|"], name="structure-repro")
        observed["repro"] = {"outcome": got.outcome, "detail": got.detail,
                             **({"saved": facts(got.saved.read_bytes())} if got.ok and got.saved else {})}
        print("repro", got.outcome, got.detail, flush=True)
    OUT.write_text(json.dumps(observed, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print("wrote", OUT)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
