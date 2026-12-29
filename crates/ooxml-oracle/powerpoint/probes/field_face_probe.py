#!/usr/bin/env python3
"""Which typeface PowerPoint draws a slide number in where a symbol typeface (``a:sym``) is
stated on its way (round 85): production reports the number in the face ``a:sym`` names in the
master's ``otherStyle``, not in the Latin one.

Made-up decks from the frozen ``sample.pptx`` (Calibri theme), the slides numbered from 1234. Each
deck of :data:`DECKS` states faces in other places of its master or presentation; each has the same
shapes (:data:`SHAPES`): the number alone and beside typed digits, in a placeholder, a text box, a
title, a body, a table cell, on the master and on the layout; a date and a footer; ``a:sym`` on the
field and in a shape's list style. Each place names a face of its own, so the face tells the place.

PowerPoint's PDF export gives each character's face (pdfium's name for it); ``--capture`` keeps the
window at 100 % of the decks named in :data:`CAPTURED`, looked at by eye against the PDF.
Written to observations/field-face.json. Through ``oracle.py`` and its lock, under en_US.

    python3 crates/ooxml-oracle/powerpoint/probes/field_face_probe.py [--capture]
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS, SAMPLE, SLIDE1_RELS  # noqa: E402
from text_probe import SHOW, slide  # noqa: E402

EMU = 12700
LATIN = '<a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/>'


def sym(face: str) -> str:
    return f'<a:sym typeface="{face}"/>'


def level(n: int, faces: str) -> str:
    return f'<a:lvl{n}pPr><a:defRPr sz="1800">{faces}</a:defRPr></a:lvl{n}pPr>'


def default(faces: str) -> str:
    return f"<a:defPPr><a:defRPr>{faces}</a:defRPr></a:defPPr>"


#: One level that states a face, a size, bold, italic and a colour.
LOUD = ('<a:lvl1pPr algn="ctr"><a:defRPr sz="3000" b="1" i="1"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>'
        '<a:latin typeface="Georgia"/></a:defRPr></a:lvl1pPr>')

#: deck -> {the style replaced: its levels}. ``defaultTextStyle`` is the presentation's,
#: ``placeholder`` what the master's number placeholder states in its own list style;
#: ``bare``: the master's date, footer and number placeholders state nothing there.
DECKS: dict[str, dict[str, str]] = {
    "none": {"otherStyle": level(1, LATIN)},
    "impact": {"otherStyle": level(1, LATIN + sym("Impact"))},
    "impact-no-latin": {"otherStyle": level(1, sym("Impact"))},
    "impact-latin-georgia": {"otherStyle": level(1, '<a:latin typeface="Georgia"/>' + sym("Impact"))},
    "wingdings": {"otherStyle": level(1, LATIN + sym("Wingdings"))},
    "absent": {"otherStyle": level(1, LATIN + sym("Nosuch Probe Face"))},
    "theme-name": {"otherStyle": level(1, '<a:latin typeface="Georgia"/>' + sym("+mj-lt"))},
    "levels": {"otherStyle": default(sym("Verdana")) + level(1, LATIN + sym("Impact"))
               + level(2, LATIN + sym("Trebuchet MS"))},
    "default-only": {"otherStyle": default(sym("Verdana")) + level(1, LATIN)},
    "presentation": {"otherStyle": level(1, LATIN), "defaultTextStyle": level(1, LATIN + sym("Impact"))},
    "title-body": {"otherStyle": level(1, LATIN), "titleStyle": level(1, LATIN + sym("Impact")),
                   "bodyStyle": level(1, LATIN + sym("Trebuchet MS"))},
    # where a placeholder's Latin face comes from, to read the above against
    "latin-other": {"otherStyle": level(1, '<a:latin typeface="Georgia"/>')},
    "latin-presentation": {"otherStyle": level(1, LATIN), "defaultTextStyle": level(1, '<a:latin typeface="Georgia"/>')},
    "latin-both": {"otherStyle": level(1, '<a:latin typeface="Georgia"/>'),
                   "defaultTextStyle": level(1, '<a:latin typeface="Verdana"/>')},
    "no-other": {"otherStyle": ""},
    # every level of both styles, as an exporter writes them that states the face everywhere
    "everywhere": {style: default(LATIN + sym("Impact")) + "".join(level(n, LATIN + sym("Impact")) for n in range(1, 10))
                   for style in ("otherStyle", "defaultTextStyle")},
    "everywhere-no-latin": {style: default(sym("Impact")) + "".join(level(n, sym("Impact")) for n in range(1, 10))
                            for style in ("otherStyle", "defaultTextStyle")},
    "on-placeholder": {"otherStyle": level(1, LATIN), "placeholder": sym("Impact")},
    "on-placeholder-latin": {"otherStyle": level(1, LATIN), "placeholder": '<a:latin typeface="Georgia"/>'},
    # the other properties, the master's date, footer and number placeholders stating none (``bare``)
    "loud-other": {"otherStyle": LOUD, "bare": "yes"},
    "loud-presentation": {"otherStyle": level(1, LATIN), "defaultTextStyle": LOUD, "bare": "yes"},
    "loud-other-no-presentation": {"otherStyle": LOUD, "defaultTextStyle": "", "bare": "yes"},
}
CAPTURED = ("none", "impact", "wingdings")

NUMBER, DATE = "slidenum", "datetime1"


def field(kind: str = NUMBER, faces: str | None = "", shown: str = "") -> str:
    """A field; ``faces``: what its own properties state (``None``: it has none)."""
    props = "" if faces is None else f'<a:rPr lang="en-US">{faces}</a:rPr>'
    shown = shown or ("1234" if kind == NUMBER else "12/29/2026")
    return f'<a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}" type="{kind}">{props}<a:t>{shown}</a:t></a:fld>'


def run(text: str, faces: str = "") -> str:
    return f'<a:r><a:rPr lang="en-US">{faces}</a:rPr><a:t>{text}</a:t></a:r>'


#: shape -> (placeholder type or None, its list style, its paragraph's properties and runs)
SHAPES: dict[str, tuple[str | None, str, str]] = {
    "number": ("sldNum", "", field()),
    "number-no-rpr": ("sldNum", "", field(faces=None)),
    "number-after-digits": ("sldNum", "", run("5678 ") + field()),
    "number-level-2": ("sldNum", "", '<a:pPr lvl="1"/>' + field()),
    "number-own-latin": ("sldNum", "", field(faces='<a:latin typeface="Georgia"/>')),
    "number-own-sym": ("sldNum", "", field(faces=sym("Courier New"))),
    "number-list-sym": ("sldNum", level(1, sym("Arial Black")), field()),
    "typed-in-number": ("sldNum", "", run("5678")),
    "date-field": ("dt", "", field(DATE)),
    "date-typed": ("dt", "", run("5678")),
    "footer": ("ftr", "", run("Depot 5678")),
    "number-in-footer": ("ftr", "", field()),
    "box": (None, "", field()),
    "box-after-digits": (None, "", run("5678 ") + field()),
    "box-own-sym": (None, "", field(faces=sym("Courier New"))),
    "box-list-sym": (None, level(1, sym("Arial Black")), field()),
    "box-typed-own-sym": (None, "", run("5678", sym("Courier New"))),
    "box-date": (None, "", field(DATE)),
    "box-date-own-sym": (None, "", field(DATE, sym("Courier New"))),
    "number-as-saved": ("sldNum", "", field(shown="‹#›")),
    "number-sym-charset": ("sldNum", "", field(faces='<a:sym typeface="Wingdings" pitchFamily="2" charset="2"/>')),
    "title": ("title", "", field()),
    "body": ("body", "", field()),
}
IDX = {"sldNum": "12", "dt": "10", "ftr": "11", "body": "1"}
CELL, MASTER, LAYOUT = "cell", "on-master", "on-layout"
NAMES = [*SHAPES, CELL, MASTER, LAYOUT]


def frame(name: str) -> tuple[int, int, int, int]:
    """A shape's frame, points: four columns of seven rows."""
    i = NAMES.index(name)
    return 20 + i % 4 * 232, 5 + i // 4 * 76, 220, 56


def shape(shape_id: int, name: str, placeholder: str | None, style: str, content: str) -> str:
    x, y, w, h = (v * EMU for v in frame(name))
    idx = f' idx="{IDX[placeholder]}"' if placeholder in IDX else ""
    held = f'<p:nvPr><p:ph type="{placeholder}"{idx}/></p:nvPr>' if placeholder else "<p:nvPr/>"
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{shape_id}" name="{name}"/><p:cNvSpPr/>{held}</p:nvSpPr><p:spPr><a:xfrm>'
            f'<a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>'
            f'</p:spPr><p:txBody><a:bodyPr wrap="square" anchor="t"><a:noAutofit/></a:bodyPr><a:lstStyle>{style}'
            f"</a:lstStyle><a:p>{content}</a:p></p:txBody></p:sp>")


def cell(shape_id: int) -> str:
    x, y, w, h = (v * EMU for v in frame(CELL))
    return (f'<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{shape_id}" name="{CELL}"/><p:cNvGraphicFramePr/><p:nvPr/>'
            f'</p:nvGraphicFramePr><p:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></p:xfrm><a:graphic>'
            '<a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/><a:tblGrid>'
            f'<a:gridCol w="{w}"/></a:tblGrid><a:tr h="{h}"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p>{run("5678 ")}'
            f'{field()}</a:p></a:txBody><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>')


def slide_xml() -> str:
    """The slide every deck shows."""
    shapes = "".join(shape(i, name, *parts) for i, (name, parts) in enumerate(SHAPES.items(), 2))
    return slide(shapes + cell(len(SHAPES) + 2))


def deck(styles: dict[str, str]) -> bytes:
    """``sample.pptx``, slide 1 with :data:`SHAPES` and ``styles`` for its master's and
    presentation's own."""
    layout = "ppt/slideLayouts/" + re.search(r"slideLayout\d+\.xml", SLIDE1_RELS).group(0)
    master = "ppt/slideMasters/slideMaster1.xml"
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            if item.filename == "ppt/slides/slide1.xml":
                data = slide_xml().encode()
            elif item.filename == "ppt/slides/_rels/slide1.xml.rels":
                data = SLIDE1_RELS.encode()
            elif item.filename in (master, layout, "ppt/presentation.xml"):
                text = data.decode()
                if item.filename == master and "placeholder" in styles:
                    text, count = re.subn(r'(type="sldNum".*?<a:lstStyle><a:lvl1pPr[^>]*><a:defRPr[^>]*>.*?)</a:defRPr>',
                                          rf'\g<1>{styles["placeholder"]}</a:defRPr>', text, count=1, flags=re.S)
                    if count != 1:
                        raise SystemExit("the master's number placeholder states no level")
                if item.filename == master and "bare" in styles:
                    text = re.sub(r'(type="(?:dt|ftr|sldNum)".*?)<a:lstStyle>.*?</a:lstStyle>', r"\1<a:lstStyle/>", text,
                                  flags=re.S)
                for style, levels in styles.items():
                    prefix = "p:" + style
                    text = re.sub(f"<{prefix}>.*?</{prefix}>", f"<{prefix}>{levels}</{prefix}>", text, flags=re.S)
                if item.filename == "ppt/presentation.xml":
                    text = re.sub(r"<p:presentation ", '<p:presentation firstSlideNum="1234" ', text, count=1)
                    if "defaultTextStyle" in styles and "<p:defaultTextStyle>" not in text:
                        raise SystemExit("the sample states no defaultTextStyle")
                else:
                    name = MASTER if item.filename == master else LAYOUT
                    text = text.replace("</p:spTree>", shape(900, name, None, "", field()) + "</p:spTree>")
                data = text.encode()
            dst.writestr(item, data)
    return out.getvalue()


def characters(pdf: Path) -> list[dict]:
    """Each character of page 1: the face, size (points) and colour it is drawn in, and its place
    (points from the page's top left)."""
    import ctypes

    import pypdfium2
    import pypdfium2.raw as raw

    document = pypdfium2.PdfDocument(str(pdf))
    try:
        page = document[0]
        height, text, out = page.get_height(), page.get_textpage(), []
        for i in range(text.count_chars()):
            code = raw.FPDFText_GetUnicode(text, i)
            if code in (0, 0xFFFE, 0xFFFF) or chr(code).isspace():
                continue
            name, flags = ctypes.create_string_buffer(256), ctypes.c_int()
            raw.FPDFText_GetFontInfo(text, i, name, 256, ctypes.byref(flags))
            left, right, bottom, top = (ctypes.c_double() for _ in range(4))
            raw.FPDFText_GetCharBox(text, i, *(ctypes.byref(v) for v in (left, right, bottom, top)))
            red, green, blue, alpha = (ctypes.c_uint() for _ in range(4))
            raw.FPDFText_GetFillColor(text, i, *(ctypes.byref(v) for v in (red, green, blue, alpha)))
            matrix = raw.FS_MATRIX()
            raw.FPDFText_GetMatrix(text, i, ctypes.byref(matrix))
            out.append({"char": f"U+{code:04X}", "face": name.value.decode("latin-1").split("+", 1)[-1],
                        "size": round(raw.FPDFText_GetFontSize(text, i) * abs(matrix.d), 1),
                        "colour": f"{red.value:02X}{green.value:02X}{blue.value:02X}",
                        "x": round(left.value, 1), "y": round(height - top.value, 1)})
        return out
    finally:
        document.close()


def by_shape(chars: list[dict]) -> dict[str, list[dict]]:
    """Each shape's characters as stretches of one look: the text, its face, size and colour, and
    where it starts (points from the page's left)."""
    out: dict[str, list[dict]] = {name: [] for name in NAMES}
    for c in chars:
        for name in NAMES:
            x, y, w, h = frame(name)
            if x - 2 <= c["x"] <= x + w and y - 8 <= c["y"] <= y + h + 8:
                ch, held = chr(int(c["char"][2:], 16)), out[name]
                look = {key: c[key] for key in ("face", "size", "colour")}
                if held and look.items() <= held[-1].items():
                    held[-1]["text"] += ch
                else:
                    held.append({"text": ch, **look, "x": c["x"]})
                break
    return out


def main() -> int:
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    drawn, windows = {}, {}
    with oracle.session() as ppt:
        ppt.launch("en_US", "en-US")
        for name, styles in DECKS.items():
            data = deck(styles)
            pdf = ppt.export_pdf(data, name=f"field-face-{name}")
            drawn[name] = by_shape(characters(pdf.path)) if pdf else f"{pdf.outcome}: {pdf.detail}"
            print(name, "ok" if pdf else drawn[name], flush=True)
            if "--capture" in sys.argv and name in CAPTURED:
                shot = ppt.capture_window(SHOW, data, name=f"field-face-{name}")
                windows[name] = shot.path.name if shot else f"{shot.outcome}: {shot.detail}"
                print("  window", shot.path if shot else shot.detail, flush=True)
    record = {
        "_about": "field-face: the face PowerPoint's PDF export draws each stretch of characters in (pdfium's name), "
                  "per deck and shape of crates/ooxml-oracle/powerpoint/probes/field_face_probe.py. 'decks': the "
                  "styles each deck states; 'slide', 'relationships': the slide they all show. 'windows': captures at 100 % (kept in the oracle folder), checked by eye. "
                  "Regenerate with the probe.",
        "platform": "PowerPoint for the Mac",
        "powerpoint": version,
        "date": date.today().isoformat(),
        "decks": DECKS,
        "slide": slide_xml(),
        "relationships": SLIDE1_RELS,
        "drawn": drawn,
        "windows": windows,
    }
    (OBSERVATIONS / "field-face.json").write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
