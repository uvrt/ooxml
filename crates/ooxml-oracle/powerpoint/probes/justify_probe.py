#!/usr/bin/env python3
"""How PowerPoint justifies slide text (Phase 4, lane ph4-jt): ``a:pPr/@algn`` ``just``,
``justLow``, ``dist`` and ``thaiDist``, and ``a:bodyPr/@anchor`` ``just`` and ``dist``.

Made-up decks from the frozen ``sample.pptx`` (``text_probe.deck``), one per case. A case's slide
holds two text boxes with the same text, frame width and properties: ``L`` left-aligned (the
control: where each glyph stands unstretched) and ``T`` with the alignment under test, one above
the other. PowerPoint opens each deck (``oracle.py``, its lock, the deck staged in ~) and exports
it as PDF; pdfium gives each character's pen x and advance (its loose box). Per line of ``T``,
each character's shift from where it stands in ``L`` says where the extra width went: at spaces
only (``just``), between every pair of characters (``dist``), or nowhere (a last line). Lines are
read from the object model too (``text_probe.DUMP``). The ``anchor`` cases put three boxes of
two short paragraphs in a tall frame at ``anchor`` t, ``just`` and ``dist`` and read each line's
baseline. ``--capture`` adds the window at 100 % zoom (``text_probe.SHOW``) and the ink's rows
and columns per box, to check the PDF against the screen.

    python crates/ooxml-oracle/powerpoint/probes/justify_probe.py [--capture] [CASE ...]

writes crates/ooxml-oracle/powerpoint/observations/text-justify.json.
"""

from __future__ import annotations

import ctypes
import json
import re
import sys
from datetime import date
from pathlib import Path
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
import text_probe as tp  # noqa: E402

LATIN = ("Calibri", "Yu Gothic", "en-US")
JAPANESE = ("Yu Gothic", "Yu Gothic", "ja-JP")
THAI = ("Tahoma", "Yu Gothic", "th-TH")

PROSE = ("The quick brown fox jumps over the lazy dog while seven bold zebras keep running far "
         "away from the quiet village near the river.")
JA = "日本語の文章を両端揃えで配置すると行末がそろいます。これは二つ目の文で、さらに続きます。"
JA_LATIN = "日本語とEnglish wordsが混在する文章を両端揃えで配置するとどうなるでしょうか。"
TH = "ภาษาไทยเป็นภาษาที่ไม่มีการเว้นวรรคระหว่างคำ แต่เว้นวรรคระหว่างประโยค และยังมีอีกมาก"


def run(text: str, script=LATIN, size: float = 18, extra: str = "") -> str:
    latin, ea, lang = script
    cs = f'<a:cs typeface="{latin}"/>' if lang == "th-TH" else ""
    return (f'<a:r><a:rPr lang="{lang}" sz="{round(size * 100)}" dirty="0"{extra}>'
            f'<a:solidFill><a:srgbClr val="000000"/></a:solidFill>'
            f'<a:latin typeface="{latin}"/><a:ea typeface="{ea}"/>{cs}</a:rPr><a:t>{escape(text)}</a:t></a:r>')


BR = '<a:br><a:rPr lang="en-US" sz="1800" dirty="0"/></a:br>'


def p(content: str, ppr: str = "") -> str:
    """A paragraph of ``content`` (runs); ``ppr`` its pPr attributes and children, ``{algn}``
    standing for the alignment's attribute."""
    attrs, _, children = ppr.partition("|")
    return f'<a:p><a:pPr {{algn}} {attrs}>{children}</a:pPr>{content}</a:p>'


def body(fit: str = "<a:noAutofit/>", attrs: str = "") -> str:
    return f'<a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0" {attrs}>{fit}</a:bodyPr>'


#: name -> (description, alignment, frame width pt, frame height pt, bodyPr, paragraphs)
CASES: dict[str, tuple[str, str, float, float, str, str]] = {
    "just-plain": ("just: one paragraph of four lines, Calibri 18 pt.", "just", 300, 120, body(), p(run(PROSE))),
    "just-break": ("just: a line break (a:br) after 'jumps' on the first line, then the rest.", "just", 300, 140,
                   body(), p(run("The quick brown fox jumps") + BR + run(PROSE[26:]))),
    "just-two": ("just: two paragraphs, each three lines; the first ends mid-line.", "just", 300, 220, body(),
                 p(run(PROSE[:100])) + p(run(PROSE))),
    "just-one-line": ("just: a paragraph of one short line.", "just", 300, 40, body(), p(run("Short line here"))),
    "just-nospace": ("just: one long word broken across lines (no spaces), then a short word.", "just", 150, 140,
                     body(), p(run("Pneumonoultramicroscopicsilicovolcanoconiosisandmoreletters end"))),
    "just-tab": ("just: a tab after the first word ('Intro\\t...'), default tab stops.", "just", 300, 140, body(),
                 p(run("Intro\t" + PROSE))),
    "just-tab-second": ("just: a tab on the second line (after 'over the lazy dog').", "just", 300, 140, body(),
                        p(run(PROSE[:44] + "\t" + PROSE[44:]))),
    "just-bullet": ("just: a bullet (buChar, marL 27 pt, indent -27 pt), four lines.", "just", 300, 140, body(),
                    p(run(PROSE), 'marL="342900" indent="-342900"|<a:buFont typeface="Arial"/><a:buChar char="•"/>')),
    "just-indent": ("just: marL 36 pt, indent 18 pt (first line further in), no bullet.", "just", 300, 140, body(),
                    p(run(PROSE), 'marL="457200" indent="228600"|<a:buNone/>')),
    "just-sizes": ("just: runs at 12, 24 and 18 pt mixed.", "just", 300, 160, body(),
                   p(run("The quick brown fox ", size=12) + run("jumps over the lazy dog ", size=24)
                     + run(PROSE[44:], size=18))),
    "just-double": ("just: double spaces between some words, and a run boundary at a space.", "just", 300, 140,
                    body(), p(run("The quick  brown fox jumps  over the ") + run("lazy dog while seven  bold zebras "
                                                                             "keep running far away from it."))),
    "just-ea": ("just: Japanese without spaces (Yu Gothic 18 pt, ja-JP).", "just", 300, 140, body(), p(run(JA, JAPANESE))),
    "just-ea-latin": ("just: Japanese with English words.", "just", 300, 140, body(), p(run(JA_LATIN, JAPANESE))),
    "just-autofit": ("just: normAutofit fontScale 70 % lnSpcReduction 10 %.", "just", 300, 100,
                     body('<a:normAutofit fontScale="70000" lnSpcReduction="10000"/>'), p(run(PROSE + " " + PROSE))),
    "just-nowrap": ("just: wrap none, one line wider than nothing.", "just", 300, 40,
                    body().replace('wrap="square"', 'wrap="none"'), p(run("No wrap here"))),
    "just-anchorctr": ("just: anchorCtr=1 (the block centred across the box).", "just", 300, 140,
                       body(attrs='anchorCtr="1"'), p(run(PROSE))),
    "just-rtl": ("just: rtl=1 on the paragraph, Latin text.", "just", 300, 140, body(),
                 p(run(PROSE), 'rtl="1"|')),
    "dist-plain": ("dist: one paragraph of four lines.", "dist", 300, 120, body(), p(run(PROSE))),
    "dist-break": ("dist: a line break after 'jumps'.", "dist", 300, 140, body(),
                   p(run("The quick brown fox jumps") + BR + run(PROSE[26:]))),
    "dist-one-line": ("dist: a paragraph of one short line, 'Short line here'.", "dist", 300, 40, body(),
                      p(run("Short line here"))),
    "dist-one-word": ("dist: a paragraph of one word, 'Word'.", "dist", 300, 40, body(), p(run("Word"))),
    "dist-ea": ("dist: Japanese without spaces.", "dist", 300, 140, body(), p(run(JA, JAPANESE))),
    "dist-bullet": ("dist: a bullet (buChar, marL 27 pt, indent -27 pt).", "dist", 300, 140, body(),
                    p(run(PROSE), 'marL="342900" indent="-342900"|<a:buFont typeface="Arial"/><a:buChar char="•"/>')),
    "dist-tab": ("dist: a tab after the first word.", "dist", 300, 140, body(), p(run("Intro\t" + PROSE))),
    "justLow-plain": ("justLow: Latin, four lines.", "justLow", 300, 120, body(), p(run(PROSE))),
    "justLow-break": ("justLow: a line break after 'jumps'.", "justLow", 300, 140, body(),
                      p(run("The quick brown fox jumps") + BR + run(PROSE[26:]))),
    "thaiDist-plain": ("thaiDist: Latin, four lines.", "thaiDist", 300, 120, body(), p(run(PROSE))),
    "thaiDist-one-line": ("thaiDist: one short Latin line.", "thaiDist", 300, 40, body(), p(run("Short line here"))),
    "just-thai": ("just: Thai (Tahoma, th-TH), spaces between sentences only.", "just", 300, 140, body(),
                  p(run(TH, THAI))),
    "dist-thai": ("dist: Thai.", "dist", 300, 140, body(), p(run(TH, THAI))),
    "thaiDist-thai": ("thaiDist: Thai.", "thaiDist", 300, 140, body(), p(run(TH, THAI))),
    "justLow-ea": ("justLow: Japanese.", "justLow", 300, 140, body(), p(run(JA, JAPANESE))),
    "dist-cap-arial": ("dist: Arial 18 pt, a line break after 'jumps' (a line with more slack than its spaces "
                       "take).", "dist", 300, 140, body(),
                       p(run("The quick brown fox jumps", ("Arial", "Yu Gothic", "en-US")) + BR
                         + run(PROSE[26:], ("Arial", "Yu Gothic", "en-US")))),
    "dist-cap-times": ("dist: Times New Roman 18 pt, as dist-cap-arial.", "dist", 300, 140, body(),
                       p(run("The quick brown fox jumps", ("Times New Roman", "Yu Gothic", "en-US")) + BR
                         + run(PROSE[26:], ("Times New Roman", "Yu Gothic", "en-US")))),
    "dist-cap-36": ("dist: Calibri 36 pt in a 600 pt box, as dist-cap-arial.", "dist", 600, 250, body(),
                    p(run("The quick brown fox jumps", size=36) + BR + run(PROSE[26:], size=36))),
    "dist-ea-latin": ("dist: Japanese with English words.", "dist", 300, 140, body(), p(run(JA_LATIN, JAPANESE))),
    "just-ea-letters": ("just: Japanese with Latin letters and no spaces.", "just", 300, 140, body(),
                        p(run("日本語の文章ABCDEFを両端揃えで配置すると行末がそろいます。これは二つ目の文で", JAPANESE))),
    "just-underline": ("just and dist underline/strike: the paragraph underlined (u=sng) and struck (sngStrike), "
                       "the test box dist so its last line stretches too.", "dist", 300, 140, body(),
                       p(run(PROSE, extra=' u="sng" strike="sngStrike"'))),
    "just-highlight": ("just: a highlighted run (yellow) in the middle of the first line.", "just", 300, 140, body(),
                       p(run("The quick ") + run("brown fox jumps", extra="").replace(
                           '<a:latin', '<a:highlight><a:srgbClr val="FFFF00"/></a:highlight><a:latin')
                         + run(PROSE[25:]))),
    "just-nbsp": ("just: no-break spaces (U+00A0) between 'quick brown', 'lazy dog' and 'bold zebras'.", "just",
                  300, 140, body(), p(run(PROSE.replace("quick brown", "quick\u00a0brown")
                                          .replace("lazy dog", "lazy\u00a0dog")
                                          .replace("bold zebras", "bold\u00a0zebras")))),
    "just-ea-calibri": ("just: Japanese in a run whose latin face is Calibri and ea Yu Gothic, lang en-US.", "just",
                        300, 140, body(), p(run(JA, LATIN))),
}

ANCHOR_TEXT = p(run("First paragraph")) + p(run("Second one"))
ANCHOR_CASES = {
    "anchor": ("bodyPr anchor t, just, dist, ctr, b: five boxes 110 x 200 pt, two one-line paragraphs, left "
               "aligned.", ANCHOR_TEXT),
    "anchor-one": ("bodyPr anchor t, just, dist, ctr, b: one one-line paragraph.", p(run("Only line"))),
    "anchor-spaced": ("bodyPr anchor t, just, dist, ctr, b: two paragraphs, spcBef 12 pt on the second and "
                      "spcAft 6 pt on the first.",
                      p(run("First paragraph"), '|<a:spcAft><a:spcPts val="600"/></a:spcAft>')
                      + p(run("Second one"), '|<a:spcBef><a:spcPts val="1200"/></a:spcBef>')),
    "anchor-wrapped": ("bodyPr anchor t, just, dist, ctr, b: one paragraph that wraps to three lines.",
                       p(run("The quick brown fox jumps over the lazy dog again"))),
}
ANCHORS = ("t", "just", "dist", "ctr", "b")


def frame(i: int, name: str, x: float, y: float, w: float, h: float, body_pr: str, paragraphs: str) -> str:
    return tp.box(i, name, x, y, w, h, body_pr, paragraphs)


def slide_for(case: str) -> tuple[str, list[dict]]:
    """The slide's shapes and their frames (points)."""
    if case in ANCHOR_CASES:
        paragraphs = ANCHOR_TEXT if case == "anchor" else ANCHOR_CASES[case][1]
        shapes, frames = "", []
        for k, anchor in enumerate(ANCHORS):
            x = 20 + 135 * k
            paras = paragraphs.replace("{algn}", 'algn="l"')
            shapes += frame(2 + k, anchor, x, 40, 110, 200, body(attrs=f'anchor="{anchor}"'), paras)
            frames.append({"name": anchor, "left": x, "top": 40, "width": 110, "height": 200})
        return shapes, frames
    _, algn, width, height, body_pr, paragraphs = CASES[case]
    shapes = (frame(2, "L", 20, 10, width, height, body_pr, paragraphs.replace("{algn}", 'algn="l"'))
              + frame(3, "T", 20, 270, width, height, body_pr, paragraphs.replace("{algn}", f'algn="{algn}"')))
    return shapes, [{"name": "L", "left": 20, "top": 10, "width": width, "height": height},
                    {"name": "T", "left": 20, "top": 270, "width": width, "height": height}]


def chars(pdf: Path) -> list[dict]:
    """Each character of the first page but white space: its text, pen x and advance (pdfium's
    loose box) and its box's bottom and top, points from the page's top left."""
    import pypdfium2

    document = pypdfium2.PdfDocument(str(pdf))
    try:
        page = document[0]
        height = page.get_height()
        text = page.get_textpage()
        out = []
        for i in range(text.count_chars()):
            ch = text.get_text_range(i, 1)
            left, bottom, right, top = text.get_charbox(i, loose=True)
            x, y = ctypes.c_double(), ctypes.c_double()
            pypdfium2.raw.FPDFText_GetCharOrigin(text.raw, i, ctypes.byref(x), ctypes.byref(y))
            if not ch.strip():
                continue  # white space: pdfium makes some up, and they are not drawn
            out.append({"ch": ch, "x": round(left, 3), "w": round(right - left, 3),
                        "top": round(height - top, 3), "bottom": round(height - bottom, 3),
                        "baseline": round(height - y.value, 3)})
        return out
    finally:
        document.close()


def in_frame(c: dict, f: dict) -> bool:
    mid = (c["top"] + c["bottom"]) / 2
    return f["left"] - 10 <= c["x"] <= f["left"] + f["width"] + 10 and f["top"] - 5 <= mid <= f["top"] + f["height"] + 5


def lines_of(found: list[dict]) -> list[list[dict]]:
    """Characters grouped into lines by their baseline (within 1 pt), top to bottom, each left
    to right."""
    rows: list[list[dict]] = []
    for c in sorted(found, key=lambda c: c["baseline"]):
        if rows and abs(rows[-1][0]["baseline"] - c["baseline"]) < 1:
            rows[-1].append(c)
        else:
            rows.append([c])
    return [sorted(r, key=lambda c: c["x"]) for r in rows]


def compare(control: list[list[dict]], test: list[list[dict]], f: dict) -> list[dict]:
    """Per line of the test box: its text, first pen x and last glyph's end (from the frame's
    left), and each character's shift from the control's same character (same line, same
    index), rounded to 0.01 pt; where they part, the test line alone."""
    out = []
    for k, line in enumerate(test):
        ref = control[k] if k < len(control) else []
        text = "".join(c["ch"] for c in line)
        row = {"text": text, "left": round(line[0]["x"] - f["left"], 2),
               "right": round(line[-1]["x"] + line[-1]["w"] - f["left"], 2),
               "baseline": round(line[0]["baseline"] - f["top"], 2)}
        if ref and "".join(c["ch"] for c in ref) == text:
            row["ref_left"] = round(ref[0]["x"] - (f["left"]), 2)
            row["ref_right"] = round(ref[-1]["x"] + ref[-1]["w"] - f["left"], 2)
            row["shift"] = [round(t["x"] - r["x"], 2) for t, r in zip(line, ref)]
            row["width_change"] = [round(t["w"] - r["w"], 2) for t, r in zip(line, ref)]
        else:
            row["ref_text"] = "".join(c["ch"] for c in ref)
        out.append(row)
    return out


def summarise(row: dict) -> str:
    shift = row.get("shift")
    if not shift:
        return f"{row['text']!r} left={row['left']} right={row['right']} (no control match: {row.get('ref_text')!r})"
    steps = [round(b - a, 2) for a, b in zip(shift, shift[1:])]
    where = [(row["text"][i], s) for i, s in enumerate(steps) if abs(s) > 0.02]
    return (f"{row.get('model_text', row['text'])[:40]!r:44} L {row['ref_left']}->{row['left']} R {row['ref_right']}->{row['right']} "
            f"first {shift[0]} steps {where[:12]}{'...' if len(where) > 12 else ''}")


def main() -> int:
    capture = "--capture" in sys.argv
    every = list(CASES) + list(ANCHOR_CASES)
    wanted = [a for a in sys.argv[1:] if not a.startswith("--")] or every
    path = tp.OBSERVATIONS / "text-justify.json"
    kept = json.loads(path.read_text()) if path.exists() else {}
    results = kept.get("cases", {})
    with oracle.session() as ppt:
        ppt.launch()
        for case in wanted:
            shapes, frames = slide_for(case)
            data = tp.deck(tp.slide(shapes))
            done = ppt.run_script(tp.DUMP, data, name=f"justify-{case}", tag="model", suffix=".txt", timeout=300)
            model = tp.model(done.path.read_text()) if done else f"{done.outcome}: {done.detail}"
            pdf = ppt.export_pdf(data, name=f"justify-{case}")
            if not pdf:
                print(case, pdf.outcome, pdf.detail)
                results[case] = {"error": f"{pdf.outcome}: {pdf.detail}"}
                continue
            found = chars(pdf.path)
            per = {f["name"]: lines_of([c for c in found if in_frame(c, f)]) for f in frames}
            record = {"about": (CASES.get(case) or ANCHOR_CASES[case])[0], "frames": frames,
                      "model": model, "pdf_faces": tp.faces(pdf.path.read_bytes())}
            if case in ANCHOR_CASES:
                record["anchors"] = {
                    name: [{"text": "".join(c["ch"] for c in line), "baseline": round(line[0]["baseline"] - 40, 2)}
                           for line in lines]
                    for name, lines in per.items()}
                for name, lines in record["anchors"].items():
                    print(case, name, [(l["text"], l["baseline"]) for l in lines])
            else:
                record["lines"] = compare(per["L"], per["T"], frames[1])
                said = next((s["lines"] for s in model if isinstance(s, dict) and s.get("name") == "T"), []) \
                    if isinstance(model, list) else []
                for row, line in zip(record["lines"], said):
                    row["model_text"] = line["text"]
                print(f"== {case}: {record['about']}")
                for row in record["lines"]:
                    print("  ", summarise(row))
            if capture:
                shot = ppt.capture_window(tp.SHOW, data, name=f"justify-{case}")
                screen_frames = [{"name": f["name"], "left": float(f["left"]), "top": float(f["top"]),
                                  "width": float(f["width"]), "height": float(f["height"])} for f in frames]
                record["screen"] = tp.ink(shot.path, screen_frames) if shot else f"{shot.outcome}: {shot.detail}"
                record["screen_png"] = shot.path.name if shot else None
            elif isinstance(results.get(case), dict):
                for key in ("screen", "screen_png"):
                    if key in results[case]:
                        record[key] = results[case][key]
            results[case] = record
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " " + __doc__.split("\n\n")[1].replace("\n", " ")
           + " Generated by probes/justify_probe.py.",
           "powerpoint": version, "date": date.today().isoformat(),
           "cases": {k: results[k] for k in every if k in results}}
    text = json.dumps(out, indent=1, ensure_ascii=False)
    # a list of numbers on one line
    text = re.sub(r"\[([^\[\]]*)\]", lambda m: "[" + re.sub(r"\s*\n\s*", " ", m.group(1)).strip() + "]"
                  if re.fullmatch(r"[-\d., \n]*", m.group(1)) else m.group(0), text)
    path.write_text(text + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
