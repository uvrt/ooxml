#!/usr/bin/env python3
"""How PowerPoint draws a line's corners, caps and dashes, and what of a shape grows with a
scaled group (decision ``line-join-2026-12-25``).

Made-up decks of one slide (4 by 3 inches, white, a magenta mark in two corners), captured on
screen at 200 % (4 device pixels a point).

- ``corners``: the ink in the square at a corner of a rectangle's line, by the join stated: all of
  it mitred, 0.79 round, 0.53 bevelled; also under a theme's bevelled line and a 3-D bevel;
- ``limits``: which corners of a mitred line reach past a bevel's, by ``a:miter@lim``;
- ``presets``: every preset with a round join, none and a mitred one: those drawn alike;
- ``groups``: one drawing in groups of other scales, against the one at 1;
- ``dashes``: the runs of ink along each preset dash, in line widths.

    python3 line_join_probe.py make DIR      # the decks
    python3 line_join_probe.py measure DIR   # PowerPoint, under its lock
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
from line_gradient_probe import BLACK, EMU, MAGENTA, RECT, custom, grey, shape  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

XSD = HERE.parents[2] / "ooxml-schema/xsd/ecma-376-5th-edition-transitional/dml-main.xsd"
NONE = "<a:noFill/>"
BLUE = BLACK.replace("000000", "9DC3E6")
JOINS = {"none": "", "round": "<a:round/>", "bevel": "<a:bevel/>", "miter": '<a:miter lim="800000"/>'}
RATIOS = (1.5, 2.5, 3.7, 4.6, 6, 7.6, 9, 12)
LIMITS = (None, 1, 2, 4, 5, 8, 10, 20)
SCALES = {"1": (1, 1), "3": (3, 3), "2": (2, 2), "half": (0.5, 0.5), "3x1": (3, 1), "1x2": (1, 2), "nested": (4, 4)}
DASHES = {"dash": 2, "dashDot": 4, "dot": 2, "lgDash": 2, "lgDashDot": 4, "lgDashDotDot": 6, "sysDash": 2, "sysDashDot": 4,
          "sysDashDotDot": 6, "sysDot": 2}
CAPS = {"flat": "", "round": ' cap="rnd"', "square": ' cap="sq"'}
STYLE = ('<p:style><a:lnRef idx="3"><a:srgbClr val="000000"/></a:lnRef><a:fillRef idx="0"><a:srgbClr val="000000"/></a:fillRef>'
         '<a:effectRef idx="0"><a:srgbClr val="000000"/></a:effectRef><a:fontRef idx="minor"/></p:style>')
SHADOW = ('<a:effectLst><a:outerShdw blurRad="25400" dist="76200" dir="2700000" algn="ctr" rotWithShape="0"><a:srgbClr val="C00000"/>'
          "</a:outerShdw></a:effectLst>")
PATTERN = f'<a:pattFill prst="wdUpDiag"><a:fgClr>{BLACK[13:-14]}</a:fgClr><a:bgClr><a:srgbClr val="FFFF00"/></a:bgClr></a:pattFill>'


def line(width: float, join: str = "", cap: str = "", dash: str = "", ends: str = "") -> str:
    dash = f'<a:prstDash val="{dash}"/>' if dash else ""
    return f'<a:ln w="{round(width * EMU)}"{cap}>{BLACK}{dash}{join}{ends}</a:ln>'


def preset(name: str) -> str:
    return f'<a:prstGeom prst="{name}"><a:avLst/></a:prstGeom>'


def with_(xml: str, extra: str) -> str:
    return xml.replace("</p:spPr>", extra + "</p:spPr>")


def presets() -> list[str]:
    return re.findall(r'enumeration value="(\w+)"', re.search(r'ST_ShapeType".*?</xsd:simpleType>', XSD.read_text(), re.S)[0])


def spot(k: int) -> tuple[float, float, float, float]:
    return 12 + k % 6 * 46, 12 + k // 6 * 40, 30, 24


def corners() -> dict[str, str]:
    """Rectangles 44 by 34 with an 8 pt line, each named."""
    box = lambda k: (16 + k % 4 * 68, 16 + k // 4 * 60, 44, 34)  # noqa: E731
    relief = bevel_probe.scene() + bevel_probe.sp3d(bevel_probe.bevel("T", 5, 5))
    out = [(j, shape(box(k), NONE, line=line(8, x))) for k, (j, x) in enumerate(JOINS.items())]
    out += [(f"theme bevel, {j}", shape(box(4 + k), NONE, line=x).replace("</p:spPr>", "</p:spPr>" + STYLE))
            for k, (j, x) in enumerate((("no a:ln", ""), ("a:ln of its own", '<a:ln w="101600"/>'), ("round", '<a:ln w="101600"><a:round/></a:ln>')))]
    out += [(f"3-D bevel, {j}", with_(shape(box(8 + k), BLUE, line=line(8, x)), relief)) for k, (j, x) in enumerate(JOINS.items())]
    return dict(out)


def grouped(scale: tuple[float, float], nested: bool) -> str:
    sx, sy = scale
    ends = '<a:headEnd type="oval"/><a:tailEnd type="triangle"/>'
    flat = custom(("M 0 0 L 100 0", ""))
    kids = (shape((6, 6, 60, 40), NONE, line=line(4)) + shape((86, 6, 60, 40), NONE, preset("triangle"), line(4, JOINS["miter"]))
            + shape((166, 6, 60, 40), BLUE, preset("roundRect"), line(2)) + shape((6, 66, 100, 0), NONE, flat, line(3, dash="dash"))
            + shape((126, 66, 90, 0), NONE, flat, line(3, ends=ends)) + with_(shape((6, 86, 50, 30), BLUE), SHADOW)
            + shape((76, 86, 60, 40), PATTERN, line=line(2)) + shape((6, 140, 60, 40), NONE, RECT, line(4), ' rot="1800000"')
            + with_(shape((96, 140, 60, 40), BLUE), '<a:effectLst><a:softEdge rad="101600"/></a:effectLst>'))
    for tag, a, b in (("off", "x", "y"), ("ext", "cx", "cy")):
        kids = re.sub(rf'<a:{tag} {a}="(\d+)" {b}="(\d+)"/>',
                      lambda m: f'<a:{tag} {a}="{round(int(m[1]) / sx)}" {b}="{round(int(m[2]) / sy)}"/>', kids)  # noqa: B023

    def group(inside: str, w: float, h: float, cw: float, ch: float) -> str:
        shape.number += 1  # type: ignore[attr-defined]
        at = f'<a:off x="0" y="0"/><a:ext cx="{round(w * EMU)}" cy="{round(h * EMU)}"/><a:chOff x="0" y="0"/><a:chExt cx="{round(cw * EMU)}" cy="{round(ch * EMU)}"/>'
        return (f'<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{shape.number}" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>'  # type: ignore[attr-defined]
                f"<p:grpSpPr><a:xfrm>{at}</a:xfrm></p:grpSpPr>{inside}</p:grpSp>")

    if nested:
        return group(group(kids, 120, 96, 60, 48), 240, 192, 120, 96)
    return group(kids, 240, 192, 240 / sx, 192 / sy)


def slides() -> dict[str, str]:
    out = {"corners": "".join(corners().values()), "limits": ""}
    for q, limit in enumerate(LIMITS):
        join = "<a:miter/>" if limit is None else f'<a:miter lim="{limit * 100000}"/>'
        for c, ratio in enumerate(RATIOS):
            half = math.asin(1 / ratio)
            across, down = 18 * math.cos(half), 18 * math.sin(half)
            out["limits"] += shape((6 + c * 35, 18 + q * 25 - down, across, 2 * down), NONE, custom(("M 0 0 L 100 50 L 0 100", "")), line(3, join))
    names = presets()
    for join in ("round", "none", "miter"):
        for page in range(0, len(names), 30):
            out[f"presets-{join}-{page // 30}"] = "".join(
                shape(spot(k), NONE, preset(p), line(3, JOINS[join])) for k, p in enumerate(names[page:page + 30]))
    out |= {f"group-{name}": grouped(scale, name == "nested") for name, scale in SCALES.items()}
    out |= {f"dash-{name}": "".join(shape((14, 14 + k * 20, 260, 0), NONE, custom(("M 0 0 L 100 0", "")), line(2, "", cap, d))
                                   for k, d in enumerate(DASHES)) for name, cap in CAPS.items()}
    marks = shape((0, 0, 3, 3), MAGENTA) + shape((285, 213, 3, 3), MAGENTA)
    return {name: xml + marks for name, xml in out.items()}


def deck(xml: str) -> bytes:
    """The deck of a slide, its theme's third line 8 pt and bevelled."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(bevel_probe.deck(bevel_probe.slide(xml)))) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item)
            if item.filename.startswith("ppt/theme/"):
                data = re.sub(rb'"38100"(.*?)</a:ln></a:lnStyleLst>', rb'"101600"\1<a:bevel/></a:ln></a:lnStyleLst>', data, flags=re.S)
            dst.writestr(item, data)
    return out.getvalue()


def make(folder: Path) -> int:
    folder.mkdir(parents=True, exist_ok=True)
    for name, xml in slides().items():
        (folder / f"{name}.pptx").write_bytes(deck(xml))
    return 0


def read(shots: dict[str, Path]) -> dict:
    """What the captures say."""
    import numpy as np

    ink = {name: (1 - image / 255, unit) for name, path in shots.items() for image, unit in [grey(path)]}
    found: dict = {"corners": {}, "limits": {}, "groups": {}, "dashes": {}}
    page, unit = ink["corners"]
    for n, name in enumerate(corners()):
        k = n + (n > 6)  # the second row holds three
        x, y = 16 + k % 4 * 68, 16 + k // 4 * 60
        x, y, size = round((x - 4) * unit), round((y - 4) * unit), round(4 * unit)
        found["corners"][name] = round(float((page[y:y + size, x:x + size] > 0.5).mean()), 2)
    page, unit = ink["limits"]
    for q, limit in enumerate(LIMITS):
        mitred = []
        for c, ratio in enumerate(RATIOS):
            tip = 6 + c * 35 + 18 * math.cos(math.asin(1 / ratio))
            row = page[round((18 + q * 25) * unit), round(tip * unit):round((tip + 8) * unit)]
            if (row > 0.5).sum() / unit > 1.8:  # a bevel reaches 1 pt at most, a mitre 2.2
                mitred.append(ratio)
        found["limits"][str(limit)] = mitred
    alike, unstated = [], []
    for page_, name in ((k // 30, (k % 30, name)) for k, name in enumerate(presets())):
        x, y, w, h = spot(name[0])
        views = {}
        for join in ("round", "none", "miter"):
            page, unit = ink[f"presets-{join}-{page_}"]
            views[join] = page[round((y - 7) * unit):round((y + h + 7) * unit), round((x - 7) * unit):round((x + w + 7) * unit)]
        other = lambda join: int((abs(views["round"] - views[join]) > 0.25).sum())  # noqa: E731, B023
        if other("miter") <= 3:
            alike.append(name[1])
        if other("none") > 3:
            unstated.append(name[1])
    found["presets"] = {"round_as_mitred": alike, "none_not_as_round": unstated}
    for name in SCALES:
        found["groups"][name] = int((abs(ink[f"group-{name}"][0] - ink["group-1"][0]) > 0.25).sum())
    for cap in CAPS:
        page, unit = ink[f"dash-{cap}"]
        for k, (dash, period) in enumerate(DASHES.items()):
            y = round((14 + k * 20) * unit)
            row = page[y - 1:y + 1].mean(0) > 0.5
            row[:round(6 * unit)] = False
            edges = np.flatnonzero(row[1:] != row[:-1]) + 1
            runs = np.diff(edges[:len(edges) // period * period]) / unit / 2
            # the first run and the last have the line's own caps
            runs = runs[period:len(runs) // period * period - period]
            found["dashes"][f"{dash}, {cap}"] = {"starts_pt": round(float(edges[0] / unit - 14), 2),
                                                "widths": [round(float(runs[n::period].mean()), 2) for n in range(period)]}
    return found


SAY = {
    "corners": "a line that states no join has round corners; the theme's line's join is taken where the shape states none; under a 3-D bevel "
               "every corner is mitred",
    "limits": "a:miter@lim is followed, 8 where it is not stated; past it the corner is bevelled",
    "presets": "of those drawn alike, the ones with corners are mitred: ooxml_render::rules::MITRED_PRESETS; the same outline as a freeform is round",
    "groups": "nothing but the boxes grows: pixels that differ from the drawing at 1",
    "dashes": "the presets' lengths; a round cap is part of its dash, a square one only at the line's two ends",
    "looked_at": "bent connectors, freeforms, pictures', letters', bars' and chart lines' outlines: round where no join is stated; "
                 "a table's borders: square corners whatever is stated",
    "known_differences": [
        "the screen cuts a mitred tip at the shape's box grown by the line's width; we draw it whole",
        "a picture's outline lies outside the picture; ours on its edge, cut to the picture's shape",
        "a letter's outline lies over its fill, its join followed; ours under it, mitred",
        "a table's outer corners are filled; ours are open by half a border",
        "a square cap at a dashed line's two ends is not drawn; a closed dashed line with a round or square cap starts elsewhere in its dash, "
        "and a dashed ellipse at another point",
    ],
}


def measure(folder: Path) -> int:
    import oracle

    make(folder)
    rows, shots = [], {}
    with oracle.session() as ppt:
        ppt.launch()
        for name in slides():
            data = (folder / f"{name}.pptx").read_bytes()
            shot = ppt.capture_window(bevel_probe.SHOW, data, name=f"line-join-{name}")
            rows.append({"case": name, "deck_sha256": hashlib.sha256(data).hexdigest(),
                         "capture": shot.path.name if shot else f"{shot.outcome}: {shot.detail}"})
            print(rows[-1], flush=True)
            if shot:
                shots[name] = shot.path
    if len(shots) < len(rows):  # a capture made is kept: run again
        return 1
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/line_join_probe.py.",
           "observation": "line-join-2026-12-25", "powerpoint": plistlib.loads(APP.read_bytes())["CFBundleShortVersionString"],
           "platform": "macOS", "locale": "en_US", "date": date.today().isoformat(), "says": SAY,
           "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "drawn": rows, **read(shots)}
    (OBSERVATIONS / "line-join.json").write_text(json.dumps(out, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("make", "measure"):
        raise SystemExit(__doc__)
    raise SystemExit({"make": make, "measure": measure}[sys.argv[1]](Path(sys.argv[2])))
