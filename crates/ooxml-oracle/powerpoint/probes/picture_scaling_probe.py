#!/usr/bin/env python3
"""How PowerPoint draws a picture much larger or smaller than its frame on screen (Phase 4 R3,
PNG budget PR 2): resvg samples a picture's full pixels bicubically straight onto the slide, so
a picture drawn eight times smaller is decoded whole and aliases; a picture scaled down once,
to the size it is drawn at, is cheaper. Which downscale looks like PowerPoint's?

One slide (frozen ``sample.pptx``, white, 960 x 540 pt) with pictures made here, all grey or
saturated primaries, so the screen's colour handling is calibrated by a grey wedge:

* ``zone8``: a 2400 px zone plate (frequency rising to Nyquist at its edge) in a 150 pt frame:
  8x down at 100 % zoom (2 device pixels a point);
* ``zone2``: the same in a 300 pt frame (4x down);
* ``lines2``: a 400 px line chart (1 px lines, text-like strokes, blocks) in 100 pt (2x down);
* ``lines8``: the same in 25 pt (8x down);
* ``up5``: a 40 px checker of 1 px and 4 px cells in 100 pt (5x up);
* ``wedge``: 256 grey steps of 1 px in 128 x 16 pt (1:1, no sampling): the screen's tone
  curve;
* two black registration squares (10 pt) at known places, which give the slide's origin and
  scale on screen.

Readings: the window at 100 % zoom (``capture_window``), each picture cut out at its frame
(inset 2 px), the screen's tone curve undone through the wedge, and compared with candidates
for the same frame at the same device size: 0.3.10's own PNG (pptx2svg 0.3.10 at 1920 px, the
reference venv's ``python``; resvg, bicubic from the full picture), and the picture first
scaled to the device size by Pillow's box, bilinear, bicubic, Lanczos (each with its support
widened by the factor, i.e. area-aware), and a mip chain (2 x 2 box halvings to the first level
at or above the size) then bilinear. The mean absolute difference per channel (0 to 255) says
which is closest. Writes ``observations/picture-scaling.json``.

    python crates/ooxml-oracle/powerpoint/probes/picture_scaling_probe.py --reference PYTHON

``PYTHON``: a Python with pptx2svg 0.3.10 and pptx2svg-fonts (the frozen reference venv).
Needs Pillow and NumPy in the Python running it.
"""

from __future__ import annotations

import io
import json
import math
import subprocess
import sys
import tempfile
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
import text_probe as tp  # noqa: E402
from placeholder_probe import APP, NS, OBSERVATIONS, SAMPLE, tree  # noqa: E402

import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402

EMU = 12700
#: Device pixels a point at 100 % zoom on this display (``capture_window``'s pointPixelScale).
SCALE = 2
#: The decision this probe answers.
DECISION = "picture-scaling-2026-12-04"
#: What the readings say (PowerPoint 16 for Mac, screen at 100 %, mean absolute difference a
#: channel after the screen's tone curve).
ANSWER = ("PowerPoint draws a picture much smaller than its pixels as if it were area-averaged first: at 8x "
          "down a box filter to the drawn size matches the screen to 2.0 (zone plate) and 2.3 (line art), "
          "where resvg's bicubic straight from the full picture is 39 and 47 (it aliases); at 4x down 7.4 "
          "(Lanczos 5.2) against 30. At 2x down resvg's own drawing is the closest (3.5; a box to the size "
          "5.5). Rule taken: the picture halved by 2 x 2 box averages while it stays at least twice the size "
          "it is drawn at, resvg drawing the rest: 2.1 and 3.7 at 8x, 7.4 at 4x, 3.5 at 2x (unchanged). A "
          "picture drawn 5x larger is closer to a Catmull-Rom-like bicubic (6.8) than to resvg's (13.7): "
          "noted, not taken.")
#: Picture name -> (image, left, top, width, height in points).
FRAMES = {
    "zone8": ("zone", 20, 20, 150, 150),
    "zone2": ("zone", 190, 20, 300, 300),
    "lines2": ("lines", 510, 20, 100, 100),
    "lines8": ("lines", 510, 140, 25, 25),
    "up5": ("checker", 510, 180, 100, 100),
    "wedge": ("wedge", 20, 190, 128, 16),
}
#: The registration squares' top left corners, points (10 pt a side).
MARKS = [(20, 380), (620, 380)]
MARK = 10


def images() -> dict[str, Image.Image]:
    n = 2400
    y, x = np.mgrid[0:n, 0:n].astype(np.float64)
    r2 = (x - n / 2 + 0.5) ** 2 + (y - n / 2 + 0.5) ** 2
    zone = (127.5 + 127.5 * np.cos(math.pi * r2 / n)).round().astype(np.uint8)
    lines = np.full((400, 400, 3), 255, np.uint8)
    for k in range(0, 400, 6):  # 1 px horizontal lines, then 1 px vertical ones
        lines[k, :200] = (0, 0, 0)
        lines[200:, k] = (0, 0, 255)
    for k in range(400):  # a 1 px diagonal and a 2 px one
        lines[k, k] = (255, 0, 0)
        lines[k, min(399, 399 - k):min(400, 401 - k)] = (0, 128, 0)
    lines[220:300, 220:300] = (255, 255, 0)
    lines[320:330, 230:390] = (0, 0, 0)
    checker = np.zeros((40, 40, 3), np.uint8)
    for j in range(40):
        for i in range(40):
            small = (i + j) % 2 if i < 20 else (i // 4 + j // 4) % 2
            checker[j, i] = (255, 255, 255) if small else ((0, 0, 0) if j < 20 else (255, 0, 0))
    wedge = np.repeat(np.arange(256, dtype=np.uint8)[None, :], 32, axis=0)
    return {"zone": Image.fromarray(zone).convert("RGB"), "lines": Image.fromarray(lines),
            "checker": Image.fromarray(checker), "wedge": Image.fromarray(wedge).convert("RGB")}


def png(image: Image.Image) -> bytes:
    out = io.BytesIO()
    image.save(out, "PNG")
    return out.getvalue()


def picture(shape_id: int, name: str, rel: str, x: float, y: float, w: float, h: float) -> str:
    return (f'<p:pic><p:nvPicPr><p:cNvPr id="{shape_id}" name="{name}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/>'
            f'</p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{rel}"/><a:stretch><a:fillRect/>'
            f'</a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="{round(x * EMU)}" y="{round(y * EMU)}"/>'
            f'<a:ext cx="{round(w * EMU)}" cy="{round(h * EMU)}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/>'
            '</a:prstGeom></p:spPr></p:pic>')


def square(shape_id: int, x: float, y: float) -> str:
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{shape_id}" name="mark{shape_id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>'
            f'<p:spPr><a:xfrm><a:off x="{round(x * EMU)}" y="{round(y * EMU)}"/><a:ext cx="{MARK * EMU}" '
            f'cy="{MARK * EMU}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill>'
            '<a:srgbClr val="000000"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>')


def deck(pictures: dict[str, Image.Image], frames: dict[str, Image.Image] | None = None) -> bytes:
    """The probe's slide; with ``frames``, each frame named there shows its own picture instead
    of its image (a candidate's pre-scaled picture, for the reference to draw)."""
    frames = frames or {}
    media = dict(pictures) | {f"f-{frame}": image for frame, image in frames.items()}
    names = sorted(media)
    rels = {name: f"rId{k + 2}" for k, name in enumerate(names)}
    shapes = "".join(picture(k + 2, frame, rels[f"f-{frame}" if frame in frames else image], *box)
                     for k, (frame, (image, *box)) in enumerate(FRAMES.items()))
    shapes += "".join(square(20 + k, x, y) for k, (x, y) in enumerate(MARKS))
    slide = (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sld {NS}><p:cSld>{tree(shapes)}</p:cSld>"
             '<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>')
    rel_xml = "".join(f'<Relationship Id="{rels[n]}" Type="http://schemas.openxmlformats.org/officeDocument/2006/'
                      f'relationships/image" Target="../media/{n}.png"/>' for n in names)
    slide_rels = ("<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n"
                  '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                  '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
                  f'slideLayout" Target="../slideLayouts/slideLayout2.xml"/>{rel_xml}</Relationships>')
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            if item.filename == "[Content_Types].xml" and b'Extension="png"' not in data:
                data = data.replace(b"<Default ", b'<Default Extension="png" ContentType="image/png"/><Default ', 1)
            data = {"ppt/slides/slide1.xml": slide.encode(),
                    "ppt/slides/_rels/slide1.xml.rels": slide_rels.encode()}.get(item.filename, data)
            dst.writestr(item, data)
        for name in names:
            dst.writestr(f"ppt/media/{name}.png", png(media[name]))
    return out.getvalue()


def origin(shot: np.ndarray) -> tuple[int, int, float]:
    """The slide's top left on screen and its device pixels a point, from the two marks' top left
    corners: the lowest pair of solid black squares, white around them (the marks sit below
    every picture). PowerPoint draws a 10 pt mark 16 px square at 100 %, its top left where
    stated, so the corners, not the centres, register."""
    dark = shot.max(axis=2) < 40
    found = []
    for row in range(1, dark.shape[0] - 1):
        for col in np.where(dark[row] & ~dark[row - 1])[0]:
            if dark[row, col - 1]:
                continue
            width = int(np.argmin(dark[row, col:])) if not dark[row, col:].all() else 0
            height = int(np.argmin(dark[row:, col])) if not dark[row:, col].all() else 0
            if 8 <= width <= 40 and abs(width - height) <= 1 and dark[row:row + height, col:col + width].all() \
                    and not dark[row + height, col:col + width].any() and not dark[row:row + height, col + width].any():
                found.append((row, int(col)))
    lowest = max((r for r, _ in found), default=None)
    pair = sorted((c, r) for r, c in found if r == lowest)
    if len(pair) != 2:
        raise SystemExit(f"registration marks not found: {found}")
    scale = (pair[1][0] - pair[0][0]) / (MARKS[1][0] - MARKS[0][0])
    return round(pair[0][0] - MARKS[0][0] * scale), round(lowest - MARKS[0][1] * scale), scale


def cut(image: np.ndarray, left: int, top: int, box: tuple, scale: float, inset: int = 2) -> np.ndarray:
    x, y, w, h = box
    x0, y0 = left + round(x * scale), top + round(y * scale)
    return image[y0 + inset:y0 + round(h * scale) - inset, x0 + inset:x0 + round(w * scale) - inset, :3]


def tone_curve(wedge: np.ndarray) -> np.ndarray:
    """Source grey -> screen grey, from the wedge's columns (one source step a device pixel)."""
    seen = wedge.astype(np.float64).mean(axis=(0, 2))
    # the cut is inset 2 px: column k is step k + 2
    curve = np.interp(np.arange(256), np.arange(2, 2 + seen.size), seen)
    return np.maximum.accumulate(curve)


def mip(image: Image.Image, size: tuple[int, int]) -> Image.Image:
    level = image
    while level.width // 2 >= size[0] and level.height // 2 >= size[1]:
        level = level.reduce(2)
    return level.resize(size, Image.Resampling.BILINEAR, reducing_gap=None)


def halve(image: Image.Image, size: tuple[int, int], keep: float) -> Image.Image:
    """2 x 2 box halvings while the picture stays at least ``keep`` times ``size`` after one."""
    while image.width / 2 >= keep * size[0] and image.height / 2 >= keep * size[1]:
        image = image.reduce(2)
    return image


#: Pictures pre-scaled to a size and then drawn by resvg (0.3.10's drawing) the rest of the way:
#: the candidates a raster pass could hand resvg.
POLICIES = {
    "box-to-size": lambda im, s: im.resize(s, Image.Resampling.BOX),
    "lanczos-to-size": lambda im, s: im.resize(s, Image.Resampling.LANCZOS),
    "halve-to-1x": lambda im, s: halve(im, s, 1.0),
    "halve-to-2x": lambda im, s: halve(im, s, 2.0),
    "box-to-2x": lambda im, s: im.resize((2 * s[0], 2 * s[1]), Image.Resampling.BOX)
    if im.width > 2 * s[0] else im,
}

CANDIDATES = {
    "box": lambda im, s: im.resize(s, Image.Resampling.BOX),
    "bilinear": lambda im, s: im.resize(s, Image.Resampling.BILINEAR),
    "bicubic": lambda im, s: im.resize(s, Image.Resampling.BICUBIC),
    "lanczos": lambda im, s: im.resize(s, Image.Resampling.LANCZOS),
    "mip-bilinear": mip,
}


def reference_png(data: bytes, python: str) -> np.ndarray:
    """0.3.10's PNG of the deck's slide at 1920 px wide (resvg, as ours draws it today)."""
    with tempfile.TemporaryDirectory() as folder:
        deck_path, out = Path(folder) / "deck.pptx", Path(folder) / "slide.png"
        deck_path.write_bytes(data)
        script = ("import sys; from pptx2svg import ConvertOptions, convert_pptx_to_png; "
                  "open(sys.argv[2], 'wb').write(convert_pptx_to_png(sys.argv[1], ConvertOptions(width=1920))[0])")
        subprocess.run([python, "-I", "-c", script, str(deck_path), str(out)], check=True)
        return np.asarray(Image.open(out).convert("RGB"))


def main() -> int:
    python = sys.argv[sys.argv.index("--reference") + 1] if "--reference" in sys.argv else None
    pictures = images()
    data = deck(pictures)
    with oracle.session() as ppt:
        shot = ppt.capture_window(tp.SHOW, data, name="picture-scaling")
        if not shot:
            print(shot.outcome, shot.detail)
            return 1
    screen = np.asarray(Image.open(shot.path).convert("RGB"))
    left, top, scale = origin(screen)
    curve = tone_curve(cut(screen, left, top, FRAMES["wedge"][1:], scale))
    ours = reference_png(data, python) if python else None
    policies = {}
    if python:
        for name, make in POLICIES.items():
            scaled = {frame: make(pictures[image], (round(box[2] * SCALE), round(box[3] * SCALE)))
                      for frame, (image, *box) in FRAMES.items() if frame != "wedge"}
            policies[name] = reference_png(deck(pictures, scaled), python)
    record: dict = {"origin_px": [left, top], "device_px_per_pt": round(scale, 4),
                    "tone_curve": [round(v, 1) for v in curve[::17]], "frames": {}}
    for frame, (image, *box) in FRAMES.items():
        if frame == "wedge":
            continue
        seen = cut(screen, left, top, box, scale).astype(np.float64)
        size = (round(box[2] * scale), round(box[3] * scale))
        source = pictures[image]
        row: dict = {"source_px": list(source.size), "device_px": list(size),
                     "factor": round(source.width / size[0], 3)}
        tests = {name: np.asarray(make(source, size)) for name, make in CANDIDATES.items()}
        if ours is not None:
            tests["resvg-0.3.10"] = cut(ours, 0, 0, box, SCALE, inset=0)
            for name, drawn in policies.items():
                tests[f"{name}+resvg"] = cut(drawn, 0, 0, box, SCALE, inset=0)
        for name, pixels in tests.items():
            pixels = pixels[2:size[1] - 2, 2:size[0] - 2, :3] if pixels.shape[:2] == (size[1], size[0]) else pixels
            mapped = curve[pixels.astype(np.uint8)]
            h, w = min(mapped.shape[0], seen.shape[0]), min(mapped.shape[1], seen.shape[1])
            diff = np.abs(mapped[:h, :w] - seen[:h, :w])
            row[name] = {"mean_abs": round(float(diff.mean()), 3), "p99_abs": round(float(np.percentile(diff, 99)), 1)}
        best = min((k for k in row if isinstance(row[k], dict)), key=lambda k: row[k]["mean_abs"])
        row["closest"] = best
        record["frames"][frame] = row
        print(f"{frame:7} x{row['factor']:<6} closest {best:13} " +
              " ".join(f"{k}={v['mean_abs']}" for k, v in row.items() if isinstance(v, dict)))
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/picture_scaling_probe.py.",
           "decision": DECISION, "answer": ANSWER, "powerpoint": version, "date": date.today().isoformat(), "capture": shot.path.name,
           **record}
    (OBSERVATIONS / "picture-scaling.json").write_text(json.dumps(out, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
