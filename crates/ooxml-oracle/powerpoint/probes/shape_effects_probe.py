#!/usr/bin/env python3
"""What PowerPoint writes for a shape's shadow, soft edge and gradient from the middle, and how
it draws them (decision ``shape-effects-2026-12-24``).

Made-up decks: sample.pptx with slide 1 replaced (4 by 3 inches, white) and its theme's third
effect style a shadow and a glow in ``phClr``.

- ``written``: shapes changed through the object model (each shadow preset of the 2007 gallery,
  a soft edge, a gradient from the centre and from a corner, a shadow off and a soft edge on over
  a theme's effects, a shadow on a group) and saved: the shapes' properties as written;
- ``fits``: how a shadow's blur and a soft edge fall away, at four radii and two zooms;
- ``alpha``: how dark a shadow of 18, 35 and 100 % is over white and over dark grey;
- ``drawn``: one shape a deck, captured on screen at 200 % (4 device pixels a point).

    python3 shape_effects_probe.py make DIR      # the decks
    python3 shape_effects_probe.py measure DIR   # PowerPoint, under its lock
"""

from __future__ import annotations

import hashlib
import io
import json
import math
import plistlib
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import bevel_probe  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

EMU = 12700
STYLE3 = ('<a:effectStyle><a:effectLst><a:glow rad="101600"><a:schemeClr val="phClr"><a:alpha val="40000"/></a:schemeClr></a:glow>'
          '<a:outerShdw blurRad="63500" dist="50800" dir="2700000" algn="tl" rotWithShape="0"><a:schemeClr val="phClr">'
          '<a:shade val="50000"/><a:alpha val="60000"/></a:schemeClr></a:outerShdw></a:effectLst></a:effectStyle>')
NO_LINE = "<a:ln><a:noFill/></a:ln>"
BLUE = '<a:solidFill><a:srgbClr val="4472C4"/></a:solidFill>'


def stops(path: str, colours: str = "") -> str:
    middle = "" if path == "lin" else f'<a:path path="{path}"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path>'
    given = colours or '<a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs>'
    return f'<a:gradFill rotWithShape="1"><a:gsLst>{given}</a:gsLst>{middle}<a:tileRect/></a:gradFill>'


def shadow(blur: float, dist: float, degrees: float, alpha: int, extra: str = 'algn="ctr" rotWithShape="0"') -> str:
    return (f'<a:outerShdw blurRad="{round(blur * EMU)}" dist="{round(dist * EMU)}" dir="{round(degrees * 60000)}" {extra}>'
            f'<a:srgbClr val="000000"><a:alpha val="{alpha * 1000}"/></a:srgbClr></a:outerShdw>')


def shape(box: tuple[float, float, float, float], fill: str = BLUE, effects: str = "", geometry: str = "rect", turn: str = "",
          ref: str = "", text: str = "", number: int = 2, line: str = NO_LINE) -> str:
    x, y, w, h = (round(v * EMU) for v in box)
    style = ('<p:style><a:lnRef idx="0"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="0"><a:schemeClr val="accent1"/></a:fillRef>'
             f'<a:effectRef idx="{ref}"><a:schemeClr val="accent2"/></a:effectRef><a:fontRef idx="minor"/></p:style>') if ref else ""
    body = (f'<p:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="2800" b="1">'
            f'<a:solidFill><a:srgbClr val="C00000"/></a:solidFill></a:rPr><a:t>{text}</a:t></a:r></a:p></p:txBody>') if text else ""
    listed = f"<a:effectLst>{effects}</a:effectLst>" if effects else ""
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{number}" name="Probe {number}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm{turn}>'
            f'<a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="{geometry}"><a:avLst/></a:prstGeom>'
            f'{fill}{line}{listed if effects != "empty" else "<a:effectLst/>"}</p:spPr>{style}{body}</p:sp>')


def connector(effects: str) -> str:
    return ('<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="2" name="Probe"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm>'
            f'<a:off x="{54 * EMU}" y="{100 * EMU}"/><a:ext cx="{180 * EMU}" cy="0"/></a:xfrm><a:prstGeom prst="line"><a:avLst/></a:prstGeom>'
            f'<a:ln w="{6 * EMU}">{BLUE}</a:ln><a:effectLst>{effects}</a:effectLst></p:spPr></p:cxnSp>')


def group(effects: str) -> str:
    frame = f'<a:off x="{54 * EMU}" y="{45 * EMU}"/><a:ext cx="{180 * EMU}" cy="{126 * EMU}"/>'
    inner = f'<a:chOff x="{54 * EMU}" y="{45 * EMU}"/><a:chExt cx="{180 * EMU}" cy="{126 * EMU}"/>'
    members = shape((54, 45, 80, 60), number=3) + shape((134, 95, 100, 76), number=4, geometry="ellipse")
    return ('<p:grpSp><p:nvGrpSpPr><p:cNvPr id="2" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>'
            f'<a:xfrm>{frame}{inner}</a:xfrm>{f"<a:effectLst>{effects}</a:effectLst>" if effects else ""}</p:grpSpPr>{members}</p:grpSp>')


BOX = (54.0, 45.0, 180.0, 126.0)
SOFT = shadow(12, 8, 45, 50)
INNER = shadow(18, 8, 0, 90, "").replace("outerShdw", "innerShdw").replace(" >", ">")


def drawn() -> dict[str, str]:
    turned, flipped = ' rot="1800000"', ' flipH="1" flipV="1"'
    edge = '<a:softEdge rad="{}"/>'.format
    out = {
        "shadow": shape(BOX, effects=SOFT),
        "shadow-wide": shape(BOX, effects=shadow(30, 0, 0, 100)),
        "shadow-turned": shape((84, 60, 120, 90), effects=SOFT, turn=turned),
        "shadow-turned-with": shape((84, 60, 120, 90), effects=shadow(12, 8, 45, 50, 'algn="ctr"'), turn=turned),
        "shadow-flipped": shape(BOX, effects=SOFT, turn=flipped, geometry="rtTriangle"),
        "shadow-flipped-with": shape(BOX, effects=shadow(12, 8, 45, 50, 'algn="ctr"'), turn=flipped, geometry="rtTriangle"),
        "shadow-text": shape(BOX, fill="<a:noFill/>", effects=shadow(3, 6, 45, 60), text="Shadow"),
        "shadow-filled-text": shape(BOX, effects=shadow(3, 6, 45, 60), text="Shadow"),
        "shadow-line": connector(shadow(4, 10, 90, 60)),
        "shadow-group": group(SOFT),
        "inner": shape(BOX, effects=INNER),
        "inner-turned": shape((84, 60, 120, 90), effects=INNER, turn=turned),
        "theme": shape(BOX, ref="3"),
        "theme-empty": shape(BOX, ref="3", effects="empty"),
        "soft": shape(BOX, effects=edge(10 * EMU)),
        "soft-wide": shape(BOX, effects=edge(25 * EMU)),
        "soft-over": shape((54, 90, 180, 40), effects=edge(25 * EMU)),
        "soft-text": shape((54, 45, 180, 60), effects=edge(15 * EMU), text="Shadow"),
        "soft-shadow": shape(BOX, effects=SOFT + edge(10 * EMU)),
    }
    for path in ("circle", "rect", "shape"):
        out |= {f"{path}-{on}": shape(BOX, fill=stops(path), geometry=on) for on in ("rect", "ellipse", "roundRect")}
    clear = '<a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"><a:alpha val="0"/></a:srgbClr></a:gs>'
    out["circle-clear"] = shape(BOX, fill=stops("circle", clear))
    corner = '<a:fillToRect r="100000" b="100000"/>'
    middle = '<a:fillToRect l="50000" t="50000" r="50000" b="50000"/>'
    for path in ("circle", "rect"):
        out[f"{path}-corner"] = shape(BOX, fill=stops(path).replace(middle, corner))
    three = ('<a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="50000"><a:srgbClr val="00FF00"/></a:gs>'
             '<a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs>')
    out["circle-three"] = shape(BOX, fill=stops("circle", three))
    out["linear"] = shape(BOX, fill=stops("circle").replace(f'<a:path path="circle">{middle}</a:path>', '<a:lin ang="0" scaled="0"/>'))
    return out


def written() -> tuple[str, list[str]]:
    """The slide of the ``written`` deck, and the changes its script makes, shape by shape."""
    steps, shapes = [], []

    def add(xml: str, change: str) -> None:
        shapes.append(xml)
        steps.append(f"set s to shape {len(shapes)} of slide 1 of opened\n{change}")

    def at(ref: str = "", effects: str = "") -> str:
        k = len(shapes)
        return shape((10 + 34 * (k % 8), 10 + 30 * (k // 8), 26, 20), ref=ref, effects=effects, number=10 + k)

    for preset in range(21, 30):
        add(at(), f"set shadow type of shadow format of s to shadow{preset}")
    add(at(), "set visible of shadow format of s to true")
    add(at(), "set blur of shadow format of s to 12\nset offset X of shadow format of s to 0\nset offset Y of shadow format of s to 6\n"
              "set transparency of shadow format of s to 0.7")
    add(at(), "set soft edge type of soft edge format of s to soft edge type3")
    add(at(ref="3"), "set visible of shadow format of s to false")
    add(at(ref="3"), "set soft edge type of soft edge format of s to soft edge type3")
    add(at(ref="3"), "set visible of shadow format of s to true")
    add(at(effects=SOFT), "set visible of shadow format of s to false")
    add(at(effects=SOFT + '<a:softEdge rad="63500"/>'), "set soft edge type of soft edge format of s to no soft edge")
    for style in ("from center gradient", "from corner gradient"):
        add(at(), f"two color gradient (fill format of s) style {style} variant 1")
    shapes.append(group(""))
    steps.append(f"set s to shape {len(shapes)} of slide 1 of opened\nset shadow type of shadow format of s to shadow21")
    return "".join(shapes), steps


def change(steps: list[str]) -> str:
    """The script that makes the changes, each on its own (one that fails is said), and saves."""
    made = "\n".join(f'try\n{step}\non error m\nset said to said & "{k}: " & m & linefeed\nend try' for k, step in enumerate(steps))
    return f'''on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set inFile to POSIX file inputPath
  set outFile to POSIX file outputPath
  set said to ""
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      activate
      open inFile
      set opened to missing value
      repeat with i from 1 to count of presentations
        if (full name of presentation i as text) is inputPath then set opened to presentation i
      end repeat
      if opened is missing value then error "no presentation matched " & inputPath
{made}
      save opened in outFile as save as Open XML presentation
      repeat with i from (count of presentations) to 1 by -1
        set candidate to presentation i
        if (full name of candidate as text) is in {{inputPath, outputPath}} then close candidate saving no
      end repeat
    end tell
  end timeout
  return said
end run'''


def deck(shapes: str) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(bevel_probe.deck(bevel_probe.slide(shapes)))) as src, zipfile.ZipFile(out, "w") as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            if item.filename == "ppt/theme/theme1.xml":
                text = data.decode()
                last = text.rindex("<a:effectStyle>")
                data = (text[:last] + STYLE3 + text[text.index("</a:effectStyleLst>"):]).encode()
            dst.writestr(zipfile.ZipInfo(item.filename, (1980, 1, 1, 0, 0, 0)), data, zipfile.ZIP_DEFLATED)
    return out.getvalue()


def make(folder: Path) -> int:
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "written.pptx").write_bytes(deck(written()[0]))
    for name, xml in drawn().items():
        (folder / f"{name}.pptx").write_bytes(deck(xml))
    return 0


def saved_properties(path: Path) -> list[str]:
    """Each shape's fill and effects as saved, in order (the changed shapes and the group)."""
    slide = zipfile.ZipFile(path).read("ppt/slides/slide1.xml").decode()
    slide = slide[slide.index("</p:grpSpPr>") + 1:]
    kept = r"<a:gradFill.*?</a:gradFill>|<a:effectLst/>|<a:effectLst>.*?</a:effectLst>|<a:effectDag.*?</a:effectDag>"
    return ["".join(re.findall(kept, p, re.S)) for p in re.findall(r"<p:(?:grpS|s)pPr.*?</p:(?:grpS|s)pPr>", slide, re.S)]


#: The radii (points) a shadow's blur and a soft edge are fitted at, and the zooms (percent).
RADII = {"shadow": (4, 12, 30, 60), "soft": (3, 10, 25, 30)}
ZOOMS = (100, 200)


def spread(path: Path, kind: str, radius: int, zoom: int) -> dict[str, float]:
    """The normal curve nearest to how a blur falls away across the shape's left and right edges: its
    standard deviation and, of a soft edge, how far in its middle lies, both as shares of
    ``radius``, and the mean distance from it (0-1); a retina capture has ``zoom / 50`` pixels a point."""
    from PIL import Image

    image = Image.open(path).convert("RGB")
    blue = [(x, y) for x in range(520, image.width, 4) for y in range(290, 1380, 4) if abs(image.getpixel((x, y))[0] - 77) < 4
            and abs(image.getpixel((x, y))[2] - 190) < 6]
    across, down = ((min(v) + max(v)) // 2 for v in zip(*blue))
    unit, half = zoom / 50, BOX[2] / 2 * zoom / 50
    # from the edge outwards (a shadow) or two radii in (a soft edge), over rows round the middle, which evens out the
    # screen's dither
    span = range(round(half) + 2, round(half + 1.5 * radius * unit)) if kind == "shadow" else \
        range(round(max(half - 2 * radius * unit, 0)), round(half + radius * unit))

    def red(x: int) -> float:
        return sum(image.getpixel((min(max(across + x * way, 0), image.width - 1), down + k))[0]
                   for way in (1, -1) for k in range(-16, 16)) / 64
    whole = 255 if kind == "shadow" else 255 - 77
    curve = [((half - x - 0.5) / unit / radius, min((255 - red(x)) / whole, 1)) for x in span]

    def off(deviation: float, inset: float) -> float:
        return sum(abs(v - (1 + math.erf((z - inset) / deviation / 2**0.5)) / 2) for z, v in curve) / len(curve)
    insets = [0.0] if kind == "shadow" else [k / 50 for k in range(75)]
    error, deviation, inset = min((off(d / 50, n), d / 50, n) for d in range(8, 40) for n in insets)
    return {"deviation": deviation} | ({"inset": inset} if kind == "soft" else {}) | {"off": round(error, 4)}


def fits(ppt) -> list[dict]:
    rows = []
    for kind, radii in RADII.items():
        for radius in radii:
            effects = shadow(radius, 0, 0, 100) if kind == "shadow" else f'<a:softEdge rad="{radius * EMU}"/>'
            data = deck(shape(BOX, effects=effects))
            for zoom in ZOOMS:
                show = bevel_probe.SHOW.replace("set zoom of view of w to 200", f"set zoom of view of w to {zoom}")
                shot = ppt.capture_window(show, data, name=f"effects-fit-{kind}-{radius}-{zoom}")
                found = spread(shot.path, kind, radius, zoom) if shot else {"failed": shot.detail}
                rows.append({"kind": kind, "radius": radius, "zoom": zoom} | found)
                print(rows[-1], flush=True)
    return rows


#: A shadow's opacities (percent), and the greys behind it: greys read the same on every display.
ALPHAS, BEHIND = (18, 35, 100), ("FFFFFF", "404040")


def faint(grey: str) -> bytes:
    """Three boxes 90 points left of their shadows, one opacity each, over ``grey``."""
    behind = shape((0, 0, 288, 216), fill=f'<a:solidFill><a:srgbClr val="{grey}"/></a:solidFill>', number=9)
    return deck(behind + "".join(shape((30, 20 + 64 * k, 60, 44), effects=shadow(4, 90, 0, alpha), number=2 + k)
                                 for k, alpha in enumerate(ALPHAS)))


def flat(image, blue, grey: str, unit: float) -> list[dict]:
    """The colour in the middle of each shadow of ``faint``, and what mixing the stored values
    straight gives; ``blue`` says whether a pixel is a box's."""
    columns = [x for x in range(0, image.width, 4) if blue(image.getpixel((x, round(image.height / 2))))]
    rows = [y for y in range(0, image.height, 2) if blue(image.getpixel(((min(columns) + max(columns)) // 2, y)))]
    starts = [y for i, y in enumerate(rows) if i == 0 or y - rows[i - 1] > 8]
    across, found, behind = (min(columns) + max(columns)) // 2 + round(90 * unit), [], int(grey[:2], 16)
    for alpha, top in zip(ALPHAS, starts):
        near = [image.getpixel((across + i, top + round(22 * unit) + k)) for i in range(-16, 16) for k in range(-16, 16)]
        found.append({"behind": grey, "alpha": alpha, "straight": round(behind * (1 - alpha / 100), 1),
                      "shown": [round(sum(v[c] for v in near) / len(near), 1) for c in range(3)]})
    return found


def alphas(ppt) -> list[dict]:
    from PIL import Image

    rows = []
    for grey in BEHIND:
        shot = ppt.capture_window(bevel_probe.SHOW, faint(grey), name=f"effects-alpha-{grey}")
        image = Image.open(shot.path).convert("RGB")
        rows += flat(image.crop((520, 290, image.width, 1380)), lambda v: abs(v[0] - 77) < 6 and abs(v[2] - 190) < 8, grey, 4)
        print(rows[-3:], flush=True)
    return rows


#: How a capture is compared with a drawing: the drawing's sRGB in linear light times this matrix is
#: the display's.  Its blue is the flat pure-blue end of ``linear``, captured (0, 32, 244); without
#: it every blue looks 32 levels off in green, which is the display and not the mixing.
DISPLAY = [[0.8225, 0.1774, 0], [0.0332, 0.9669, 0.0144], [0.0171, 0.0724, 0.9047]]
KNOWN = ("shape in a rounded rectangle: PowerPoint rounds the rings' corners a little, we draw rect's; at most 55 levels off "
         "away from the outline, mean 4.0/0.4/1.0 (red/green/blue); in an ellipse the rings are the ellipse's, as drawn")


def measure(folder: Path) -> int:
    import oracle

    make(folder)
    steps, rows = written()[1], []
    with oracle.session() as ppt:
        ppt.launch()
        saved = ppt.run_script(change(steps), (folder / "written.pptx").read_bytes(), name="effects-written", tag="saved", timeout=240)
        print(saved.outcome, saved.detail, flush=True)
        for name in drawn():
            data = (folder / f"{name}.pptx").read_bytes()
            shot = ppt.capture_window(bevel_probe.SHOW, data, name=f"effects-{name}")
            rows.append({"case": name, "deck_sha256": hashlib.sha256(data).hexdigest(),
                         "capture": shot.path.name if shot else f"{shot.outcome}: {shot.detail}"})
            print(rows[-1], flush=True)
        fitted, faded = fits(ppt), alphas(ppt)
    properties = saved_properties(saved.path) if saved else []
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/shape_effects_probe.py.",
           "observation": "shape-effects-2026-12-24", "powerpoint": plistlib.loads(APP.read_bytes())["CFBundleShortVersionString"],
           "platform": "macOS", "locale": "en_US", "date": date.today().isoformat(),
           "written": [{"change": step.split("\n", 1)[1], "properties": p} for step, p in zip(steps, properties)],
           "failed": saved.detail, "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "drawn": rows,
           "display": {"linear_srgb_to_shown": DISPLAY, "from": "linear"}, "known_difference": KNOWN,
           "fits": fitted, "fits_say": "shares of the radius; drawn as deviation 1/3 and inset 0.88", "alpha": faded}
    (OBSERVATIONS / "shape-effects.json").write_text(json.dumps(out, indent=1) + "\n")
    return 0 if saved and all(r["capture"].endswith(".png") for r in rows) else 1


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("make", "measure"):
        raise SystemExit(__doc__)
    raise SystemExit({"make": make, "measure": measure}[sys.argv[1]](Path(sys.argv[2])))
