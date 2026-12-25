#!/usr/bin/env python3
"""How PowerPoint draws character spacing (``a:rPr/@spc``; round 79, decision
text-spacing-2026-12-25): what each character gains, a line's end under each alignment, with a
decoration and a highlight, kerning and ligatures, a join of two runs, a stored ``fontScale``,
superscript, ``just``, ``dist`` and tabs, other scripts, vertical text and bullets.

Made-up decks from the frozen ``sample.pptx``. A case is two text boxes side by side: ``C`` with
no ``spc`` and ``S`` with it. PowerPoint exports each deck as PDF, whose glyph origins (pdfium)
say what each character gained, and shows it in its window, whose ink is compared with the PDF's
own drawn at the same scale (``screen``: how far each box's ink columns begin and end apart,
points): the screen is the reference, the PDF read where they agree.

``wrap`` cases ask the object model for the lines of one text in boxes a quarter of a point apart;
``layers`` states ``spc`` in the master, the layout, the presentation's default text style and the box.

Ink in runs that touch in one of the two counts as another number of runs. A short ``dist`` line
(``dist-short``) is stretched otherwise in the PDF than on the screen, which is followed. A table
cell takes none of the default text style.

    python crates/ooxml-oracle/powerpoint/probes/spacing_probe.py [CASE ...]

writes crates/ooxml-oracle/powerpoint/observations/text-spacing.json.
"""

from __future__ import annotations

import io
import json
import re
import statistics
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import justify_probe as jp  # noqa: E402
import oracle  # noqa: E402
import text_probe as tp  # noqa: E402

ARIAL = ("Arial", "Yu Gothic", "en-US")
ARABIC = ("Arial", "Yu Gothic", "ar-SA")
HINDI = ("Kohinoor Devanagari", "Yu Gothic", "hi-IN")
YELLOW = '<a:highlight><a:srgbClr val="FFFF00"/></a:highlight>'
WIDTH, LEFTS = 330, {"C": 15, "S": 372}


def run(text: str, spc: int | None = None, script=jp.LATIN, size: float = 24, extra: str = "", inside: str = "") -> str:
    made = jp.run(text, script, size, extra + ("" if spc is None else f' spc="{spc}"'))
    return made.replace("<a:latin", inside + "<a:latin", 1)


def p(content: str, algn: str = "l", children: str = "", attrs: str = "") -> str:
    return f'<a:p><a:pPr algn="{algn}" {attrs}>{children}</a:pPr>{content}</a:p>'


def plain(text: str, spc: int, *, algn: str = "l", height: float = 34, body: str | None = None, attrs: str = "",
          children: str = "", **how):
    return height, body or jp.body(), lambda on: p(run(text, spc if on else None, **how), algn, children, attrs)


def runs(*parts: tuple[str, int], height: float = 34, algn: str = "l"):
    return height, jp.body(), lambda on: p("".join(run(t, s if on else None) for t, s in parts), algn)


def cases() -> dict:
    found = {}
    for size in (12, 24, 40):
        for spc in (-300, -100, -50, 33, 100, 300, 600):
            found[f"calibri-{size}@{spc}"] = plain("Hamburg to", spc, size=size, height=size * 1.3)
    for spc in (-100, 33, 300):
        found[f"arial-24@{spc}"] = plain("Hamburg to", spc, script=ARIAL)
    found["tiny@-1000"] = plain("Hamil to", -1000, size=12)
    found["tiny@-600"] = plain("Hamil to", -600, size=12)
    marks = {"plain": {}, "underline": {"extra": ' u="sng"'}, "strike": {"extra": ' strike="sngStrike"'},
             "highlight": {"inside": YELLOW}}
    for algn in ("l", "ctr", "r"):
        for name, how in marks.items():
            found[f"end-{algn}-{name}@600"] = plain("HIH", 600, algn=algn, **how)
        found[f"end-{algn}-plain@-200"] = plain("HIH", -200, algn=algn)
    for kern in ("", ' kern="0"', ' kern="1200"'):
        for spc in (300, -50):
            found[f"kern-{kern[7:-1] or 'none'}@{spc}"] = plain("AVAToWaTe", spc, extra=kern)
    for spc in (33, 300, -50):
        found[f"ligature-calibri@{spc}"] = plain("office ffi fi ti", spc)
    found["join-600-0"] = runs(("HIH", 600), ("IHI", 0))
    found["join-0-600"] = runs(("HIH", 0), ("IHI", 600))
    found["join-600-200"] = runs(("HIH", 600), ("IHI", 200))
    found["join-same"] = runs(("HIH", 300), ("IHI", 300))
    found["join-r-0-600"] = runs(("HIH", 0), ("IHI", 600), algn="r")
    for scale in (50, 90):
        found[f"autofit-{scale}@600"] = plain(
            "HIHI", 600, body=jp.body(f'<a:normAutofit fontScale="{scale}000" lnSpcReduction="10000"/>'))
    for base in (30000, -25000):
        found[f"baseline-{base}@600"] = plain("HIHI", 600, extra=f' baseline="{base}"')
    for algn in ("just", "dist", "l"):
        found[f"prose-{algn}@200"] = plain(jp.PROSE[:88], 200, algn=algn, size=18, height=80)
    found["dist-word@300"] = plain("Word", 300, algn="dist", size=18)
    found["dist-short@300"] = plain("Short line", 300, algn="dist", size=18)
    found["just-ea@200"] = plain(jp.JA[:32], 200, algn="just", size=18, script=jp.JAPANESE, height=60)
    found["tab@600"] = plain("HI\tHI\tH", 600)
    found["ea@300"] = plain("日本語の文章", 300, script=jp.JAPANESE)
    found["ea-latin@300"] = plain("日本ab語", 300, script=jp.JAPANESE)
    found["thai@300"] = plain("ภาษาที่ไม่มี", 300, script=jp.THAI)
    found["arabic@300"] = plain("مرحبا بكم", 300, script=ARABIC, algn="l")
    found["devanagari@300"] = plain("नमस्ते किताब", 300, script=HINDI)
    found["hebrew@300"] = plain("שלום עולם", 300, script=("Arial", "Yu Gothic", "he-IL"))
    found["combining@300"] = plain("e\u0301a\u0308o", 300, script=ARIAL)
    found["bullet@600"] = plain("HIH", 600, attrs='marL="342900" indent="-342900"',
                                children='<a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod" startAt="10"/>')
    found["bullet-short@600"] = plain("HIH", 600, attrs='marL="508000" indent="-508000"', size=18,
                                      children='<a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod" startAt="10"/>')
    for vert, height in (("vert", 100), ("wordArtVert", 200)):
        found[f"{vert}@600"] = plain("HIH", 600, height=height, body=jp.body(attrs=f'vert="{vert}"'))
    return found


def layered(master: int | None = None, layout: int | None = None, default: int | None = None):
    """``text_probe.deck`` with ``spc`` stated by the master's title style, the layout's title and
    the presentation's default text style."""
    def made(slide: str) -> bytes:
        out = io.BytesIO()
        with zipfile.ZipFile(io.BytesIO(tp.deck(slide))) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
            for item in src.infolist():
                text = src.read(item.filename)
                if item.filename == "ppt/slideMasters/slideMaster1.xml" and master is not None:
                    text = stated(text, r"(<p:titleStyle>.*?<a:defRPr)", rf'\g<1> spc="{master}"')
                if item.filename == "ppt/presentation.xml" and default is not None:
                    text = stated(text, r"(<p:defaultTextStyle>.*?<a:lvl1pPr.*?<a:defRPr)", rf'\g<1> spc="{default}"')
                if item.filename == "ppt/slideLayouts/slideLayout2.xml" and layout is not None:
                    text = stated(text, r'(type="title".*?)<a:lstStyle\s*/>',
                                  rf'\g<1><a:lstStyle><a:lvl1pPr><a:defRPr spc="{layout}"/></a:lvl1pPr></a:lstStyle>')
                dst.writestr(item, text)
        return out.getvalue()
    return made


def stated(xml: bytes, pattern: str, new: str) -> bytes:
    text, count = re.subn(pattern, new, xml.decode(), count=1, flags=re.S)
    if count != 1:
        raise SystemExit(f"not found: {pattern}")
    return text.encode()


def title(content: str) -> str:
    return ('<p:sp><p:nvSpPr><p:cNvPr id="90" name="title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr>'
            f'<p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{content}</p:txBody></p:sp>')


def table(content: str) -> str:
    return ('<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="91" name="table"/><p:cNvGraphicFramePr/><p:nvPr/>'
            '</p:nvGraphicFramePr><p:xfrm><a:off x="254000" y="5080000"/><a:ext cx="5080000" cy="508000"/></p:xfrm>'
            '<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/>'
            f'<a:tblGrid><a:gridCol w="5080000"/></a:tblGrid><a:tr h="508000"><a:tc><a:txBody><a:bodyPr/><a:lstStyle/>'
            f'{content}</a:txBody><a:tcPr/></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>')


def inherited(ppt) -> dict:
    """What each run of HIH gains in decks whose layers state ``spc``: hundredths of a point, by the
    distance from its first letter to its last beside an unspaced one's."""
    style = '<a:lstStyle><a:lvl1pPr><a:defRPr spc="500"/></a:lvl1pPr></a:lstStyle>'
    boxes_ = {"none": p(run("HIH")), "paragraph defRPr 300": p(run("HIH"), children='<a:defRPr spc="300"/>'),
              "list style 500": p(run("HIH")), "list style 500, run 0": p(run("HIH", 0)),
              "list style 500, run 100": p(run("HIH", 100))}
    shapes = ""
    for k, (name, text) in enumerate(boxes_.items()):
        made = tp.box(k + 2, name, 15, 150 + 40 * k, WIDTH, 34, jp.body(), text)
        shapes += made.replace("<a:lstStyle/>", style) if name.startswith("list") else made
    shapes += title(p(run("HIH"))) + table(p(run("HIH")))
    out, first = {}, 0.0
    for name, how in {"nothing": {}, "master 600, default 400": {"master": 600, "default": 400},
                      "master 600, layout 200, default 400": {"master": 600, "layout": 200, "default": 400}}.items():
        pdf = ppt.export_pdf(layered(**how)(tp.slide(shapes)), name="spacing-layers")
        lines = jp.lines_of(jp.chars(pdf.path)) if pdf else []
        spans = [round(line[2]["x"] - line[0]["x"], 2) for line in lines if len(line) == 3]
        names = ["title", *boxes_, "table"]
        if len(spans) != len(names):
            return {"error": pdf.detail or spans}
        first = first if out else spans[1]
        out[name] = {n: round((s - first) * 50) for n, s in zip(names, spans)}
    return out


def decks(wanted: dict) -> list[list[tuple[str, float]]]:
    """The cases in slides, each with its top."""
    out, y = [[]], 8.0
    for name, (height, _, _) in wanted.items():
        if y + height > 532:
            out.append([])
            y = 8.0
        out[-1].append((name, y))
        y += height + 6
    return out


def boxes(which: list[tuple[str, float]], wanted: dict) -> tuple[str, list[dict]]:
    shapes, frames = "", []
    for name, top in which:
        height, body, make = wanted[name]
        for side, left in LEFTS.items():
            shapes += tp.box(len(frames) + 2, f"{name} {side}", left, top, WIDTH, height, body, make(side == "S"))
            frames.append({"case": name, "side": side, "left": left, "top": top, "width": WIDTH, "height": height})
    return shapes.replace("BFBFBF", "F4F4F4"), frames


def columns(image, frame: dict, origin: tuple[float, float], scale: float) -> list[list[float]]:
    """The runs of columns with ink in ``frame`` (a yellow highlight's too: ``image`` is the blue
    channel), points from its left."""
    x0, y0 = origin[0] + frame["left"] * scale, origin[1] + frame["top"] * scale
    crop = image.crop((round(x0 - 8 * scale), round(y0 + 1), round(x0 + (frame["width"] + 8) * scale),
                       round(y0 + frame["height"] * scale)))
    dark = [min(crop.crop((x, 3, x + 1, crop.height - 3)).tobytes()) < 110 for x in range(crop.width)]
    found = []
    for x, is_dark in enumerate(dark + [False]):
        if is_dark and (x == 0 or not dark[x - 1]):
            found.append([x])
        elif not is_dark and x and dark[x - 1]:
            found[-1].append(x)
    return [[round(a / scale - 8, 2), round(b / scale - 8, 2)] for a, b in found]


def slide_origin(image) -> tuple[int, int, float]:
    """The slide's left and top in the window and its pixels a point: the white pane right of the
    thumbnails, 960 points wide."""
    width, height = image.size
    row = image.crop((0, height // 2, width, height // 2 + 1)).tobytes()
    white, best, start = [v >= 250 for v in row] + [False], (0, 0), None
    # the slide's own ink breaks the run: gaps up to 60 pixels are its text
    last = None
    for x, is_white in enumerate(white):
        if is_white:
            if start is None or x - last > 60:
                start = x
            last = x
            if last - start > best[1] - best[0]:
                best = (start, last)
    left, right = best
    column = image.crop((left + 3, 0, left + 4, height)).tobytes()
    middle = height // 2
    top = middle
    while top and column[top - 1] >= 250:
        top -= 1
    return left, top, (right + 1 - left) / 960


def blue(shot: Path):
    from PIL import Image

    return Image.open(shot).convert("RGB").getchannel("B")


def read(pdf: Path, shot: Path | None, frames: list[dict], origin: tuple[float, float, float] | None) -> dict:
    import pypdfium2

    found, out = jp.chars(pdf), {}
    screen = blue(shot) if shot and origin else None
    if screen is not None:
        left, top, scale = origin
    document = pypdfium2.PdfDocument(str(pdf))
    page = document[0]
    for frame in frames:
        case = out.setdefault(frame["case"], {})
        mine = [c for c in found if jp.in_frame(c, frame)]
        record = {"lines": [{"text": "".join(c["ch"] for c in line), "x": [round(c["x"] - frame["left"], 2) for c in line],
                             "end": round(line[-1]["x"] + line[-1]["w"] - frame["left"], 2)}
                            for line in jp.lines_of(mine)]}
        if screen is not None:
            drawn = page.render(scale=scale).to_pil().convert("RGB").getchannel("B")
            ours, theirs = columns(drawn, frame, (0, 0), scale), columns(screen, frame, (left, top), scale)
            record["ink"] = theirs
            if len(ours) == len(theirs):
                record["screen"] = max((abs(a - b) for o, t in zip(ours, theirs) for a, b in zip(o, t)), default=None)
                record["screen"] = record["screen"] and round(record["screen"], 2)
            else:
                record["screen"] = f"{len(theirs)} runs of ink, {len(ours)} in the PDF"
        case[frame["side"]] = record
    for case in out.values():
        c, s = case["C"]["lines"], case["S"]["lines"]
        case["gain"] = [
            [round((b2 - b1) - (a2 - a1), 2) for (a1, a2), (b1, b2) in zip(zip(x["x"], x["x"][1:]), zip(y["x"], y["x"][1:]))]
            if x["text"] == y["text"] else None for x, y in zip(c, s)]
    page.close()
    document.close()
    return out


WRAPS = {"end": "Hamburg Hill", "spaces": "Hamburg  Hill", "letters": "Hamburghill"}


def wraps(ppt) -> dict:
    """The lines of each text at ``spc`` in boxes 0.25 pt apart round where it breaks."""
    out = {}
    for name, text in WRAPS.items():
        for spc in (None, 300, -100):
            wide = {None: 129, 300: 162, -100: 118}[spc]
            widths = [wide - 13 + 0.25 * k for k in range(104)]
            shapes = "".join(tp.box(k + 2, str(w), 5 + (k % 4) * 175, 4 + (k // 4) * 20, w, 18, jp.body(),
                                    p(run(text, spc))) for k, w in enumerate(widths))
            done = ppt.run_script(tp.DUMP, tp.deck(tp.slide(shapes)), name=f"spacing-wrap-{name}-{spc}", tag="model",
                                  suffix=".txt", timeout=400)
            if not done:
                out[f"{name}@{spc}"] = done.detail
                continue
            steps, last = [], None
            for width, shape in zip(widths, tp.model(done.path.read_text())):
                lines = [line["text"] for line in shape["lines"]]
                if lines != last:
                    steps.append({"from": width, "lines": lines, "widths": [line["width"] for line in shape["lines"]]})
                    last = lines
            out[f"{name}@{spc}"] = steps
    return out


def main() -> int:
    every = cases()
    asked = sys.argv[1:]
    wanted = {k: v for k, v in every.items() if not asked or any(k.startswith(a) for a in asked)}
    path = tp.OBSERVATIONS / "text-spacing.json"
    kept = json.loads(path.read_text()) if path.exists() else {"cases": {}, "wrap": {}, "layers": {}}
    results, wrap, layers = kept["cases"], kept["wrap"], kept.get("layers", {})
    show = tp.SHOW.replace("to 1100", "to 1500").replace("to 760", "to 1050").replace("to 40", "to 0").replace("to 60", "to 30")
    show = show.replace("set zoom of view of w to 100", "set zoom of view of w to 110")
    with oracle.session() as ppt:
        ppt.launch("en_US", "en-US")
        made = []
        for k, which in enumerate(decks(wanted) if wanted else []):
            shapes, frames = boxes(which, wanted)
            data = tp.deck(tp.slide(shapes))
            pdf = ppt.export_pdf(data, name=f"spacing-{k}")
            if not pdf:
                print(k, pdf.outcome, pdf.detail)
                continue
            shot = ppt.capture_window(show, data, name=f"spacing-{k}")
            print(k, pdf.path, shot.path or shot.detail, flush=True)
            made.append((pdf.path, shot.path if shot else None, frames))
        # (one window: the slide stands at the same place in each shot, and ink can hide it in one)
        origins = [slide_origin(blue(shot)) for _, shot, _ in made if shot]
        origin = tuple(statistics.median(v) for v in zip(*origins)) if origins else None
        for pdf, shot, frames in made:
            results.update(read(pdf, shot, frames, origin))
        if not asked or "wrap" in asked:
            wrap = wraps(ppt)
        if not asked or "layers" in asked:
            layers = inherited(ppt)
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": " ".join(__doc__.split("\n\n")[:4]).replace("\n", " ") + " Generated by probes/spacing_probe.py.",
           "decision": "text-spacing-2026-12-25", "powerpoint": version, "date": date.today().isoformat(),
           "cases": {k: results[k] for k in every if k in results}, "wrap": wrap, "layers": layers}
    text = json.dumps(out, indent=1, ensure_ascii=False)
    text = re.sub(r"\[([-\d., \n]*)\]", lambda m: "[" + re.sub(r"\s+", " ", m.group(1)).strip() + "]", text)
    path.write_text(text + "\n")
    for name in wanted:
        case = results.get(name)
        if case:
            print(f"{name:26} gain {case['gain']} end {[x['end'] for x in case['C']['lines']]} -> "
                  f"{[x['end'] for x in case['S']['lines']]} x0 {[x['x'][0] for x in case['S']['lines']]} "
                  f"screen {case['C'].get('screen')} {case['S'].get('screen')}")
    for name, steps in wrap.items():
        print(name, steps)
    print(json.dumps(layers, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
