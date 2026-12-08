#!/usr/bin/env python3
"""Whether PowerPoint draws a family a deck embeds from the deck or from the copy installed on
the host (decision embedded-not-on-host-2026-12-02; ooxml-fonts' POWERPOINT_LOOKUP,
``EmbeddedWhen::NotOnHost``).

The embedded-font part of pptx2svg's ``tools/make_font_resolution_probe.py`` and
``read_font_resolution_probe.py`` (v2026.12.01), moved here when pptx2svg's Python went. The
deck is the frozen ``real-basic-theme.pptx`` (``frozen/pptx2svg/decks/vrt``), which embeds
Lato 1.104 (a 272-glyph subset, no ``●``); Office's cloud font cache holds Lato 2.015, whose
advances differ. Its slide 1 gets one box per probe (Lato and Raleway: regular, bold, a bullet
line, a kana line), in three variants:

``embed-older``   the deck's own Lato 1.104, unchanged
``embed-newer``   the same face claiming version 9.000 (``head.fontRevision``, name 5)
``embed-absent``  the same face renamed ``Latoprobe``, a family nothing installs

The embedded faces are re-wrapped as uncompressed EOT, the shape a ``.fntdata`` part may take
(ECMA-376 leaves the payload to EOT, and EOT's flags allow it); nothing else about them
changes. They are the deck's own OFL faces, and the decks are throwaway.

For each box: the PostScript faces PowerPoint's PDF export draws it with, by script, and for
the Latin lines the largest glyph-position error, in pt, of each candidate face's advances (the
deck's embedded copy and every installed copy) over the glyphs drawn. Written to
``observations/font-embedded-vs-installed.json``. PowerPoint runs through ``oracle.py`` and its
lock, under en_US.

Runs on the frozen reference (``frozen_reference.py install phase4``: its ooxml-common reads
EOT and finds Office's installed faces) with fontTools and pymupdf; never on the checkout's
``python/``::

    python crates/ooxml-oracle/python/frozen_reference.py install phase4
    python -m pip install fonttools pymupdf
    caffeinate -d -i -u python crates/ooxml-oracle/powerpoint/probes/font_embedded_probe.py
"""

from __future__ import annotations

import io
import json
import plistlib
import re
import struct
import sys
import zipfile
from datetime import date
from pathlib import Path
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import oracle  # noqa: E402

SOURCE = HERE.parents[1] / "frozen/pptx2svg/decks/vrt/real-basic-theme.pptx"
OBSERVATION = HERE.parent / "observations" / "font-embedded-vs-installed.json"
APP = Path("/Applications/Microsoft PowerPoint.app/Contents/Info.plist")
DECISION = "embedded-not-on-host-2026-12-02"

PT = 12700
LATIN = "Hamburgefonstiv 0123"
#: Hundredths of a point.
SIZE = 1400
#: The grid, in points: columns of boxes, one line each.
LEFT, TOP, COLUMN, ROW, BOX_W, BOX_H, PER_COLUMN = 10, 10, 315, 30, 300, 22, 15

#: deck -> the edit made to its embedded Lato.
DECKS = {
    "embed-older": {},
    "embed-newer": {"version": 9.0},
    "embed-absent": {"family": "Latoprobe"},
}


def probe(key: str, family: str, text: str, bold: bool = False) -> dict:
    return {"key": key, "family": family, "text": text, "bold": bold}


def family_probes(family: str) -> list[dict]:
    return [
        probe(f"{family}:regular", family, LATIN),
        probe(f"{family}:bold", family, LATIN, bold=True),
        probe(f"{family}:bullet", family, "Hamburg ● ○ ■ fonstiv"),
        probe(f"{family}:kana", family, "Lato かなカナ"),
    ]


def deck_probes(deck: str) -> list[dict]:
    return family_probes(DECKS[deck].get("family", "Lato")) + family_probes("Raleway")


def place(index: int) -> tuple[float, float]:
    """``(x, y)`` in points of probe ``index`` on slide 1."""
    column, line = divmod(index, PER_COLUMN)
    return LEFT + column * COLUMN, TOP + line * ROW


def shape(shape_id: int, spec: dict, x: float, y: float) -> str:
    face = escape(spec["family"])
    bold = " b='1'" if spec["bold"] else ""
    run = (f"<a:r><a:rPr lang='en-US' sz='{SIZE}'{bold} dirty='0'>"
           "<a:solidFill><a:srgbClr val='000000'/></a:solidFill>"
           f"<a:latin typeface='{face}'/><a:ea typeface='{face}'/><a:cs typeface='{face}'/>"
           f"</a:rPr><a:t>{escape(spec['text'])}</a:t></a:r>")
    return (
        f"<p:sp><p:nvSpPr><p:cNvPr id='{shape_id}' name='{escape(spec['key'])}'/>"
        "<p:cNvSpPr txBox='1'/><p:nvPr/></p:nvSpPr><p:spPr>"
        f"<a:xfrm><a:off x='{int(x * PT)}' y='{int(y * PT)}'/>"
        f"<a:ext cx='{int(BOX_W * PT)}' cy='{int(BOX_H * PT)}'/></a:xfrm>"
        "<a:prstGeom prst='rect'><a:avLst/></a:prstGeom><a:noFill/></p:spPr>"
        "<p:txBody><a:bodyPr wrap='none' lIns='0' tIns='0' rIns='0' bIns='0'/><a:lstStyle/>"
        f"<a:p>{run}</a:p></p:txBody></p:sp>"
    )


# ------------------------------------------------------------------------------------------
# The embedded faces
# ------------------------------------------------------------------------------------------

def _eot_names(data: bytes) -> tuple[list[str], int]:
    """The four header names of an EOT and the offset just past them."""
    names, offset = [], 80
    for _ in range(4):
        size = struct.unpack_from("<H", data, offset + 2)[0]
        names.append(data[offset + 4:offset + 4 + size].decode("utf-16-le"))
        offset += 4 + size
    return names, offset


def rewrap(fntdata: bytes, font: bytes, family: str | None) -> bytes:
    """``fntdata``'s header around ``font``, uncompressed, its family renamed to ``family``."""
    from ooxml_common.fonts.eot import read_eot_header

    header = read_eot_header(fntdata)
    names, after = _eot_names(fntdata)
    if family is not None:
        names = [names[0].replace("Lato", family), names[1], names[2], names[3].replace("Lato", family)]
    tail = fntdata[after:header.font_data_offset]
    fixed = bytearray(fntdata[:80])
    struct.pack_into("<I", fixed, 12, header.flags & ~0x4)  # not MTX-compressed
    strings = b"".join(struct.pack("<HH", 0, len(n.encode("utf-16-le"))) + n.encode("utf-16-le") for n in names)
    body = bytes(fixed) + strings + tail
    out = bytearray(body + font)
    struct.pack_into("<II", out, 0, len(out), len(font))
    return bytes(out)


def edited_face(font: bytes, *, version: float | None = None, family: str | None = None) -> bytes:
    from fontTools.ttLib import TTFont

    face = TTFont(io.BytesIO(font))
    if version is not None:
        face["head"].fontRevision = version
    for record in face["name"].names:
        if version is not None and record.nameID == 5:
            record.string = f"Version {version:.3f}"
        if family is not None and record.nameID in (1, 3, 4, 6, 16, 18):
            record.string = record.toUnicode().replace("Lato", family)
    out = io.BytesIO()
    face.save(out)
    return out.getvalue()


def rewritten(data: bytes, edit) -> bytes:
    """The package ``data`` with each part through ``edit(name, data) -> data``."""
    source = zipfile.ZipFile(io.BytesIO(data))
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as target:
        for item in source.infolist():
            target.writestr(item, edit(item.filename, source.read(item.filename)))
    return out.getvalue()


def build(deck: str) -> bytes:
    """The source deck whole, its slides' shapes replaced (Google Slides' masters do not survive
    being emptied: PowerPoint hangs opening the result) and its embedded Lato edited."""
    from ooxml_common.fonts.eot import decode_eot

    shapes = "".join(shape(100 + index, spec, *place(index)) for index, spec in enumerate(deck_probes(deck)))
    tree = re.compile(r"(</p:grpSpPr>).*(</p:spTree>)", re.S)
    edit = DECKS[deck]

    def change(name: str, data: bytes) -> bytes:
        if re.match(r"ppt/slides/slide\d+\.xml$", name):
            return tree.sub(lambda m: m.group(1) + (shapes if name.endswith("slide1.xml") else "") + m.group(2),
                            data.decode()).encode()
        if edit and re.match(r"ppt/fonts/Lato-\w+\.fntdata$", name):
            return rewrap(data, edited_face(decode_eot(data), **edit), edit.get("family"))
        if name == "ppt/presentation.xml" and "family" in edit:
            return data.replace(b'<p:font typeface="Lato"/>', f'<p:font typeface="{edit["family"]}"/>'.encode())
        return data

    return rewritten(SOURCE.read_bytes(), change)


# ------------------------------------------------------------------------------------------
# Reading the export
# ------------------------------------------------------------------------------------------

def box_chars(page: dict, x: float, y: float) -> list[tuple[float, str, str]]:
    """``(x origin, char, face)`` of every glyph whose origin is inside the box."""
    out = []
    for block in page["blocks"]:
        for line in block.get("lines", []):
            for span in line["spans"]:
                for char in span["chars"]:
                    ox, oy = char["origin"]
                    if x - 1 <= ox <= x + BOX_W and y <= oy <= y + BOX_H + 6:
                        out.append((ox, char["c"], re.sub(r"^[A-Z]{6}\+", "", span["font"])))
    return sorted(out)


def faces_by_script(glyphs) -> dict[str, list[str]]:
    out: dict[str, list[str]] = {}
    for _, char, face in glyphs:
        if char.isspace():
            continue
        code = ord(char)
        kind = ("emoji" if code >= 0x1F000 or 0x2600 <= code <= 0x27BF else
                "east-asian" if 0x2E80 <= code <= 0x9FFF or 0xAC00 <= code <= 0xD7AF or 0xFF00 <= code <= 0xFFEF
                else "other")
        faces = out.setdefault(kind, [])
        if face not in faces:
            faces.append(face)
    return out


def candidates(deck: bytes, family: str, bold: bool) -> dict:
    """``label -> face`` for the deck's embedded face of ``family`` and every installed copy
    PowerPoint could find."""
    from fontTools.ttLib import TTFont
    from ooxml_common.fonts import office
    from ooxml_common.fonts.eot import decode_eot

    out = {}
    style = "bold" if bold else "regular"
    stem = re.escape("Lato" if family == "Latoprobe" else family)
    with zipfile.ZipFile(io.BytesIO(deck)) as archive:
        for name in archive.namelist():
            if re.match(rf"ppt/fonts/{stem}-{style}\.fntdata$", name):
                face = TTFont(io.BytesIO(decode_eot(archive.read(name))))
                out["embedded " + face["name"].getDebugName(5)[:14]] = face
    for host in office.find(family):
        if host.bold == bold and not host.italic:
            face = TTFont(host.path, fontNumber=host.number, lazy=True)
            out[f"{host.location} " + face["name"].getDebugName(5)[:14]] = face
    return out


def max_error(glyphs, face) -> float | None:
    if not glyphs:
        return None
    cmap = face.getBestCmap() or {}
    advances = face["hmtx"].metrics
    scale = SIZE / 100 / face["head"].unitsPerEm
    predicted, at = [], 0.0
    for _, char, _ in glyphs:
        predicted.append(at)
        glyph = cmap.get(ord(char))
        if glyph is None:
            return None
        at += advances[glyph][0] * scale
    return max(abs((x - glyphs[0][0]) - p) for (x, _, _), p in zip(glyphs, predicted))


def answered(deck: str, data: bytes, pdf: Path) -> dict:
    import pymupdf

    with pymupdf.open(str(pdf)) as document:
        page = document[0].get_text("rawdict")
    entries = {}
    for index, spec in enumerate(deck_probes(deck)):
        glyphs = box_chars(page, *place(index))
        entry: dict = {"drawn": faces_by_script(glyphs)}
        if spec["text"] == LATIN:
            errors = {}
            for label, face in candidates(data, spec["family"], spec["bold"]).items():
                error = max_error(glyphs, face)
                if error is not None:
                    errors[label] = round(error, 3)
            entry["glyphs"] = sum(not char.isspace() for _, char, _ in glyphs)
            entry["max_error_pt"] = errors
        entries[spec["key"]] = entry
    return entries


def main() -> int:
    version = APP.exists() and plistlib.loads(APP.read_bytes()).get("CFBundleShortVersionString")
    result = {}
    with oracle.session() as ppt:
        ppt.launch("en_US", "en-US")
        for deck in DECKS:
            data = build(deck)
            pdf = ppt.export_pdf(data, name=f"font-{deck}")
            result[deck] = answered(deck, data, pdf.path) if pdf else f"{pdf.outcome}: {pdf.detail}"
    record = {
        "_about": "font-embedded-vs-installed: whether PowerPoint draws a family a deck embeds from the deck or "
                  "from the copy installed on the host. The deck is real-basic-theme.pptx "
                  "(crates/ooxml-oracle/frozen/pptx2svg/decks/vrt), which embeds Lato 1.104 (a 272-glyph subset); "
                  "Office's cloud font cache holds Lato 2.015, whose advances differ. Three variants: 'embed-older' "
                  "the deck's own Lato 1.104; 'embed-newer' the same face claiming version 9.000 (head.fontRevision, "
                  "name 5); 'embed-absent' the same face renamed Latoprobe, a family nothing installs. 'answered': "
                  "per case and cut, the PostScript faces the PDF export draws with and, for the Latin lines, the "
                  "largest glyph-position error, in pt, of each candidate face. A family the host has installed is "
                  "taken from the host, not from the deck; a family only the deck has is drawn from the deck: "
                  "ooxml-fonts' POWERPOINT_LOOKUP, EmbeddedWhen::NotOnHost. Regenerate with "
                  "crates/ooxml-oracle/powerpoint/probes/font_embedded_probe.py.",
        "decision": DECISION,
        "powerpoint": version or None,
        "date": date.today().isoformat(),
        "answered": result,
    }
    OBSERVATION.write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
    print(json.dumps(record, ensure_ascii=False)[:1200])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
