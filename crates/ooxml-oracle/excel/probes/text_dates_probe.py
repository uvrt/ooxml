#!/usr/bin/env python3
"""What Excel makes of text that is a date, a date and time, or a number (E3-3b2, `coerce`): a
made-up workbook, one row per text -- column A the text, column B ``=VALUE(A1)`` and column C
``=DATEVALUE(A1)``, calculated on open -- read as Excel gives each value (``value of``: a
serial or number, or the error), under each locale Excel is started in (``Session.launch``,
``-AppleLocale`` for the run only: nothing of the machine's settings changes).

xlsx-agent 0.1 reads such text only when a derive opts in (``coerce``: ``text_number``,
``text_date`` with the locale's day order): the observation is what that reading is compared
with, text by text and locale by locale.

    python crates/ooxml-oracle/excel/probes/text_dates_probe.py [locale ...]

writes crates/ooxml-oracle/excel/observations/text-dates-excel.json (default locales: en_US,
nl_BE, fr_FR, de_CH, ja_JP).
"""

from __future__ import annotations

import io
import json
import sys
import zipfile
from pathlib import Path
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "text-dates-excel.json"

LOCALES = ("en_US", "nl_BE", "fr_FR", "de_CH", "ja_JP")

#: Dates and dates with times as text: ISO 8601 (with a space or a T, seconds and fractions),
#: each day order with `/`, `-` and `.`, two-digit years, days that do not exist, the 1900
#: leap day, years before 1900, and text that is not a date.
DATES = (
    "2026-01-05", "2026-01-05 10:30", "2026-01-05T10:30", "2026-01-05 10:30:15", "2026-01-05T10:30:15",
    "2026-01-05T10:30:15.250", "2026-01-05 23:59:59.999", " 2026-03-01 ", "2026-1-5", "2026-02-30",
    "05/01/2026", "5/1/2026", "13/01/2026", "01/13/2026", "05-01-2026", "05.01.2026", "5.1.2026",
    "2026/01/05", "2026.01.05", "2026-01-05Z", "05/01/26", "5.1.26", "31/12/2026", "12/31/2026",
    "29/02/2028", "29/02/2027", "1900-02-28", "1900-02-29", "1900-03-01", "1899-12-31", "1904-01-01",
    "9999-12-31", "10:30", "2026-01-05 25:00", "Jan 5, 2026", "5 Jan 2026", "soon",
    # year first, written otherwise; what is no day; month names (lane fx-f13b, DATEVALUE)
    "2026/1/5", "2026-1-05", "2026-01-5", "2026/01/05 10:30", "2026-01-05 1:30", "2026-01-05 10:30 PM", "2026-01-05  10:30",
    "2026-01-05 24:00", "2026-01-05 10:60", "2026-01-05 10", "2026-01-05 10:30:15.5", "2026-01-05 10:30:60", "2026-01-05 ",
    "2026-01", "2026/01", "2026-1", "1-2026", "1-5", "2026-13-01", "2026-00-10", "2026-01-00", "2026-01-32", "2026-04-31",
    "2024-02-29", "2025-02-29", "2026/02-03", "2026-02/03", "0026-01-05", "02026-01-05", "10000-01-01", "999-01-05",
    "100-01-05", "-2026-01-05", "2026 -01-05", "2026 - 01 - 05", "2026-001-05", "2026-01-005", "2026-01-05x", "2026-01-05 x",
    "20260105", "1900-01-01", "1900-01-00", "1900/02/29", "1899/12/31", "5 January 2026", "5-Jan-2026", "5-Jan-26",
    "5 Feb 2026", "5 Mar 2026", "5 Apr 2026", "5 May 2026", "5 Jun 2026", "5 Jul 2026", "5 Aug 2026", "5 Sep 2026",
    "5 Oct 2026", "5 Nov 2026", "5 Dec 2026", "5", "46027", "",
)
#: Numbers as text: grouped, signed, percent, exponents, other separators, other scripts.
NUMBERS = (
    "1,234.5", "1.234,5", "1 234,5", "1 234,5", "1'234.5", "-7", "+3.25", " 42 ", "12%", "12,5%",
    "0.1%", "1e3", "1E+2", "1e-3%", ".5", ",5", "3.", "007", "-0", "1,23", "4,5", "1,234,567",
    "١٢٣", "12abc", "1e400",
)


def cases() -> list[tuple[str, str]]:
    return [("date", t) for t in DATES] + [("number", t) for t in NUMBERS]


def workbook(rows: list[tuple[str, str]]) -> bytes:
    body = []
    for n, (_, text) in enumerate(rows, 1):
        body.append(f'<row r="{n}"><c r="A{n}" t="inlineStr"><is><t xml:space="preserve">{escape(text)}</t></is></c>'
                    f'<c r="B{n}"><f>VALUE(A{n})</f></c><c r="C{n}"><f>DATEVALUE(A{n})</f></c></row>')
    sheet = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
             '<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">'
             f'<sheetData>{"".join(body)}</sheetData></worksheet>')
    parts = {
        "[Content_Types].xml": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
            '<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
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
            '<sheets><sheet name="Txt" sheetId="1" r:id="rId1"/></sheets>'
            '<calcPr calcId="191029" fullCalcOnLoad="1"/></workbook>'),
        "xl/_rels/workbook.xml.rels": (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>'
            '</Relationships>'),
        "xl/worksheets/sheet1.xml": sheet,
    }
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, text in parts.items():
            archive.writestr(name, text)
    return out.getvalue()


def measure(locale: str, rows: list[tuple[str, str]]) -> dict[str, str] | str:
    """Each B and C cell's value as Excel gives it, by address; the outcome when not ok."""
    shown_file = oracle.ORACLE_DIR / f"text-dates-{locale}-shown.txt"
    shown_file.unlink(missing_ok=True)
    with oracle.session() as excel:
        excel.launch(locale, locale.split("_")[0] + "-" + locale.split("_")[-1])
        outcome = excel.operate(workbook(rows), [f"read|Txt|B1:C{len(rows)}|{shown_file}"],
                                name=f"text-dates-{locale}", script=oracle.VALUES_SCRIPT)
    if outcome.outcome != "ok" or not shown_file.exists():
        return f"{outcome.outcome} {outcome.detail}"
    out = {}
    for line in shown_file.read_text(encoding="utf-8").splitlines():
        address, _, value = line.partition("\t")
        if address[:1] in "BC" and address[1:].isdigit():
            out[address] = value
    return out


def main(argv: list[str]) -> int:
    locales = tuple(argv) or LOCALES
    rows = cases()
    measured = {}
    for locale in locales:
        found = measure(locale, rows)
        if isinstance(found, str):
            print(f"Excel under {locale}: {found}")
            return 1
        measured[locale] = [{"kind": kind, "text": text, "value": found.get(f"B{n}"),
                             "datevalue": found.get(f"C{n}")}
                            for n, (kind, text) in enumerate(rows, 1)]
    observed = {
        "_about": (
            "What Excel for Mac makes of text that is a date, a date and time, or a number (E3-3b2, "
            "xlsx_derive's coerce): per locale Excel was started in (-AppleLocale for the run), each "
            "text's =VALUE() and =DATEVALUE(), calculated on open, as Excel gives the value (a serial "
            "or number; an error as Excel's AppleScript gives it). Regenerate with python "
            "crates/ooxml-oracle/excel/probes/text_dates_probe.py."),
        "excel": oracle_version(),
        "locales": measured,
    }
    OUT.write_text(json.dumps(observed, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"wrote {OUT}: {len(rows)} texts under {', '.join(locales)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
