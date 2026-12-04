#!/usr/bin/env python3
"""What PowerPoint shows for text 0.3.10 lays out from what the file stores (Phase 4 R2, slide
text layout; lane ph4-r2): autofit whose stored scales are stale or missing (P1), a shape that
grows to its text with a stale extent (P2), the gap between columns (P3), vertical text (P4) and
autonumbering schemes with a start (P5), and the line pitch of a face the Mac does not have (P6).

Made-up decks from the frozen ``sample.pptx`` (``frozen/pptx2svg/decks/vrt``): its slide 1 on its
layout 2 replaced by text boxes (not placeholders: no inherited body properties) at known frames,
Calibri 18 pt, each case a deck of its own. PowerPoint opens each (``oracle.py``, its lock, the
deck staged in ~). Three readings:

- ``model``: the object model's answer per shape: its frame, its text frame's auto size, the
  first character's size, the text range's bounds, and each line's bounds, size and text
  (points);
- ``pdf``: PowerPoint's PDF export, each text show of the first page: the size it is set at
  (``Tf`` times the text matrix's scale) and its origin, points from the page's top left --
  geometry, read only where the screen agrees -- and the page's text as pdfium extracts it (a
  bullet's number is in it, not in the object model's text);
- ``screen`` (``--capture``): the document window captured at 100 % zoom, normal view, and the
  rows and columns of ink inside each shape's frame (device pixels at pointPixelScale 2).

    python crates/ooxml-oracle/powerpoint/probes/text_probe.py [--capture] [CASE ...]

writes crates/ooxml-oracle/powerpoint/observations/text-<case>.json.
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
import zlib
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
from placeholder_probe import APP, NS, OBSERVATIONS, SAMPLE, SLIDE1_RELS, tree  # noqa: E402

EMU = 12700


def box(shape_id: int, name: str, x: float, y: float, w: float, h: float, body_pr: str, paragraphs: str) -> str:
    """A text box (no placeholder) at ``(x, y, w, h)`` points."""
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{shape_id}" name="{name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>'
            f'<p:spPr><a:xfrm><a:off x="{round(x * EMU)}" y="{round(y * EMU)}"/>'
            f'<a:ext cx="{round(w * EMU)}" cy="{round(h * EMU)}"/></a:xfrm>'
            '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/>'
            '<a:ln w="3175"><a:solidFill><a:srgbClr val="BFBFBF"/></a:solidFill></a:ln></p:spPr>'
            f'<p:txBody>{body_pr}<a:lstStyle/>{paragraphs}</p:txBody></p:sp>')


def para(text: str, size: int = 18, ppr: str = "", lang: str = "en-US") -> str:
    font = '<a:latin typeface="Calibri"/><a:ea typeface="Yu Gothic"/>'
    return (f'<a:p>{ppr}<a:r><a:rPr lang="{lang}" sz="{size * 100}" dirty="0">{font}'
            f'<a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:rPr><a:t>{text}</a:t></a:r></a:p>')


def slide(shapes: str) -> str:
    return (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sld {NS}><p:cSld>{tree(shapes)}</p:cSld>"
            '<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>')


def deck(slide_xml: str, theme_font: str | None = None) -> bytes:
    """sample.pptx with its slide 1 (on layout 2) replaced, and its theme's major and minor latin
    fonts (Calibri) set to ``theme_font``."""
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            data = {"ppt/slides/slide1.xml": slide_xml.encode(),
                    "ppt/slides/_rels/slide1.xml.rels": SLIDE1_RELS.encode()}.get(item.filename, data)
            if theme_font and item.filename == "ppt/theme/theme1.xml":
                text, count = re.subn(r'(<a:(?:major|minor)Font><a:latin typeface=")Calibri"',
                                      rf'\g<1>{theme_font}"', data.decode())
                if count != 2:
                    raise SystemExit("theme1.xml: the major and minor latin fonts not found")
                data = text.encode()
            dst.writestr(item, data)
    return out.getvalue()


#: Cases whose deck's theme fonts are another face than sample.pptx's Calibri.
THEME_FONTS = {"pitch-arial-theme": "Arial"}


LINES8 = "".join(para(f"Line {n} of the autofit probe") for n in range(1, 9))
ONE = para("One short line")


def body(attrs: str = "", fit: str = "") -> str:
    return f'<a:bodyPr wrap="square" {attrs}>{fit}</a:bodyPr>'


#: ECMA-376 ST_TextAutonumberScheme, every value.
SCHEMES = ("alphaLcParenBoth alphaUcParenBoth alphaLcParenR alphaUcParenR alphaLcPeriod alphaUcPeriod "
           "arabicParenBoth arabicParenR arabicPeriod arabicPlain romanLcParenBoth romanUcParenBoth romanLcParenR "
           "romanUcParenR romanLcPeriod romanUcPeriod circleNumDbPlain circleNumWdBlackPlain circleNumWdWhitePlain "
           "arabicDbPeriod arabicDbPlain ea1ChsPeriod ea1ChsPlain ea1ChtPeriod ea1ChtPlain ea1JpnChsDbPeriod "
           "ea1JpnKorPlain ea1JpnKorPeriod arabic1Minus arabic2Minus hebrew2Minus thaiAlphaPeriod thaiAlphaParenR "
           "thaiAlphaParenBoth thaiNumPeriod thaiNumParenR thaiNumParenBoth hindiAlphaPeriod hindiNumPeriod "
           "hindiNumParenR hindiAlpha1Period").split()


def numbered(text: str, scheme: str | None, start: int | None = None, level: int = 0, size: int = 8) -> str:
    """A paragraph numbered in ``scheme`` (``None``: ``a:buNone``) from ``start`` at ``level``."""
    at = f' startAt="{start}"' if start is not None else ""
    bullet = "<a:buNone/>" if scheme is None else f'<a:buAutoNum type="{scheme}"{at}/>'
    indent = 228600 * (level + 1)
    return para(text, size, f'<a:pPr marL="{indent}" lvl="{level}" indent="-228600">{bullet}</a:pPr>')


#: name -> (what is staged, the slide's shapes)
CASES = {
    "autofit": (
        "P1. Four boxes 240 x 120 pt at x 40 / 360, y 40 / 290: A eight 18 pt lines, <a:normAutofit/> (no stored "
        "scale, overfull); B the same with fontScale=62500 lnSpcReduction=20000 (a scale PowerPoint could have "
        "stored); C one short line with fontScale=50000 lnSpcReduction=20000 (stale: the box is underfull); D eight "
        "lines with noAutofit (the overflow, for reference).",
        box(2, "A norm none", 40, 40, 240, 120, body(fit="<a:normAutofit/>"), LINES8)
        + box(3, "B norm 62.5", 360, 40, 240, 120,
              body(fit='<a:normAutofit fontScale="62500" lnSpcReduction="20000"/>'), LINES8)
        + box(4, "C norm stale", 40, 290, 240, 120,
              body(fit='<a:normAutofit fontScale="50000" lnSpcReduction="20000"/>'), ONE)
        + box(5, "D none", 360, 290, 240, 120, body(fit="<a:noAutofit/>"), LINES8),
    ),
    "autofit-sizes": (
        "P1, the scaled size's rounding. Twelve boxes 200 x 36 pt in three columns (x 20, 250, 480; y 20 + 42 k), "
        "each one line 'Scaled text' at a size and a stored normAutofit fontScale, lnSpcReduction=10000: sizes 18, "
        "24, 13 and 40 pt by scales 92500, 77500, 55000 (the products 16.65, 13.95, 9.9; 22.2, 18.6, 13.2; 12.025, "
        "10.075, 7.15; 37, 31, 22).",
        "".join(box(2 + i, f"{size} x {scale}", 20 + 230 * (i % 3), 20 + 42 * (i // 3), 200, 36,
                    body(fit=f'<a:normAutofit fontScale="{scale}" lnSpcReduction="10000"/>'),
                    para("Scaled text", size))
                for i, (size, scale) in enumerate(
                    (size, scale) for size in (18, 24, 13, 40) for scale in (92500, 77500, 55000))),
    ),
    "autofit-ties": (
        "P1, the scaled size's rounding at a half point. Six boxes 200 x 36 pt as autofit-sizes: 18 pt by 75000 "
        "(13.5), 30 by 85000 (25.5), 22 by 25000 (5.5), 9 by 50000 (4.5), 21 by 50000 (10.5), 11 by 50000 (5.5).",
        "".join(box(2 + i, f"{size} x {scale}", 20 + 230 * (i % 3), 20 + 42 * (i // 3), 200, 36,
                    body(fit=f'<a:normAutofit fontScale="{scale}" lnSpcReduction="10000"/>'),
                    para("Scaled text", size))
                for i, (size, scale) in enumerate([(18, 75000), (30, 85000), (22, 25000), (9, 50000), (21, 50000),
                                                   (11, 50000)])),
    ),
    "autonum-all": (
        "P5, every ECMA-376 autonumber scheme: three boxes 230 x 500 pt (x 5, 245, 485, y 20), 8 pt, noAutofit, "
        "each scheme three paragraphs from startAt 8 ('<scheme> 8', 9, 10), the schemes in the standard's order, "
        "fourteen to a box.",
        "".join(box(2 + b, f"schemes {b}", 5 + 240 * b, 20, 230, 500, body(fit="<a:noAutofit/>"),
                    "".join(numbered(f"{scheme} {n}", scheme, 8) for scheme in SCHEMES[14 * b:14 * b + 14]
                            for n in (8, 9, 10)))
                for b in range(3)),
    ),
    "autonum-counting": (
        "P5, how numbers count. One box 640 x 480 pt, 12 pt, noAutofit, arabicPeriod at level 0 unless said: 'A1' "
        "'A2', then alphaLcPeriod 'B1', then arabicPeriod 'A3?' 'A4?' (resumed or restarted after another "
        "scheme); a buNone paragraph 'plain', then 'A5?'; an empty numbered paragraph, then 'A6?'; 'L1-1' 'L1-2' at "
        "level 1, then 'A7?' at level 0; 'S5-1' 'S5-2' with startAt 5; 'A8?' with no startAt again.",
        box(2, "counting", 40, 30, 640, 480, body(fit="<a:noAutofit/>"),
            numbered("A1", "arabicPeriod", size=12) + numbered("A2", "arabicPeriod", size=12)
            + numbered("B1", "alphaLcPeriod", size=12)
            + numbered("A3?", "arabicPeriod", size=12) + numbered("A4?", "arabicPeriod", size=12)
            + numbered("plain", None, size=12) + numbered("A5?", "arabicPeriod", size=12)
            + '<a:p><a:pPr marL="228600" indent="-228600"><a:buAutoNum type="arabicPeriod"/></a:pPr>'
              '<a:endParaRPr lang="en-US" sz="1200"/></a:p>'
            + numbered("A6?", "arabicPeriod", size=12)
            + numbered("L1-1", "arabicPeriod", level=1, size=12) + numbered("L1-2", "arabicPeriod", level=1, size=12)
            + numbered("A7?", "arabicPeriod", size=12)
            + numbered("S5-1", "arabicPeriod", 5, size=12) + numbered("S5-2", "arabicPeriod", 5, size=12)
            + numbered("A8?", "arabicPeriod", size=12)),
    ),
    "autonum-counting-deeper": (
        "P5, counting across levels and other bullets. One box 640 x 480 pt, 12 pt, noAutofit, arabicPeriod: 'M1' at "
        "level 0, 'D1' 'D2' at level 1, 'M2' at level 0, 'D3?' at level 1 (resumed or restarted after its parent); "
        "'C1' at level 0, a character bullet paragraph 'dot' at level 0, 'C2?'; 'E1' at level 0, a character "
        "bullet paragraph at level 1, 'E2?' at level 0; 'G1' 'G2', a level 1 buNone paragraph 'deep plain', 'G3?'; "
        "and circleNumDbPlain from 18 for five paragraphs.",
        box(2, "deeper", 40, 30, 640, 480, body(fit="<a:noAutofit/>"),
            numbered("M1", "arabicPeriod", size=12) + numbered("D1", "arabicPeriod", level=1, size=12)
            + numbered("D2", "arabicPeriod", level=1, size=12) + numbered("M2", "arabicPeriod", size=12)
            + numbered("D3?", "arabicPeriod", level=1, size=12)
            + numbered("C1", "alphaUcPeriod", size=12)
            + para("dot", 12, '<a:pPr marL="228600" indent="-228600"><a:buChar char="&#8226;"/></a:pPr>')
            + numbered("C2?", "alphaUcPeriod", size=12)
            + numbered("E1", "romanUcPeriod", size=12)
            + para("deep dot", 12, '<a:pPr marL="457200" lvl="1" indent="-228600"><a:buChar char="&#8226;"/></a:pPr>')
            + numbered("E2?", "romanUcPeriod", size=12)
            + numbered("G1", "alphaLcParenR", size=12) + numbered("G2", "alphaLcParenR", size=12)
            + numbered("deep plain", None, level=1, size=12) + numbered("G3?", "alphaLcParenR", size=12)
            + "".join(numbered(f"circle {n}", "circleNumDbPlain", 18, size=12) for n in range(18, 23))),
    ),
    "spautofit": (
        "P2. Two boxes with <a:spAutoFit/> and a stale extent: A 240 x 40 pt holding eight 18 pt lines, B 240 x 300 "
        "pt holding one; at x 40 and 360, y 40.",
        box(2, "A grow", 40, 40, 240, 40, body(fit="<a:spAutoFit/>"), LINES8)
        + box(3, "B shrink", 360, 40, 240, 300, body(fit="<a:spAutoFit/>"), ONE),
    ),
    "columns": (
        "P3. Four boxes 300 x 110 pt, twelve short 18 pt paragraphs ('Item 1'...), noAutofit: A numCol=2 spcCol=0, B "
        "numCol=2 spcCol=457200 (0.5 in), C numCol=2 spcCol=914400 (1 in), D numCol=3 spcCol=457200; at x 30 / 380, "
        "y 30 / 280.",
        "".join(box(2 + i, name, x, y, 300, 110, body(attrs, "<a:noAutofit/>"),
                    "".join(para(f"Item {n}") for n in range(1, 13)))
                for i, (name, x, y, attrs) in enumerate([
                    ("A 2 col 0", 30, 30, 'numCol="2" spcCol="0"'),
                    ("B 2 col 0.5in", 380, 30, 'numCol="2" spcCol="457200"'),
                    ("C 2 col 1in", 30, 280, 'numCol="2" spcCol="914400"'),
                    ("D 3 col 0.5in", 380, 280, 'numCol="3" spcCol="457200"')])),
    ),
    "columns-overflow": (
        "P3, which column overflowing text goes to. Six boxes 220 x 110 pt (four 18 pt lines fit a column), "
        "numCol=2 spcCol=0, noAutofit, holding 6, 7, 9 and 10 short paragraphs, and two with numCol=3 holding 13 "
        "and 14; in three columns (x 20, 250, 480), rows y 20 and 280.",
        "".join(box(2 + i, f"{cols} col {n} items", 20 + 230 * (i % 3), 20 + 260 * (i // 3), 220, 110,
                    body(f'numCol="{cols}" spcCol="0"', "<a:noAutofit/>"),
                    "".join(para(f"Item {k}") for k in range(1, n + 1)))
                for i, (cols, n) in enumerate([(2, 6), (2, 7), (2, 9), (2, 10), (3, 13), (3, 14)])),
    ),
    "columns-overflow-mixed": (
        "P3, the balance at other capacities and with paragraphs that wrap. Six boxes 220 pt wide, spcCol=0, "
        "noAutofit, 18 pt (columns about 103 pt wide): A 80 pt high (three lines a column), 2 columns, paragraphs of "
        "1, 3, 2 and 1 lines; B the same with 1, 3, 2, 1, 2 and 1; C 140 pt high (six lines), 2 columns, 15 lines "
        "in paragraphs of 1-4; D 140 pt, 2 columns, 11 lines; E 80 pt, 3 columns, 11 lines; F 80 pt, 3 columns, "
        "7 lines. The lines counted per column from the object model.",
        "".join(box(2 + i, name, 20 + 230 * (i % 3), 20 + 260 * (i // 3), 220, h,
                    body('numCol="%d" spcCol="0"' % cols, "<a:noAutofit/>"),
                    "".join(para(" ".join(["word"] * (2 * n - 1)) if n > 1 else f"P{k}") for k, n in enumerate(ps)))
                for i, (name, h, cols, ps) in enumerate([
                    ("A cap3 2col 1-3-2-1", 80, 2, [1, 3, 2, 1]),
                    ("B cap3 2col 1-3-2-1-2-1", 80, 2, [1, 3, 2, 1, 2, 1]),
                    ("C cap6 2col 15", 140, 2, [1, 4, 2, 3, 1, 4]),
                    ("D cap6 2col 11", 140, 2, [2, 3, 1, 4, 1]),
                    ("E cap3 3col 11", 80, 3, [1, 4, 2, 3, 1]),
                    ("F cap3 3col 7", 80, 3, [2, 1, 3, 1])])),
    ),
    "vertical": (
        "P4. Four boxes 120 x 300 pt holding 'Latin text 日本語のテキスト' twice as two paragraphs, noAutofit: A vert, "
        "B vert270, C eaVert, D wordArtVert; at x 30, 200, 370, 540, y 60.",
        "".join(box(2 + i, f"{chr(65 + i)} {vert}", 30 + 170 * i, 60, 120, 300,
                    body(f'vert="{vert}"', "<a:noAutofit/>"),
                    para("Latin text 日本語のテキスト", lang="ja-JP") + para("Second 第二段落", lang="ja-JP"))
                for i, vert in enumerate(["vert", "vert270", "eaVert", "wordArtVert"])),
    ),
    "wordartvert": (
        "P4, wordArtVert stacked. Eight boxes 80 x 300 pt (x 10 + 88 k, y 40), noAutofit, wordArtVert: A 'AAAA' 18 "
        "pt Calibri; B 'iiii' 18 pt; C 'WWWW' 36 pt; D '日日日日' 18 pt (ea Yu Gothic); E 'AB CD EF GH IJ KL MN' 18 "
        "pt (wraps); F two paragraphs 'Ab' and 'Cd'; G 'AAAA' 18 pt Arial; H 'A日A日' 18 pt.",
        "".join(box(2 + k, name, 10 + 88 * k, 40, 80, 300, body('vert="wordArtVert"', "<a:noAutofit/>"), paras)
                for k, (name, paras) in enumerate([
                    ("A AAAA", para("AAAA")), ("B iiii", para("iiii")), ("C WWWW 36", para("WWWW", 36)),
                    ("D CJK", para("日日日日", lang="ja-JP")), ("E wraps", para("AB CD EF GH IJ KL MN")),
                    ("F two", para("Ab") + para("Cd")),
                    ("G Arial", para("AAAA").replace('typeface="Calibri"', 'typeface="Arial"')),
                    ("H mixed", para("A日A日", lang="ja-JP"))])),
    ),
    "wordartvert-anchors": (
        "P4 probe 2, wordArtVert stacked, anchored. Seven boxes 80 x 300 pt (x 10 + 88 k, y 40), noAutofit, "
        "wordArtVert, 18 pt: A 'AAAA' anchor t; B 'AAAA' ctr; C 'AAAA' b; D two paragraphs 'AA' and 'BB' t; E the "
        "same ctr; F the same b; G 'AAAA' ctr with anchorCtr.",
        "".join(box(2 + k, name, 10 + 88 * k, 40, 80, 300,
                    body(f'vert="wordArtVert" anchor="{anchor}"{extra}', "<a:noAutofit/>"), paras)
                for k, (name, anchor, extra, paras) in enumerate([
                    ("A t", "t", "", para("AAAA")), ("B ctr", "ctr", "", para("AAAA")),
                    ("C b", "b", "", para("AAAA")), ("D two t", "t", "", para("AA") + para("BB")),
                    ("E two ctr", "ctr", "", para("AA") + para("BB")), ("F two b", "b", "", para("AA") + para("BB")),
                    ("G ctr anchorCtr", "ctr", ' anchorCtr="1"', para("AAAA"))])),
    ),
    "anchorctr-horizontal": (
        "anchorCtr on horizontal text. Eight boxes 200 x 200 pt (x 20 + 235 k, y 40 / 290), noAutofit, 18 pt, "
        "two left-aligned paragraphs 'Short' and 'A longer line' unless said: A anchor t; B t anchorCtr; C ctr "
        "anchorCtr; D b anchorCtr; E t anchorCtr wrap none; F t anchorCtr, both paragraphs centred; G t anchorCtr, "
        "one paragraph long enough to wrap; H t anchorCtr vert.",
        "".join(box(2 + k, name, 20 + 235 * (k % 4), 40 + 250 * (k // 4), 200, 200,
                    f'<a:bodyPr wrap="{wrap}" anchor="{anchor}"{extra}><a:noAutofit/></a:bodyPr>', paras)
                for k, (name, anchor, wrap, extra, paras) in enumerate([
                    ("A t", "t", "square", "", para("Short") + para("A longer line")),
                    ("B t anchorCtr", "t", "square", ' anchorCtr="1"', para("Short") + para("A longer line")),
                    ("C ctr anchorCtr", "ctr", "square", ' anchorCtr="1"', para("Short") + para("A longer line")),
                    ("D b anchorCtr", "b", "square", ' anchorCtr="1"', para("Short") + para("A longer line")),
                    ("E none anchorCtr", "t", "none", ' anchorCtr="1"', para("Short") + para("A longer line")),
                    ("F centred anchorCtr", "t", "square", ' anchorCtr="1"',
                     para("Short", ppr='<a:pPr algn="ctr"/>') + para("A longer line", ppr='<a:pPr algn="ctr"/>')),
                    ("G wraps anchorCtr", "t", "square", ' anchorCtr="1"',
                     para("A paragraph long enough to wrap over several lines in the box")),
                    ("H vert anchorCtr", "t", "square", ' anchorCtr="1" vert="vert"',
                     para("Short") + para("A longer line"))])),
    ),
    "pitch": (
        "P6, the line pitch of a face by whether the Mac has it. Six boxes 210 x 230 pt (x 20 + 230 k, y 40 / "
        "300), noAutofit, three 28 pt paragraphs 'Pitch line N' (no spacing) in: A Inter (not installed), B Inter "
        "SemiBold (not installed), C Calibri, D Arial, E 'Nosuchface Probe' (no such family anywhere), F Inter at 28 "
        "pt with 100 % line spacing stated. The pitch is the step between the lines' tops.",
        "".join(box(2 + k, name, 20 + 230 * (k % 3), 40 + 260 * (k // 3), 210, 230, body(fit="<a:noAutofit/>"),
                    "".join(para(f"Pitch line {n}", 28, ppr).replace('typeface="Calibri"', f'typeface="{face}"')
                            for n in range(1, 4)))
                for k, (name, face, ppr) in enumerate([
                    ("A Inter", "Inter", ""), ("B Inter SemiBold", "Inter SemiBold", ""),
                    ("C Calibri", "Calibri", ""), ("D Arial", "Arial", ""),
                    ("E Nosuchface", "Nosuchface Probe", ""),
                    ("F Inter 100%", "Inter", '<a:pPr><a:lnSpc><a:spcPct val="100000"/></a:lnSpc></a:pPr>')])),
    ),
    "pitch-arial-theme": (
        "P6 again with the theme's major and minor latin fonts Arial (sample.pptx's are Calibri): which face "
        "stands in for a missing one, the theme's or Calibri.",
        None,
    ),
    "autonum": (
        "P5. One box 640 x 460 pt, noAutofit, ten groups of three 14 pt paragraphs, each group numbered by one "
        "scheme with a start: alphaLcParenR 3, alphaUcPeriod 25, romanUcPeriod 4, romanLcParenBoth 9, arabicParenR "
        "7, arabicParenBoth 1, arabicPlain 98, circleNumDbPlain 19, alphaLcPeriod 26, romanUcParenR 3999.",
        box(2, "numbers", 40, 40, 640, 460, body(fit="<a:noAutofit/>"), "".join(
            para(f"{scheme} from {start}, item {k}", 14,
                 f'<a:pPr marL="457200" indent="-457200"><a:buFont typeface="+mj-lt"/>'
                 f'<a:buAutoNum type="{scheme}" startAt="{start}"/></a:pPr>')
            for scheme, start in [("alphaLcParenR", 3), ("alphaUcPeriod", 25), ("romanUcPeriod", 4),
                                  ("romanLcParenBoth", 9), ("arabicParenR", 7), ("arabicParenBoth", 1),
                                  ("arabicPlain", 98), ("circleNumDbPlain", 19), ("alphaLcPeriod", 26),
                                  ("romanUcParenR", 3999)]
            for k in range(1, 4))),
    ),
}

#: Each shape of slide 1: name, frame, auto size, first character's size, the text range's bounds
#: and, per line, its bounds, size and text (points; a value PowerPoint will not give is "-").
DUMP = r'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set report to ""
  set inFile to POSIX file inputPath
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      activate
      open inFile
      set opened to missing value
      repeat with i from 1 to count of presentations
        if (full name of presentation i as text) is inputPath then set opened to presentation i
      end repeat
      if opened is missing value then error "no presentation matched " & inputPath
      set s to slide 1 of opened
      repeat with i from 1 to count of shapes of s
        set sh to shape i of s
        set report to report & "shape" & tab & (name of sh) & tab & (left position of sh) & tab & (top of sh) & tab & (width of sh) & tab & (height of sh)
        set tf to text frame of sh
        try
          set report to report & tab & (auto size of tf as text)
        on error
          set report to report & tab & "-"
        end try
        set tr to text range of tf
        try
          set report to report & tab & (font size of font of character 1 of tr)
        on error
          set report to report & tab & "-"
        end try
        try
          set report to report & tab & (left bounds of tr) & tab & (top bounds of tr) & tab & (bounds width of tr) & tab & (bounds height of tr)
        on error
          set report to report & tab & "-" & tab & "-" & tab & "-" & tab & "-"
        end try
        set report to report & linefeed
        try
          repeat with k from 1 to count of lines of tr
            set p to line k of tr
            set report to report & "line" & tab & k & tab & (left bounds of p) & tab & (top bounds of p) & tab & (bounds width of p) & tab & (bounds height of p) & tab & (font size of font of p) & tab & (content of p) & linefeed
          end repeat
        end try
      end repeat
      close opened saving no
    end tell
  end timeout
  do shell script "printf %s " & quoted form of report & " > " & quoted form of outputPath
end run
'''

#: Opens the deck in normal view at a fixed window and 100 % zoom, slide 1; answers the window's
#: bounds in points.
SHOW = r'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set inFile to POSIX file inputPath
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      activate
      open inFile
      set opened to missing value
      repeat with i from 1 to count of presentations
        if (full name of presentation i as text) is inputPath then set opened to presentation i
      end repeat
      set w to document window 1 of opened
      set view type of w to normal view
      set left position of w to 40
      set top of w to 60
      set width of w to 1100
      set height of w to 760
      set zoom of view of w to 100
      go to slide (view of w) number 1
    end tell
  end timeout
  delay 4
  tell application "Microsoft PowerPoint"
    set w to document window 1 of opened
    set report to "" & ((left position of w) as integer) & "|" & ((top of w) as integer) & "|" & ((width of w) as integer) & "|" & ((height of w) as integer)
  end tell
  do shell script "printf %s " & quoted form of report & " > " & quoted form of outputPath
end run
'''


def number(text: str):
    try:
        return float(text.replace(",", "."))
    except ValueError:
        return text


def model(text: str) -> list[dict]:
    shapes: list[dict] = []
    for row in text.splitlines():
        cells = row.split("\t")
        if cells[0] == "shape":
            keys = ("name", "left", "top", "width", "height", "auto_size", "size", "text_left", "text_top",
                    "text_width", "text_height")
            shapes.append({k: number(v) if k != "name" else v for k, v in zip(keys, cells[1:])} | {"lines": []})
        elif cells[0] == "line" and shapes:
            keys = ("index", "left", "top", "width", "height", "size")
            line = {k: number(v) for k, v in zip(keys, cells[1:7])}
            line["text"] = "\t".join(cells[7:]).rstrip("\r")
            shapes[-1]["lines"].append(line)
    return shapes


def shows(pdf: bytes, height: float = 540.0) -> list[dict]:
    """Each text show of the PDF's first page: the size it is set at (``Tf`` times the text matrix's
    vertical scale, under the page's ``cm``) and its origin from the top left, points."""
    found = []
    for match in re.finditer(rb"stream\r?\n(.*?)\r?\nendstream", pdf, re.S):
        try:
            text = zlib.decompress(match.group(1)).decode("latin-1")
        except zlib.error:
            continue
        if found:
            break  # the first page's
        size, matrix, cm = None, (1.0, 0.0, 0.0, 1.0, 0.0, 0.0), (1.0, 0.0, 0.0, 1.0, 0.0, 0.0)
        for token in re.finditer(
                r"(-?[\d.]+)\s+(-?[\d.]+)\s+(-?[\d.]+)\s+(-?[\d.]+)\s+(-?[\d.]+)\s+(-?[\d.]+)\s+(cm|Tm)\b"
                r"|/\S+\s+(-?[\d.]+)\s+Tf\b|(Tj|TJ)\b", text):
            if token.group(7) == "cm":
                cm = tuple(float(token.group(i)) for i in range(1, 7))
            elif token.group(7) == "Tm":
                matrix = tuple(float(token.group(i)) for i in range(1, 7))
            elif token.group(8) is not None:
                size = float(token.group(8))
            elif token.group(9) and size is not None:
                a, b, c, d, e, f = matrix
                scale = (c * c + d * d) ** 0.5 * (cm[2] ** 2 + cm[3] ** 2) ** 0.5
                x = cm[0] * e + cm[2] * f + cm[4]
                y = cm[1] * e + cm[3] * f + cm[5]
                found.append({"size": round(size * scale, 3), "x": round(x, 3), "y": round(height - y, 3)})
    return found


def faces(pdf: bytes) -> list[str]:
    """The fonts the PDF names (``/BaseFont``, subset tags dropped): which faces PowerPoint drew with."""
    return sorted({name.split(b"+", 1)[-1].decode("latin-1") for name in re.findall(rb"/BaseFont\s*/([^\s/<>\[\]]+)", pdf)})


def page_text(pdf: Path) -> list[str]:
    """The first page's text as pdfium extracts it, by line."""
    import pypdfium2

    document = pypdfium2.PdfDocument(str(pdf))
    try:
        return document[0].get_textpage().get_text_range().splitlines()
    finally:
        document.close()


def ink(png: Path, frames: list[dict]) -> list[dict]:
    """Per shape, the ink inside its frame on screen: its first and last dark rows and columns
    (device pixels, from the frame's top left) and the rows' runs, at 100 % zoom where a point is
    two device pixels. The slide's top left on screen is where the white slide pane starts, right
    of the thumbnails."""
    from PIL import Image

    image = Image.open(png).convert("L")
    pixels = image.load()
    width, height = image.size
    # the slide is the white area right of the thumbnails: its left edge on the window's middle
    # row, its top edge down that column
    middle = height * 3 // 5
    white = lambda x, y: all(pixels[x + k, y] >= 250 for k in range(0, 200, 10))  # noqa: E731
    left = next((x for x in range(width // 5, width - 200) if white(x, middle)), None)
    top = None if left is None else next((y for y in range(height // 8, middle) if white(left + 4, y)), None)
    origin = None if top is None else (left, top)
    out = []
    for frame in frames:
        if origin is None or not isinstance(frame.get("left"), float):
            out.append({"name": frame.get("name"), "ink": None})
            continue
        x0, y0 = origin[0] + round(frame["left"] * 2), origin[1] + round(frame["top"] * 2)
        x1, y1 = x0 + round(frame["width"] * 2), y0 + round(frame["height"] * 2)
        rows = [y for y in range(max(y0 + 3, 0), min(y1 - 3, height)) if any(
            pixels[x, y] < 128 for x in range(max(x0 + 3, 0), min(x1 - 3, width)))]
        cols = [x for x in range(max(x0 + 3, 0), min(x1 - 3, width)) if any(
            pixels[x, y] < 128 for y in range(max(y0 + 3, 0), min(y1 - 3, height)))]
        runs, start, last = [], None, None
        for y in rows:
            if start is None:
                start = last = y
            elif y == last + 1:
                last = y
            else:
                runs.append([start - y0, last - y0])
                start = last = y
        if start is not None:
            runs.append([start - y0, last - y0])
        out.append({"name": frame["name"], "rows": [rows[0] - y0, rows[-1] - y0] if rows else None,
                    "columns": [cols[0] - x0, cols[-1] - x0] if cols else None, "row_runs": runs})
    return out


def bands(png: Path) -> list[list[int]]:
    """The ink of the slide pane by text line, independent of where the slide sits in the window:
    each run of rows with dark pixels right of the thumbnails and above the notes, as
    ``[first row, last row, first column, last column]`` (device pixels)."""
    from PIL import Image

    image = Image.open(png).convert("L")
    pixels = image.load()
    width, height = image.size
    left, top, bottom = width * 6 // 25, height // 6, height * 22 // 25
    out: list[list[int]] = []
    for y in range(top, bottom):
        dark = [x for x in range(left, width - 10) if pixels[x, y] < 100]
        if not dark:
            continue
        if out and out[-1][1] == y - 1:
            out[-1][1] = y
            out[-1][2], out[-1][3] = min(out[-1][2], dark[0]), max(out[-1][3], dark[-1])
        else:
            out.append([y, y, dark[0], dark[-1]])
    return [b for b in out if b[1] - b[0] >= 10]


def main() -> int:
    version = APP.exists() and __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    OBSERVATIONS.mkdir(exist_ok=True)
    capture = "--capture" in sys.argv
    wanted = [a for a in sys.argv[1:] if not a.startswith("--")] or list(CASES)
    with oracle.session() as ppt:
        for name in wanted:
            staged, shapes = CASES[name]
            data = deck(slide(shapes if shapes is not None else CASES["pitch"][1]), THEME_FONTS.get(name))
            done = ppt.run_script(DUMP, data, name=f"text-{name}", tag="model", suffix=".txt")
            answered = model(done.path.read_text()) if done else f"{done.outcome}: {done.detail}"
            pdf = ppt.export_pdf(data, name=f"text-{name}")
            printed = shows(pdf.path.read_bytes()) if pdf else f"{pdf.outcome}: {pdf.detail}"
            text = page_text(pdf.path) if pdf else None
            fonts = faces(pdf.path.read_bytes()) if pdf else None
            record = {"_about": f"{name}: {staged} 'model': the object model's answer per shape (points; frame, "
                                "auto size, first character's size, text bounds, per line its bounds, size and text). "
                                "'pdf': each text show of PowerPoint's PDF export (size: Tf times the text matrix; "
                                "x, y: its origin from the page's top left, points); 'pdf_text': the page's text by line, as pdfium "
                                "extracts it; 'pdf_faces': the fonts the PDF names. 'screen' (--capture): ink "
                                "inside each frame at 100 % zoom, device pixels at 2 a point. Regenerate with "
                                "crates/ooxml-oracle/powerpoint/probes/text_probe.py.",
                      "powerpoint": version, "date": date.today().isoformat(), "model": answered, "pdf": printed,
                      "pdf_text": text, "pdf_faces": fonts}
            path = OBSERVATIONS / f"text-{name}.json"
            if capture:
                shot = ppt.capture_window(SHOW, data, name=f"text-{name}")
                frames = answered if isinstance(answered, list) else []
                record["screen"] = ink(shot.path, frames) if shot else f"{shot.outcome}: {shot.detail}"
                record["screen_png"] = shot.path.name if shot else None
            elif path.exists():
                kept = json.loads(path.read_text())
                for key in ("screen", "screen_png"):
                    if key in kept:
                        record[key] = kept[key]
            path.write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
            print(name, "model", json.dumps(answered, ensure_ascii=False)[:600])
            print(name, "pdf", json.dumps(printed, ensure_ascii=False)[:600])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
