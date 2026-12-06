#!/usr/bin/env python3
"""What Excel does with the values `xlsx_set_cells` writes (E5-1b), under en_US:

1. **Typed dates.**  Dates, dates and times and times of day typed into cells of General,
   percentage, currency, accounting, number and custom formats (Excel's AppleScript `value`,
   as typed): the number format each cell has after Excel saves it, and the value it stores
   (the millisecond rounding of a typed time).
2. **Rich text and line breaks.**  A cell of runs, each with the cell's whole font and its
   own marks (as `xlsx_set_cells` writes `markdown`), a cell of lines in a wrapping format
   in a row without a height of its own, and one in a row of a fixed height
   (`customHeight`): whether Excel opens the file without a repair, what it keeps of the
   runs on a save, and each row's height after it.

    python crates/ooxml-oracle/excel/probes/set_cells_probe.py

writes crates/ooxml-oracle/excel/observations/set-cells-excel.json.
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

OUT = HERE.parent / "observations" / "set-cells-excel.json"
LOCALE = "en_US"
X = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"

#: The cell formats typed into, one row each: (label, numFmtId, custom code or None).
FORMATS = (
    ("General", 0, None), ("0.00", 2, None), ("#,##0.00", 4, None), ("currency 5", 5, None),
    ("currency 7", 7, None), ("accounting 44", 44, None), ("percent 9", 9, None),
    ("percent 10", 10, None), ("scientific 11", 11, None), ("fraction 12", 12, None),
    ("short date 14", 14, None), ("time 20", 20, None), ("text 49", 49, None),
    ("custom 0.0", 164, "0.0"), ("custom $", 165, '"$"#,##0.00'), ("custom yyyy-mm-dd", 166, "yyyy-mm-dd"),
    ("custom h:mm:ss", 167, "h:mm:ss"),
)
#: What is typed, one column each.
TYPED = ("2026-01-05", "1/5/2026", "2026-01-05 14:30", "2026-01-05 14:30:15", "14:30", "14:30:15",
         "14:30:15.1234", "14:30:15.12345", "0:00:00.0005", "0:00:00.0004", "23:59:59.9996")


def _column(n: int) -> str:
    return chr(ord("A") + n)


def package(sheet: str, styles: str, strings: str | None = None) -> bytes:
    types = ('<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.'
             'spreadsheetml.styles+xml"/>')
    rels = '<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>'
    if strings is not None:
        types += ('<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-'
                  'officedocument.spreadsheetml.sharedStrings+xml"/>')
        rels += ('<Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/'
                 'relationships/sharedStrings" Target="sharedStrings.xml"/>')
    parts = {
        "[Content_Types].xml": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
            '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
            f'{types}</Types>'),
        "_rels/.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>'
            '</Relationships>'),
        "xl/workbook.xml": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" '
            'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">'
            '<sheets><sheet name="D" sheetId="1" r:id="rId1"/></sheets></workbook>'),
        "xl/_rels/workbook.xml.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>'
            f'{rels}</Relationships>'),
        "xl/worksheets/sheet1.xml": sheet,
        "xl/styles.xml": styles,
    }
    if strings is not None:
        parts["xl/sharedStrings.xml"] = strings
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in parts.items():
            archive.writestr(name, text)
    return out.getvalue()


def styles(xfs: list[str], codes: list[tuple[int, str]]) -> str:
    fmts = "".join(f'<numFmt numFmtId="{i}" formatCode="{c.replace(chr(34), "&quot;")}"/>' for i, c in codes)
    return ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
            + (f'<numFmts count="{len(codes)}">{fmts}</numFmts>' if codes else "")
            + '<fonts count="1"><font><sz val="12"/><color theme="1"/><name val="Calibri"/>'
            '<family val="2"/><scheme val="minor"/></font></fonts>'
            '<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill '
            'patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/>'
            '<bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" '
            'fillId="0" borderId="0"/></cellStyleXfs>'
            f'<cellXfs count="{len(xfs)}">{"".join(xfs)}</cellXfs>'
            '<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>'
            '</styleSheet>')


def sheet_xml(rows: str, extra: str = "") -> str:
    return ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
            f'<sheetData>{rows}</sheetData>{extra}</worksheet>')


def xf(number: int, wrap: bool = False) -> str:
    apply = ' applyNumberFormat="1"' if number else ""
    if wrap:
        return (f'<xf numFmtId="{number}" fontId="0" fillId="0" borderId="0" xfId="0"{apply} '
                'applyAlignment="1"><alignment wrapText="1"/></xf>')
    return f'<xf numFmtId="{number}" fontId="0" fillId="0" borderId="0" xfId="0"{apply}/>'


def dates_book() -> tuple[bytes, list[str]]:
    """Row n+1 is format n, its cells B.. styled with it and empty; the steps type each text."""
    xfs = [xf(0)] + [xf(number) for _, number, _ in FORMATS]
    codes = [(number, code) for _, number, code in FORMATS if code is not None]
    rows = []
    steps = []
    for n, _ in enumerate(FORMATS):
        r = n + 1
        cells = "".join(f'<c r="{_column(k + 1)}{r}" s="{n + 1}"/>' for k in range(len(TYPED)))
        rows.append(f'<row r="{r}">{cells}</row>')
        steps += [f"text|D|{_column(k + 1)}{r}|{text}" for k, text in enumerate(TYPED)]
    return package(sheet_xml("".join(rows)), styles(xfs, codes)), steps


#: The cell's font as each run's properties, in Excel's order (b, i, strike, sz, color, rFont, family, scheme).
FONT = '<sz val="12"/><color theme="1"/><rFont val="Calibri"/><family val="2"/><scheme val="minor"/>'


def rich_book() -> tuple[bytes, list[str]]:
    """A1: runs (bold, plain, italic, struck, bold italic) with the whole font; A2: lines in a
    wrapping format, row 2 without a height; A3: the same lines, row 3 of a fixed height (15);
    A4: runs whose rPr holds only the mark (what Excel shows in its default font)."""
    runs = (f'<si><r><rPr><b/>{FONT}</rPr><t>Total</t></r><r><rPr>{FONT}</rPr><t xml:space="preserve"> due </t></r>'
            f'<r><rPr><i/>{FONT}</rPr><t>now</t></r><r><rPr>{FONT}</rPr><t xml:space="preserve">, </t></r>'
            f'<r><rPr><strike/>{FONT}</rPr><t>old</t></r><r><rPr>{FONT}</rPr><t xml:space="preserve"> </t></r>'
            f'<r><rPr><b/><i/>{FONT}</rPr><t>both</t></r></si>')
    lines = '<si><t xml:space="preserve">• one\n• two\n    • nested\n1. first</t></si>'
    bare = '<si><r><rPr><b/></rPr><t>Bold</t></r><r><t xml:space="preserve"> plain</t></r></si>'
    strings = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
               '<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="4" uniqueCount="3">'
               f'{runs}{lines}{bare}</sst>')
    rows = ('<row r="1"><c r="A1" t="s"><v>0</v></c></row>'
            '<row r="2"><c r="A2" s="1" t="s"><v>1</v></c></row>'
            '<row r="3" ht="15" customHeight="1"><c r="A3" s="1" t="s"><v>1</v></c></row>'
            '<row r="4"><c r="A4" t="s"><v>2</v></c></row>')
    book = package(sheet_xml(rows), styles([xf(0), xf(0, wrap=True)], []), strings)
    # A step that changes nothing the probe reads, so Excel saves the workbook as its own.
    return book, ["text|D|C1|x"]


def saved_parts(path: Path) -> dict[str, ElementTree.Element]:
    with zipfile.ZipFile(path) as archive:
        names = archive.namelist()
        return {name: ElementTree.fromstring(archive.read(name)) for name in names
                if name in ("xl/worksheets/sheet1.xml", "xl/styles.xml", "xl/sharedStrings.xml")}


def formats_of(styles_root: ElementTree.Element) -> tuple[list[int], dict[int, str]]:
    ids = [int(x.get("numFmtId", "0")) for x in styles_root.find(X + "cellXfs").findall(X + "xf")]
    codes = {int(n.get("numFmtId")): n.get("formatCode") for n in styles_root.iter(X + "numFmt")}
    return ids, codes


def read_dates(path: Path) -> list[dict]:
    parts = saved_parts(path)
    ids, codes = formats_of(parts["xl/styles.xml"])
    strings = [ "".join(t.text or "" for t in si.iter(X + "t"))
               for si in parts.get("xl/sharedStrings.xml", ElementTree.Element("x")).findall(X + "si")]
    cells = {c.get("r"): c for c in parts["xl/worksheets/sheet1.xml"].iter(X + "c")}
    out = []
    for n, (label, number, code) in enumerate(FORMATS):
        for k, text in enumerate(TYPED):
            c = cells.get(f"{_column(k + 1)}{n + 1}")
            fmt = ids[int(c.get("s", "0"))] if c is not None else None
            v = c.find(X + "v") if c is not None else None
            stored = None if v is None else v.text
            if c is not None and c.get("t") == "s" and stored is not None:
                stored = "text: " + strings[int(stored)]
            out.append({"format": label, "typed": text, "numFmtId": fmt,
                        "code": codes.get(fmt) if fmt is not None and fmt >= 164 else None,
                        "stored": stored})
    return out


def read_rich(path: Path) -> dict:
    parts = saved_parts(path)
    sheet = parts["xl/worksheets/sheet1.xml"]
    rows = {r.get("r"): {k: r.get(k) for k in ("ht", "customHeight") if r.get(k) is not None}
            for r in sheet.iter(X + "row")}
    items = []
    for si in parts["xl/sharedStrings.xml"].findall(X + "si"):
        runs = []
        for r in si.findall(X + "r"):
            props = r.find(X + "rPr")
            runs.append({"text": "".join(t.text or "" for t in r.iter(X + "t")),
                         "rPr": [re.sub(r"\{.*\}", "", p.tag) + ("" if p.get("val") is None else "=" + p.get("val"))
                                 for p in (props if props is not None else [])]})
        items.append(runs or "".join(t.text or "" for t in si.iter(X + "t")))
    return {"rows": rows, "items": items}


#: What the measurement showed beyond the records (2026-12-06), kept with them.
NOTES = (
    "custom yyyy-mm-dd and h:mm:ss rows: Excel saved code 166 as yyyy\\-mm\\-dd, and took custom 167 "
    "h:mm:ss (a built-in's code) as built-in 21: a typed date there got 14, a date and time 22. "
    "xlsx_set_cells keeps 0.1's refusal for a custom time format given a date (main's ruling 2026-12-06: "
    "the tool never replaces a format the user chose; its way out gives format). Fraction-of-a-second "
    "times got 47 (mm:ss.0); 0.1 gives 21/22 by design. Row 3's fixed height (ht 15) was saved as 20 and "
    "not grown; row 2 without a height grew to 68."
)


def dump(observed: dict) -> str:
    """The observation as JSON, one value per line ('dates': one entry per line)."""
    parts = []
    for key, value in observed.items():
        if key == "dates":
            inner = ",\n  ".join(json.dumps(e, ensure_ascii=False) for e in value)
            parts.append(f" {json.dumps(key)}: [\n  {inner}\n ]")
        else:
            parts.append(f" {json.dumps(key)}: {json.dumps(value, ensure_ascii=False)}")
    return "{\n" + ",\n".join(parts) + "\n}\n"


def main() -> int:
    observed = {
        "_about": (
            "What Excel for Mac (en_US, -AppleLocale for the run) does with what xlsx_set_cells writes (E5-1b): "
            "'dates': each text typed (AppleScript value) into an empty cell of each number format, the cell's "
            "numFmtId after Excel's save and the value stored; 'rich': a workbook of rich text runs with the "
            "cell's whole font, lines in a wrapping format in a row without a height and in a row of a fixed "
            "height (customHeight, ht 15), and runs whose rPr holds only the mark, resaved: the outcome, the "
            "runs kept and each row's height. Regenerate with python "
            "crates/ooxml-oracle/excel/probes/set_cells_probe.py."),
        "excel": oracle_version(),
        "locale": LOCALE,
        "notes": NOTES,
    }
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        book, steps = dates_book()
        dated = excel.operate(book, steps, name="set-cells-dates", script=oracle.WRITE_SCRIPT)
        book, steps = rich_book()
        rich = excel.operate(book, steps, name="set-cells-rich", script=oracle.WRITE_SCRIPT)
    observed["dates_outcome"] = f"{dated.outcome} {dated.detail}".strip()
    observed["rich_outcome"] = f"{rich.outcome} {rich.detail}".strip()
    if dated.ok and dated.saved is not None:
        observed["dates"] = read_dates(dated.saved)
    if rich.ok and rich.saved is not None:
        observed["rich"] = read_rich(rich.saved)
    OUT.write_text(dump(observed), encoding="utf-8")
    print(f"wrote {OUT}: dates {observed['dates_outcome']}, rich {observed['rich_outcome']}")
    return 0 if dated.ok and rich.ok else 1


if __name__ == "__main__":
    sys.exit(main())
