#!/usr/bin/env python3
"""Measure what Word writes for an SVG picture it inserts, and how it takes ours (round 60, R136a).

Word -- through ``crates/ooxml-oracle/word/oracle.py``'s machine-wide lock:

* ``inserted_by_word``: a blank document given a 24x24 px SVG by AppleScript's ``make new inline
  picture`` (the scripted path; Insert > Pictures is not scriptable), saved: its media parts, the
  SVG's content type and relationships, the blip with its SVG extension, the extent and the name;
* ``differences_from_docx_agent_0_1``: where that drawing differs from the one docx-agent 0.1 and
  the Rust tools write (kept by main's ruling of 2026-12-01, R136a Q5);
* ``ours_in_word``: a document made through docx-agent's Toolbox with an asset catalogue -- an
  asset PNG, an asset SVG icon, a held-blob PNG, an SVG blob, and two of them tracked -- saved
  again by Word (no prompt?) with the extents it keeps, and Word's PDF of a copy whose PNG fallback
  is solid red: the colours drawn say whether Word draws the SVG or the fallback (macOS ``sips``
  rasterises the PDF).

    python crates/ooxml-oracle/word/probes/svg_pictures_probe.py   # writes crates/ooxml-oracle/word/observations/svg-pictures-word.json

Only the facts read from Word's answers are recorded.  Made-up documents and icons.
"""

from __future__ import annotations

import io
import json
import re
import struct
import subprocess
import sys
import tempfile
import zipfile
import zlib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "svg-pictures-word.json"
ICON = (b'<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">'
        b'<circle cx="12" cy="12" r="10" fill="#0000FF"/></svg>')


def png(width: int, height: int, rgb: tuple[int, int, int]) -> bytes:
    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    raw = b"".join(b"\0" + bytes(rgb) * width for _ in range(height))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))


def parts(data: bytes) -> dict[str, bytes]:
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


def extents(data: bytes) -> dict[str, list]:
    xml = parts(data)["word/document.xml"].decode()
    found = re.finditer(r'<wp:extent cx="(\d+)" cy="(\d+)"/>.*?<wp:docPr id="(\d+)" name="([^"]*)"', xml, re.S)
    return {f"d:{m[3]}": [int(m[1]) / 12700, int(m[2]) / 12700, m[4]] for m in found}


def ours() -> tuple[bytes, dict]:
    """The made-up document through docx-agent's Toolbox, and what each insert said."""
    from ooxml_edit.tools import Toolbox
    from docx_agent.tools import GROUPS, TOOLS, docx_format
    import word_docs

    folder = Path(tempfile.mkdtemp()) / "catalogue"
    (folder / "icons").mkdir(parents=True)
    (folder / "icons" / "dot.svg").write_bytes(ICON)
    (folder / "icons" / "logo.png").write_bytes(png(60, 30, (200, 30, 30)))
    (folder / "index.json").write_text(json.dumps([{"id": "icons/dot", "file": "icons/dot.svg"},
                                                   {"id": "icons/logo", "file": "icons/logo.png"}]))
    said = {}
    with Toolbox(TOOLS, formats=[docx_format(assets=str(folder))], groups=GROUPS) as box:
        session = box.session()
        d = session.open(word_docs.blank(), "probe.docx")
        made = box.dispatch(session, "word_insert_markdown", {"doc": d, "at": "end", "markdown": "A\n\nB"})
        first = made.created[0]
        held = session.add_blob(png(40, 20, (30, 160, 30)), "held.png")
        svg = session.add_blob(ICON, "icon.svg")
        inserts = [("asset png", {"asset": "icons/logo", "width": 60}), ("asset svg", {"asset": "icons/dot"}),
                   ("held blob", {"image": held, "alt_text": "Held"}),
                   ("svg blob", {"image": svg, "alt_text": "Icon", "width": 36}),
                   ("tracked asset svg", {"asset": "icons/dot", "width": 24}),
                   ("tracked held blob", {"image": held, "alt_text": "Held tracked"})]
        for name, arguments in inserts:
            if name.startswith("tracked") and "tracking" not in said:
                said["tracking"] = box.dispatch(session, "word_set_tracking", {"doc": d, "on": True,
                                                                               "author": "Probe"}).ok
            result = box.dispatch(session, "word_drawings", {"doc": d, "action": "insert_picture",
                                                             "at": f"{first}@0", **arguments})
            said[name] = result.data if result.ok else result.to_json()
        return word_docs.saved(session, d), said


def rgb_rows(data: bytes):
    """A PNG's rows of ``(r, g, b)`` pixels (8-bit RGB or RGBA, not interlaced), decoded with the
    standard library alone."""
    at, chunks, header = 8, b"", None
    while at < len(data):
        n = struct.unpack(">I", data[at:at + 4])[0]
        kind, body = data[at + 4:at + 8], data[at + 8:at + 8 + n]
        at += 12 + n
        header = struct.unpack(">IIBB", body[:10]) if kind == b"IHDR" else header
        chunks += body if kind == b"IDAT" else b""
    width, height, _, colour_type = header
    bpp = {2: 3, 6: 4}[colour_type]
    raw, stride, prev, at = zlib.decompress(chunks), width * bpp, bytearray(width * bpp), 0
    for _ in range(height):
        kind, line = raw[at], bytearray(raw[at + 1:at + 1 + stride])
        at += 1 + stride
        for x in range(stride):
            a, b, c = (line[x - bpp] if x >= bpp else 0), prev[x], (prev[x - bpp] if x >= bpp else 0)
            p = a + b - c
            pick = a if abs(p - a) <= abs(p - b) and abs(p - a) <= abs(p - c) else b if abs(p - b) <= abs(p - c) else c
            line[x] = (line[x] + (0, a, b, (a + b) // 2, pick)[kind]) & 255
        yield [tuple(line[x:x + 3]) for x in range(0, stride, bpp)]
        prev = line


def colours(pdf: Path) -> dict[str, int]:
    """Pure blue and pure red pixels of the PDF's first page (``sips``' PNG)."""
    out = Path(tempfile.mkdtemp()) / "page.png"
    subprocess.run(["sips", "-s", "format", "png", str(pdf), "--out", str(out)], capture_output=True, check=True)
    counted = {"blue": 0, "red": 0}
    for row in rgb_rows(out.read_bytes()):
        for r, g, blue in row:
            counted["blue"] += blue > 200 and r < 60 and g < 60
            counted["red"] += r > 240 and g < 20 and blue < 20
    return counted


def main() -> None:
    import word_docs

    data, said = ours()
    oracle.ORACLE_DIR.mkdir(exist_ok=True)
    svg = oracle.ORACLE_DIR / "svg-pictures-probe-icon.svg"
    svg.write_bytes(ICON)
    insert = oracle.word_script([f'set p to (POSIX file "{svg}") as text',
                                 "make new inline picture at end of text object of d with properties "
                                 "{file name:p, link to file:false, save with document:true}"])
    with oracle.session() as word:
        inserted = word.run_script(insert, word_docs.blank(), name="svg-pictures-m1", tag="svg")
        resaved = word.resave(data, name="svg-pictures-ours")
        pdf = word.export_pdf(data, name="svg-pictures-ours")
        red = parts(data)
        for name, body in red.items():
            if name.startswith("word/media/") and body[16:24] == struct.pack(">II", 48, 48):
                red[name] = png(48, 48, (255, 0, 0))
        buffer = io.BytesIO()
        with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as archive:
            for name, body in red.items():
                archive.writestr(name, body)
        red_pdf = word.export_pdf(buffer.getvalue(), name="svg-pictures-red")
    m1 = parts(inserted.path.read_bytes()) if inserted.ok else {}
    drawing = re.search(r"<w:drawing>.*?</w:drawing>", m1.get("word/document.xml", b"").decode(), re.S)
    back = resaved.path.read_bytes() if resaved.ok else None
    observed = {
        "word": subprocess.run(["defaults", "read", str(oracle.WORD_APP / "Contents" / "Info.plist"),
                                "CFBundleShortVersionString"], capture_output=True, text=True).stdout.strip(),
        "_about": "R136a (lane ph3-r136): an SVG picture, as Word writes one and as Word takes ours",
        "inserted_by_word": {
            "outcome": inserted.outcome,
            "media": {name: (list(struct.unpack(">II", body[16:24])) if body.startswith(b"\x89PNG") else len(body))
                      for name, body in m1.items() if name.startswith("word/media/")},
            "svg_content_type": '<Default Extension="svg" ContentType="image/svg+xml"/>'
                                in m1.get("[Content_Types].xml", b"").decode(),
            "drawing": drawing[0] if drawing else None,
        },
        "differences_from_docx_agent_0_1": {
            "pic:cNvPr@name": {"word": "", "0.1 and R136a": "Graphic N"},
            "wp:cNvGraphicFramePr": {"word": "empty", "0.1 and R136a": "a:graphicFrameLocks noChangeAspect"},
            "pic:cNvPicPr": {"word": "empty", "0.1 and R136a": "a:picLocks noChangeAspect noChangeArrowheads"},
            "pic:spPr@bwMode": {"word": "absent", "0.1 and R136a": "auto"},
            "decided": "main's ruling 2026-12-01 (R136a Q5): keep 0.1's form, SVG and bitmap pictures alike",
        },
        "ours_in_word": {
            "said": said,
            "resave": resaved.outcome,
            "extents": extents(data),
            "extents_after_word": extents(back) if back else None,
            "svg_blips_after_word": parts(back)["word/document.xml"].count(b"svgBlip") if back else None,
            "pdf_colours": colours(pdf.path) if pdf.ok else pdf.outcome,
            "red_fallback_pdf_colours": colours(red_pdf.path) if red_pdf.ok else red_pdf.outcome,
        },
    }
    OBSERVATIONS.write_text(json.dumps(observed, indent=1) + "\n", encoding="utf-8")
    print(json.dumps(observed["ours_in_word"], indent=1))


if __name__ == "__main__":
    main()
