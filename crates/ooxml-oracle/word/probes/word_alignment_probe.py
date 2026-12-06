#!/usr/bin/env python3
"""Measure the smallest offsets Word draws differently, and where it draws edges (lane ph4-wf,
probe A1), for Word check's ``misaligned`` fact and its near-miss floor.

Three made-up documents (``cases/wf_cases.py``), each a column of cases offset from the
first by :data:`OFFSETS` twips (0.05 pt each):

* ``paragraphs``: paragraphs shaded grey, ``Case kk`` at a left indent of the offset;
* ``tables``: one-cell tables shaded grey, ``w:tblInd`` the offset;
* ``floats``: grey rectangles 100 x 10 pt floating at the offset from the left margin.

Word -- through ``oracle.py``'s machine-wide lock, started in ``en_US`` -- exports each to PDF
and shows it at 100 % in print layout.  Recorded per case:

* ``pdf``: the grey fill's left edge (the PDF's path), and for paragraphs the label's pen x
  (the first character's origin), in pt from the page's left;
* ``screen``: the grey band's left edge on screen, in px from case 0's, and the px per pt
  (the page's width on screen against A4's): the smallest offset that moves an edge by a
  screen px is the smallest Word draws differently at 100 %.

The documents are written to ``tests/data/word-probes/word_alignment_probe/`` for the
layout's test against these observations (``tests/integration/word_observed/alignment.rs``).

    python crates/ooxml-oracle/word/probes/word_alignment_probe.py
    # writes crates/ooxml-oracle/word/observations/alignment-word.json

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
from word_contrast_probe import GAP, SHOW, page_on_screen  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "alignment-word.json"
DOCUMENTS = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "word_alignment_probe"
#: Each case's offset from case 0, twips.
OFFSETS = (0, 1, 2, 3, 4, 5, 6, 8, 10, 15, 20, 30, 40)
GREY = "C0C0C0"


def documents() -> dict[str, bytes]:
    paragraphs = "".join(wf.para(f"Case {k:02d} aligned text", f'<w:ind w:left="{t}"/>' + wf.shd(GREY)) + GAP
                         for k, t in enumerate(OFFSETS))
    tables = "".join(wf.table([[wf.para(f"Case {k:02d}")]], [3000], tblpr=f'<w:tblInd w:w="{t}" w:type="dxa"/>',
                              tcpr=wf.shd(GREY)) + GAP for k, t in enumerate(OFFSETS))
    floats = wf.para("Floats.", "", "").replace("</w:p>", "".join(
        wf.shape(k + 1, 100, 10, fill=GREY, anchor=(t / 20, 30 + 16 * k)) for k, t in enumerate(OFFSETS)) + "</w:p>")
    return {"paragraphs": wf.package(paragraphs), "tables": wf.package(tables), "floats": wf.package(floats)}


def pdf_edges(pdf: Path) -> dict:
    """Each grey fill's left edge, top to bottom, and each label's pen x, in pt."""
    import ctypes

    import pypdfium2
    import pypdfium2.raw as raw

    document = pypdfium2.PdfDocument(str(pdf))
    page = document[0]
    fills = []
    for obj in page.get_objects():
        if obj.type != raw.FPDF_PAGEOBJ_PATH:
            continue
        r, g, b, a = (ctypes.c_uint() for _ in range(4))
        raw.FPDFPageObj_GetFillColor(obj.raw, r, g, b, a)
        if (r.value, g.value, b.value) == (0xC0, 0xC0, 0xC0):
            left, _, right, top = obj.get_bounds()
            fills.append((-top, round(left, 3), round(right - left, 3)))
    textpage = page.get_textpage()
    text = textpage.get_text_range()
    pens = []
    for k in range(len(OFFSETS)):
        at = text.find(f"Case {k:02d}")
        if at >= 0:
            x, y = ctypes.c_double(), ctypes.c_double()
            raw.FPDFText_GetCharOrigin(textpage.raw, at, x, y)
            pens.append(round(x.value, 3))
    document.close()
    return {"fills": [[left, width] for _, left, width in sorted(fills)], "pens": pens}


def screen_edges(capture: Path) -> dict:
    """The grey bands' left edges on the capture's page, top to bottom, in px from the first's,
    their widths in pt, and the screen's px per pt (the page's width against A4's)."""
    rows = list(rgb_rows(capture.read_bytes()))
    page = page_on_screen(rows)
    if page is None:
        return {"bands": 0}
    left, top, scale = page
    bands, current, last = [], None, -2
    for y, row in enumerate(r[left:left + round(595.3 * scale)] for r in rows[top:len(rows) - 60]):
        grey = [x for x, p in enumerate(row) if 150 < p[0] < 225 and max(p) - min(p) < 12]
        runs = []
        for x in grey:  # the longest run of grey in the row: a band, not the window's chrome
            if runs and x == runs[-1][1] + 1:
                runs[-1][1] = x
            else:
                runs.append([x, x])
        best = max(runs, key=lambda r: r[1] - r[0], default=None)
        if best and best[1] - best[0] > 120:
            if current is None or y != last + 1:
                current = {"lefts": [], "widths": []}
                bands.append(current)
            current["lefts"].append(best[0])
            current["widths"].append(best[1] - best[0] + 1)
            last = y
    bands = [b for b in bands if len(b["lefts"]) >= 6]
    if not bands:
        return {"bands": 0}
    # a row through text breaks the grey at the glyphs: the band's edge is its rows' leftmost
    lefts = [min(b["lefts"]) for b in bands]
    widths = [max(b["widths"]) for b in bands]
    return {"bands": len(bands), "px_per_pt": round(scale, 3), "lefts": [x - lefts[0] for x in lefts],
            "widths_pt": [round(w / scale, 2) for w in widths]}


def main() -> None:
    observed = {
        "word": subprocess.run(["defaults", "read", str(oracle.WORD_APP / "Contents" / "Info.plist"),
                                "CFBundleShortVersionString"], capture_output=True, text=True).stdout.strip(),
        "_about": "lane ph4-wf probe A1: edges offset by a few twips, as Word's PDF and screen (100 %) draw them",
        "locale": "en_US", "offsets_twips": list(OFFSETS), "cases": {}}
    DOCUMENTS.mkdir(parents=True, exist_ok=True)
    with oracle.session(locale="en_US") as word:
        for name, data in documents().items():
            (DOCUMENTS / f"{name}.docx").write_bytes(data)
            got = word.export_pdf(data, name=f"wf-alignment-{name}")
            shown = word.capture_window(SHOW, data, name=f"wf-alignment-{name}")
            observed["cases"][name] = {
                "outcome": got.outcome, "pdf": pdf_edges(got.path) if got.ok else None,
                "screen": screen_edges(shown.path) if shown.ok else {"outcome": shown.outcome}}
            print(name, json.dumps(observed["cases"][name]), flush=True)
    OBSERVATIONS.write_text(wf.compact_json(observed) + "\n")


if __name__ == "__main__":
    main()
