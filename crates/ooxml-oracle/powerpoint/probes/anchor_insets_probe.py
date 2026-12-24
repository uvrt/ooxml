#!/usr/bin/env python3
"""Where PowerPoint stands a text body anchored ``t``, ``ctr`` or ``b`` whose insets differ, leave
less room than its text, or cross; and that it draws no ligature (round 76).

Made-up decks over ``text_probe``'s: shapes 100 x 100 pt holding 18 pt Calibri rows, read back from
the object model (each shape's text bounds against its frame), table cells from the PDF (each
cell's baseline), and one line of words with ``ti``, ``tti``, ``fi``, ``fl``, ``ffi`` and ``ffl`` in
six faces with those ligatures, its faces from the PDF and its window captured to be looked at.

    python3 crates/ooxml-oracle/powerpoint/probes/anchor_insets_probe.py
"""

from __future__ import annotations

import json
import plistlib
from datetime import date

import text_probe as tp
from text_probe import APP, EMU, OBSERVATIONS, oracle

NONE = "<a:noAutofit/>"


def body(anchor: str, t: int = 0, b: int = 0, left: int = 0, r: int = 0, extra: str = "", fit: str = NONE) -> str:
    return (f'<a:bodyPr wrap="square" lIns="{left * EMU}" tIns="{t * EMU}" rIns="{r * EMU}" bIns="{b * EMU}" '
            f'anchor="{anchor}"{extra}>{fit}</a:bodyPr>')


def rows(n: int, size: int = 18) -> str:
    return "".join(tp.para(f"Row {k}", size) for k in range(1, n + 1))


#: (name, body, rows, preset, what a:xfrm says)
WITHIN = [
    ("ctr t56", body("ctr", 56), 1, "rect", ""),
    ("ctr b56", body("ctr", 0, 56), 1, "rect", ""),
    ("ctr", body("ctr"), 1, "rect", ""),
    ("b t56", body("b", 56), 1, "rect", ""),
    ("b b30", body("b", 0, 30), 1, "rect", ""),
    ("t t56", body("t", 56), 1, "rect", ""),
    ("chevron ctr t56", body("ctr", 56), 1, "chevron", ""),
    ("homePlate ctr t56", body("ctr", 56), 1, "homePlate", ""),
    ("ellipse ctr t30", body("ctr", 30), 1, "ellipse", ""),
    ("anchorCtr ctr t56 l40", body("ctr", 56, left=40, extra=' anchorCtr="1"'), 1, "rect", ""),
    ("spAutoFit ctr t56", body("ctr", 56, fit="<a:spAutoFit/>"), 1, "rect", ""),
    ("ctr t30 b10, 2 rows", body("ctr", 30, 10), 2, "rect", ""),
    ("2 columns ctr t30", body("ctr", 30, extra=' numCol="2" spcCol="0"'), 3, "rect", ""),
    ("just t56", body("just", 56), 1, "rect", ""),
]
PAST = [
    ("ctr t56, 3 rows", body("ctr", 56), 3, "rect", ""),
    ("b t56, 3 rows", body("b", 56), 3, "rect", ""),
    ("t t56, 3 rows", body("t", 56), 3, "rect", ""),
    ("ctr b56, 3 rows", body("ctr", 0, 56), 3, "rect", ""),
    ("ctr t56, 6 rows", body("ctr", 56), 6, "rect", ""),
    ("ctr t70 b50", body("ctr", 70, 50), 1, "rect", ""),
    ("b t70 b50", body("b", 70, 50), 1, "rect", ""),
    ("t t70 b50", body("t", 70, 50), 1, "rect", ""),
    ("ctr t120", body("ctr", 120), 1, "rect", ""),
    ("b t120", body("b", 120), 1, "rect", ""),
    ("ctr t30 b90", body("ctr", 30, 90), 1, "rect", ""),
    ("ctr b120", body("ctr", 0, 120), 1, "rect", ""),
]
TURNED = [
    ("vert ctr l56", body("ctr", left=56, extra=' vert="vert"'), 1, "rect", ""),
    ("vert ctr r56", body("ctr", r=56, extra=' vert="vert"'), 1, "rect", ""),
    ("vert270 ctr l56", body("ctr", left=56, extra=' vert="vert270"'), 1, "rect", ""),
    ("eaVert ctr l56", body("ctr", left=56, extra=' vert="eaVert"'), 1, "rect", ""),
    ("vert ctr l56, 3 rows", body("ctr", left=56, extra=' vert="vert"'), 3, "rect", ""),
    ("vert b l30", body("b", left=30, extra=' vert="vert"'), 1, "rect", ""),
    ("flipV ctr t56", body("ctr", 56), 1, "rect", ' flipV="1"'),
    ("rot 90 ctr t56", body("ctr", 56), 1, "rect", ' rot="5400000"'),
]
#: A row of cells 110 x 120 pt: (anchor, marT, marB).
CELLS = [("ctr", 56, 0), ("ctr", 0, 56), ("b", 56, 0), ("b", 0, 30), ("t", 56, 0), ("ctr", 0, 0)]
FACES = ["Calibri", "Candara", "Constantia", "Cambria", "Gabriola", "Corbel"]
WORDS = "titan tti fine flow office waffle"


def shapes(cases) -> str:
    out = []
    for k, (name, body_pr, count, preset, turn) in enumerate(cases):
        shape = tp.box(k + 2, name, 12 + 116 * (k % 6), 30 + 165 * (k // 6), 100, 100, body_pr, rows(count))
        out.append(shape.replace('prst="rect"', f'prst="{preset}"').replace("<a:xfrm>", f"<a:xfrm{turn}>"))
    return "".join(out)


def group() -> str:
    """A 50 x 50 pt shape of 10 pt text, tIns 28, in a group drawn at twice its size."""
    child = tp.box(41, "in a group ctr t28", 0, 0, 50, 50, body("ctr", 28), rows(1, 10))
    return ('<p:grpSp><p:nvGrpSpPr><p:cNvPr id="40" name="in a group ctr t28"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>'
            f'<p:grpSpPr><a:xfrm><a:off x="{400 * EMU}" y="{195 * EMU}"/><a:ext cx="{100 * EMU}" cy="{100 * EMU}"/>'
            f'<a:chOff x="0" y="0"/><a:chExt cx="{50 * EMU}" cy="{50 * EMU}"/></a:xfrm></p:grpSpPr>{child}</p:grpSp>')


def table() -> str:
    cells = "".join(f'<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>{rows(1)}</a:txBody><a:tcPr marL="0" marR="0" '
                    f'marT="{t * EMU}" marB="{b * EMU}" anchor="{anchor}"/></a:tc>' for anchor, t, b in CELLS)
    return ('<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="50" name="table"/><p:cNvGraphicFramePr/><p:nvPr/>'
            f'</p:nvGraphicFramePr><p:xfrm><a:off x="{12 * EMU}" y="{360 * EMU}"/>'
            f'<a:ext cx="{660 * EMU}" cy="{120 * EMU}"/></p:xfrm><a:graphic>'
            '<a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/><a:tblGrid>'
            + f'<a:gridCol w="{110 * EMU}"/>' * len(CELLS)
            + f'</a:tblGrid><a:tr h="{120 * EMU}">{cells}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>')


def ligatures() -> str:
    line = tp.para(WORDS, 32)
    out = [tp.box(k + 2, face, 20, 10 + 60 * k, 680, 50, body("t"), line.replace("Calibri", face))
           for k, face in enumerate(FACES)]
    arabic = tp.para("\u0644\u0627 \u0633\u0644\u0627\u0645", 32, lang="ar-SA")
    out.append(tp.box(20, "Arabic", 20, 380, 300, 50, body("t"),
                      arabic.replace('<a:latin typeface="Calibri"/>', '<a:latin typeface="Arial"/>')))
    return "".join(out)


def answered(ppt, name: str, data: bytes) -> list[dict]:
    done = ppt.run_script(tp.DUMP, data, name=name, tag="model", suffix=".txt")
    if not done:
        raise SystemExit(f"{name}: {done.outcome}: {done.detail}")
    return tp.model(done.path.read_text())


def seen(case, shape: dict) -> dict:
    name, body_pr, count, preset, turn = case
    return {"name": name, "body": body_pr, "rows": count, "preset": preset, "xfrm": turn.strip(),
            "text": [round(shape["text_left"] - shape["left"], 2), round(shape["text_top"] - shape["top"], 2),
                     round(shape["text_width"], 2), round(shape["text_height"], 2)]}


def write(name: str, record: dict) -> None:
    (OBSERVATIONS / name).write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")


def main() -> int:
    version = plistlib.loads(APP.read_bytes()).get("CFBundleShortVersionString")
    head = {"powerpoint": version, "date": date.today().isoformat()}
    made = "Regenerate with crates/ooxml-oracle/powerpoint/probes/anchor_insets_probe.py."
    with oracle.session() as ppt:
        ppt.launch("en_US", "en-US")
        found = []
        for name, cases in (("within", WITHIN), ("past", PAST), ("turned", TURNED)):
            more = group() + table() if name == "turned" else ""
            data = tp.deck(tp.slide(shapes(cases) + more))
            read = answered(ppt, f"anchor-insets-{name}", data)
            found += [seen(case, shape) for case, shape in zip(cases, read)]
        grouped = read[len(TURNED)]
        pdf = ppt.export_pdf(data, name="anchor-insets-turned")
        shows = tp.shows(pdf.path.read_bytes())[-len(CELLS):]
        write("text-anchor-insets.json", {
            "_about": "Text anchored within insets. 'shapes': 100 x 100 pt, 18 pt Calibri rows; 'text': the object "
                      "model's text bounds from the shape's top left, points (left, top, width, height), as shown "
                      "(a turned shape's in the slide's directions). 'group': 50 x 50 pt, tIns 28, 10 pt, drawn at "
                      "twice its size. 'cells': 120 pt high; 'baseline' from the cell's top, points, from the PDF. " + made,
            **head, "shapes": found, "group": round(grouped["text_top"] - grouped["top"], 2),
            "cells": [{"anchor": a, "top": t, "bottom": b, "baseline": round(s["y"] - 360, 2)}
                      for (a, t, b), s in zip(CELLS, shows)]})
        data = tp.deck(tp.slide(ligatures()))
        read = answered(ppt, "ligatures", data)
        pdf = ppt.export_pdf(data, name="ligatures")
        shot = ppt.capture_window(tp.SHOW, data, name="ligatures")
        write("text-ligatures.json", {
            "_about": "One 32 pt line in faces with ti, tti, fi, fl, ffi or ffl ligatures. 'width': the object model's, "
                      "points. Looked at magnified, in the PDF and in the window: every Latin letter is drawn apart, "
                      "in each face; the Arabic lam-alef is one form. " + made,
            **head, "words": WORDS, "faces": {s["name"]: {"width": round(s["lines"][0]["width"], 2)} for s in read},
            "pdf_faces": tp.faces(pdf.path.read_bytes())})
        print(pdf.path, shot.path if shot else shot.detail)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
