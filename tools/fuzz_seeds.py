"""rust.yml's fuzz job's seed corpora from this checkout's documents.

    python3 tools/fuzz_seeds.py DIR

DIR/package (each document under python/ with a FUZZ_SEED_SUFFIXES suffix, for zip_read and
opc_open), DIR/xml (each XML part of them and XML_SEEDS, for xml_roundtrip, xml_scan, xml_scan_stream,
chart_layout, drawing_render, vml_paint and sheet_rows), DIR/metafile (the metafiles in ooxml-oracle's recorded case bundle, for
metafile_draw), DIR/font (the .ttf and .otf faces under python/ and font_seeds(), for glyph_ink), DIR/eot (each
embedded-font part of them, for eot_decode), DIR/mtx (the MicroType Express payload of each
compressed one, for mtx_decode), DIR/markdown (the Markdown under python/, for
markdown_parse), DIR/data (DATA_SEEDS: made-up exports, for data_import), DIR/picture (each
media part of them, for png_rows), DIR/jpeg (each JPEG of them and ooxml-prepare's test JPEGs,
progressive ones included, after JPEG_LEAD, for jpeg_stream), DIR/tiff (ooxml-prepare's test
TIFFs and any TIFF media part, for tiff_prepare), DIR/plan (PLAN_SEEDS, for prepare_plan and jpeg_encode)
DIR/formula (the formulas Excel was measured with and FORMULA_SEEDS, for formula_calc) and DIR/path (PATH_SEEDS, for freeform_path)
and DIR/svg (ooxml-oracle's made-up drawings and SVG_SEEDS, for svg_design), every distinct
file once, none over 1 MiB.  Prints the count per kind as JSON.

Standard library only, Python 3.11+.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PY = ROOT / "python"

#: The documents this script takes, and the parts of them it takes for the XML target (as
#: tools/rust_oracles.py does), up to libFuzzer's -max_len in rust.yml.
FUZZ_SEED_SUFFIXES = (".docx", ".docm", ".dotx", ".dotm", ".pptx", ".pptm", ".potx", ".xlsx", ".xlsm", ".xltx")
FUZZ_XML_SUFFIXES = (".xml", ".rels", ".vml")
FUZZ_FONT_SUFFIXES = (".ttf", ".otf")
FUZZ_MAX_LEN = 1 << 20
#: Made-up XML: a declaration of 4 KB, its last two bytes xml_scan_stream's one-byte pieces
#: and one-byte window.
XML_SEEDS = (b"<?xml version='1.0'" + b" " * 4096 + b"?><a/>\0\0",)
FORMULA_CASES = ROOT / "crates" / "ooxml-oracle" / "excel" / "observations" / "formulas-excel.json"
#: formula_calc's own seeds, a formula to a line: fractions of more places after the slash than a
#: 64-bit number has digits, which overflowed or were looked for without end.
FORMULA_SEEDS = (
    b'TEXT(1238.567,"""Q""0?????????/' + b"?" * 44 + b'")',
    b"\n".join(b'TEXT(%s,"?/%s")' % (n, b"?" * places) for n in (b"3.3E-11", b"7E-13") for places in (20, 64, 200)),
)
# prepare_plan's inputs: width, height, tile, overlap, max_tiles (u32 little-endian each).
PLAN_SEEDS = tuple(
    b"".join(v.to_bytes(4, "little") for v in seed)
    for seed in ((10_000, 10_000, 1536, 0, 64), (12_000, 8_000, 1536, 64, 64), (65_535, 3, 7, 3, 1))
)
#: jpeg_stream's leading bytes: the scale (1/1) and a progressive JPEG's pass budget (2^12
#: bytes, so that a test photo is read in several passes).
JPEG_LEAD = b"\x00\x0c"
#: svg_design's own seed: a text as our slides' SVG writes it, a place for each symbol the
#: advance it was laid out with and the box it fills, stretched lines after them.
SVG_SEEDS = (
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540"><text x="0" y="40" font-size="24">'
    '<tspan x="8.959 26.877 44.795" text-anchor="middle" data-advance="17.918 1e39 -5" data-ink="2 -16 16 -2 3 3 1 1 0 -1e38 1e38 9">■■✓</tspan>'
    '<tspan x="60" textLength="48" lengthAdjust="spacingAndGlyphs">━━━</tspan></text></svg>'.encode(),
    # (the target's images are an SVG without a size or a bitmap by how long their address is)
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540"><g transform="translate(90 9) rotate(9) scale(-1 1)" '
    'style="display:flex; gap:8px; width:90px"><image href="icon" width="24" style="flex:1; border-radius:50%"/>'
    '<image href="key" width="9" height="9" fill="red" preserveAspectRatio="xMidYMid slice"/><text font-size="14">Access</text>'
    '</g><image href="icon" x="9" height="40%" opacity=".5"/></svg>'.encode(),
    # (texts whose cells are over 10,000 points wide: by a long word, and by a share of a wide group)
    ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540"><g style="display:flex; width:200px"><text>' + "a" * 2100 + " bb</text></g>"
     '<g style="display:flex; width:9000px"><text style="flex:none; width:200%">aa bb</text></g></svg>').encode(),
)
#: freeform_path's seeds: every command of SVG path data, absolute, relative, repeated and compact.
PATH_SEEDS = (
    b"M 60 200 C 200 200 260 240 400 240 L 400 280 Z",
    b"m10-5.5.5h10v-10q5 5 10 0t10 0s1 1 2 2zl5 5",
    b"M0 0A12 6 30 1 0 24 0a5 5 0 01-1e1 0M5 5H9V9T8 8",
)
METAFILE_CASES = ROOT / "crates" / "ooxml-oracle" / "tests" / "data" / "metafile-cases.gz"
#: data_import's seeds: made-up exports, each led by the byte that picks its format (its low
#: two bits: CSV, TSV, JSON, CSV without a header), a Dutch locale (bit 2) and a schema
#: reading column `a` as floats with a decimal comma (bit 3).
DATA_SEEDS = (
    b'\x00id,name,price,day,at,ok\n1,"a, ""b""",1.5,2024-01-31,2024-01-31T10:00Z,TRUE\n2,,7,,,false\n',
    b"\x01id\tname\n1\tx\r\n\r\n2\ty\n",
    b'\x02[{"id": 1, "who": {"name": "a", "tags": [1, 2]}}, {"id": 2.5, "ok": null}]',
    b'\x02{"id": 1, "at": "2024-01-31"}\n{"id": 2, "x": "y"}\n',
    # Nested arrays: child and grandchild tables, mixed items, empty and null arrays.
    b'\x02{"n": "a", "p": {"rules": [{"x": 1, "ports": [80, 443]}, {"x": 2, "ports": []}]}, "t": ["u", 1, {"v": 2}, [3, [4]]]}\n'
    b'\x02{"n": "b", "p": {"rules": null}, "t": [], "r": 5}\n{"n": "c", "r": [{"#parent": 1}]}\n',
    # JSON in CSV cells: an object column, an array column with nested arrays, a column that
    # turns out to be text on its last row, an all-blank column and a name collision.
    b'\x00id,props,tags,late,blank\n1,"{""region"": ""west"", ""disk"": {""gb"": 8}}","[""a"", [1, 2]]","[1]",\n'
    b'2,," [{""k"": 1, ""v"": [true]}]","{""x"": 1}",\n3,"{""region"": null}",[],text,\n',
    b'\x00a,a.b\n"{""b"": 1}",x\n',
    b'\x03"[{""#parent"": 1}]","{""a"": [[[[[1]]]]]}"\n',
    b"\x03" + bytes.fromhex("28b52ffd0458410000612c620a312c320a35e7cace"),  # "a,b\\n1,2\\n", zstd
    # Locale formats: `;` with decimal commas and dates day first, a `sep=` line, columns
    # that read both ways, a schema's type.
    b'\x04id;amount;day;at\n1;1.234,56;13/04/2026;13.04.2026 13:45\n2;"1,5";03/04/2026;\n3;(12,5);;\n',
    b'\x00sep=;\r\na;b\r\n1,5;12,5 %\r\n2;3 %\r\n',
    b'\x00n,day,at\n"1,234",03/04/2026,2026-04-03T10:00+02:00\n12,04/04/26 1:45 PM,2026-04-03T10:00-05:30\n',
    b'\x08a,b\n"1,5",1775000000\n2,1775000300\n',
)


def font_seeds() -> list[bytes]:
    """Small made-up faces of what took memory without bound: pair subtables laid over each
    other, a CFF subroutine of numbers only, and name records all of one string."""

    def words(*values: int) -> bytes:
        return b"".join(v.to_bytes(2, "big") for v in values)

    def face(**tables: bytes) -> bytes:
        # U+0020-U+007F are glyphs 1-96, each 500 of 1000 units wide.
        tables = {
            "cmap": words(0, 1, 3, 1, 0, 12) + words(6, 0, 0, 0x20, 96, *range(1, 97)),
            "head": bytes(18) + words(1000) + bytes(34),
            "hhea": bytes(34) + words(1),
            "hmtx": words(500, 0),
            **tables,
        }
        records, body = words(1, 0, len(tables), 0, 0, 0), b""
        for tag, data in sorted(tables.items()):
            at = 12 + 16 * len(tables) + len(body)
            records += tag.encode().ljust(4) + bytes(4) + at.to_bytes(4, "big") + len(data).to_bytes(4, "big")
            body += data + bytes(-len(data) % 4)
        return records + body

    def index(*items: bytes) -> bytes:
        ends = [1]
        for item in items:
            ends.append(ends[-1] + len(item))
        return words(len(items)) + b"\x02" + words(*ends) + b"".join(items)

    # 40 subtables 2 bytes apart, each of 512 ranges in its coverage and its classes.
    kern = words(1, 0, 0, 10, 24, 1) + b"kern" + words(8, 0, 1, 0, 1, 4, 2, 0, 40)
    gpos = kern + words(*range(86, 166, 2)) + words(*[512] * 1900)
    # Each glyph calls global subroutine 0 (-107 with the bias) five times: 200 numbers.
    lead = b"\x01\x00\x04\x02" + index(b"x")
    subroutines = words(0) + index(b"\x8b" * 200 + b"\x0b")
    at = len(lead) + len(index(bytes(4))) + len(subroutines)
    cff = lead + index(b"\x1c" + words(at) + b"\x11") + subroutines + index(*[b"\x20\x1d" * 5 + b"\x0e"] * 97)
    names = words(0, 40, 6) + words(3, 1, 0x409, 1, 480, 0) * 40
    return [face(GPOS=gpos), face(**{"CFF ": cff}), face(name=names)]


def fuzz_seeds(out: Path) -> dict[str, int]:
    import hashlib
    import zipfile

    counts = {"package": 0, "xml": 0, "metafile": 0, "font": 0, "eot": 0, "mtx": 0, "markdown": 0, "data": 0, "picture": 0, "jpeg": 0, "tiff": 0, "plan": 0, "formula": 0, "path": 0, "svg": 0}
    seen: set[str] = set()

    def keep(kind: str, data: bytes) -> None:
        digest = hashlib.sha256(data).hexdigest()
        if len(data) <= FUZZ_MAX_LEN and digest not in seen:
            seen.add(digest)
            (out / kind / digest[:20]).write_bytes(data)
            counts[kind] += 1

    for kind in counts:
        (out / kind).mkdir(parents=True, exist_ok=True)
    for path in sorted(PY.rglob("*")):
        if not path.is_file() or ".venv" in path.parts:
            continue
        if path.suffix.lower() in FUZZ_FONT_SUFFIXES:
            keep("font", path.read_bytes())  # the faces the repository ships, for glyph_ink
            continue
        if path.suffix.lower() == ".md":
            keep("markdown", path.read_bytes())  # the documentation's Markdown, for markdown_parse
            continue
        if path.suffix.lower() not in FUZZ_SEED_SUFFIXES:
            continue
        data = path.read_bytes()
        keep("package", data)
        try:
            with zipfile.ZipFile(path) as archive:
                for info in archive.infolist():
                    if info.file_size > FUZZ_MAX_LEN:
                        continue
                    if info.filename.lower().endswith(FUZZ_XML_SUFFIXES):
                        keep("xml", archive.read(info))
                    elif "/media/" in info.filename.lower():
                        keep("picture", archive.read(info))
                        if archive.read(info).startswith(b"\xff\xd8"):
                            keep("jpeg", JPEG_LEAD + archive.read(info))
                        if archive.read(info)[:4] in (b"II*\0", b"MM\0*"):
                            keep("tiff", archive.read(info))
                    elif info.filename.lower().endswith(".fntdata"):
                        part = archive.read(info)
                        keep("eot", part)
                        payload = mtx_payload(part)
                        if payload is not None:
                            keep("mtx", payload)
        except (zipfile.BadZipFile, OSError, RuntimeError, NotImplementedError):
            continue  # a deliberately damaged document: a package seed only
    for data in metafile_cases():
        keep("metafile", data)
    for data in XML_SEEDS:
        keep("xml", data)
    for data in DATA_SEEDS:
        keep("data", data)
    for data in font_seeds():
        keep("font", data)
    for data in PLAN_SEEDS:
        keep("plan", data)
    for data in PATH_SEEDS:
        keep("path", data)
    for cases in json.loads(FORMULA_CASES.read_text(encoding="utf-8"))["groups"].values():
        for i in range(0, len(cases), 8):  # a line a cell
            keep("formula", "\n".join(case[0] for case in cases[i:i + 8]).encode())
    for data in FORMULA_SEEDS:
        keep("formula", data)
    for path in sorted((ROOT / "crates" / "ooxml-prepare" / "tests" / "data").glob("**/*.jpg")):
        keep("jpeg", JPEG_LEAD + path.read_bytes())
    for path in sorted((ROOT / "crates" / "ooxml-prepare" / "tests" / "data" / "tiff").glob("*.tif")):
        keep("tiff", path.read_bytes())
    for path in sorted((ROOT / "crates" / "ooxml-oracle" / "tests" / "data" / "svg").glob("*.svg")):
        keep("svg", path.read_bytes())
    for seed in SVG_SEEDS:
        keep("svg", seed)
    return counts


def mtx_payload(part: bytes) -> "bytes | None":
    """The MicroType Express payload of an EOT part whose flags say it is compressed
    (TTEMBED_TTCOMPRESSED), unobfuscated (TTEMBED_XORENCRYPTDATA); else None."""
    import struct

    if len(part) < 84:
        return None
    eot_size, data_size, _, flags = struct.unpack_from("<IIII", part)
    if not flags & 0x4 or data_size > eot_size or eot_size > len(part):
        return None
    payload = part[eot_size - data_size:eot_size]
    return bytes(b ^ 0x50 for b in payload) if flags & 0x10000000 else payload


def metafile_cases(path: Path = METAFILE_CASES) -> list[bytes]:
    """The metafiles in ooxml-oracle's recorded case bundle (the repository has no .emf or
    .wmf files; its tests build them): a gzip stream of length-prefixed cases, each a list
    of length-prefixed fields, field 0 the kind and field 1 a metafile's bytes."""
    import gzip

    def fields(data: bytes) -> list[bytes]:
        out, at = [], 0
        while at + 4 <= len(data):
            n = int.from_bytes(data[at:at + 4], "little")
            out.append(data[at + 4:at + 4 + n])
            at += 4 + n
        return out

    if not path.is_file():
        return []
    blob = gzip.decompress(path.read_bytes())
    found, at = [], 0
    while at + 4 <= len(blob):
        n = int.from_bytes(blob[at:at + 4], "little")
        case = fields(blob[at + 4:at + 4 + n])
        if len(case) > 1 and case[0] == b"metafile":
            found.append(case[1])
        at += 4 + n
    return found


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    print(json.dumps(fuzz_seeds(Path(sys.argv[1]))))
