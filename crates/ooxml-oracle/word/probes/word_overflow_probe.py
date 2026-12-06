#!/usr/bin/env python3
"""Measure how Word shows text that does not fit its room (lane ph4-wf, probe F1), for Word
check's ``overflows`` fact.

One made-up document per case (``cases/wf_cases.py``): the case's room outlined in red where it
has an outline, ten lines ``Line 01`` .. ``Line 10`` of 11 pt Calibri where it holds text.
Word -- through ``oracle.py``'s machine-wide lock, started in ``en_US`` -- exports each to PDF
and shows it at 100 % in print layout (captured on screen: the screen is the reference).  Read
from each picture (the PDF at 200 dpi, the screen capture), in points measured against the red
outline (its known width gives the scale):

* the outline's box as drawn (a box that grew to its text is taller than declared);
* the black ink inside it, and below it (text drawn past the room);
* the ink's last row against the outline's bottom (a line cut part way, or whole lines hidden).

The PDF's characters say which lines Word put in the PDF at all, and where.

* ``text_box``: a DrawingML text box 120 x 50 pt, no autofit, too much text;
* ``text_box_autofit``: the same with ``a:spAutoFit`` (does Word grow it on open?);
* ``vml_box`` / ``vml_box_fit``: a VML text box 120 x 50 pt, without and with
  ``mso-fit-shape-to-text``;
* ``exact_row``: a one-cell table row of exact height 40 pt (``w:hRule="exact"``) holding the
  ten lines, red borders;
* ``frame``: a frame (``w:framePr``) 150 pt wide, exactly 40 pt high, red paragraph borders;
* ``exact_line``: 24 pt ``HHHH`` at exact line spacing 12 pt against the same at single
  spacing: how much of the glyphs' ink is cut;
* ``negative_indent``: a paragraph indented -100 pt (past the page's left edge);
* ``wide_table``: a fixed-layout table 700 pt wide (past the page's right edge).

    python crates/ooxml-oracle/word/probes/word_overflow_probe.py
    # writes crates/ooxml-oracle/word/observations/overflow-word.json

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import wf_cases as wf  # noqa: E402
from svg_pictures_probe import rgb_rows  # noqa: E402
from word_contrast_probe import SHOW, page_on_screen  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "overflow-word.json"
LINES = [f"Line {k:02d}" for k in range(1, 11)]
TIGHT = '<w:spacing w:after="0" w:line="240" w:lineRule="auto"/>'
RED_BORDERS = "".join(f'<w:{side} w:val="single" w:sz="8" w:space="0" w:color="FF0000"/>'
                      for side in ("top", "left", "bottom", "right"))


def lines() -> str:
    return "".join(wf.para(text, TIGHT) for text in LINES)


def outlined(drawing: str) -> str:
    """A shape's run with a red outline instead of none."""
    return drawing.replace("<a:ln><a:noFill/></a:ln>",
                           '<a:ln w="12700"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln>')


def cases() -> dict[str, tuple[str, float | None]]:
    """Each case's body, and the outline's declared width in pt (the picture's scale)."""
    frame = (f'<w:framePr w:w="3000" w:h="800" w:hRule="exact" w:wrap="around" w:vAnchor="text" '
             f'w:hAnchor="margin" w:x="0" w:y="0"/><w:pBdr>{RED_BORDERS}</w:pBdr>')
    table_borders = f'<w:tblBorders>{RED_BORDERS}</w:tblBorders>'.replace("w:space=\"0\" ", "")
    wide = wf.table([[wf.para(f"Cell {k}") for k in range(7)]], [2000] * 7,
                    tblpr='<w:tblLayout w:type="fixed"/>')
    return {
        "text_box": (wf.para("").replace("</w:p>", outlined(wf.shape(1, 120, 50, text=lines())) + "</w:p>"), 120),
        "text_box_autofit": (wf.para("").replace("</w:p>", outlined(wf.shape(1, 120, 50, text=lines(),
                                                                          autofit=True)) + "</w:p>"), 120),
        "vml_box": (wf.para("").replace("</w:p>", wf.vml_box(120, 50, lines(), fit=False)
                                        .replace('stroked="t"', 'stroked="t" strokecolor="red"') + "</w:p>"), 120),
        "vml_box_fit": (wf.para("").replace("</w:p>", wf.vml_box(120, 50, lines(), fit=True)
                                            .replace('stroked="t"', 'stroked="t" strokecolor="red"') + "</w:p>"),
                        120),
        "exact_row": (wf.table([[lines()]], [3000], tblpr=table_borders,
                               trpr='<w:trHeight w:val="800" w:hRule="exact"/>') + wf.para(""), 150),
        "frame": ("".join(wf.para(text, frame + TIGHT) for text in LINES) + wf.para("After the frame."), 150),
        "exact_line": (wf.para("HHHH", '<w:spacing w:before="400" w:after="400" w:line="240" w:lineRule="exact"/>'
                               + wf.shd("FF0000"), '<w:sz w:val="48"/>'), wf.COLUMN),
        "single_line": (wf.para("HHHH", '<w:spacing w:before="400" w:after="400" w:line="240" w:lineRule="auto"/>'
                                + wf.shd("FF0000"), '<w:sz w:val="48"/>'), wf.COLUMN),
        "negative_indent": (wf.para("Indented past the page edge.", '<w:ind w:left="-2000"/>'), None),
        "wide_table": (wide, None),
    }


def picture(rows, pt_per_px: float | None) -> dict:
    """The red outline's box and the black ink inside, above and below it, in pt from the
    outline's top-left (or the ink's box alone, in px, without an outline)."""
    import numpy as np

    image = np.asarray(rows, dtype=np.int16)[:, :, :3]
    r, g, b = image[:, :, 0], image[:, :, 1], image[:, :, 2]
    red = (r > 180) & (g < 90) & (b < 90)
    ink = ~red & (image.max(axis=2) < 100)
    if not ink.any():
        return {"ink": None}
    if not red.any():
        ys, xs = np.nonzero(ink)
        return {"ink_px": [int(xs.min()), int(ys.min()), int(xs.max()), int(ys.max())]}
    ys, xs = np.nonzero(red)
    left, right, top, bottom = int(xs.min()), int(xs.max()), int(ys.min()), int(ys.max())
    scale = pt_per_px or 1.0
    inside = sorted(set(np.nonzero(ink[top + 1:bottom, left + 1:right].any(axis=1))[0] + top + 1))
    below = np.nonzero(ink[bottom + 1:, left:right + 1].any(axis=1))[0]
    above = np.nonzero(ink[:top, left:right + 1].any(axis=1))[0]
    first = int(above.min()) if len(above) else (inside[0] if inside else None)
    last = int(below.max()) + bottom + 1 if len(below) else (inside[-1] if inside else None)
    return {
        "outline_pt": [round((right - left) * scale, 1), round((bottom - top) * scale, 1)],
        "ink_inside_last_pt": round((inside[-1] - top) * scale, 1) if inside else None,
        "ink_inside_rows": len(inside),
        "ink_below_rows": len(below),
        "ink_above_rows": len(above),
        "ink_pt": [round((first - top) * scale, 1), round((last - top) * scale, 1)] if inside else None,
    }


def pdf_reading(pdf: Path, width: float | None) -> dict:
    import pypdfium2

    document = pypdfium2.PdfDocument(str(pdf))
    page = document[0]
    textpage = page.get_textpage()
    text = textpage.get_text_range()
    placed = {}
    for label in LINES + ["Indented", "Cell 6", "HHHH"]:
        at = text.find(label)
        if at >= 0:
            left, bottom, right, top = textpage.get_charbox(at)
            placed[label] = [round(left, 2), round(page.get_height() - top, 2), round(bottom, 2)]
    image = page.render(scale=200 / 72).to_pil().convert("RGB")
    reading = {"pages": len(document), "page_width": round(page.get_width(), 2), "placed": placed,
               "picture": picture(image, 72 / 200)}
    if width is None and reading["picture"].get("ink_px"):
        x0, y0, x1, y1 = reading["picture"]["ink_px"]
        reading["picture"]["ink_pt"] = [round(v * 72 / 200, 1) for v in (x0, y0, x1, y1)]
    document.close()
    return reading


def screen_reading(capture: Path, width: float | None) -> dict:
    """The capture's page (its toolbar has red and black of its own) read as :func:`picture`."""
    rows = list(rgb_rows(capture.read_bytes()))
    page = page_on_screen(rows)
    if page is None:
        return {"page": None}
    left, top, scale = page
    rows = [row[left:left + round(595.3 * scale)] for row in rows[top:len(rows) - 60]]
    first = picture(rows, None)
    if width and first.get("outline_pt"):
        scale = width / first["outline_pt"][0]
        return {"pt_per_px": round(scale, 4), **picture(rows, scale)}
    return first


def main() -> None:
    observed = {
        "word": subprocess.run(["defaults", "read", str(oracle.WORD_APP / "Contents" / "Info.plist"),
                                "CFBundleShortVersionString"], capture_output=True, text=True).stdout.strip(),
        "_about": "lane ph4-wf probe F1: text that does not fit its room, as Word's PDF and screen show it",
        "locale": "en_US", "cases": {}}
    with oracle.session(locale="en_US") as word:
        for name, (body, width) in cases().items():
            data = wf.package(body)
            got = word.export_pdf(data, name=f"wf-overflow-{name}")
            entry = {"outcome": got.outcome}
            if got.ok:
                entry["pdf"] = pdf_reading(got.path, width)
            else:
                entry["detail"] = got.detail[:300]
            if name not in ("negative_indent", "wide_table"):
                shown = word.capture_window(SHOW, data, name=f"wf-overflow-{name}")
                entry["screen"] = screen_reading(shown.path, width) if shown.ok else {"outcome": shown.outcome}
            observed["cases"][name] = entry
            print(name, json.dumps(entry), flush=True)
    OBSERVATIONS.write_text(wf.compact_json(observed) + "\n")


if __name__ == "__main__":
    main()
