"""A number format code given to ``xlsx_format`` reads back as given (round 72): a code is
written as a built-in id only where every locale reads that id as the code, else as the
workbook's own.  Every code the reader shows for an id 0 to 49, in each measured locale and
another, is written, saved, opened again and read in each locale.  Made-up data."""

from __future__ import annotations

import io
import re
import zipfile

from ooxml_edit.tools import Toolbox

from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS, read_cells

LOCALES = ["en-US", "nl-BE", "fr-BE", "de-DE"]
#: The ids every locale reads alike, so a code that is one of theirs is written as the id.
BUILT_IN = {0, 1, 2, 3, 4, 9, 10, 11, 12, 13, 18, 19, 45, 46, 48, 49}


def _replace(data: bytes, parts: dict[str, bytes]) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as given, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for item in given.infolist():
            made.writestr(item, parts.get(item.filename, given.read(item)))
    return out.getvalue()


def _part(data: bytes, name: str) -> str:
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        return archive.read(name).decode("utf-8")


def _ids_book(box: Toolbox) -> bytes:
    """A new workbook whose A1:A50 hold 1.5, styled with the built-in ids 0 to 49."""
    session = box.session()
    assert box.dispatch(session, "new_document", {"kind": "xlsx", "name": "ids.xlsx"}).ok
    data = session.save("d1").data
    styles = _part(data, "xl/styles.xml")
    xfs = "".join(f'<xf numFmtId="{i}" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>'
                  for i in range(50))
    styles = re.sub(r"<cellXfs[^>]*>.*?</cellXfs>", f'<cellXfs count="50">{xfs}</cellXfs>', styles, flags=re.S)
    sheet = _part(data, "xl/worksheets/sheet1.xml")
    rows = "".join(f'<row r="{i + 1}"><c r="A{i + 1}" s="{i}"><v>1.5</v></c></row>' for i in range(50))
    sheet = re.sub(r"<sheetData\s*/>|<sheetData>.*?</sheetData>", f"<sheetData>{rows}</sheetData>", sheet, flags=re.S)
    return _replace(data, {"xl/styles.xml": styles.encode(), "xl/worksheets/sheet1.xml": sheet.encode()})


def _codes(box: Toolbox, data: bytes, locale: str, target: str) -> list[str | None]:
    session = box.session(locale=locale)
    doc = session.open(data, "book.xlsx")
    rows = read_cells(session, doc, target, formats=True)["data"]["rows"]
    return [row[0].get("format") for row in rows]


def test_every_builtin_code_reads_back_as_given_in_every_locale():
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        ids = _ids_book(box)
        codes: list[str] = []
        for locale in LOCALES:
            for code in _codes(box, ids, locale, "Sheet1!A1:A50"):
                if code is not None and code not in codes:
                    codes.append(code)
        assert "#,##0.00_);(#,##0.00)" in codes, "id 39 as Excel shows it"
        codes += ["#,##0.00;(#,##0.00)", "#,##0 ;[Red](#,##0)"]  # §18.8.30's spellings
        session = box.session()
        assert box.dispatch(session, "new_document", {"kind": "xlsx", "name": "made.xlsx"}).ok
        cells = [{"address": f"Sheet1!A{n}", "number": -1234.5} for n in range(1, len(codes) + 1)]
        assert box.dispatch(session, "xlsx_set_cells", {"doc": "d1", "cells": cells}).ok
        for n, code in enumerate(codes, 1):
            done = box.dispatch(session, "xlsx_format", {"doc": "d1", "target": [f"Sheet1!A{n}"],
                                                         "number_format": code})
            assert done.ok, (code, done.error)
        made = session.save("d1").data
        styles, sheet = _part(made, "xl/styles.xml"), _part(made, "xl/worksheets/sheet1.xml")
        xf_ids = [int(i) for i in re.findall(r'<xf numFmtId="(\d+)"', styles.split("<cellXfs", 1)[1])]
        written = [xf_ids[int(s or 0)] for s in re.findall(r'<c r="A\d+"(?: s="(\d+)")?', sheet)]
        assert {i for i in written if i < 164} == BUILT_IN
        own = dict(re.findall(r'<numFmt numFmtId="(\d+)" formatCode="([^"]*)"', styles))
        assert "#,##0.00_);(#,##0.00)" in [c.replace("&quot;", '"') for c in own.values()], \
            "id 39's code as Excel shows it is the workbook's own"
        for locale in LOCALES:
            assert _codes(box, made, locale, f"Sheet1!A1:A{len(codes)}") == codes, locale
