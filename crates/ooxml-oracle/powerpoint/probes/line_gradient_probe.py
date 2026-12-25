#!/usr/bin/env python3
"""How PowerPoint lays a linear gradient, and where and how large it draws arrowheads
(decision ``line-gradient-2026-12-25``).

Made-up decks of one slide (4 by 3 inches, white, a magenta mark in two corners), captured on
screen at 200 % (4 device pixels a point).

- ``linear``: a black, grey and white ramp is a plane over the slide; the least-squares plane
  through each box's pixels gives the ramp's direction and length;
- ``heads``: a black line's head drawn from its proportions and compared with the capture, the
  proportions changed until nothing is nearer;
- ``chords``: a head on a curve: the direction it points in, and the chord of the curve from the
  tip that has that direction;
- ``looked_at``: cases compared with our drawing by eye.

    python3 line_gradient_probe.py make DIR      # the decks
    python3 line_gradient_probe.py measure DIR   # PowerPoint, under its lock
"""

from __future__ import annotations

import hashlib
import itertools
import json
import math
import plistlib
import sys
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import bevel_probe  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

EMU = 12700
BLACK = '<a:solidFill><a:srgbClr val="000000"/></a:solidFill>'
MAGENTA = BLACK.replace("000000", "FF00FF")
RECT = '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>'
NO_LINE = "<a:ln><a:noFill/></a:ln>"
SIZES = {"sm": 2, "med": 3, "lg": 5}
KINDS = ("triangle", "stealth", "diamond", "oval", "arrow")
#: The proportions drawn, in units of the line's width (2 pt at least), by the stated size.
NOTCH = {"sm": 1, "med": 2, "lg": 3}
ARM = {"sm": 2, "med": 3, "lg": 4.5}
SPREAD = {"sm": 1.25, "med": 1.75, "lg": 2.5}


def shape(box: tuple[float, ...], fill: str, geometry: str = RECT, line: str = NO_LINE, turn: str = "") -> str:
    x, y, w, h = (round(v * EMU) for v in box)
    shape.number += 1  # type: ignore[attr-defined]
    number = shape.number  # type: ignore[attr-defined]
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{number}" name="Probe {number}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm{turn}>'
            f'<a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm>{geometry}{fill}{line}</p:spPr></p:sp>')


shape.number = 100  # type: ignore[attr-defined]


def ramp(angle: float, scaled: int = 0, turns: int = 1) -> str:
    stops = "".join(f'<a:gs pos="{p}"><a:srgbClr val="{c}"/></a:gs>' for p, c in ((0, "000000"), (50000, "808080"), (100000, "FFFFFF")))
    return (f'<a:gradFill rotWithShape="{turns}"><a:gsLst>{stops}</a:gsLst><a:lin ang="{round(angle * 60000)}" scaled="{scaled}"/>'
            "</a:gradFill>")


def line(width: float, kind: str, across: str, along: str, start: str = "") -> str:
    head = f'<a:headEnd type="{start}"/>' if start else ""
    return f'<a:ln w="{round(width * EMU)}">{BLACK}<a:miter lim="800000"/>{head}<a:tailEnd type="{kind}" w="{across}" len="{along}"/></a:ln>'


def custom(*paths: tuple[str, str]) -> str:
    """``M``, ``L``, ``C`` and ``Z`` data over 100 by 100, each path with its own attributes."""
    names = {"M": ("moveTo", 1), "L": ("lnTo", 1), "C": ("cubicBezTo", 3), "Z": ("close", 0)}
    out = ""
    for data, extra in paths:
        words = data.split()
        out += f'<a:path w="100" h="100"{extra}>'
        while words:
            name, count = names[words.pop(0)]
            points = "".join(f'<a:pt x="{words.pop(0)}" y="{words.pop(0)}"/>' for _ in range(count))
            out += f"<a:{name}>{points}</a:{name}>" if count else f"<a:{name}/>"
        out += "</a:path>"
    return ('<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l="0" t="0" r="r" b="b"/>'
            f"<a:pathLst>{out}</a:pathLst></a:custGeom>")


#: angle, scaled, rotWithShape, turned by, flipped left to right
LINEAR = [(0, 0, 1, 0, 0), (30, 0, 1, 0, 0), (60, 0, 1, 0, 0), (135, 0, 1, 0, 0), (30, 1, 1, 0, 0), (60, 1, 1, 0, 0),
          (45, 0, 1, 30, 0), (45, 0, 0, 30, 0), (45, 1, 0, 30, 0), (45, 0, 1, 0, 1), (45, 0, 0, 0, 1), (20, 0, 0, 30, 1)]
CHORDS = [("triangle", "med", "med"), ("triangle", "lg", "lg"), ("stealth", "med", "med"), ("stealth", "lg", "lg"),
          ("diamond", "sm", "lg"), ("oval", "sm", "lg"), ("arrow", "med", "med"), ("arrow", "med", "lg")]
CURVE = "M 0 0 C 40 0 100 0 100 100"


def cell(k: int) -> tuple[float, float, float, float]:
    return 8 + k % 3 * 94, 20 + k // 3 * 48, 84, 28


def slides() -> dict[str, str]:
    """The slides' shapes, a deck each."""
    out = {"linear": "".join(shape(cell(k), ramp(a, s, r), turn=f' rot="{t * 60000}" flipH="{f}"')
                             for k, (a, s, r, t, f) in enumerate(LINEAR))}
    for kind in KINDS:
        for width in (1, 3):
            out[f"head-{kind}-{width}"] = "".join(
                shape((20 + k % 3 * 90, 40 + k // 3 * 60, 60, 0), "<a:noFill/>", custom(("M 0 0 L 100 0", "")), line(width, kind, w, ln))
                for k, (w, ln) in enumerate((w, ln) for w in SIZES for ln in SIZES))
    for width in (1, 3):
        out[f"chord-{width}"] = "".join(
            shape((14 + k % 4 * 68, 20 + k // 4 * 90, 50, 50), "<a:noFill/>", custom((CURVE, "")), line(width, *c)) for k, c in enumerate(CHORDS))
    one, two, shut = ("M 0 10 L 100 10", ""), ("M 0 90 L 100 90", ""), "M 0 40 L 40 40 L 40 60 Z"
    cases = [custom(one, two), custom((one[0] + " " + two[0], "")), custom((f"{one[0]} {shut}", "")), custom(one, (shut, ""), two),
             custom((one[0], ' stroke="0"'), two), custom(("M 0 10 L 90 10 L 90 14", "")),
             *(f'<a:prstGeom prst="{p}"><a:avLst/></a:prstGeom>' for p in ("borderCallout1", "flowChartPredefinedProcess", "arc"))]
    out["paths"] = "".join(shape((20 + k % 3 * 90, 20 + k // 3 * 62, 60, 40), "<a:noFill/>", g, line(3, "triangle", "med", "med", "oval"))
                           for k, g in enumerate(cases))
    half = custom(("M 0 0 L 100 0 L 100 100 L 0 100 Z", ' fill="none"'), ("M 0 0 L 50 0 L 50 100 L 0 100 Z", ' stroke="0"'))
    out["bounds"] = (shape((20, 20, 100, 60), ramp(45), half) + shape((160, 20, 100, 60), ramp(45), RECT.replace('"rect"', '"can"'))
                     + shape((20, 120, 100, 60), "<a:noFill/>", line=f'<a:ln w="{10 * EMU}">{ramp(45)}</a:ln>'))
    marks = shape((0, 0, 3, 3), MAGENTA) + shape((285, 213, 3, 3), MAGENTA)
    return {name: xml + marks for name, xml in out.items()}


def make(folder: Path) -> int:
    folder.mkdir(parents=True, exist_ok=True)
    for name, xml in slides().items():
        (folder / f"{name}.pptx").write_bytes(bevel_probe.deck(bevel_probe.slide(xml)))
    return 0


def grey(path: Path):
    """The slide's green channel, and the pixels a point: it lies between its two marks."""
    import numpy as np
    from PIL import Image

    image = np.asarray(Image.open(path).convert("RGB")).astype(float)
    mark = (image[..., 0] > 200) & (image[..., 1] < 90) & (image[..., 2] > 200)
    mark[:, :300] = False
    down, across = np.nonzero(mark)
    return image[down.min():down.max() + 1, across.min():across.max() + 1, 1], (across.max() + 1 - across.min()) / 288


def linear(path: Path) -> list[dict]:
    import numpy as np

    image, unit = grey(path)
    y, x = (np.mgrid[:image.shape[0], :image.shape[1]] + 0.5) / unit
    rows = []
    for k, (angle, scaled, turns, turned, flipped) in enumerate(LINEAR):
        left, top, w, h = cell(k)
        turn, dx, dy = math.radians(turned), x - left - w / 2, y - top - h / 2
        inside = (abs(dx * math.cos(turn) + dy * math.sin(turn)) < w / 2 - 1) & (abs(dy * math.cos(turn) - dx * math.sin(turn)) < h / 2 - 1)
        plane = np.linalg.lstsq(np.stack([dx[inside], dy[inside], np.ones(inside.sum())], 1), image[inside] / 255, rcond=None)[0]
        if not turns:  # over the box the turned shape takes on the page
            c, s = abs(math.cos(turn)), abs(math.sin(turn))
            w, h = w * c + h * s, w * s + h * c
        stated = math.radians(angle)
        aim = math.atan2(w * math.sin(stated), h * math.cos(stated)) if scaled else stated
        length = w * abs(math.cos(aim)) + h * abs(math.sin(aim))
        shown = (math.pi - aim if flipped else aim) + turn if turns else aim
        rows.append({"angle": angle, "scaled": scaled, "rotWithShape": turns, "turned": turned, "flipped": flipped,
                     "direction": round(math.degrees(math.atan2(plane[1], plane[0])) % 360, 1), "length": round(1 / math.hypot(*plane[:2]), 1),
                     "rule": [round(math.degrees(shown) % 360, 1), round(length, 1)]})
    return rows


def corners(kind: str, p: list[float], unit: float, width: float) -> tuple[list, list, float]:
    """A head's polygons, its strokes' round ends and where its line ends; the tip at 0, 0, along +x."""
    along, half = p[0] * unit, p[1] * unit
    if kind == "triangle":
        return [[(0, 0), (-along, half), (-along, -half)]], [], along
    if kind == "stealth":
        return [[(0, 0), (-along, half), (-p[2] * unit, 0), (-along, -half)]], [], p[2] * unit
    if kind in ("diamond", "oval"):
        steps = 4 if kind == "diamond" else 48
        turns = [2 * math.pi * k / steps for k in range(steps)]
        return [[(along / 2 * math.cos(t), half * math.sin(t)) for t in turns]], [], 0
    slope = math.atan2(half, along)
    inset, nx, ny = width / 2 / math.sin(slope), math.sin(slope) * width / 2, math.cos(slope) * width / 2
    arms = [[(0, 0), (-inset - along + nx, s * (half + ny)), (-inset - along - nx, s * (half - ny)), (-2 * inset, 0)] for s in (1, -1)]
    return arms, [(-inset - along, s * half) for s in (1, -1)], inset


def painted(kind: str, p: list[float], width: float, angle: float, size: int, shaft: bool):
    """The ink (0-1) of a head at the middle of a picture of ``size``, 4 pixels a point."""
    import numpy as np
    from PIL import Image, ImageDraw

    zoom, c, s = 4, math.cos(angle), math.sin(angle)
    image = Image.new("L", (size * zoom, size * zoom))
    draw = ImageDraw.Draw(image)
    at = lambda x, y: ((x * c - y * s) * 4 * zoom + size * zoom / 2, (x * s + y * c) * 4 * zoom + size * zoom / 2)  # noqa: E731
    shapes, ends, back = corners(kind, p, max(width, 2), width)
    if shaft:
        shapes = [*shapes, [(-size, width / 2), (-back, width / 2), (-back, -width / 2), (-size, -width / 2)]]
    for polygon in shapes:
        draw.polygon([at(x, y) for x, y in polygon], fill=255)
    for x, y in ends:
        (a, b), r = at(x, y), width / 2 * 4 * zoom
        draw.ellipse((a - r, b - r, a + r, b + r), fill=255)
    return np.asarray(image.resize((size, size), Image.Resampling.BOX)).astype(float) / 255


def nearest(off, start: list[float]) -> tuple[list[float], float]:
    """The values nearest to a capture, moved one or more at a time in ever smaller steps."""
    best, error = list(start), off(start)
    ways = [w for w in itertools.product((0, 1, -1), repeat=len(start)) if any(w)]
    for step in (0.2, 0.05, 0.02):
        moved = True
        while moved:
            moved = False
            for way in ways:
                tried = [v + step * w for v, w in zip(best, way)]
                if min(tried) > 0.1 and (e := off(tried)) < error - 1e-9:
                    best, error, moved = tried, e, True
    return best, error


def around(image, unit: float, x: float, y: float, size: int):
    left, top = round(x * unit) - size // 2, round(y * unit) - size // 2
    return 1 - image[top:top + size, left:left + size] / 255


def stated(kind: str, across: str, along: str) -> list[float]:
    if kind == "arrow":
        return [ARM[along], SPREAD[across]]
    return [SIZES[along], SIZES[across] / 2] + ([NOTCH[along]] if kind == "stealth" else [])


def heads(path: Path, kind: str, width: float) -> list[dict]:
    image, unit = grey(path)
    rows = []
    for k, (across, along) in enumerate((w, ln) for w in SIZES for ln in SIZES):
        ink, size = around(image, unit, 80 + k % 3 * 90, 40 + k // 3 * 60, 168), 168
        # the picture's left end holds the line's start for the short heads: the head's own part
        part = slice(size // 2 - round((SIZES[along] + 1.5) * max(width, 2) * 4) if width < 3 else 0, size)
        rule = stated(kind, across, along)
        off = lambda p: float(abs(painted(kind, p, width, 0, size, True) - ink)[:, part].sum() / 16)  # noqa: E731, B023
        found, error = min((nearest(off, [v * by for v in rule]) for by in (0.9, 0.96, 1.1)), key=lambda f: f[1])
        rows.append({"kind": kind, "width": width, "w": across, "len": along, "units": [round(v, 2) for v in found], "rule": rule,
                     "off_pt2": round(error, 2), "rule_off_pt2": round(off(rule), 2)})
    return rows


def chords(path: Path, width: float) -> list[dict]:
    """The direction whose head has the least outside the ink, and the curve's chord of that direction."""
    image, unit = grey(path)
    rows = []
    for k, (kind, across, along) in enumerate(CHORDS):
        x, y = 64 + k % 4 * 68, 70 + k // 4 * 90
        ink, rule = around(image, unit, x, y, 144), stated(kind, across, along)
        off = [(float((painted(kind, rule, width, math.radians(d / 20), 144, False) - ink).clip(0).sum()), d / 20) for d in range(1400, 1840)]
        near = [d for e, d in off if e <= min(off)[0] * 1.02 + 0.05]
        turn = sum(near) / len(near)
        points = [(50 * (3 * (1 - t) ** 2 * t * 0.4 + 3 * (1 - t) * t * t + t**3), 50 * t**3) for t in (1 - n / 2000 for n in range(1, 1600))]
        chord = min((abs(math.degrees(math.atan2(50 - b, 50 - a)) - turn), math.hypot(50 - a, 50 - b)) for a, b in points)[1]
        size = max(width, 2)
        reach = {"triangle": rule[0] * size, "stealth": rule[-1] * size}.get(kind, rule[0] / 2 * size)
        if kind == "arrow":
            reach = corners(kind, rule, size, width)[2]
        rows.append({"kind": kind, "width": width, "w": across, "len": along, "direction": round(turn, 2), "chord_pt": round(chord, 1),
                     "rule_pt": round(reach, 1)})
    return rows


SAY = {
    "fitted": "linear: direction and length; heads: every proportion in units of the line's width, 2 pt at least; chords of a triangle, "
              "a stealth head, a diamond and an oval on a 3 pt line, each read 0.5 to 1 pt long; on a 1 pt line they are within the noise",
    "compared_only": "a chevron's chord (its corner's distance; on a 1 pt line PowerPoint's was near 4 pt at both lengths), how far a line is "
                     "cut back under its head, which paths have heads (paths), the box of painted paths (bounds)",
    "known_differences": [
        "two stops at one place: this PowerPoint keeps the first and ramps on, we draw the hard edge; Windows not measured",
        "a gradient on a line with heads runs 16 to 25 pt beyond the tip of a 5 pt line's; ours ends at the line's box",
        "a gradient with path shape and rotWithShape 0 on a turned shape has its focus elsewhere",
        "a path without a stated join is drawn with round ones here and mitred by us: every case above states its join or has no corner",
    ],
}


def measure(folder: Path) -> int:
    import oracle

    make(folder)
    rows, shots, found = [], {}, {"linear": [], "heads": [], "chords": []}
    with oracle.session() as ppt:
        ppt.launch()
        for name in slides():
            data = (folder / f"{name}.pptx").read_bytes()
            shot = ppt.capture_window(bevel_probe.SHOW, data, name=f"line-gradient-{name}")
            rows.append({"case": name, "deck_sha256": hashlib.sha256(data).hexdigest(),
                         "capture": shot.path.name if shot else f"{shot.outcome}: {shot.detail}"})
            print(rows[-1], flush=True)
            if shot:
                shots[name] = shot.path
    for name, path in shots.items():  # the lock is given back first
        kind, *rest = name.split("-")
        if kind == "linear":
            found["linear"] = linear(path)
        elif kind == "head":
            found["heads"] += heads(path, rest[0], float(rest[1]))
        elif kind == "chord":
            found["chords"] += chords(path, float(rest[0]))
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/line_gradient_probe.py.",
           "observation": "line-gradient-2026-12-25", "powerpoint": plistlib.loads(APP.read_bytes())["CFBundleShortVersionString"],
           "platform": "macOS", "locale": "en_US", "date": date.today().isoformat(), "says": SAY,
           "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "drawn": rows, **found}
    text = json.dumps(out, indent=1)
    (OBSERVATIONS / "line-gradient.json").write_text(text + "\n")
    return 0 if all(r["capture"].endswith(".png") for r in rows) else 1


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("make", "measure"):
        raise SystemExit(__doc__)
    raise SystemExit({"make": make, "measure": measure}[sys.argv[1]](Path(sys.argv[2])))
