#!/usr/bin/env python3
"""What colours does PowerPoint draw a CMYK JPEG in (Phase 4 R3, the CMYK JPEG defect)? resvg's
own decode (zune-jpeg to RGBA) gives a CMYK JPEG a broken alpha, so 0.3.x draws one nearly
transparent; the raster is to decode CMYK and YCCK JPEGs itself, as PowerPoint draws them.

One slide (frozen ``sample.pptx``): the same eight patches of known inks (``cmyk_pictures.py``) as
four JPEGs, Adobe's inverted CMYK, the same with a CMYK profile embedded (``--profile``), CMYK without
Adobe's marker, and YCCK, each 256 x 128 px in a 160 x 80 pt frame (all four in the window at 100 %); under them four rows of
40 pt squares filled (sRGB) with each patch's candidate colour: ``naive`` (255 - ink)(255 - key),
``profiled`` (through macOS's Generic CMYK profile), ``embedded`` (through the embedded profile) and ``flipped`` (the samples read the other way
round: ink times key, what reduce::jpeg first did); and two registration marks below.

Reading: the window at 100 % zoom (``capture_window``): each patch's mean colour against the
squares' (the screen's colour space is the same for both), the nearest candidate named. The
default CMYK profile PowerPoint uses is the platform's (macOS: Generic CMYK), hence Windows'.
Writes ``observations/cmyk-jpeg.json``; Word's answer is ``word/probes/cmyk_jpeg_probe.py``'s.
Windows PowerPoint's (``--write DIR`` for the decks; ``--windows PNG`` reads its Slide.Export,
in sRGB with no window around it) is ``observations/cmyk-jpeg-windows.json``; its default
conversion, measured on a grid of inks (the grid deck, ``--windows-grid PNG``), is
``observations/cmyk-grid-windows.json``: the table the raster's default is to interpolate.

    python crates/ooxml-oracle/powerpoint/probes/cmyk_jpeg_probe.py --profile PATH [--write DIR | --windows PNG] | --windows-grid PNG

Needs Pillow, NumPy in the Python running it.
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
from picture_scaling_probe import MARKS, origin, square  # noqa: E402
from placeholder_probe import APP, NS, OBSERVATIONS, SAMPLE, tree  # noqa: E402
from exif_orientation_probe import picture  # noqa: E402

import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402
import cmyk_pictures as cp  # noqa: E402

EMU = 12700
DECISION = "cmyk-jpeg-2026-12-05"
#: Variant -> frame (left, top, width, height in points).
FRAMES = {v: (20 + 180 * i, 30, 160, 80) for i, v in enumerate(cp.VARIANTS)}
#: Candidate -> the top of its row of squares.
ROWS = {"naive": 140, "profiled": 190, "embedded": 240, "flipped": 290}
SQUARE = 40


def flipped(ink: tuple[int, int, int, int]) -> tuple[int, int, int]:
    c, m, y, k = ink
    return tuple(round(v * k / 255) for v in (c, m, y))


CANDIDATES = {"naive": cp.naive, "profiled": cp.profiled, "embedded": cp.embedded, "flipped": flipped}


def filled(shape_id: int, x: float, y: float, rgb: tuple[int, int, int]) -> str:
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{shape_id}" name="ref{shape_id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>'
            f'<p:spPr><a:xfrm><a:off x="{round(x * EMU)}" y="{round(y * EMU)}"/><a:ext cx="{SQUARE * EMU}" '
            f'cy="{SQUARE * EMU}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill>'
            f'<a:srgbClr val="{"%02X%02X%02X" % rgb}"/></a:solidFill><a:ln><a:noFill/></a:ln></p:spPr></p:sp>')


def square_left(j: int) -> float:
    return 20 + 60 * j


def deck() -> bytes:
    shapes = "".join(picture(i + 1, v, f"rId{i + 2}", *box) for i, (v, box) in enumerate(FRAMES.items()))
    sid = 10
    for name, top in ROWS.items():
        for j, ink in enumerate(cp.INKS):
            shapes += filled(sid, square_left(j), top, CANDIDATES[name](ink))
            sid += 1
    shapes += "".join(square(100 + k, x, y) for k, (x, y) in enumerate(MARKS))
    slide = (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sld {NS}><p:cSld>{tree(shapes)}</p:cSld>"
             '<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>')
    rel_xml = "".join(f'<Relationship Id="rId{i + 2}" Type="http://schemas.openxmlformats.org/officeDocument/2006/'
                      f'relationships/image" Target="../media/cmyk-{v}.jpeg"/>' for i, v in enumerate(FRAMES))
    slide_rels = ("<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n"
                  '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                  '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
                  f'slideLayout" Target="../slideLayouts/slideLayout2.xml"/>{rel_xml}</Relationships>')
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            if item.filename == "[Content_Types].xml" and b'Extension="jpeg"' not in data:
                data = data.replace(b"<Default ", b'<Default Extension="jpeg" ContentType="image/jpeg"/><Default ', 1)
            data = {"ppt/slides/slide1.xml": slide.encode(),
                    "ppt/slides/_rels/slide1.xml.rels": slide_rels.encode()}.get(item.filename, data)
            dst.writestr(item, data)
        for v in FRAMES:
            dst.writestr(f"ppt/media/cmyk-{v}.jpeg", cp.jpeg(v))
    return out.getvalue()


#: The grid picture's frame (points): the slide's full height, centred.
GRID_FRAME = (210, 0, 540, 540)


def grid_deck() -> bytes:
    """One slide: the CMYK grid (``cmyk_pictures.grid_jpeg``, Adobe CMYK, no profile) filling
    ``GRID_FRAME``; Windows PowerPoint's Slide.Export of it is the measured default conversion."""
    shapes = picture(2, "grid", "rId2", *GRID_FRAME)
    slide = (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sld {NS}><p:cSld>{tree(shapes)}</p:cSld>"
             '<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>')
    slide_rels = ("<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n"
                  '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                  '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
                  'slideLayout" Target="../slideLayouts/slideLayout2.xml"/><Relationship Id="rId2" '
                  'Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" '
                  'Target="../media/cmyk-grid.jpeg"/></Relationships>')
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            if item.filename == "[Content_Types].xml" and b'Extension="jpeg"' not in data:
                data = data.replace(b"<Default ", b'<Default Extension="jpeg" ContentType="image/jpeg"/><Default ', 1)
            data = {"ppt/slides/slide1.xml": slide.encode(),
                    "ppt/slides/_rels/slide1.xml.rels": slide_rels.encode()}.get(item.filename, data)
            dst.writestr(item, data)
        dst.writestr("ppt/media/cmyk-grid.jpeg", cp.grid_jpeg())
    return out.getvalue()


def grid_table(exported: np.ndarray) -> list[list[int]]:
    """``[C, M, Y, K, R, G, B]`` for every grid ink, read from a Slide.Export of ``grid_deck``
    (the middle half of each patch)."""
    scale = exported.shape[1] / 960
    frame = cut(exported, 0, 0, scale, GRID_FRAME)
    side, rows = cp.grid_side(), []
    h, w = frame.shape[:2]
    for n, ink in enumerate(cp.grid_inks()):
        x0, y0 = (n % side) * w / side, (n // side) * h / side
        q = w / side / 4
        patch = frame[round(y0 + q):round(y0 + 3 * q), round(x0 + q):round(x0 + 3 * q)].reshape(-1, 3)
        rows.append([*ink, *(round(float(v)) for v in patch.mean(axis=0))])
    return rows


def cut(image: np.ndarray, left: float, top: float, scale: float, box: tuple) -> np.ndarray:
    x, y, w, h = box
    x0, y0 = round(left + x * scale), round(top + y * scale)
    return image[y0:y0 + round(h * scale), x0:x0 + round(w * scale), :3]


def middle(image: np.ndarray) -> list[int]:
    h, w = image.shape[:2]
    part = image[h // 4:3 * h // 4, w // 4:3 * w // 4].reshape(-1, 3)
    return [round(float(v)) for v in part.mean(axis=0)]


def readings(screen: np.ndarray, left: float, top: float, scale: float) -> tuple[dict, dict]:
    """The reference squares' colours and each variant's patches, read from a drawn slide."""
    refs = {name: [middle(cut(screen, left, top, scale, (square_left(j), row, SQUARE, SQUARE)))
                   for j in range(len(cp.INKS))] for name, row in ROWS.items()}
    variants = {}
    for v, box in FRAMES.items():
        seen = cp.read(cut(screen, left, top, scale, box))
        patches = []
        for j, ink in enumerate(cp.INKS):
            on_screen = {name: refs[name][j] for name in ROWS}
            best = cp.nearest(seen[j], on_screen)
            gap = round(sum((a - b) ** 2 for a, b in zip(seen[j], on_screen[best])) ** 0.5, 1)
            patches.append({"ink": list(ink), "screen": seen[j], "reads": best, "distance": gap})
        # only the patches whose candidates look different on screen tell them apart
        telling = [j for j in range(len(cp.INKS)) if len({tuple(refs[n][j]) for n in ROWS}) == len(ROWS)]
        reads = sorted({patches[j]["reads"] for j in telling})
        variants[v] = {"reads": reads, "patches": patches}
        print(v, reads, [(p["screen"], p["reads"], p["distance"]) for p in patches])
    return refs, variants


def record(name: str, refs: dict, variants: dict, **facts) -> None:
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/cmyk_jpeg_probe.py.",
           "decision": DECISION, "answer": {v: r["reads"] for v, r in variants.items()}, **facts,
           "date": date.today().isoformat(),
           "candidates": {row: [list(CANDIDATES[row](ink)) for ink in cp.INKS] for row in ROWS},
           "references_drawn": refs, "variants": variants}
    (OBSERVATIONS / name).write_text(json.dumps(out, indent=1) + "\n")


def main() -> int:
    import argparse

    parser = argparse.ArgumentParser()
    parser.add_argument("--write", type=Path, help="only write the deck into this folder (for Windows)")
    parser.add_argument("--windows", type=Path, help="read Windows PowerPoint's Slide.Export PNG (1920 x 1080) "
                        "and record observations/cmyk-jpeg-windows.json")
    parser.add_argument("--windows-grid", type=Path, help="read Windows PowerPoint's Slide.Export PNG of the "
                        "grid deck (3840 x 2160) and record observations/cmyk-grid-windows.json")
    parser.add_argument("--version", help="with --windows or --windows-grid: the Windows PowerPoint's version and build")
    parser.add_argument("--profile", type=Path, help="the CMYK profile the adobe-icc variant embeds (such as Adobe's "
                        "EuroscaleCoated.icc); needed by every run but --windows-grid")
    args = parser.parse_args()
    if not args.windows_grid:
        if not args.profile:
            parser.error("--profile PATH is needed: the adobe-icc variant embeds it")
        cp.use_embedded(args.profile)
    if args.write:
        (args.write / "cmyk-jpeg.pptx").write_bytes(deck())
        (args.write / "cmyk-grid.pptx").write_bytes(grid_deck())
        return 0
    if args.windows_grid:
        table = grid_table(np.asarray(Image.open(args.windows_grid).convert("RGB")))
        out = {"_about": "Windows PowerPoint's default CMYK conversion, measured: a JPEG (Adobe CMYK, no profile) "
                         f"of every combination of {cp.GRID_STEPS} levels an ink, drawn by Slide.Export; each row "
                         "[C, M, Y, K, R, G, B] (inks 0..255, sRGB). Generated by probes/cmyk_jpeg_probe.py "
                         "--windows-grid.", "decision": DECISION, "powerpoint": args.version, "platform": "Windows",
               "date": date.today().isoformat(), "export": args.windows_grid.name, "steps": cp.GRID_STEPS,
               "table": table}
        (OBSERVATIONS / "cmyk-grid-windows.json").write_text(json.dumps(out, separators=(",", ":")) + "\n")
        return 0
    if args.windows:
        exported = np.asarray(Image.open(args.windows).convert("RGB"))
        refs, variants = readings(exported, 0, 0, exported.shape[1] / 960)
        record("cmyk-jpeg-windows.json", refs, variants, powerpoint=args.version, platform="Windows",
               export=args.windows.name)
        return 0
    data = deck()
    with oracle.session() as ppt:
        shot = ppt.capture_window(tp.SHOW, data, name="cmyk-jpeg")
        if not shot:
            print(shot.outcome, shot.detail)
            return 1
    screen = np.asarray(Image.open(shot.path).convert("RGB"))
    refs, variants = readings(screen, *origin(screen))
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    record("cmyk-jpeg.json", refs, variants, powerpoint=version, platform="macOS", capture=shot.path.name)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
