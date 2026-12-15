#!/usr/bin/env python3
"""Which face PowerPoint draws a run's characters in when the run names a symbol font
(``a:sym``) beside its Latin face (round 66, T2; decision symbol-font-sym-2026-12-15).

One made-up deck (sample.pptx, Calibri theme), one slide of text boxes and a one-cell table,
each a single run at 32 pt with ``latin +mn-lt`` unless the case says otherwise:

* ``a:sym`` Wingdings 2 / Wingdings / Symbol / Webdings with a character in U+F020-U+F0FF;
* plain ASCII, a Latin-1 letter, characters outside U+F000-U+F0FF, in a run with ``a:sym``;
* an ``a:sym`` face no machine has; a run with no ``a:sym``; a Latin face that has the
  private-use glyph itself (Wingdings) under an ``a:sym`` of another face;
* an ``a:sym`` without panose/charset, and one naming a text face (Arial);
* the production shape: a table cell run with ``+mn-lt``/``+mn-ea``/``cs Arial``/``sym
  Wingdings 2``.

PowerPoint's PDF export gives each character's face (pdfium's per-character font name); the
window captured on screen (``--capture``) is the reference the PDF is checked against (one PNG,
looked at by eye; screenshots over PDF). Written to observations/symbol-font.json. Through
``oracle.py`` and its lock, under en_US.

    python3 crates/ooxml-oracle/powerpoint/probes/symbol_font_probe.py [--capture]
"""

from __future__ import annotations

import ctypes
import json
import sys
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402
from text_probe import SHOW, box, deck, slide  # noqa: E402

EMU = 12700
SYM = {
    "Wingdings 2": 'panose="05020102010507070707" pitchFamily="18" charset="2"',
    "Wingdings": 'panose="05000000000000000000" pitchFamily="2" charset="2"',
    "Symbol": 'panose="05050102010706020507" pitchFamily="18" charset="2"',
    "Webdings": 'panose="05030102010509060703" pitchFamily="18" charset="2"',
    "Nosuch Probe Symbols": 'pitchFamily="2" charset="2"',
}

#: name -> (latin face, sym face or None, sym attributes override or None, text)
CASES: dict[str, tuple[str, str | None, str | None, str]] = {
    "w2-pua": ("+mn-lt", "Wingdings 2", None, "\uF098"),
    "w1-pua": ("+mn-lt", "Wingdings", None, "\uF0FC"),
    "symbol-pua": ("+mn-lt", "Symbol", None, "\uF061"),
    "webdings-pua": ("+mn-lt", "Webdings", None, "\uF06E"),
    "w2-ascii": ("+mn-lt", "Wingdings 2", None, "Ab"),
    "symbol-ascii": ("+mn-lt", "Symbol", None, "ab"),
    "w2-mixed": ("+mn-lt", "Wingdings 2", None, "A\uF098b\u2605"),
    "w2-latin1": ("+mn-lt", "Wingdings 2", None, "\u00E9\u00FC"),
    "w2-pua-outside": ("+mn-lt", "Wingdings 2", None, "\uE001\uF120"),
    "absent-sym": ("+mn-lt", "Nosuch Probe Symbols", None, "\uF098"),
    "no-sym": ("+mn-lt", None, None, "\uF098"),
    "latin-w1-sym-w2": ("Wingdings", "Wingdings 2", None, "\uF098"),
    "latin-w1-no-sym": ("Wingdings", None, None, "\uF098"),
    "w2-bare": ("+mn-lt", "Wingdings 2", "", "\uF098"),
    "sym-arial": ("+mn-lt", "Arial", "", "\uF098A"),
    "symbol-greek": ("+mn-lt", "Symbol", None, "\u03B1\u2192"),
    "symbol-lacks": ("+mn-lt", "Symbol", None, "\uF098"),
    "absent-sym-latin-w1": ("Wingdings", "Nosuch Probe Symbols", None, "\uF098"),
    "latin-w1-sym-w2-ascii": ("Wingdings", "Wingdings 2", None, "J"),
    "inherited-sym": ("+mn-lt", None, None, "\uF098"),
    "w2-symbol-cmap-codes": ("+mn-lt", "Wingdings 2", None, "\u0098\u00A1"),
}

#: Cases whose sym comes from the body's list style (lvl1pPr defRPr), not the run.
LIST_SYM = {"inherited-sym": "Wingdings 2"}


def rpr(latin: str, sym: str | None, attrs: str | None, extra: str = "") -> str:
    sym_xml = ""
    if sym is not None:
        more = SYM.get(sym, "") if attrs is None else attrs
        sym_xml = f'<a:sym typeface="{sym}" {more}/>'
    return (f'<a:rPr lang="en-US" sz="3200" dirty="0"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill>'
            f'<a:latin typeface="{latin}"/>{extra}{sym_xml}</a:rPr>')


def run_para(latin: str, sym: str | None, attrs: str | None, text: str) -> str:
    return f"<a:p><a:r>{rpr(latin, sym, attrs)}<a:t>{text}</a:t></a:r></a:p>"


def frame(i: int) -> tuple[float, float, float, float]:
    """The ``i``th case's frame, points: five columns of five rows."""
    col, row = i % 5, i // 5
    return (20 + col * 188, 15 + row * 104, 178, 90)


def table(shape_id: int, x: float, y: float) -> str:
    """The production shape: one cell, its run as Insert Symbol writes it (made-up text)."""
    cell_rpr = ('<a:rPr lang="en-GB" sz="3200"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill>'
                '<a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="Arial"/>'
                f'<a:sym typeface="Wingdings 2" {SYM["Wingdings 2"]}/></a:rPr>')
    w, h = 178 * EMU, 60 * EMU
    return (f'<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{shape_id}" name="table-cell"/>'
            '<p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>'
            f'<p:xfrm><a:off x="{round(x * EMU)}" y="{round(y * EMU)}"/><a:ext cx="{w}" cy="{h}"/></p:xfrm>'
            '<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl>'
            f'<a:tblPr/><a:tblGrid><a:gridCol w="{w}"/></a:tblGrid><a:tr h="{h}"><a:tc><a:txBody><a:bodyPr/>'
            f'<a:lstStyle/><a:p><a:r>{cell_rpr}<a:t>\uF098</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc></a:tr>'
            '</a:tbl></a:graphicData></a:graphic></p:graphicFrame>')


def shapes() -> tuple[str, list[str]]:
    out, names = [], []
    for i, (name, (latin, sym, attrs, text)) in enumerate(CASES.items()):
        paragraphs = run_para(latin, sym, attrs, text)
        if name in LIST_SYM:
            face = LIST_SYM[name]
            paragraphs = (f'<a:lstStyle><a:lvl1pPr><a:defRPr><a:sym typeface="{face}" {SYM[face]}/></a:defRPr>'
                          f'</a:lvl1pPr></a:lstStyle>{paragraphs}')
        shape = box(i + 2, name, *frame(i), '<a:bodyPr wrap="square"><a:noAutofit/></a:bodyPr>', paragraphs)
        if name in LIST_SYM:
            shape = shape.replace("<a:lstStyle/><a:lstStyle>", "<a:lstStyle>")
        out.append(shape)
        names.append(name)
    out.append(table(len(CASES) + 2, *frame(len(CASES))[:2]))
    names.append("table-cell")
    return "".join(out), names


def characters(pdf: Path) -> list[dict]:
    """Each character pdfium extracts from page 1, with the face it is drawn in and its box
    (points from the page's top left)."""
    import pypdfium2
    import pypdfium2.raw as raw

    document = pypdfium2.PdfDocument(str(pdf))
    try:
        page = document[0]
        height = page.get_height()
        text = page.get_textpage()
        out = []
        for i in range(text.count_chars()):
            code = raw.FPDFText_GetUnicode(text, i)
            buffer = ctypes.create_string_buffer(256)
            flags = ctypes.c_int()
            raw.FPDFText_GetFontInfo(text, i, buffer, 256, ctypes.byref(flags))
            left, right, bottom, top = (ctypes.c_double() for _ in range(4))
            raw.FPDFText_GetCharBox(text, i, ctypes.byref(left), ctypes.byref(right), ctypes.byref(bottom),
                                    ctypes.byref(top))
            face = buffer.value.decode("latin-1").split("+", 1)[-1]
            if chr(code).isspace() or code in (0xFFFE, 0xFFFF, 0):
                continue
            out.append({"char": f"U+{code:04X}", "face": face, "x": round(left.value, 1),
                        "y": round(height - top.value, 1)})
        return out
    finally:
        document.close()


def by_case(chars: list[dict]) -> dict[str, list[dict]]:
    """The characters grouped by the case whose frame holds them."""
    frames = {name: frame(i) for i, name in enumerate(CASES)}
    frames["table-cell"] = frame(len(CASES))
    out: dict[str, list[dict]] = {n: [] for n in frames}
    for c in chars:
        for name, (x, y, w, h) in frames.items():
            if x - 2 <= c["x"] <= x + w and y - 10 <= c["y"] <= y + h:
                out[name].append({"char": c["char"], "face": c["face"]})
                break
    return out


def main() -> int:
    version = APP.exists() and __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    xml, _ = shapes()
    data = deck(slide(xml))
    with oracle.session() as ppt:
        ppt.launch("en_US", "en-US")
        pdf = ppt.export_pdf(data, name="symbol-font")
        drawn = by_case(characters(pdf.path)) if pdf else f"{pdf.outcome}: {pdf.detail}"
        shot = ppt.capture_window(SHOW, data, name="symbol-font") if "--capture" in sys.argv else None
    record = {
        "_about": "symbol-font: one slide of 32 pt runs (Calibri theme), each case's run as CASES in "
                  "crates/ooxml-oracle/powerpoint/probes/symbol_font_probe.py states it (latin face, a:sym face, "
                  "text). 'cases': per case, each character PowerPoint's PDF export draws, with the face pdfium "
                  "names for it. 'screen_png': the window captured at 100 % zoom (kept in the oracle folder), "
                  "checked by eye against 'cases'. Regenerate with the probe.",
        "decision": "symbol-font-sym-2026-12-15",
        "powerpoint": version,
        "date": date.today().isoformat(),
        "inputs": {name: {"latin": c[0], "sym": c[1], "text": " ".join(f"U+{ord(ch):04X}" for ch in c[3])}
                   for name, c in CASES.items()},
        "cases": drawn,
    }
    if shot is not None:
        record["screen_png"] = shot.path.name if shot else f"{shot.outcome}: {shot.detail}"
        print("screen", shot.path if shot else shot.detail)
    (OBSERVATIONS / "symbol-font.json").write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
    print(json.dumps(record["cases"], ensure_ascii=False, indent=0)[:4000])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
