#!/usr/bin/env python3
"""How PowerPoint draws a picture much larger or smaller than its frame on screen (Phase 4 R3,
PNG budget PR 2): resvg samples a picture's full pixels bicubically straight onto the slide, so
a picture drawn eight times smaller is decoded whole and aliases; a picture scaled down once,
to the size it is drawn at, is cheaper. Which downscale looks like PowerPoint's?

One slide (frozen ``sample.pptx``, white, 960 x 540 pt; every frame left of 830 pt, which the window shows) with pictures made here, all grey or
saturated primaries, so the screen's colour handling is calibrated by a grey wedge:

* ``zone8``: a 2400 px zone plate (frequency rising to Nyquist at its edge) in a 150 pt frame:
  8x down at 100 % zoom (2 device pixels a point);
* ``zone2``: the same in a 300 pt frame (4x down);
* ``lines2``: a 400 px line chart (1 px lines, text-like strokes, blocks) in 100 pt (2x down);
* ``lines8``: the same in 25 pt (8x down);
* ``zone3``: a 1200 px zone plate in 200 pt (3x down); ``zone15``: a 300 px one in 100 pt
  (1.5x down);
* ``lines3``: the line chart in 66.67 pt (3x down); ``lines15``: in 133.33 pt (1.5x down);
* ``photo8``, ``photo4``, ``photo3``: a 720 px photo-like picture (1/f colour noise, hard-edged
  discs, fine grain; nothing darker than 50 so no mark is mistaken) in 45, 90 and 120 pt (8x, 4x,
  3x down); ``photo15``: a 360 px one in 120 pt (1.5x down);
* ``photo8g``: ``photo8`` with a grey-scale blip effect (``a:grayscl``): whether a picture
  halved before its blip filter stays as close as one that is not filtered;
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
which is closest. Pre-scale policies (each picture halved by 2 x 2 box averages while it stays at
least 1, 1.5 or 2 times its drawn size after a halving, then drawn by 0.3.10) are drawn too. The
answer and the rule are computed from the frames written, never written by hand. Writes
``observations/picture-scaling.json``.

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
#: Why the record was written again (the first record's answer was written by hand).
CORRECTION = ("2026-12-04 re-run: the first record's answer text was written by hand and did not match its own "
              "frames (it named halving while the picture stays at least twice its drawn size; the frames "
              "favoured at least its drawn size). The answer and rule are now computed from the frames, with 3x, "
              "1.5x, photo-like and blip-filtered cases added.")
#: Picture name -> (image, left, top, width, height in points).
FRAMES = {
    "zone8": ("zone", 20, 20, 150, 150),
    "zone2": ("zone", 190, 20, 300, 300),
    "lines2": ("lines", 510, 20, 100, 100),
    "lines8": ("lines", 510, 140, 25, 25),
    "up5": ("checker", 510, 180, 100, 100),
    "zone3": ("zone1200", 630, 20, 200, 200),
    "zone15": ("zone300", 470, 400, 100, 100),
    "lines3": ("lines", 600, 400, 200 / 3, 200 / 3),
    "lines15": ("lines", 630, 230, 400 / 3, 400 / 3),
    "photo8": ("photo", 780, 230, 45, 45),
    "photo8g": ("photo", 780, 290, 45, 45),
    "photo4": ("photo", 20, 215, 90, 90),
    "photo3": ("photo", 190, 400, 120, 120),
    "photo15": ("photo360", 330, 400, 120, 120),
    "wedge": ("wedge", 20, 190, 128, 16),
}
#: Frames drawn with a grey-scale blip effect.
FILTERED = {"photo8g"}
#: Pre-scale thresholds tried: halve while the picture stays at least this many times its drawn size.
KEEPS = (1.0, 1.5, 2.0)
#: Two drawings within this much of each other (mean absolute difference a channel) are as close:
#: a quarter of a level, below what one capture of the same frame varies by.
TIE = 0.25
#: The registration squares' top left corners, points (10 pt a side).
MARKS = [(20, 380), (620, 380)]
MARK = 10


def zone_plate(n: int) -> Image.Image:
    """A zone plate whose frequency rises to Nyquist at its edge."""
    y, x = np.mgrid[0:n, 0:n].astype(np.float64)
    r2 = (x - n / 2 + 0.5) ** 2 + (y - n / 2 + 0.5) ** 2
    return Image.fromarray((127.5 + 127.5 * np.cos(math.pi * r2 / n)).round().astype(np.uint8)).convert("RGB")


def photo(n: int, seed: int) -> Image.Image:
    """A photo-like picture: 1/f colour noise (a shared field and one a channel), hard-edged discs
    and a fine grain, mapped to 50..245."""
    rng = np.random.default_rng(seed)
    fy, fx = np.meshgrid(np.fft.fftfreq(n), np.fft.fftfreq(n), indexing="ij")
    radius = np.hypot(fx, fy)
    radius[0, 0] = 1.0

    def field() -> np.ndarray:
        spectrum = (rng.normal(size=(n, n)) + 1j * rng.normal(size=(n, n))) / radius
        spectrum[0, 0] = 0
        out = np.real(np.fft.ifft2(spectrum))
        return (out - out.mean()) / out.std()

    shared = field()
    image = np.stack([0.7 * shared + 0.3 * field() for _ in range(3)], axis=2) * 40 + 140
    y, x = np.mgrid[0:n, 0:n]
    for _ in range(12):
        cx, cy, r = rng.uniform(0, n), rng.uniform(0, n), rng.uniform(n / 36, n / 6)
        image[(x - cx) ** 2 + (y - cy) ** 2 <= r * r] = rng.uniform(60, 240, 3)
    image += rng.normal(0, 10, (n, n, 3))
    return Image.fromarray(np.clip(image, 50, 245).round().astype(np.uint8))


def images() -> dict[str, Image.Image]:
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
    return {"zone": zone_plate(2400), "zone1200": zone_plate(1200), "zone300": zone_plate(300),
            "photo": photo(720, 20261204), "photo360": photo(360, 20261205), "lines": Image.fromarray(lines),
            "checker": Image.fromarray(checker), "wedge": Image.fromarray(wedge).convert("RGB")}


def png(image: Image.Image) -> bytes:
    out = io.BytesIO()
    image.save(out, "PNG")
    return out.getvalue()


def picture(shape_id: int, name: str, rel: str, x: float, y: float, w: float, h: float) -> str:
    blip = f'<a:blip r:embed="{rel}"><a:grayscl/></a:blip>' if name in FILTERED else f'<a:blip r:embed="{rel}"/>'
    return (f'<p:pic><p:nvPicPr><p:cNvPr id="{shape_id}" name="{name}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/>'
            f'</p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill>{blip}<a:stretch><a:fillRect/>'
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
    **{f"halve-to-{keep:g}x": (lambda keep: lambda im, s: halve(im, s, keep))(keep) for keep in KEEPS},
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


def conclusions(frames: dict) -> dict:
    """The answer and the rule, computed from ``frames``: the threshold whose drawing is closest
    to the screen at every downscale (within ``TIE``), else the one closest in sum; whether a
    filtered picture halved before its filter stays within the unfiltered case's difference (one
    level of a channel over it at most) and closer than drawn directly; the closest upscale."""
    if not all("resvg-0.3.10" in row for row in frames.values()):
        return {"answer": "No reference drawings (run with --reference): no rule computed.", "rule": None}
    keeps = [f"halve-to-{keep:g}x+resvg" for keep in KEEPS]
    down = {f: r for f, r in frames.items() if r["factor"] > 1.01 and f not in FILTERED}
    error = {k: {f: r[k]["mean_abs"] for f, r in down.items()} for k in keeps}
    margin = {k: max(error[k][f] - min(error[o][f] for o in keeps) for f in down) for k in keeps}
    best = sorted((k for k in keeps if margin[k] <= TIE), key=lambda k: sum(error[k].values()))
    chosen = best[0] if best else min(keeps, key=lambda k: sum(error[k].values()))
    keep = KEEPS[keeps.index(chosen)]
    lines = [f"{f} ({down[f]['factor']:g}x): direct {down[f]['resvg-0.3.10']['mean_abs']}, "
             + ", ".join(f"keep {KEEPS[i]:g} {error[k][f]}" for i, k in enumerate(keeps)) for f in down]
    text = ("Mean absolute difference from the screen a channel, per frame: " + "; ".join(lines) + ". "
            + (f"Halving while the picture stays at least {keep:g} times its drawn size is closest at every "
               f"downscale (at most {margin[chosen]:.3f} from the closest threshold, within {TIE}; "
               + ", ".join(f"keep {KEEPS[i]:g} is up to {margin[k]:.3f} off" for i, k in enumerate(keeps) if k != chosen)
               + ")" if best else f"No threshold is closest at every downscale; {keep:g} is closest in sum")
            + ".")
    rule: dict = {"keep": keep, "every_ratio": bool(best)}
    for frame in sorted(FILTERED):
        plain = frame.rstrip("g")
        if frame in frames and plain in frames:
            halved, direct = frames[frame][chosen]["mean_abs"], frames[frame]["resvg-0.3.10"]["mean_abs"]
            limit = frames[plain][chosen]["mean_abs"] + 1.0
            follows = halved <= limit and halved < direct
            rule["filtered"] = "halved" if follows else "direct"
            text += (f" A grey-scale picture at {frames[frame]['factor']:g}x halved before its filter: {halved} "
                     f"(drawn directly {direct}; unfiltered and halved {frames[plain][chosen]['mean_abs']}), so "
                     + ("filtered pictures follow the rule." if follows else "filtered pictures stay drawn directly."))
    up = {f: r for f, r in frames.items() if r["factor"] < 0.99}
    for frame, row in up.items():
        text += (f" Drawn {1 / row['factor']:g}x larger ({frame}), the closest is {row['closest']} "
                 f"({row[row['closest']]['mean_abs']}; resvg {row['resvg-0.3.10']['mean_abs']}): noted, not taken.")
    return {"answer": text, "rule": rule}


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
        # a filtered frame is compared with drawings through 0.3.10's filter only
        tests = {} if frame in FILTERED else {name: np.asarray(make(source, size)) for name, make in CANDIDATES.items()}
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
           "decision": DECISION, **conclusions(record["frames"]), "correction": CORRECTION, "powerpoint": version, "date": date.today().isoformat(), "capture": shot.path.name,
           **record}
    (OBSERVATIONS / "picture-scaling.json").write_text(json.dumps(out, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
