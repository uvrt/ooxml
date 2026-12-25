#!/usr/bin/env python3
"""How PowerPoint draws b="1" in a face that has no bold of its own (round 79): which face it takes,
which it thickens, and by how much; read from its PDF export (a line of a width round the letters:
text render mode 2) and, for the widths, from the screen.

Per case a text box (no insets, not wrapped). ``faces``: each family in four styles at 40 pt, with
its file's OS/2 weight class (a variable face's: the weight of the instance named). ``sizes``: Open
Sans Light bold at 8 to 96 pt. ``screen``: the stem of its "I" at 400 % zoom, plain and bold, in
points, beside its outline's. ``see_through``: the greys of a row of the bold letters set half
transparent (the overlap of line and letter is darker). ``kinds``: bold Open Sans Light coloured,
shadowed..., in a table cell and in a chart, as ``[size, line]``. Writes ``observations/bold-without-cut.json``.

    python crates/ooxml-oracle/powerpoint/probes/bold_without_cut_probe.py
"""

from __future__ import annotations

import io
import json
import math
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
import text_probe as tp  # noqa: E402

LIGHT = "Open Sans Light"
#: Family -> the weight class of its upright file (fontTools, 2026-12-25), and whether it has a bold.
FACES = {
    LIGHT: (300, False), "Open Sans SemiBold": (600, False), "Calibri Light": (300, False),
    "Segoe UI Light": (300, False), "Segoe UI Semilight": (350, False), "Segoe UI Semibold": (600, False),
    "Segoe UI Black": (900, False), "Aptos Light": (300, False), "Aptos SemiBold": (600, False),
    "Lato Light": (300, False), "Raleway Light": (300, False), "Raleway SemiBold": (600, False),
    "Poppins Light": (300, False), "Poppins Medium": (500, False), "Poppins SemiBold": (600, False),
    "Montserrat ExtraBold": (800, False), "Anton": (400, False), "Lobster": (400, False), "Impact": (400, False),
    # a weight class of 400 beside a name that is heavier: some are thickened, some are not
    "Franklin Gothic Medium": (400, False), "Franklin Gothic Demi": (400, False), "Franklin Gothic Heavy": (400, False),
    "Franklin Gothic Demi Cond": (400, False), "Eras Medium ITC": (400, False), "Eras Demi ITC": (400, False),
    "Eras Bold ITC": (400, False), "Convection Extra Bold": (400, False),
    "Tw Cen MT Condensed Extra Bold": (400, False), "Cooper Black": (400, False),
    "Arial Rounded MT Bold": (400, False), "Britannic Bold": (400, False), "Gill Sans Ultra Bold": (400, False),
    "Copperplate Gothic Bold": (400, False), "Elephant": (400, False), "Bauhaus 93": (400, False),
    "Rockwell Extra Bold": (800, False), "Bodoni MT Black": (900, False), "Gill Sans Nova Cond XBd": (800, False),
    "Trade Gothic Next HvyCd": (800, False),
    # a variable face's instances (the file's own class is 100)
    "Noto Sans JP Light": (300, False), "Noto Sans JP Medium": (500, False), "Noto Sans JP SemiBold": (600, False),
    "MS Gothic": (400, False), "SimSun": (400, False), "Wingdings": (400, False), "Symbol": (400, False),
    "Open Sans": (400, True), "Calibri": (400, True),
}
STYLES = {"plain": "", "bold": ' b="1"', "italic": ' i="1"', "bold italic": ' b="1" i="1"'}
SIZES = (8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 32, 36, 40, 48, 54, 60, 72, 80, 96)
SCREEN = (14, 24, 40, 96)
#: The width of the letter I's stem in Open Sans Light's outline, ems.
STEM = 0.0498
A_SLIDE = 8
ZOOMED = tp.SHOW.replace("set zoom of view of w to 100", "set zoom of view of w to 400")
BODY = '<a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0"><a:noAutofit/></a:bodyPr>'


def solid(colour: str, inner: str = "") -> str:
    return f'<a:solidFill><a:srgbClr val="{colour}">{inner}</a:srgbClr></a:solidFill>'


BLACK = solid("000000")
KINDS = {
    "coloured": ("", solid("FFC000")),
    "shadow": ("", solid("FFC000") + '<a:effectLst><a:outerShdw blurRad="0" dist="50800" dir="2700000">'
               '<a:srgbClr val="808080"/></a:outerShdw></a:effectLst>'),
    "underlined": (' u="sng"', BLACK),
    "superscript": (' baseline="30000"', BLACK),
    "small capitals": (' cap="small"', BLACK),
}


def run(text: str, face: str, size: int, attrs: str = "", inner: str = BLACK) -> str:
    return (f'<a:p><a:r><a:rPr lang="en-US" sz="{size * 100}"{attrs} dirty="0">{inner}<a:latin typeface="{face}"/>'
            f'<a:ea typeface="{face}"/></a:rPr><a:t>{text}</a:t></a:r></a:p>')


def box(k: int, x: float, y: float, w: float, h: float, paragraph: str) -> str:
    return tp.box(k + 2, f"s{k}", x, y, w, h, BODY, paragraph).replace(solid("BFBFBF"), "<a:noFill/>")


TOKEN = re.compile(r"\((?:\\.|[^\\)])*\)|<[0-9A-Fa-f\s]*>|[\[\]]|/[^\s/\[\]()<>]+|[^\s\[\]()/<>]+")
NUMBER = re.compile(r"[-+]?\d*\.?\d+")


def shown(pdf: bytes, page: int = 0) -> list[dict]:
    """Each text a page shows, in order: its font, size, origin, and the line round its letters
    (points; 0: none)."""
    base = {int(m[1]): m[2].decode("latin-1").split("+")[-1] for m in re.finditer(
        rb"(\d+) 0 obj\s*<<(?:(?!endobj).)*?/BaseFont\s*/([^\s/<>\[\]]+)", pdf, re.S)}
    names = {m[1].decode(): base[int(m[2])] for m in re.finditer(rb"/(TT\d+) (\d+) 0 R", pdf) if int(m[2]) in base}
    pages = []
    for m in re.finditer(rb"stream\r?\n", pdf):
        try:
            data = zlib.decompressobj().decompress(pdf[m.end():pdf.find(b"endstream", m.end())])
        except zlib.error:
            continue
        if b" Tf" in data:
            pages.append(data.decode("latin-1"))
    state, stack, args, out = {"w": 1.0, "Tr": 0.0, "at": (1.0, 0.0, 0.0)}, [], [], []
    font, matrix = "", [0.0] * 6
    for token in TOKEN.findall(pages[page]):
        if token[0] in "([</]" or NUMBER.fullmatch(token):
            args.append(token)
            continue
        n = [float(a) for a in args if NUMBER.fullmatch(a)]
        if token == "q":
            stack.append(dict(state))
        elif token == "Q":
            state = stack.pop()
        elif token == "cm":
            scale, x, y = state["at"]
            state["at"] = (scale * math.hypot(n[-6], n[-5]), x + scale * n[-2], y + scale * n[-1])
        elif token in ("w", "Tr"):
            state[token] = n[-1]
        elif token == "Tf":
            font = names.get(args[-2][1:], args[-2])
        elif token == "Tm":
            matrix = n[-6:]
        elif token in ("Tj", "TJ"):
            scale, x, y = state["at"]
            size = math.hypot(matrix[0], matrix[1])
            out.append({"font": font, "size": round(size * scale, 2),
                        "height": round(math.hypot(matrix[2], matrix[3]) / size, 4),
                        "line": round(state["w"] * scale, 3) if state["Tr"] else 0.0,
                        "x": x + matrix[4] * scale, "y": 540 - y - matrix[5] * scale})
        args = []
    return out


def stem(png: Path, points: float) -> list[float]:
    """The widths, in points, of the dark runs of the row through the letters' middle."""
    from PIL import Image

    image = Image.open(png).convert("L")
    left, top, right, bottom = image.width * 24 // 100, image.height // 4, image.width - 10, image.height * 88 // 100
    pane = image.crop((left, top, right, bottom))
    box_ = pane.point(lambda v: 255 if v < 128 else 0).getbbox()
    middle = (box_[1] + box_[3]) // 2
    found, ink, darkest = [], 0.0, 255
    for x in range(pane.width):
        value = pane.getpixel((x, middle))
        if value < 250:
            ink, darkest = ink + (255 - value) / 255, min(darkest, value)
        elif ink:
            if darkest < 100:  # a letter, not the pane's own lines
                found.append(round(ink / points, 2))
            ink, darkest = 0.0, 255
    return found


def greys(png: Path) -> list[list[int]]:
    """The greys of the row through the letters' middle, left to right: ``[grey, device pixels]``,
    runs of three pixels or more."""
    from PIL import Image

    image = Image.open(png).convert("L")
    y, runs = image.height * 2 // 3, []
    for x in range(image.width * 24 // 100, image.width - 40):
        value = image.getpixel((x, y))
        if runs and runs[-1][0] == value:
            runs[-1][1] += 1
        else:
            runs.append([value, 1])
    return [r for r in runs if r[1] >= 3 and r[0] < 250]


def chart_deck() -> bytes:
    """The chart gallery, every text of its charts bold Open Sans Light."""
    text = ('<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1400" b="1">'
            f'<a:latin typeface="{LIGHT}"/></a:defRPr></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>')
    out = io.BytesIO()
    source = HERE.parents[1] / "frozen/pptx2svg/decks/vrt/chart-gallery.pptx"
    with zipfile.ZipFile(source) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            if re.fullmatch(r"ppt/charts/chart\d+\.xml", item.filename):
                xml = re.sub(r"<c:txPr>.*?</c:txPr>", "", data.decode(), flags=re.S)
                data = re.sub(r"(</c:chart>(?:<c:spPr>.*?</c:spPr>)?)", lambda m: m[1] + text, xml, count=1,
                              flags=re.S).encode()
            dst.writestr(item, data)
    return out.getvalue()


def table() -> str:
    cell = ("<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>" + run("HI8ag", LIGHT, 24, ' b="1"')
            + "</a:txBody><a:tcPr/></a:tc>")
    return ('<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="t"/><p:cNvGraphicFramePr/><p:nvPr/>'
            '</p:nvGraphicFramePr><p:xfrm><a:off x="381000" y="381000"/><a:ext cx="2540000" cy="635000"/></p:xfrm>'
            '<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblPr/>'
            f'<a:tblGrid><a:gridCol w="2540000"/></a:tblGrid><a:tr h="635000">{cell}</a:tr></a:tbl></a:graphicData>'
            '</a:graphic></p:graphicFrame>')


def dump(record: dict) -> str:
    """``record`` as JSON, one case a line."""
    parts = [f" {json.dumps(k)}: " + (json.dumps(v, ensure_ascii=False) if not isinstance(v, dict) else "{\n" + ",\n".join(
        f"  {json.dumps(name)}: {json.dumps(row, ensure_ascii=False)}" for name, row in v.items()) + "\n }")
        for k, v in record.items()]
    return "{\n" + ",\n".join(parts) + "\n}\n"


def measure(ppt) -> dict:
    def pdf(shapes: str, name: str) -> list[dict]:
        done = ppt.export_pdf(tp.deck(tp.slide(shapes)), name=f"bold-without-cut-{name}")
        if not done:
            raise SystemExit(f"{name}: {done.outcome} {done.detail}")
        return shown(done.path.read_bytes())

    faces: dict[str, dict] = {}
    for start in range(0, len(FACES), A_SLIDE):
        part = list(FACES)[start:start + A_SLIDE]
        found = pdf("".join(box(4 * i + j, 10 + 235 * j, 5 + 65 * i, 230, 60, run("HIl8ag", face, 40, attrs))
                            for i, face in enumerate(part) for j, attrs in enumerate(STYLES.values())), f"faces-{start}")
        for i, face in enumerate(part):
            row = {}
            for j, style in enumerate(STYLES):
                shows = [s for s in found if 5 + 65 * i < s["y"] < 70 + 65 * i and 0 <= s["x"] - 10 - 235 * j < 230]
                row[style] = {"fonts": sorted({s["font"] for s in shows}), "line": max(s["line"] for s in shows)}
            faces[face] = {"weight_class": FACES[face][0], "bold_file": FACES[face][1], **row}
    lines = pdf("".join(box(k, 10 + 300 * (k % 3), 5 + sum(SIZES[: k // 3 * 3]) / 2.6, 200, size,
                            run("HI", LIGHT, size, ' b="1"')) for k, size in enumerate(SIZES)), "sizes")
    screen = {}
    for size in SCREEN:
        shapes = "".join(box(j, 400 + 80 * j, 220, 70, 110, run("I", LIGHT, size, attrs))
                         for j, attrs in enumerate(("", ' b="1"')))
        shot = ppt.capture_window(ZOOMED, tp.deck(tp.slide(shapes)), name=f"bold-without-cut-{size}")
        if not shot:
            raise SystemExit(f"{size}: {shot.outcome} {shot.detail}")
        found = stem(shot.path, 8.0)
        if len(found) != 2:
            raise SystemExit(f"{size}: stems {found} in {shot.path}")
        plain, bold = found
        screen[str(size)] = {"plain_pt": plain, "bold_pt": bold, "outline_pt": round(STEM * size, 2),
                             "outline_and_line_pt": round(STEM * size + 0.12 + 0.02 * size, 2)}
    half = solid("000000", '<a:alpha val="50000"/>')
    shapes = "".join(box(j, 400 + 80 * j, 220, 70, 110, run("I", LIGHT, 96, attrs, half))
                     for j, attrs in enumerate(("", ' b="1"')))
    shot = ppt.capture_window(ZOOMED, tp.deck(tp.slide(shapes)), name="bold-without-cut-see-through")
    if not shot:
        raise SystemExit(f"see-through: {shot.outcome} {shot.detail}")
    kinds = {}
    for name, (attrs, inner) in KINDS.items():
        found = pdf(box(0, 10, 10, 400, 60, run("HI8ag", LIGHT, 40, attrs + ' b="1"', inner)), f"kind-{name.replace(' ', '-')}")
        kinds[name] = [[s["size"], s["line"]] for s in found]
    kinds["table cell"] = [[s["size"], s["line"]] for s in pdf(table(), "table")]
    done = ppt.export_pdf(chart_deck(), name="bold-without-cut-chart")
    if not done:
        raise SystemExit(f"chart: {done.outcome} {done.detail}")
    kinds["chart"] = sorted({(s["size"], s["line"]) for s in shown(done.path.read_bytes())
                             if s["font"] == "OpenSans-Light" and s["line"]})
    return {"faces": faces, "sizes": {f"{s['size']:g}": {"line": s["line"], "height": s["height"]} for s in lines},
            "screen": screen, "see_through": greys(shot.path), "kinds": kinds}


def main() -> int:
    with oracle.session() as ppt:
        ppt.launch("en_US", "en-US")
        seen = measure(ppt)
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    record = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/bold_without_cut_probe.py.",
              "decision": "bold-without-cut-2026-12-25", "answer": ANSWER, "powerpoint": version,
              "date": date.today().isoformat(), **seen}
    (tp.OBSERVATIONS / "bold-without-cut.json").write_text(dump(record))
    print("see through", seen["see_through"])
    for part in ("faces", "sizes", "screen", "kinds"):
        for name, row in seen[part].items():
            print(part, name, row)
    return 0


ANSWER = ("Bold in a family that has no bold file keeps the family's own cut, and its letters are thickened by a "
          "line of their colour round them, 0.12 pt and 2 % of the size wide, centred on the outline, its corners "
          "sharp (miter limit 10): at 14 pt 1/35 of the size, at 40 pt 1/43. Widths stay the plain cut's. A face of "
          "weight class 600 or more is not thickened (a 500 is), a variable face by its instance's weight; of the "
          "faces whose class is 400 beside a heavier name, Franklin Gothic Demi and Heavy, Eras Demi and Bold, "
          "Convection Extra Bold and Tw Cen MT Condensed Extra Bold are not, Cooper Black, Arial Rounded MT Bold, "
          "Britannic Bold, Gill Sans Ultra Bold and Copperplate Gothic Bold are; no field of the files read here "
          "tells the two apart. The thickened letters are squeezed to 1/1.02 of their height and raised half the "
          "line, so that they stand on the baseline (not drawn by us). On screen the line is as wide as in the PDF; "
          "see-through letters show its overlap with them darker.")

if __name__ == "__main__":
    raise SystemExit(main())
