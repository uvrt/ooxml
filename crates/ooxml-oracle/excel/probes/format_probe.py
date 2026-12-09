#!/usr/bin/env python3
"""What Excel for Mac (en_US) makes of the cell formats xlsx_format writes (Phase 4 ph4-xf, 2026-12-09).

Two questions, each a made-up workbook of one sheet ``F`` given to Excel, opened and saved again:

* **number formats (M1)**: is a custom number format code Excel's own dialog would not take
  (an unclosed quote or bracket, five sections, a letter that is no part of a format, a trailing
  escape) opened without a repair, and what does the cell show?  Each code in a workbook of its
  own, the number 1234.5 in A1 formatted with it (``numFmtId`` 164), a control ``0.0`` beside them.
* **cell formats (M4)**: the forms xlsx_format writes -- a font's parts in Excel's order with an
  ``rgb`` colour, a solid fill (``fgColor rgb``, ``bgColor indexed="64"``), thin borders with the
  automatic colour (``indexed="64"``), an alignment, ``protection locked="0"``, each ``apply*`` flag
  only where the part differs from the cell style, and a named cell style applied -- in one
  workbook: opened without a repair, and each cell's format as Excel saved it (its font, fill,
  border, alignment, protection and number format code, resolved from the saved styles).

    caffeinate -d -i -u python3 crates/ooxml-oracle/excel/probes/format_probe.py

writes crates/ooxml-oracle/excel/observations/format-excel.json.
"""

from __future__ import annotations

import io
import json
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree as ET
from xml.sax.saxutils import quoteattr

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "format-excel.json"
LOCALE = "en_US"
SML = "application/vnd.openxmlformats-officedocument.spreadsheetml."
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
DECL = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'

#: Codes Excel's Format Cells dialog would refuse, or might; ``0.0`` the control.
CODES = {
    "control": "0.0",
    "open_quote": '"abc',
    "open_bracket": "[Red",
    "five_sections": "0;0;0;0;0",
    "letters": "qqq",
    "trailing_backslash": "0\\",
    "trailing_underscore": "0_",
    "trailing_star": "0*",
    "two_points": "0.0.0",
    "bad_locale": "[$-xyz]0",
    "bad_condition": "[>=abc]0",
}

#: The cell formats xlsx_format writes, each a cell of row 1 (A1, B1, ...): the font, fill,
#: border, alignment, protection and number format given as written.  Fonts 0, fills 0-1,
#: borders 0 and the cell style formats are the base's.
FONTS = [
    '<font><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font>',
    '<font><b/><sz val="11"/><color rgb="FF1F3864"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font>',
    '<font><i/><sz val="14"/><color theme="1"/><name val="Arial"/></font>',
    '<font><b/><sz val="13"/><color theme="3"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font>',
]
FILLS = [
    '<fill><patternFill patternType="none"/></fill>',
    '<fill><patternFill patternType="gray125"/></fill>',
    '<fill><patternFill patternType="solid"><fgColor rgb="FFDDEBF7"/><bgColor indexed="64"/></patternFill></fill>',
]
BORDERS = [
    "<border><left/><right/><top/><bottom/><diagonal/></border>",
    '<border><left/><right/><top/><bottom style="thin"><color indexed="64"/></bottom><diagonal/></border>',
    '<border><left style="thin"><color indexed="64"/></left><right style="thin"><color indexed="64"/></right>'
    '<top style="thin"><color indexed="64"/></top><bottom style="thin"><color indexed="64"/></bottom><diagonal/>'
    "</border>",
]
STYLE_XFS = [
    '<xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>',
    '<xf numFmtId="0" fontId="3" fillId="0" borderId="1" applyNumberFormat="0" applyFill="0" '
    'applyAlignment="0" applyProtection="0"/>',
]
CELL_STYLES = ('<cellStyle name="Heading 2" xfId="1" builtinId="17"/>'
               '<cellStyle name="Normal" xfId="0" builtinId="0"/>')
#: (cell, its xf as xlsx_format writes it).
CELLS = [
    ("A1", '<xf numFmtId="0" fontId="1" fillId="2" borderId="1" xfId="0" applyFont="1" applyFill="1" '
           'applyBorder="1" applyAlignment="1"><alignment horizontal="center"/></xf>'),
    ("B1", '<xf numFmtId="164" fontId="2" fillId="0" borderId="2" xfId="0" applyNumberFormat="1" applyFont="1" '
           'applyBorder="1"/>'),
    ("C1", '<xf numFmtId="4" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" '
           'applyAlignment="1" applyProtection="1"><alignment vertical="top" wrapText="1"/>'
           '<protection locked="0"/></xf>'),
    ("D1", '<xf numFmtId="0" fontId="3" fillId="0" borderId="1" xfId="1"/>'),
    ("E1", '<xf numFmtId="0" fontId="3" fillId="2" borderId="1" xfId="1" applyFill="1"/>'),
]
NUMFMTS = '<numFmts count="1"><numFmt numFmtId="164" formatCode="0.000"/></numFmts>'


def package(sheet: str, styles: str) -> bytes:
    parts = {
        "[Content_Types].xml": (
            DECL + '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            f'<Override PartName="/xl/workbook.xml" ContentType="{SML}sheet.main+xml"/>'
            f'<Override PartName="/xl/worksheets/sheet1.xml" ContentType="{SML}worksheet+xml"/>'
            f'<Override PartName="/xl/styles.xml" ContentType="{SML}styles+xml"/></Types>'),
        "_rels/.rels": (
            DECL + '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>'),
        "xl/workbook.xml": (
            DECL + f'<workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets>'
            '<sheet name="F" sheetId="1" r:id="rId1"/></sheets></workbook>'),
        "xl/_rels/workbook.xml.rels": (
            DECL + '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            f'<Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/>'
            f'<Relationship Id="rId2" Type="{REL}/styles" Target="styles.xml"/></Relationships>'),
        "xl/worksheets/sheet1.xml": sheet,
        "xl/styles.xml": styles,
    }
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in parts.items():
            archive.writestr(name, text)
    return out.getvalue()


def styles(numfmts: str, xfs: list[str]) -> str:
    return (DECL + f'<styleSheet xmlns="{MAIN}">{numfmts}'
            f'<fonts count="{len(FONTS)}">{"".join(FONTS)}</fonts>'
            f'<fills count="{len(FILLS)}">{"".join(FILLS)}</fills>'
            f'<borders count="{len(BORDERS)}">{"".join(BORDERS)}</borders>'
            f'<cellStyleXfs count="{len(STYLE_XFS)}">{"".join(STYLE_XFS)}</cellStyleXfs>'
            f'<cellXfs count="{len(xfs)}">{"".join(xfs)}</cellXfs>'
            f'<cellStyles count="2">{CELL_STYLES}</cellStyles></styleSheet>')


def sheet(cells: list[tuple[str, int]], value: str = "1234.5") -> str:
    row = "".join(f'<c r="{ref}" s="{style}"><v>{value}</v></c>' for ref, style in cells)
    last = cells[-1][0]
    return (DECL + f'<worksheet xmlns="{MAIN}"><dimension ref="A1:{last}"/>'
            f'<sheetData><row r="1">{row}</row></sheetData></worksheet>')


def code_book(code: str) -> bytes:
    numfmts = f'<numFmts count="1"><numFmt numFmtId="164" formatCode={quoteattr(code)}/></numFmts>'
    xfs = ['<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>',
           '<xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>']
    return package(sheet([("A1", 1)]), styles(numfmts, xfs))


def formats_book() -> bytes:
    xfs = ['<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>'] + [xf for _, xf in CELLS]
    return package(sheet([(ref, n) for n, (ref, _) in enumerate(CELLS, 1)]), styles(NUMFMTS, xfs))


def q(tag: str) -> str:
    return f"{{{MAIN}}}{tag}"


def resolved(path: Path) -> dict:
    """Each cell of row 1's format as the saved file gives it: its parts, as XML text."""
    with zipfile.ZipFile(path) as archive:
        names = archive.namelist()
        styles_name = next(n for n in names if n.endswith("styles.xml"))
        root = ET.fromstring(archive.read(styles_name))
        sheet_root = ET.fromstring(archive.read("xl/worksheets/sheet1.xml"))
    codes = {n.get("numFmtId"): n.get("formatCode") for n in root.iter(q("numFmt"))}
    lists = {}
    for tag in ("font", "fill", "border"):
        found = root.find(q(tag + "s"))
        lists[tag] = list(found) if found is not None else []
    xfs = list(root.find(q("cellXfs")))
    style_xfs = list(root.find(q("cellStyleXfs")))
    names = {c.get("xfId"): c.get("name") for c in root.iter(q("cellStyle"))}

    def text(node) -> str | None:
        if node is None:
            return None
        return ET.tostring(node, encoding="unicode").replace(f"ns0:", "").replace(f' xmlns:ns0="{MAIN}"', "")

    out = {}
    for c in sheet_root.iter(q("c")):
        xf = xfs[int(c.get("s", "0"))]
        number = xf.get("numFmtId", "0")
        out[c.get("r")] = {
            "xf": text(xf),
            "number_format": codes.get(number, f"builtin {number}"),
            "font": text(lists["font"][int(xf.get("fontId", "0"))]),
            "fill": text(lists["fill"][int(xf.get("fillId", "0"))]),
            "border": text(lists["border"][int(xf.get("borderId", "0"))]),
            "style": names.get(xf.get("xfId", "0")),
            "style_xf": text(style_xfs[int(xf.get("xfId", "0"))]),
        }
    return out


def main() -> int:
    observed: dict = {
        "what": "xlsx_format's cell formats and unusual number format codes, opened and saved by Excel "
                "(ph4-xf, M1 and M4)",
        "excel": oracle_version(),
        "locale": LOCALE,
        "codes": {},
    }
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        for name, code in CODES.items():
            data = code_book(code)
            shown_file = oracle.ORACLE_DIR / f"fmt-code-{name}-shown.txt"
            shown_file.unlink(missing_ok=True)
            got = excel.operate(data, [f"text|F|A1:A1|{shown_file}"], name=f"fmt-code-{name}",
                                script=oracle.VALUES_SCRIPT)
            entry: dict = {"code": code, "outcome": got.outcome, "detail": got.detail}
            if shown_file.exists():
                lines = [line.split("\t") for line in shown_file.read_text().splitlines() if line]
                entry["shown"] = lines[0][1] if lines and len(lines[0]) > 1 else None
            if got.ok and got.saved is not None:
                entry["saved_code"] = resolved(got.saved)["A1"]["number_format"]
            observed["codes"][name] = entry
            print(name, repr(code), got.outcome, entry.get("shown"), flush=True)
        given = formats_book()
        got = excel.resave(given, name="fmt-cells")
        observed["cells"] = {"outcome": got.outcome, "detail": got.detail,
                             "given": {ref: xf for ref, xf in CELLS}}
        if got.ok and got.saved is not None:
            observed["cells"]["saved"] = resolved(got.saved)
        print("cells", got.outcome, flush=True)
    OUT.write_text(json.dumps(observed, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print("wrote", OUT)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
