#!/usr/bin/env python3
"""What PowerPoint makes of shapes drawn as lines and of freeforms (round 75, lane r75-path).

``inserted-shapes.json``: the style PowerPoint gives each autoshape its scripting can insert
(``make new shape`` with every ``MsoAutoShapeType`` its dictionary names), in test_touched's
``plan.pptx``, whose theme has a default for lines (``a:objectDefaults/a:lnDef``), and in the same
deck without it; the presets are grouped by the style written. What the user interface inserts
is not measured (it needs a click).

``freeform-paths.json``: custom geometries of made-up paths, exported by PowerPoint as a PDF:
at places inside each shape, whether the fill, the outline or nothing is there. Two squares in
one ``a:path`` running the same way and opposite ways, two that cross, a star that crosses
itself, open paths with a fill, and paths without a width or a height; and a preset brace, whose
curls are of its shorter side; and a path stretched into a shape of other proportions; and how thick a chart's flat line is,
stating 6 pt and nothing, in the PDF and in PowerPoint's window (400 %), there beside a freeform's
outline and a filled rectangle of that height.

    python crates/ooxml-oracle/powerpoint/probes/freeform_probe.py
"""

from __future__ import annotations

import io
import json
import plistlib
import re
import struct
import subprocess
import sys
import tempfile
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE.parent), str(HERE)]
import oracle  # noqa: E402
from connector_routing_probe import APP, OBSERVATIONS, PLAN  # noqa: E402
from placeholder_probe import SHOW  # noqa: E402

EMU = 12700  # per point
GALLERY_WIDE = 720  # points
SLIDE = "ppt/slides/slide1.xml"
GALLERY = HERE.parent.parent / "frozen" / "pptx2svg" / "decks" / "vrt" / "chart-gallery.pptx"

INSERT = '''
on run argv
  set inputPath to item 1 of argv
  set outFile to POSIX file (item 2 of argv)
  set inFile to POSIX file inputPath
  with timeout of 900 seconds
    tell application "Microsoft PowerPoint"
      open inFile
      set opened to missing value
      repeat with i from 1 to count of presentations
        if (full name of presentation i as text) is inputPath then set opened to presentation i
      end repeat
      if opened is missing value then error "no presentation matched " & inputPath
%s
      save opened in outFile as save as Open XML presentation
      close opened saving no
    end tell
  end timeout
end run
'''

SQUARE = "M 0 0 L 100 0 L 100 100 L 0 100 Z "
#: Each path: its name, its place, its size, its data and where in it to look (in points).
PATHS = [
    ("same way", (20, 20), (100, 100), SQUARE + "M 25 25 L 75 25 L 75 75 L 25 75 Z", [(12, 50), (50, 50)]),
    ("opposite ways", (140, 20), (100, 100), SQUARE + "M 25 25 L 25 75 L 75 75 L 75 25 Z", [(12, 50), (50, 50)]),
    ("crossing", (260, 20), (100, 100), "M 0 0 L 70 0 L 70 70 L 0 70 Z M 30 30 L 100 30 L 100 100 L 30 100 Z",
     [(15, 15), (50, 50), (85, 85)]),
    ("star", (380, 20), (100, 100), "M 50 0 L 80 100 L 0 38 L 100 38 L 20 100 Z", [(50, 20), (50, 55)]),
    ("open", (20, 160), (100, 100), "M 0 100 L 50 0 L 100 100", [(50, 60), (50, 99.5), (25, 50)]),
    ("open curve", (380, 160), (100, 50), "M 0 50 Q 50 -50 100 50", [(50, 25), (50, 49.5), (50, 0)]),
    ("no height", (140, 200), (100, 0), "M 0 0 L 100 0", [(50, 0)]),
    ("no width", (260, 160), (0, 100), "M 0 0 L 0 100", [(0, 50)]),
    ("brace", (520, 20), (60, 240), "leftBrace", [(30, 10), (30, 90), (55, 10), (0, 120)]),
    ("stretched", (640, 20), (60, 240), "M 0 0 L 60 0 L 60 60 L 0 60 Z",
     [(0.6, 120), (1.8, 120), (30, 0.6), (30, 1.8), (30, 3)]),
]
#: A chart series' properties: a line stated 6 pt, and none.
CHART_LINES = {"6 pt": '<c:spPr><a:ln w="76200"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln></c:spPr>',
               "none stated": ""}
#: How thick the shapes beside each are in the window, in points.
BESIDE = {"6 pt": 6, "none stated": 1.5}
#: The size of a path that is not its shape's.
PATH_SIZE = {"stretched": (60, 60)}
FILL, LINE = (0x44, 0x72, 0xC4), (0, 0, 0)


def deck(shapes: str | None = None, line_default: bool = True) -> bytes:
    """plan.pptx, its first slide holding ``shapes`` alone, its theme with its default for lines or not."""
    out = io.BytesIO()
    with zipfile.ZipFile(PLAN) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as target:
        for name in source.namelist():
            data = source.read(name)
            if "theme/theme" in name and not line_default:
                text = re.sub(r"<a:objectDefaults>.*?</a:objectDefaults>", "<a:objectDefaults/>", data.decode(), flags=re.S)
                data = text.encode()
            if shapes is not None and name == SLIDE:
                head, rest = data.decode().split("<p:spTree>")
                group = ('<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>'
                         "<p:grpSpPr/>")
                data = (head + group + shapes + "</p:spTree>" + rest.split("</p:spTree>")[1]).encode()
            target.writestr(name, data)
    return out.getvalue()


def chart_line(line: str, beside: float | None = None) -> bytes:
    """The chart gallery, its first chart one flat line, its properties `line`; for the window, moved
    to the middle, a flat freeform `beside` pt thick and a rectangle as high under it."""
    values = "".join(f'<c:pt idx="{n}"><c:v>5</c:v></c:pt>' for n in range(3))
    numbers = f'<c:numLit><c:formatCode>General</c:formatCode><c:ptCount val="3"/>{values}</c:numLit>'
    axis = ('<c:axId val="{0}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="1"/>'
            '<c:axPos val="{2}"/><c:crossAx val="{1}"/>')
    chart = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace '
             'xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" '
             'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart><c:autoTitleDeleted val="1"/>'
             '<c:plotArea><c:layout/><c:lineChart><c:grouping val="standard"/><c:ser><c:idx val="0"/><c:order val="0"/>'
             f'{line}<c:marker><c:symbol val="none"/></c:marker><c:val>{numbers}</c:val><c:smooth val="0"/></c:ser>'
             f'<c:axId val="1"/><c:axId val="2"/></c:lineChart><c:catAx>{axis.format(1, 2, "b")}</c:catAx>'
             f'<c:valAx>{axis.format(2, 1, "l")}</c:valAx></c:plotArea></c:chart></c:chartSpace>')
    out = io.BytesIO()
    with zipfile.ZipFile(GALLERY) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as target:
        for name in source.namelist():
            data = chart if name == "ppt/charts/chart1.xml" else source.read(name)
            if name == SLIDE and beside is not None:
                black = '<a:solidFill><a:srgbClr val="000000"/></a:solidFill>'
                line = freeform(201, "line", (300, 215), (120, 0), "M 0 0 L 120 0").replace(
                    '<a:ln w="25400">', f'<a:ln w="{int(beside * EMU)}">')
                bar = freeform(202, "bar", (300, 235), (120, 10), "rect").replace(
                    f'cy="{10 * EMU}"', f'cy="{int(beside * EMU)}"')
                bar = re.sub(r"<a:solidFill>.*</a:ln>", f"{black}<a:ln><a:noFill/></a:ln>", bar)
                data = data.decode().replace("<a:off x='457200' y='584200'/>", "<a:off x='2743200' y='1524000'/>")
                data = data.replace("</p:spTree>", f"{line}{bar}</p:spTree>")
            target.writestr(name, data)
    return out.getvalue()


def thickness(at) -> float:
    """How much of the page at 200 pt from the left, below its title, is ink, in points."""
    column = [at(200, y / 10) for y in range(400, 4000)]
    ink = [255 - min(colour) for colour in column]
    return round(sum(ink) / max(ink) / 10, 2)


def on_screen(png: Path) -> list[float]:
    """The lines in the slide pane's middle columns, top down, each its height over the last's (the
    rectangle's)."""
    from PIL import Image

    image = Image.open(png).convert("RGB")
    heights: list[float] = []
    run: list[int] = []
    for y in range(285, 1380):  # line_width_probe's pane
        ink = 255 - min(image.getpixel((1350, y)))
        if ink > 5:
            run.append(ink)
        elif run:
            heights.append(sum(run) / max(run))
            run = []
    return [round(h / heights[-1], 3) for h in heights]


def autoshapes() -> list[str]:
    """Every autoshape PowerPoint's scripting dictionary names."""
    names = subprocess.run(["sdef", str(oracle.POWERPOINT_APP)], capture_output=True, text=True, check=True).stdout
    found = sorted(set(re.findall(r'<enumerator name="(autoshape [^"]+)"', names)))
    return [n for n in found if n not in ("autoshape shape type unset", "autoshape not primitive")]


def insertion() -> str:
    """The script that inserts each of them on the first slide, named after its type."""
    steps = [f"""      try
        set made to make new shape at end of slide 1 of opened with properties {{auto shape type:{n}, left position:100, top:100, width:120, height:80}}
        set name of made to "p|{n}"
      end try""" for n in autoshapes()]
    return INSERT % "\n".join(steps)


def styles(saved: bytes) -> list[dict]:
    """The presets inserted, by the style PowerPoint wrote for them."""
    with zipfile.ZipFile(io.BytesIO(saved)) as z:
        slide = z.read(SLIDE).decode()
    groups: dict[str, list[str]] = {}
    for shape in re.findall(r"<p:sp>.*?</p:sp>", slide, re.S):
        if 'name="p|' not in shape:
            continue
        style = re.search(r"<p:style>.*?</p:style>", shape, re.S).group(0)
        stated = re.sub(r".*</a:prstGeom>|</p:spPr>.*", "", shape, flags=re.S)
        said = {"properties": stated}
        for tag in ("lnRef", "fillRef", "effectRef", "fontRef"):
            idx, colour = re.search(rf'<a:{tag} idx="(\w+)">(.*?)</a:{tag}>', style, re.S).groups()
            shade = re.search(r'<a:shade val="(\d+)"', colour)
            said[tag] = [idx, re.search(r'val="(\w+)"', colour).group(1)] + ([shade.group(1)] if shade else [])
        groups.setdefault(json.dumps(said), []).append(re.search(r'prst="(\w+)"', shape).group(1))
    return [{**json.loads(key), "presets": sorted(set(presets))} for key, presets in groups.items()]


def freeform(shape_id: int, name: str, place: tuple, size: tuple, data: str) -> str:
    outline = f'<a:prstGeom prst="{data}"><a:avLst/></a:prstGeom>' if data.isalpha() else drawn(PATH_SIZE.get(name, size), data)
    (x, y), (w, h) = place, size
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{shape_id}" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm>'
            f'<a:off x="{x * EMU}" y="{y * EMU}"/><a:ext cx="{w * EMU}" cy="{h * EMU}"/></a:xfrm>{outline}'
            '<a:solidFill><a:srgbClr val="4472C4"/></a:solidFill>'
            '<a:ln w="25400"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></p:spPr></p:sp>')


def drawn(size: tuple, data: str) -> str:
    """Path data as a custom geometry."""
    points = iter(data.split())
    body = ""
    tags = {"M": ("moveTo", 1), "L": ("lnTo", 1), "Q": ("quadBezTo", 2), "Z": ("close", 0)}
    for letter in points:
        tag, count = tags[letter]
        inner = "".join(f'<a:pt x="{int(next(points)) * EMU}" y="{int(next(points)) * EMU}"/>' for _ in range(count))
        body += f"<a:{tag}>{inner}</a:{tag}>"
    w, h = size
    return ('<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="l" t="t" r="r" b="b"/><a:pathLst>'
            f'<a:path w="{w * EMU}" h="{h * EMU}">{body}</a:path></a:pathLst></a:custGeom>')


def pixels(pdf: Path, points: int = 960, width: int = 3840):
    """The PDF's first page, `points` wide, as a function from a place in points to its colour."""
    with tempfile.TemporaryDirectory() as folder:
        bmp = Path(folder) / "page.bmp"
        subprocess.run(["sips", "-s", "format", "bmp", str(pdf), "--resampleWidth", str(width), "--out", str(bmp)],
                       check=True, capture_output=True)
        data = bmp.read_bytes()
    start = struct.unpack_from("<I", data, 10)[0]
    across, down, _, depth = struct.unpack_from("<iiHH", data, 18)
    step = depth // 8
    row = (across * step + 3) // 4 * 4
    scale = across / points

    def at(x: float, y: float) -> tuple[int, int, int]:
        line = int(y * scale)
        line = line if down < 0 else abs(down) - 1 - line
        blue, green, red = data[start + line * row + int(x * scale) * step:][:3]
        return red, green, blue
    return at


def what(colour: tuple[int, int, int]) -> str:
    near = lambda other: max(abs(a - b) for a, b in zip(colour, other)) < 40  # noqa: E731
    return "line" if near(LINE) else "fill" if near(FILL) else "nothing" if near((255, 255, 255)) else str(colour)


def main() -> int:
    version = APP.exists() and plistlib.loads(APP.read_bytes()).get("CFBundleShortVersionString")
    stamp = {"powerpoint": version, "date": date.today().isoformat()}
    paths = deck("".join(freeform(2 + n, *case[:4]) for n, case in enumerate(PATHS)))
    with oracle.session() as ppt:
        ppt.launch()
        inserted = {key: ppt.run_script(insertion(), deck(line_default=default), name="inserted-shapes", tag=tag, timeout=900)
                    for key, default, tag in (("theme with lnDef", True, "with"), ("theme without lnDef", False, "without"))}
        drawn = ppt.export_pdf(paths, name="freeform-paths")
        charted = {key: ppt.export_pdf(chart_line(line), name="freeform-chart-line")
                   for key, line in CHART_LINES.items()}
        shown = {key: ppt.capture_window(SHOW, chart_line(line, BESIDE[key]), name="freeform-chart-line")
                 for key, line in CHART_LINES.items()}
    for outcome in (*inserted.values(), drawn, *charted.values(), *shown.values()):
        if not outcome:
            print(f"{outcome.outcome}: {outcome.detail}", file=sys.stderr)
            return 1
    record = {"_about": "The style PowerPoint writes for each autoshape its scripting inserts, the presets grouped by it: "
                        "each reference's index and colour (and shade), and what the shape's properties state after its "
                        "geometry. Regenerate with crates/ooxml-oracle/powerpoint/probes/freeform_probe.py.", **stamp,
              "styles": {key: styles(outcome.path.read_bytes()) for key, outcome in inserted.items()}}
    (OBSERVATIONS / "inserted-shapes.json").write_text(json.dumps(record, indent=1) + "\n")
    at = pixels(drawn.path)
    cases = [{"name": name, "path": data, "path_size": PATH_SIZE.get(name, size), "size": size,
              "looked": [{"at": spot, "is": what(at(place[0] + spot[0], place[1] + spot[1]))} for spot in spots]}
             for name, place, size, data, spots in PATHS]
    record = {"_about": "Custom geometries, and one preset, as PowerPoint draws them (PDF export): what is at places in the path's own "
                        "points; each filled 4472C4 with a black outline of 2 pt. Regenerate with "
                        "crates/ooxml-oracle/powerpoint/probes/freeform_probe.py.", **stamp, "cases": cases,
              "chart_line": {key: thickness(pixels(outcome.path, GALLERY_WIDE)) for key, outcome in charted.items()},
              "on_screen": {"_about": "chart line, freeform, rectangle: heights over the rectangle's",
                            **{key: on_screen(outcome.path) for key, outcome in shown.items()}}}
    (OBSERVATIONS / "freeform-paths.json").write_text(json.dumps(record, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
