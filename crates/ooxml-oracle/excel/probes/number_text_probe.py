#!/usr/bin/env python3
"""What Excel shows of a cell's value through its number format (X1, the formatted text a
workbook source gives): a made-up workbook, one row per value and format code -- column A the
code as text, column B the value with the code as its number format, the column wide enough
that no number turns into ``####`` -- opened by Excel and each B cell's text read as Excel
shows it (``string value``, Range.Text: ``excel_values.applescript``'s ``text`` step).

Excel shows numbers with the machine's separators and dates with its language's names: the
observation records the system locale it was measured under (``locale``), and the formatter is
compared under that locale (``ooxml_numfmt``'s tests read it back).

    python crates/ooxml-oracle/excel/probes/number_text_probe.py
    python crates/ooxml-oracle/excel/probes/number_text_probe.py --locale en_US

writes crates/ooxml-oracle/excel/observations/number-text-excel.json under the system locale,
or number-text-excel-en_US.json with Excel started in that locale and English for the run
(``Session.launch``: nothing of the machine's settings changes; without ``--locale`` Excel is
started in the system locale the same way).
"""

from __future__ import annotations

import io
import json
import subprocess
import sys
import zipfile
from pathlib import Path
from xml.sax.saxutils import escape, quoteattr

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

import oracle  # noqa: E402

OUT = HERE.parent / "observations" / "number-text-excel.json"

#: Numbers shown through every code: signs, zero, halves (rounding), large and small,
#: and a serial (a date and time).
NUMBERS = (0, 1, -1, 2.5, -2.5, 0.5, 0.125, 0.005, -0.004, 1234.5, -1234.5, 1234567.891,
           0.0001234, 12345678901234.0, 1e20, 123456789012345678.0, 46027.75, 0.3333333333333333)

#: The codes: General, digits, grouping, scaling, percent, exponents, fractions, literals,
#: sections and conditions, colours, text sections, dates and times.
CODES = (
    "General", "0", "0.00", "#,##0", "#,##0.00", "0%", "0.0%", "0.00E+00", "##0.0E+0", "0.0E-0",
    "# ?/?", "# ??/??", "?/8", "0.0,,", "#,##0,", '"$"#,##0.00_);("$"#,##0.00)', "[Red]0;[Blue]-0",
    "[>=100]0;0.0", '0;-0;"zero";"text:"@', "@", "000.00", "#.##", "0.###", '"x"0"y"',
    "#,##0;(#,##0)", "0.00;-0.00;0", "\\$0.00", "0_);(0)", "d-mmm-yy", "yyyy-mm-dd hh:mm",
    "h:mm AM/PM", "[h]:mm:ss", "mm:ss.0", "General;-General", "0 \"units\"", "#,##0.00 [$€-413]",
)

#: Other values: text, booleans and errors, each through a few codes.
OTHERS = (("text", "abc"), ("bool", True), ("bool", False), ("error", "#N/A"), ("error", "#DIV/0!"))
OTHER_CODES = ("General", "0.00", "@", '0;-0;"zero";"text:"@', '0;-0;0;"[" @ "]"')

#: Where a fraction without an integer part stops showing (a numerator too long): numbers
#: around the bound through a fixed and a fitted denominator.
FRACTION_NUMBERS = (2047.0, 2048.0, 4095.0, 4096.0, 8191.0, 8192.0, 9999.0, 12345.0, 12499.0, 12500.0, 99999.0, 100000.0, 131071.0, 131072.0,
                    1234.5, 12345.5, 99999.5, 123456.5)
FRACTION_CODES = ("?/8", "?/16", "?/2", "?/?", "??/??")

#: Values a calculation left just under a half (1.15 - 1, 0.285 * 100, 1.255 * 100), and their
#: negatives: whether Excel rounds the double or its fifteen digits.
UNDER_HALVES = tuple(sign * value for value in (1.15 - 1, 0.285 * 100, 1.255 * 100) for sign in (1, -1))
UNDER_HALF_CODES = ("General", "0", "0.0", "#,##0", "0%", "0.0%")


def cases() -> list[tuple[str, object, str]]:
    """Each row: the kind of value, the value, the code."""
    out = [("number", value, code) for code in CODES for value in NUMBERS]
    out += [(kind, value, code) for code in OTHER_CODES for kind, value in OTHERS]
    out += [("number", value, code) for code in FRACTION_CODES for value in FRACTION_NUMBERS]
    out += [("number", value, code) for code in UNDER_HALF_CODES for value in UNDER_HALVES]
    return out


def cell_xml(ref: str, kind: str, value: object, style: int) -> str:
    if kind == "number":
        return f'<c r="{ref}" s="{style}"><v>{value!r}</v></c>'
    if kind == "text":
        return f'<c r="{ref}" s="{style}" t="inlineStr"><is><t>{escape(str(value))}</t></is></c>'
    if kind == "bool":
        return f'<c r="{ref}" s="{style}" t="b"><v>{int(bool(value))}</v></c>'
    return f'<c r="{ref}" s="{style}" t="e"><v>{escape(str(value))}</v></c>'


def workbook(rows: list[tuple[str, object, str]]) -> bytes:
    codes = list(dict.fromkeys(code for _, _, code in rows))
    ids = {code: 164 + n for n, code in enumerate(codes)}
    num_fmts = "".join(f'<numFmt numFmtId="{ids[c]}" formatCode={quoteattr(c)}/>' for c in codes)
    xfs = '<xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>' + "".join(
        f'<xf numFmtId="{ids[c]}" fontId="0" fillId="0" borderId="0" applyNumberFormat="1"/>' for c in codes)
    styles = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
        '<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
        f'<numFmts count="{len(codes)}">{num_fmts}</numFmts>'
        '<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>'
        '<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>'
        '<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>'
        '<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>'
        f'<cellXfs count="{len(codes) + 1}">{xfs}</cellXfs>'
        '</styleSheet>')
    body = []
    for n, (kind, value, code) in enumerate(rows, 1):
        body.append(f'<row r="{n}"><c r="A{n}" t="inlineStr"><is><t>{escape(code)}</t></is></c>'
                    f'{cell_xml(f"B{n}", kind, value, codes.index(code) + 1)}</row>')
    sheet = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
             '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
             '<cols><col min="1" max="1" width="40" customWidth="1"/>'
             '<col min="2" max="2" width="120" customWidth="1"/></cols>'
             f'<sheetData>{"".join(body)}</sheetData></worksheet>')
    parts = {
        "[Content_Types].xml": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
            '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
            '<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>'
            '</Types>'),
        "_rels/.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>'
            '</Relationships>'),
        "xl/workbook.xml": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" '
            'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">'
            '<sheets><sheet name="Fmt" sheetId="1" r:id="rId1"/></sheets></workbook>'),
        "xl/_rels/workbook.xml.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>'
            '<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>'
            '</Relationships>'),
        "xl/worksheets/sheet1.xml": sheet,
        "xl/styles.xml": styles,
    }
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in parts.items():
            archive.writestr(name, text)
    return out.getvalue()


def system_locale() -> str:
    return subprocess.run(["defaults", "read", "-g", "AppleLocale"], capture_output=True,
                          text=True).stdout.strip()


def main(argv: list[str]) -> int:
    locale = argv[argv.index("--locale") + 1] if "--locale" in argv else None
    rows = cases()
    name = f"number-text-{locale}" if locale else "number-text"
    out = OUT.with_name(f"number-text-excel-{locale}.json") if locale else OUT
    shown_file = oracle.ORACLE_DIR / f"{name}-shown.txt"
    with oracle.session() as excel:
        started = locale or system_locale()     # the session starts Excel in en_US otherwise
        excel.launch(started, started.split("_")[0] + "-" + started.split("_")[-1])
        outcome = excel.operate(workbook(rows), [f"text|Fmt|B1:B{len(rows)}|{shown_file}"], name=name,
                                script=oracle.VALUES_SCRIPT)
    if outcome.outcome != "ok" or not shown_file.exists():
        print(f"Excel: {outcome.outcome} {outcome.detail}")
        return 1
    shown = {}
    for line in shown_file.read_text(encoding="utf-8").splitlines():
        address, _, text = line.partition("\t")
        if address.startswith("B"):
            shown[int(address[1:])] = text
    observed = {
        "_about": (
            "What Excel for Mac shows of a cell's value through its number format (X1, a workbook "
            "source's formatted text): each case a cell holding the value with the code as its "
            "number format, its column wide enough for every number, read as Excel shows it "
            "(string value, Range.Text). Numbers use the machine's separators and dates its "
            "language's names: 'locale' is the system locale measured under. Regenerate with "
            "python crates/ooxml-oracle/excel/probes/number_text_probe.py."),
        "excel": oracle_version(),
        "locale": locale or system_locale(),
        "launched": bool(locale),
        "cases": [{"kind": kind, "value": value, "code": code, "shown": shown.get(n)}
                  for n, (kind, value, code) in enumerate(rows, 1)],
    }
    out.write_text(json.dumps(observed, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"wrote {out}: {len(rows)} cases")
    return 0


def oracle_version() -> str:
    plist = oracle.EXCEL_APP / "Contents" / "Info.plist"
    return subprocess.run(["defaults", "read", str(plist), "CFBundleShortVersionString"], capture_output=True,
                          text=True).stdout.strip()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
