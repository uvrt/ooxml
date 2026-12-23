"""``xlsx_agent.convert``: a workbook's sheets read as Markdown where the package lies (round
71, Y2).  Every workbook is made up here, with ``zipfile``."""

from __future__ import annotations

import concurrent.futures
import hashlib
import io
import os
import struct
import subprocess
import sys
import threading
import time
import zipfile
import zlib
from pathlib import Path

import pytest

import ooxml_edit.convert
from docx_agent.convert import EncryptedDocumentError as WordEncrypted
from docx_agent.convert import NotAWordPackageError
from docx_agent.convert import PackageLimitError as WordLimit
from ooxml_edit.streams import PackageStream
from xlsx_agent.convert import (
    Embedded,
    EncryptedDocumentError,
    Media,
    NotAPackageError,
    PackageLimitError,
    Picture,
    Prepared,
    open_xlsx,
)

MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PKG = "http://schemas.openxmlformats.org/package/2006/relationships"
XDR = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
CT = "application/vnd.openxmlformats-officedocument."

#: Styles: 0 General, 1 a date (14), 2 a percent (10), 3 currency (164).
STYLES = (f'<styleSheet xmlns="{MAIN}"><numFmts count="1"><numFmt numFmtId="164" formatCode="&quot;$&quot;#,##0.00"/>'
          '</numFmts><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill>'
          '<patternFill patternType="none"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1">'
          '<xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="4">'
          '<xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>'
          '<xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>'
          '<xf numFmtId="10" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>'
          '<xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs></styleSheet>')


def png(width: int, height: int) -> bytes:
    """A whole PNG of one grey, ``width`` by ``height``."""
    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    rows = b"".join(b"\0" + bytes([128]) * width for _ in range(height))
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def letters(column: int) -> str:
    out = ""
    while column:
        column, rest = divmod(column - 1, 26)
        out = chr(65 + rest) + out
    return out


def cell(at: str, value: object) -> str:
    """A cell: a str inline, ``("s", n)`` shared string n, ``(style, number)`` a styled
    number, ``("b", 1)`` a boolean, ``("e", "#DIV/0!")`` an error, a number as it is."""
    if isinstance(value, str):
        return f'<c r="{at}" t="inlineStr"><is><t>{value}</t></is></c>'
    if isinstance(value, tuple):
        kind, v = value
        if kind in ("s", "b", "e"):
            return f'<c r="{at}" t="{kind}"><v>{v}</v></c>'
        return f'<c r="{at}" s="{kind}"><v>{v}</v></c>'
    return f'<c r="{at}"><v>{value}</v></c>'


def rows(table: list[list[object]], first: int = 1) -> str:
    out = []
    for n, values in enumerate(table, first):
        cells = "".join(cell(f"{letters(k)}{n}", v) for k, v in enumerate(values, 1) if v is not None)
        out.append(f'<row r="{n}">{cells}</row>')
    return "".join(out)


def anchor(col: int, row: int, body: str) -> str:
    return (f"<xdr:oneCellAnchor><xdr:from><xdr:col>{col}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row>"
            f'<xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:ext cx="1905000" cy="952500"/>{body}<xdr:clientData/>'
            "</xdr:oneCellAnchor>")


def pic(sid: int, name: str, alt: str, blip: str) -> str:
    return (f'<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="{sid}" name="{name}" descr="{alt}"/><xdr:cNvPicPr/></xdr:nvPicPr>'
            f"<xdr:blipFill><a:blip {blip}/></xdr:blipFill><xdr:spPr/></xdr:pic>")


def rels(items: list[tuple[str, str, str]], external: frozenset[str] = frozenset()) -> str:
    mode = ' TargetMode="External"'
    body = "".join(f'<Relationship Id="{i}" Type="{R}/{k}" Target="{t}"{mode if i in external else ""}/>'
                   for i, k, t in items)
    return f'<Relationships xmlns="{PKG}">{body}</Relationships>'


#: Each sheet: name, state, its rows' XML, its drawing's anchors (or None).
Sheet = tuple[str, "str | None", str, "str | None"]


def book(sheets: list[Sheet], strings: list[str], *, main: str = CT + "spreadsheetml.sheet.main+xml") -> bytes:
    """A made-up workbook of ``sheets`` and shared ``strings``; its media: two pictures."""
    out = io.BytesIO()
    types = [("/xl/workbook.xml", main), ("/xl/styles.xml", CT + "spreadsheetml.styles+xml"),
             ("/xl/sharedStrings.xml", CT + "spreadsheetml.sharedStrings+xml")]
    listed, wrels = [], []
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for n, (name, state, xml, drawing) in enumerate(sheets, 1):
            shown = f' state="{state}"' if state else ""
            listed.append(f'<sheet name="{name}" sheetId="{n}"{shown} r:id="rId{n}"/>')
            wrels.append((f"rId{n}", "worksheet", f"worksheets/sheet{n}.xml"))
            types.append((f"/xl/worksheets/sheet{n}.xml", CT + "spreadsheetml.worksheet+xml"))
            ref = '<drawing r:id="rIdD"/>' if drawing else ""
            z.writestr(f"xl/worksheets/sheet{n}.xml",
                       f'<worksheet xmlns="{MAIN}" xmlns:r="{R}"><sheetData>{xml}</sheetData>{ref}</worksheet>')
            if drawing:
                z.writestr(f"xl/worksheets/_rels/sheet{n}.xml.rels",
                           rels([("rIdD", "drawing", f"../drawings/drawing{n}.xml")]))
                z.writestr(f"xl/drawings/drawing{n}.xml",
                           f'<xdr:wsDr xmlns:xdr="{XDR}" xmlns:a="{A}" xmlns:r="{R}">{drawing}</xdr:wsDr>')
                z.writestr(f"xl/drawings/_rels/drawing{n}.xml.rels", rels(
                    [("rIdP", "image", "../media/image1.png"), ("rIdQ", "image", "../media/image2.png"),
                     ("rIdL", "image", "https://example.invalid/made-up.png")], frozenset({"rIdL"})))
                types.append((f"/xl/drawings/drawing{n}.xml", CT + "drawing+xml"))
        k = len(sheets)
        wrels += [(f"rId{k + 1}", "styles", "styles.xml"), (f"rId{k + 2}", "sharedStrings", "sharedStrings.xml")]
        z.writestr("xl/workbook.xml", f'<workbook xmlns="{MAIN}" xmlns:r="{R}"><sheets>{"".join(listed)}</sheets></workbook>')
        z.writestr("xl/_rels/workbook.xml.rels", rels(wrels))
        z.writestr("xl/styles.xml", STYLES)
        z.writestr("xl/sharedStrings.xml", f'<sst xmlns="{MAIN}">{"".join(f"<si><t>{s}</t></si>" for s in strings)}</sst>')
        z.writestr("xl/media/image1.png", png(9, 4))
        z.writestr("xl/media/image2.png", png(16, 16))
        z.writestr("_rels/.rels", rels([("rId1", "officeDocument", "xl/workbook.xml")]))
        overrides = "".join(f'<Override PartName="{n}" ContentType="{t}"/>' for n, t in types)
        z.writestr("[Content_Types].xml", (
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            f'<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>'
            f"{overrides}</Types>"))
    return out.getvalue()


SALES = rows([["Region", ("s", 0), "Booked", "Share", "Total", "Open", "Check"],
              ["North", 12, (1, 45306), (2, 0.125), (3, 1234.5), ("b", 1), ("e", "#DIV/0!")],
              [None] * 7,
              ["South|East", 3, None, None, None, ("b", 0), None]])
DRAWING = (anchor(3, 9, pic(4, "Second", "A made-up map", 'r:embed="rIdQ"'))
           + anchor(1, 2, pic(3, "Logo", "A made-up logo", 'r:embed="rIdP"'))
           + anchor(5, 20, pic(5, "Linked", "A linked picture", 'r:link="rIdL"')))
BOOK = book([("Sales", None, SALES, DRAWING),
             ("Notes", "hidden", rows([["Note"], ["Made up"]]), None),
             ("Secret", "veryHidden", rows([["Key"], ["k1"]]), anchor(0, 0, pic(2, "Hidden logo", "Again", 'r:embed="rIdP"')))],
            ["Q1 units"])


def read_all(source, **kwargs) -> str:
    with open_xlsx(source, **kwargs) as b:
        return "".join(b.markdown())


@pytest.fixture(scope="module")
def text() -> str:
    return read_all(BOOK)


def test_sheets_read_as_tables_with_displayed_values_and_hidden_labels(text):
    assert text.startswith("Sheet: Sales\n\n| Region | Q1 units | Booked | Share | Total | Open | Check |\n")
    assert "| North | 12 | 1/15/24 | 12.50% | $1,234.50 | TRUE | #DIV/0! |\n" in text
    assert "| South\\|East | 3 |  |  |  | FALSE |  |\n" in text, "a row showing nothing is left out"
    assert "\nSheet: Notes (hidden)\n\n| Note |\n| --- |\n| Made up |\n" in text
    assert "\nSheet: Secret (hidden)\n\n| Key |\n" in text, "a very hidden sheet is labelled like a hidden one"
    logo, second = text.index('![A made-up logo](xl/media/image1.png "Logo")'), text.index("![A made-up map]")
    assert text.index("| South") < logo < second, "pictures after the table, in anchor order"
    with open_xlsx(BOOK) as b:
        assert b.main_part == "xl/workbook.xml"


#: Formulas as a generator (openpyxl, say) writes them: the formula and an empty saved value.
GENERATED = (
    '<row r="1"><c r="A1"><f>"Item"</f><v></v></c><c r="B1"><f>UPPER("total")</f><v></v></c></row>'
    '<row r="2"><c r="A2" t="inlineStr"><is><t>plain</t></is></c><c r="B2"><f>1+1</f><v></v></c></row>'
    '<row r="3"><c r="A3" t="inlineStr"><is><t>pipe</t></is></c><c r="B3"><f>IF(A3="a|b",1,2)</f><v></v></c></row>'
    '<row r="4"><c r="A4" t="inlineStr"><is><t>shared</t></is></c>'
    '<c r="B4"><f t="shared" ref="B4:B5" si="0">B2*$B$2</f><v></v></c></row>'
    '<row r="5"><c r="B5"><f t="shared" si="0"/><v></v></c></row>'
    '<row r="6"><c r="A6" t="inlineStr"><is><t>saved</t></is></c><c r="B6"><f>2*3</f><v>6</v></c></row>')


def test_a_formula_with_no_saved_value_shows_its_formula():
    with open_xlsx(book([("Gen", None, GENERATED, None)], [])) as b:
        assert b.counters() is None, "no reading has ended"
        text = "".join(b.markdown())
        counters = b.counters()
    assert set(counters) == {"sheets", "rows", "rows_repeated", "tables_widened", "formulas_unsaved", "largest_piece",
                             "outstanding_peak", "held_peak"}
    assert text == ('Sheet: Gen\n\n| `="Item"` | `=UPPER("total")` |\n| --- | --- |\n| plain | `=1+1` |\n'
                    '| pipe | `=IF(A3="a\\|b",1,2)` |\n| shared | `=B2*$B$2` |\n|  | `=B3*$B$2` |\n| saved | 6 |\n'), \
        "a code span, the header row too; a shared formula moved to its cell; a saved value as before"
    assert counters["formulas_unsaved"] == 6


def register(entries: int, filled: int, columns: int, formulas: int) -> bytes:
    """A made-up register: a header, ``entries`` rows of ``columns`` cells, then the last
    ``formulas`` columns filled down ``filled`` rows further, with the same saved values."""
    first = columns - formulas + 1
    out = [rows([[f"Field {k}" for k in range(1, columns + 1)]])]
    for n in range(2, entries + filled + 2):
        cells = [cell(f"{letters(k)}{n}", f"e{n}-{k}") for k in range(1, first)] if n <= entries + 1 else []
        cells += [f'<c r="{letters(k)}{n}"><f>IF(A{n}="",0,LEN(A{n}))</f><v>{0 if n > entries + 1 else n}</v></c>'
                  for k in range(first, columns + 1)]
        out.append(f'<row r="{n}">{"".join(cells)}</row>')
    return book([("Register", None, "".join(out), DRAWING)], [])


def test_a_run_of_identical_rows_is_written_once():
    source = register(20, 3000, 6, 2)
    with open_xlsx(source) as b:
        full, all_ = "".join(b.markdown()), b.counters()
        assert "".join(b.markdown(repeated_rows="all")) == full
        text, counters = "".join(b.markdown(100, repeated_rows="once")), b.counters()
        assert all(text[p.offset:].startswith("![") for p in b.pictures())
        written = io.BytesIO()
        assert b.write_markdown(written, repeated_rows="once") == len(text)
        seen: list[tuple[int, str]] = []
        b.write_markdown(io.StringIO(), repeated_rows="once", before_chars=20,
                         picture_text=lambda _, request: seen.append((request.plain_offset, request.before)))
        assert seen == [(p.offset, text[p.offset - 20:p.offset]) for p in b.pictures()]
    assert written.getvalue().decode() == text
    same = "|  |  |  |  | 0 | 0 |\n"
    head, tail = full.split(same, 1)
    assert text == head + same + "| (rows 23–3021: the same as row 22) |  |  |  |  |  |\n" + tail.replace(same, "")
    assert (counters["rows"], counters["rows_repeated"], all_["rows_repeated"]) == (22, 2999, 0)
    assert counters["rows"] + counters["rows_repeated"] == all_["rows"]


def test_repeated_rows_is_all_or_once_and_a_workbooks_own():
    with open_xlsx(BOOK) as b:
        for given in ("twice", "", None, True):
            with pytest.raises(ValueError, match="repeated_rows must be one of 'all', 'once', not"):
                b.markdown(repeated_rows=given)
            with pytest.raises(ValueError, match="repeated_rows must be one of 'all', 'once', not"):
                b.write_markdown(io.StringIO(), repeated_rows=given)
        with pytest.raises(ValueError, match="chunk_chars must be"):
            b.markdown(0, repeated_rows="once")
    with pytest.raises(TypeError, match="repeated_rows"):
        ooxml_edit.convert.Converter(None).markdown(repeated_rows="once")
    with pytest.raises(ValueError, match='repeated_rows is one of "all", "once", not "twice"'):
        PackageStream.from_bytes(BOOK, "xlsx").markdown(10, repeated_rows="twice")


def test_every_kind_of_source_reads_the_same(tmp_path, text):
    path = tmp_path / "made-up.xlsx"
    path.write_bytes(BOOK)
    assert read_all(path) == text
    assert read_all(str(path)) == text
    assert read_all(bytearray(BOOK)) == text
    assert read_all(memoryview(BOOK)) == text
    assert read_all(io.BytesIO(BOOK)) == text
    with open(path, "rb") as f:
        f.seek(5)
        assert read_all(f) == text
        assert f.tell() == 5, "the caller's position is left as it is"
    with open(path, encoding="utf-8", errors="ignore") as f, pytest.raises(TypeError, match="open_xlsx reads a binary"):
        read_all(f)


@pytest.mark.parametrize("size", [1, 7, 100, 65536])
def test_chunks_are_bounded_and_join_to_the_whole(size, text):
    with open_xlsx(BOOK) as b:
        chunks = list(b.markdown(size))
    assert all(len(c) <= size for c in chunks)
    assert "".join(chunks) == text
    sink = io.StringIO()
    with open_xlsx(BOOK) as b:
        assert b.write_markdown(sink) == len(text)
    assert sink.getvalue() == text


def test_records_carry_their_sheet_anchor_and_part(text):
    with open_xlsx(BOOK) as b:
        pictures, objects, media = b.pictures(), b.embedded(), b.media()
        counters = b.counters()
    assert all(isinstance(p, Picture) and isinstance(p, ooxml_edit.convert.Picture) for p in pictures)
    assert objects == [] and Embedded is ooxml_edit.convert.Embedded, "a sheet shows no embedded object"
    assert [(p.ordinal, p.sheet, p.anchor, p.title) for p in pictures] == [
        (1, "Sales", "B3", "Logo"), (2, "Sales", "D10", "Second"), (3, "Sales", "F21", "Linked"),
        (4, "Secret", "A1", "Hidden logo")]
    logo = pictures[0]
    assert text[logo.offset:].startswith("![A made-up logo](xl/media/image1.png")
    assert (logo.alt, logo.heading, logo.caption) == ("A made-up logo", "Sales", None)
    assert (logo.source_part, logo.rel_id, logo.target) == ("xl/drawings/drawing1.xml", "rIdP", "xl/media/image1.png")
    assert (logo.size_emu, logo.size_px) == ((1905000, 952500), (200, 100))
    assert (logo.pixels, logo.format, logo.content_type) == ((9, 4), "png", "image/png")
    assert logo.sha256 == hashlib.sha256(png(9, 4)).hexdigest()
    linked = pictures[2]
    assert linked.external and linked.sha256 is None and linked.pixels is None
    assert all(text[p.offset:].startswith("![") for p in pictures)
    assert all(isinstance(m, Media) for m in media)
    assert [m.target for m in media] == ["xl/media/image1.png", "xl/media/image2.png",
                                         "https://example.invalid/made-up.png"], "external pictures last, once"
    assert counters["sheets"] == 3 and counters["tables_widened"] == 0 and counters["formulas_unsaved"] == 0
    with open_xlsx(BOOK) as b:
        assert all(p.sha256 is None for p in b.pictures(hash=False))


def test_open_part_and_a_closed_workbook():
    with open_xlsx(BOOK) as b:
        with b.open_part("xl/media/image2.png") as f:
            assert f.read() == png(16, 16)
        with pytest.raises(KeyError, match="part_names"):
            b.open_part("xl/none.xml")
        assert "xl/worksheets/sheet1.xml" in b.part_names()
    with pytest.raises(ValueError, match="within open_xlsx's with block"):
        b.pictures()


def test_prepare_a_sheet_picture():
    with open_xlsx(BOOK) as b:
        picture = b.pictures()[0]
        prepared = b.prepare(picture, max_side=4)
        with pytest.raises(ValueError, match="never fetched"):
            b.prepare(b.pictures()[2])
    assert isinstance(prepared, Prepared)
    assert prepared.sha256 == picture.sha256 and prepared.source_pixels == (9, 4)
    assert max(prepared.overview.pixels) <= 4


def zipped(entries: dict[str, str]) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as z:
        for name, data in entries.items():
            z.writestr(name, data)
    return out.getvalue()


def compound(names: list[str]) -> bytes:
    """A made-up compound file (as docx-agent's test_convert.py makes one): 512-byte
    sectors, the FAT in sector 0, the directory in sector 1 holding ``names``."""
    end, free = 0xFFFFFFFE, 0xFFFFFFFF
    header = bytearray(512)
    header[:8] = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"
    header[0x1E:0x20] = struct.pack("<H", 9)
    header[0x2C:0x30] = struct.pack("<I", 1)
    header[0x30:0x34] = struct.pack("<I", 1)
    header[0x44:0x48] = struct.pack("<I", end)
    for k in range(109):
        header[0x4C + 4 * k:0x50 + 4 * k] = struct.pack("<I", 0 if k == 0 else free)
    fat = bytearray(512)
    for k in range(128):
        fat[4 * k:4 * k + 4] = struct.pack("<I", {0: 0xFFFFFFFD, 1: end}.get(k, free))
    directory = bytearray(512)
    for i, name in enumerate(["Root Entry", *names][:4]):
        units = name.encode("utf-16-le")
        entry = bytearray(128)
        entry[: len(units)] = units
        entry[0x40:0x42] = struct.pack("<H", len(units) + 2)
        entry[0x42] = 5 if i == 0 else 2
        directory[i * 128:(i + 1) * 128] = entry
    return bytes(header + fat + directory)


def test_refusals_are_the_word_librarys_types():
    assert EncryptedDocumentError is WordEncrypted and PackageLimitError is WordLimit
    assert issubclass(NotAWordPackageError, NotAPackageError) and issubclass(NotAPackageError, ValueError)
    with pytest.raises(NotAPackageError) as refused:
        read_all(b"not a package")
    assert not isinstance(refused.value, NotAWordPackageError)
    types = '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>'
    with pytest.raises(NotAPackageError, match="not an Excel workbook"):
        read_all(zipped({"[Content_Types].xml": types, "_rels/.rels": rels([])}))
    with pytest.raises(EncryptedDocumentError, match="password"):
        read_all(compound(["EncryptionInfo", "EncryptedPackage"]))
    with pytest.raises(NotAPackageError, match="legacy binary"):
        read_all(compound(["Workbook"]))
    with pytest.raises(NotAPackageError, match=r"\.xlsb"):
        read_all(book([], [], main="application/vnd.ms-excel.sheet.binary.macroEnabled.main"))
    for other in (CT + "wordprocessingml.document.main+xml", CT + "presentationml.presentation.main+xml"):
        with pytest.raises(NotAPackageError, match="not an Excel workbook"):
            read_all(other_main(other))


def other_main(content_type: str) -> bytes:
    """The made-up workbook with another format's main part declared for its workbook part."""
    source = zipfile.ZipFile(io.BytesIO(book([("Sales", None, SALES, None)], ["Q1 units"])))
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as z:
        for name in source.namelist():
            data = source.read(name)
            if name == "[Content_Types].xml":
                data = data.replace((CT + "spreadsheetml.sheet.main+xml").encode(), content_type.encode())
            z.writestr(name, data)
    return out.getvalue()


def test_limits_are_settings_by_name_and_their_refusal_names_one():
    with pytest.raises(PackageLimitError) as refused:
        read_all(BOOK, limits={"max_entries": 3})
    assert refused.value.limit == "max_entries"
    with pytest.raises(PackageLimitError) as refused:
        read_all(BOOK, limits={"max_text_len": 4})
    assert refused.value.limit == "max_text_len"
    with pytest.raises(ValueError, match='no setting "max_rows"'):
        read_all(BOOK, limits={"max_rows": 1})
    with pytest.raises(TypeError, match="limits must be a mapping"):
        read_all(BOOK, limits=3)


def test_an_unknown_kind_is_refused_naming_the_kinds():
    with pytest.raises(ValueError, match='"docx", "pptx", "xlsx"'):
        PackageStream.from_bytes(BOOK, "xls")
    with pytest.raises(ValueError, match='comments are listed for kind "docx" only; open a "xlsx"'):
        PackageStream.from_bytes(BOOK, "xlsx", None, comments=True)


def described(source, **kwargs) -> tuple[str, list[Picture]]:
    with open_xlsx(source) as b:
        out = "".join(b.markdown(**kwargs))
        return out, b.pictures()


def test_a_mapping_and_a_callable_describe_after_the_markers_block(text):
    out, pictures = described(BOOK, picture_text={1: "A **round** logo.", 3: "Linked."})
    assert "\n\nA **round** logo.\n" in out and "\n\nLinked.\n" in out
    assert all(out[p.offset:].startswith("![") for p in pictures)
    assert out.replace("A **round** logo.\n\n", "").replace("Linked.\n\n", "") == text
    asked: list[int] = []
    assert described(BOOK, picture_text=lambda n: asked.append(n))[0] == text
    assert asked == [1, 2, 3, 4], "once per marker, in order"
    assert described(BOOK, embedded_text={1: "never asked"})[0] == text


def test_a_description_that_is_not_text_names_its_ordinal():
    with pytest.raises(TypeError, match="picture 2"):
        described(BOOK, picture_text={2: 7})


def test_futures_completed_out_of_order_give_the_same_text():
    order = {1: 0.06, 2: 0.0, 3: 0.03, 4: 0.01}

    def slow(n: int) -> str:
        time.sleep(order[n])
        return f"Picture {n} described."

    expected = described(BOOK, picture_text=slow)[0]
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        out, pictures = described(BOOK, picture_text=lambda n: pool.submit(slow, n), ahead=2)
    assert out == expected
    assert all(out[p.offset:].startswith("![") for p in pictures)


def test_threads_converting_at_once_read_what_one_thread_reads(tmp_path, text):
    path = tmp_path / "made-up.xlsx"
    path.write_bytes(BOOK)
    failures: list[str] = []
    start = threading.Barrier(8)
    with open_xlsx(BOOK) as shared:
        expected = shared.pictures()

        def work(k: int) -> None:
            start.wait()
            for round_ in range(3):
                if read_all(path if k % 2 else BOOK) != text:
                    failures.append(f"thread {k} round {round_}")
                if shared.pictures() != expected:
                    failures.append(f"thread {k}: shared records")

        threads = [threading.Thread(target=work, args=(k,)) for k in range(8)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
    assert failures == []


#: Distinct shared strings in a large made-up book: column B's values.
POOL = 1000


def large_book(path: Path, cells: int) -> int:
    """A made-up book of ``cells`` cells (10 columns: numbers, a shared string, a date, a
    percent), written to ``path`` a row at a time; returns its shared strings part's size."""
    count = cells // 10
    strings = f'<sst xmlns="{MAIN}">' + "".join(f"<si><t>Made-up item {k:04}</t></si>" for k in range(POOL)) + "</sst>"
    frame = zipfile.ZipFile(io.BytesIO(book([("Data", None, "", None)], [])))
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED, compresslevel=1) as z:
        for name in frame.namelist():
            if name == "xl/sharedStrings.xml":
                z.writestr(name, strings)
            elif name != "xl/worksheets/sheet1.xml":
                z.writestr(name, frame.read(name))
        with z.open("xl/worksheets/sheet1.xml", "w", force_zip64=True) as f:
            f.write(f'<worksheet xmlns="{MAIN}"><dimension ref="A1:J{count}"/><sheetData>'.encode())
            for n in range(1, count + 1):
                f.write((f'<row r="{n}"><c r="A{n}"><v>{n}</v></c><c r="B{n}" t="s"><v>{n % POOL}</v></c>'
                         f'<c r="C{n}" s="1"><v>{45000 + n % 900}</v></c><c r="D{n}" s="2"><v>0.{n % 97:02}</v></c>'
                         f'<c r="E{n}"><v>{n * 3}</v></c><c r="F{n}"><v>{n * 7 % 1000}</v></c>'
                         f'<c r="G{n}"><v>{n % 13}.5</v></c><c r="H{n}"><v>{n % 101}</v></c>'
                         f'<c r="I{n}"><v>{n * 11 % 9973}</v></c><c r="J{n}"><v>{n % 7}</v></c></row>').encode())
            f.write(b"</sheetData></worksheet>")
    return len(strings)


CHILD = r"""
import resource, sys
from xlsx_agent.convert import open_xlsx
def peak():
    rss = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss
    return rss if sys.platform == "darwin" else rss * 1024
start = peak()
with open_xlsx(sys.argv[1]) as b:
    opened, chars = peak(), 0
    for chunk in b.markdown():
        chars += len(chunk)
    rows = b.counters()["rows"]
print(start, opened, peak(), chars, rows)
"""


def peak_reading(path: Path) -> tuple[int, int, int, int]:
    """The peak above the interpreter (library imported) of reading ``path`` whole, in a
    process of its own; the open's share of it, the characters and rows written."""
    done = subprocess.run([sys.executable, "-c", CHILD, str(path)], capture_output=True, text=True, timeout=1800)
    assert done.returncode == 0, done.stderr
    start, opened, peak, chars, rows = map(int, done.stdout.split())
    return peak - start, opened - start, chars, rows


def test_a_made_up_book_is_read_in_bounded_memory(tmp_path):
    """A fast smoke of the plan's target (round 71, section 6): a 50,000-cell book read from a
    path within 64 MB above the interpreter plus its shared strings."""
    path = tmp_path / "small.xlsx"
    strings = large_book(path, 50_000)
    above, _, chars, rows = peak_reading(path)
    assert rows == 5_000 and chars > 0, "the first row is the header"
    assert above <= 64 * 2**20 + strings


@pytest.mark.slow
def test_books_of_1_and_5_million_cells_are_read_in_flat_memory(tmp_path):
    """The plan's target (round 71, section 6): made-up books of 1 M and 5 M cells read from a
    path, each in a process of its own, within 64 MB above the interpreter plus the shared
    strings, and flat from 1 M to 5 M (within 8 MB)."""
    mib, peaks = 2**20, {}
    for cells in (1_000_000, 5_000_000):
        path = tmp_path / f"book{cells}.xlsx"
        begun = time.perf_counter()
        strings = large_book(path, cells)
        made = time.perf_counter() - begun
        begun = time.perf_counter()
        above, opened, chars, rows = peak_reading(path)
        read = time.perf_counter() - begun
        assert rows == cells // 10
        peaks[cells] = above
        print(f"\n{cells:,} cells, input {os.path.getsize(path) / mib:.1f} MiB, shared strings {strings / mib:.2f} MiB: "
              f"peak {above / mib:.1f} MiB above the interpreter (the open {opened / mib:.1f} MiB), "
              f"{chars:,} characters; made in {made:.1f} s, read in {read:.1f} s")
        assert above <= 64 * mib + strings
        path.unlink()
    assert peaks[5_000_000] - peaks[1_000_000] <= 8 * mib


def context_requests(open_, source, before_chars: int, slow_last: bool, **kinds):
    """The requests a two-argument describer is given (by kind and ordinal), and the text:
    answered at once, or by futures finishing last first (``slow_last``)."""
    import time
    from concurrent.futures import ThreadPoolExecutor

    seen = {}

    def answer(ordinal: int, request, kind: str):
        seen[(kind, ordinal)] = request
        text = f"About {kind} {ordinal}."
        if not slow_last:
            return text
        return pool.submit(lambda: (time.sleep(0.02 * (5 - min(ordinal, 4))), text)[1])

    with ThreadPoolExecutor(4) as pool, open_(source) as doc:
        describers = {f"{k}_text": (lambda n, r, k=k: answer(n, r, k)) for k in kinds}
        text = "".join(doc.markdown(5, before_chars=before_chars, **describers))
    return seen, text


def check_context(open_, source, kinds, before_chars=30):
    """Each request's text before, offset and record are the plain reading's, whatever
    order the answers come in; the described text is a one-argument describer's."""
    import dataclasses

    with open_(source) as doc:
        plain = "".join(doc.markdown())
        records = {"picture": doc.pictures(hash=False)}
        if "embedded" in kinds:
            records["embedded"] = doc.embedded(hash=False)
        one = "".join(doc.markdown(5, **{f"{k}_text": (lambda n, k=k: f"About {k} {n}.") for k in kinds}))
    seen, text = context_requests(open_, source, before_chars, False, **{k: True for k in kinds})
    late, late_text = context_requests(open_, source, before_chars, True, **{k: True for k in kinds})
    assert text == late_text == one
    shown = {(k, r.ordinal) for k, rs in records.items() for r in rs if r.offset is not None}
    assert set(seen) == set(late) == shown
    for (kind, ordinal), request in seen.items():
        met = records[kind][ordinal - 1]
        assert (request.kind, request.ordinal, request.waiting) == (kind, ordinal, False)
        assert request.plain_offset == met.offset
        assert request.before == plain[max(0, met.offset - before_chars):met.offset]
        assert type(request.record) is type(met)
        assert request.record == dataclasses.replace(met, offset=None)
        other = late[(kind, ordinal)]
        assert (other.before, other.plain_offset, other.record) == (request.before, request.plain_offset,
                                                                   request.record)
    return seen


def test_a_two_argument_describer_gets_the_text_before_and_the_record():
    seen = check_context(open_xlsx, BOOK, ("picture",))
    assert all(r.record.offset is None and r.record.sha256 is None for r in seen.values())


def test_cell_descriptions_is_accepted_and_changes_nothing():
    # a workbook's pictures float over the sheet, never in a cell
    with open_xlsx(BOOK) as doc:
        given = {"picture_text": lambda n: f"Line one {n}\n\nline two"}
        inline = "".join(doc.markdown(**given))
        assert "Line one 1" in inline
        for cells in ("after_table", "auto"):
            assert "".join(doc.markdown(cell_descriptions=cells, **given)) == inline
        with pytest.raises(ValueError, match="cell_descriptions must be one of"):
            doc.markdown(cell_descriptions="below")
