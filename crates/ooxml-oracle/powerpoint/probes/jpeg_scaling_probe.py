#!/usr/bin/env python3
"""Is a JPEG decoded smaller by its scaled IDCT as close to PowerPoint's screen as one decoded
whole and halved by 2 x 2 box averages (Phase 4 R3, picture item 3)? The raster halves a picture
drawn much smaller than its pixels while it stays at least 1.5 times its drawn size
(picture-scaling-2026-12-04); a JPEG could instead be decoded at 1/2, 1/4 or 1/8 of its size by
its scaled IDCT, skipping the whole decode.

One slide (frozen ``sample.pptx``) with JPEG photos (``picture_scaling_probe.photo``, quality 90,
4:2:0, as a camera writes them) drawn smaller than their pixels, a grey wedge (PNG, the screen's
tone curve) and the two registration marks:

* ``jpeg3``: 720 px in 120 pt (3x down at 2 device pixels a point: one halving);
* ``jpeg4``: 720 px in 90 pt (4x: one halving);
* ``jpeg8``: 720 px in 45 pt (8x: two halvings);
* ``jpeg16``: 2880 px in 90 pt (16x: three halvings);
* ``jpeg6``: 2880 px in 240 pt (6x: two halvings).

Readings: the window at 100 % zoom (``capture_window``), each frame cut out (inset 2 px), the
tone curve undone through the wedge, and compared with three drawings of the deck by pptx2svg
0.3.10 (the reference venv's ``python``; resvg, bicubic, as the raster draws a level): its
JPEG drawn directly; decoded whole (Pillow) and halved by 2 x 2 box averages to the level the
rule picks (``box``); and decoded at that level by libjpeg's scaled IDCT (Pillow's ``draft``,
the same reduction jpeg-decoder's ``scale`` makes; levels past 1/8 halved by boxes after it)
(``idct``). The mean absolute difference per channel (0 to 255) says which is closer; the
answer is computed from the frames. Writes ``observations/jpeg-scaling.json``.

    python crates/ooxml-oracle/powerpoint/probes/jpeg_scaling_probe.py --reference PYTHON

``PYTHON``: a Python with pptx2svg 0.3.10 and pptx2svg-fonts (the frozen reference venv).
Needs Pillow and NumPy in the Python running it.
"""

from __future__ import annotations

import io
import json
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
import text_probe as tp  # noqa: E402
from picture_scaling_probe import (  # noqa: E402
    MARKS, SCALE, cut, origin, photo, reference_png, square, tone_curve,
)
from placeholder_probe import APP, NS, OBSERVATIONS, SAMPLE, tree  # noqa: E402

import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402

EMU = 12700
#: The decision this probe answers.
DECISION = "jpeg-idct-levels-2026-12-05"
#: The halving rule (picture-scaling-2026-12-04): halve while at least this many times the drawn size.
KEEP = 1.5
#: Two drawings within this much of each other (mean absolute difference a channel) are as close.
TIE = 0.25
#: Frame name -> (image, left, top, width, height in points).
FRAMES = {
    "jpeg3": ("photo720", 20, 20, 120, 120),
    "jpeg4": ("photo720", 160, 20, 90, 90),
    "jpeg8": ("photo720", 270, 20, 45, 45),
    "jpeg16": ("photo2880", 340, 20, 90, 90),
    "jpeg6": ("photo2880", 450, 20, 240, 240),
    "wedge": ("wedge", 20, 190, 128, 16),
}


def jpeg(image: Image.Image) -> bytes:
    out = io.BytesIO()
    image.save(out, "JPEG", quality=90, subsampling="4:2:0")
    return out.getvalue()


def media() -> dict[str, bytes]:
    wedge = np.repeat(np.arange(256, dtype=np.uint8)[None, :], 32, axis=0)
    out = io.BytesIO()
    Image.fromarray(wedge).convert("RGB").save(out, "PNG")
    return {"photo720": jpeg(photo(720, 20261204)), "photo2880": jpeg(photo(2880, 20261206)),
            "wedge": out.getvalue()}


def halvings(width: int, height: int, size: tuple[int, int]) -> int:
    n = 0
    while width / 2 >= KEEP * size[0] and height / 2 >= KEEP * size[1]:
        width, height, n = width // 2, height // 2, n + 1
    return n


def box_level(data: bytes, n: int) -> Image.Image:
    image = Image.open(io.BytesIO(data)).convert("RGB")
    for _ in range(n):
        image = image.reduce(2)
    return image


def idct_level(data: bytes, n: int) -> Image.Image:
    image = Image.open(io.BytesIO(data))
    scaled = min(n, 3)
    image.draft("RGB", (image.width >> scaled, image.height >> scaled))
    image = image.convert("RGB")
    for _ in range(n - scaled):
        image = image.reduce(2)
    return image


def picture(shape_id: int, name: str, rel: str, x: float, y: float, w: float, h: float) -> str:
    return (f'<p:pic><p:nvPicPr><p:cNvPr id="{shape_id}" name="{name}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/>'
            f'</p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{rel}"/><a:stretch><a:fillRect/>'
            f'</a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="{round(x * EMU)}" y="{round(y * EMU)}"/>'
            f'<a:ext cx="{round(w * EMU)}" cy="{round(h * EMU)}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/>'
            '</a:prstGeom></p:spPr></p:pic>')


def deck(pictures: dict[str, bytes], frames: dict[str, Image.Image] | None = None) -> bytes:
    """The probe's slide; with ``frames``, each frame named there shows that picture (PNG)
    instead of its own (a level made here, for the reference to draw)."""
    files = {f"{name}.{'png' if name == 'wedge' else 'jpeg'}": data for name, data in pictures.items()}
    for frame, image in (frames or {}).items():
        out = io.BytesIO()
        image.save(out, "PNG")
        files[f"f-{frame}.png"] = out.getvalue()
    names = sorted(files)
    rels = {name: f"rId{k + 2}" for k, name in enumerate(names)}

    def target(frame: str, image: str) -> str:
        if frames and frame in frames:
            return rels[f"f-{frame}.png"]
        return rels[f"{image}.{'png' if image == 'wedge' else 'jpeg'}"]

    shapes = "".join(picture(k + 2, frame, target(frame, image), *box)
                     for k, (frame, (image, *box)) in enumerate(FRAMES.items()))
    shapes += "".join(square(20 + k, x, y) for k, (x, y) in enumerate(MARKS))
    slide = (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sld {NS}><p:cSld>{tree(shapes)}</p:cSld>"
             '<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>')
    rel_xml = "".join(f'<Relationship Id="{rels[n]}" Type="http://schemas.openxmlformats.org/officeDocument/2006/'
                      f'relationships/image" Target="../media/{n}"/>' for n in names)
    slide_rels = ("<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n"
                  '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                  '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
                  f'slideLayout" Target="../slideLayouts/slideLayout2.xml"/>{rel_xml}</Relationships>')
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            if item.filename == "[Content_Types].xml":
                for ext, kind in (("png", "image/png"), ("jpeg", "image/jpeg")):
                    if f'Extension="{ext}"'.encode() not in data:
                        data = data.replace(b"<Default ", f'<Default Extension="{ext}" ContentType="{kind}"/>'
                                            .encode() + b"<Default ", 1)
            data = {"ppt/slides/slide1.xml": slide.encode(),
                    "ppt/slides/_rels/slide1.xml.rels": slide_rels.encode()}.get(item.filename, data)
            dst.writestr(item, data)
        for name in names:
            dst.writestr(f"ppt/media/{name}", files[name])
    return out.getvalue()


def main() -> int:
    python = sys.argv[sys.argv.index("--reference") + 1] if "--reference" in sys.argv else None
    if not python:
        raise SystemExit("--reference PYTHON is needed: the comparison is between reference drawings")
    pictures = media()
    data = deck(pictures)
    with oracle.session() as ppt:
        shot = ppt.capture_window(tp.SHOW, data, name="jpeg-scaling")
        if not shot:
            print(shot.outcome, shot.detail)
            return 1
    screen = np.asarray(Image.open(shot.path).convert("RGB"))
    left, top, scale = origin(screen)
    curve = tone_curve(cut(screen, left, top, FRAMES["wedge"][1:], scale))
    levels: dict[str, int] = {}
    made: dict[str, dict[str, Image.Image]] = {"box": {}, "idct": {}}
    for frame, (image, *box) in FRAMES.items():
        if frame == "wedge":
            continue
        source = Image.open(io.BytesIO(pictures[image]))
        size = (round(box[2] * SCALE), round(box[3] * SCALE))
        levels[frame] = halvings(source.width, source.height, size)
        made["box"][frame] = box_level(pictures[image], levels[frame])
        made["idct"][frame] = idct_level(pictures[image], levels[frame])
    drawn = {"direct": reference_png(data, python)}
    for name, frames in made.items():
        drawn[name] = reference_png(deck(pictures, frames), python)
    record: dict = {"origin_px": [left, top], "device_px_per_pt": round(scale, 4), "frames": {}}
    for frame, (image, *box) in FRAMES.items():
        if frame == "wedge":
            continue
        seen = cut(screen, left, top, box, scale).astype(np.float64)
        size = (round(box[2] * scale), round(box[3] * scale))
        width = Image.open(io.BytesIO(pictures[image])).width
        row: dict = {"source_px": width, "device_px": list(size), "factor": round(width / size[0], 3),
                     "halvings": levels[frame]}
        for name, pixels in drawn.items():
            mapped = curve[cut(pixels, 0, 0, box, SCALE, inset=2).astype(np.uint8)]
            h, w = min(mapped.shape[0], seen.shape[0]), min(mapped.shape[1], seen.shape[1])
            diff = np.abs(mapped[:h, :w] - seen[:h, :w])
            row[name] = {"mean_abs": round(float(diff.mean()), 3), "p99_abs": round(float(np.percentile(diff, 99)), 1)}
        record["frames"][frame] = row
        print(f"{frame:7} x{row['factor']:<6} n={levels[frame]} "
              + " ".join(f"{k}={v['mean_abs']}" for k, v in row.items() if isinstance(v, dict)))
    rows = record["frames"]
    as_close = all(r["idct"]["mean_abs"] <= r["box"]["mean_abs"] + TIE for r in rows.values())
    answer = ("Mean absolute difference from the screen a channel, per frame (direct, box halvings, scaled IDCT): "
              + "; ".join(f"{f} ({r['factor']:g}x, {r['halvings']} halvings): {r['direct']['mean_abs']}, "
                          f"{r['box']['mean_abs']}, {r['idct']['mean_abs']}" for f, r in rows.items())
              + ". " + ("The scaled IDCT is at least as close as box halvings at every frame (within "
                        f"{TIE}): it may replace them for a JPEG." if as_close else
                        "The scaled IDCT is not as close as box halvings at every frame: the box rule stays."))
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/jpeg_scaling_probe.py.",
           "decision": DECISION, "answer": answer, "idct_as_close": as_close, "powerpoint": version,
           "date": date.today().isoformat(), "capture": shot.path.name, **record}
    (OBSERVATIONS / "jpeg-scaling.json").write_text(json.dumps(out, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
