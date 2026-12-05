#!/usr/bin/env python3
"""Does PowerPoint turn a JPEG by its EXIF orientation (Phase 4 R3, picture item 4)? A camera
writes a JPEG's pixels as the sensor read them and says in its EXIF ``Orientation`` (0x0112,
values 1 to 8) how they are to be turned and mirrored for viewing; resvg draws the stored pixels.

One slide (frozen ``sample.pptx``) with eight pictures, one an orientation, each the same 240 x
160 px JPEG (quality 95) whose quadrants are red, green, blue and yellow (top left, top right,
bottom left, bottom right; the eight turnings of four distinct corners are all distinct), in a
180 x 120 pt frame (the stored pixels' 3 : 2), and two registration marks below them.

Readings: the window at 100 % zoom (``capture_window``) and PowerPoint's PDF; in each frame the
colour at the centre of each quadrant (named by the nearest of the four), compared with the
stored pixels' quadrants (``ignored``) and with the pixels turned as the EXIF says (Pillow's
``ImageOps.exif_transpose``, ``applied``), both fitted to the frame. Writes
``observations/exif-orientation.json``; Word's answer is ``word/probes/exif_orientation_probe.py``'s.

    python crates/ooxml-oracle/powerpoint/probes/exif_orientation_probe.py

Needs Pillow, NumPy and pypdfium2 in the Python running it.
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

import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402
from exif_pictures import corners, expected, jpeg, verdict  # noqa: E402

EMU = 12700
#: The decision this probe answers.
DECISION = "exif-orientation-2026-12-05"
#: Orientation -> frame (left, top, width, height in points).
FRAMES = {n: (20 + 200 * ((n - 1) % 4), 20 + 160 * ((n - 1) // 4), 180, 120) for n in range(1, 9)}


def picture(shape_id: int, name: str, rel: str, x: float, y: float, w: float, h: float) -> str:
    return (f'<p:pic><p:nvPicPr><p:cNvPr id="{shape_id}" name="{name}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/>'
            f'</p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{rel}"/><a:stretch><a:fillRect/>'
            f'</a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="{round(x * EMU)}" y="{round(y * EMU)}"/>'
            f'<a:ext cx="{round(w * EMU)}" cy="{round(h * EMU)}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/>'
            '</a:prstGeom></p:spPr></p:pic>')


def deck() -> bytes:
    shapes = "".join(picture(n + 1, f"orientation{n}", f"rId{n + 1}", *box) for n, box in FRAMES.items())
    shapes += "".join(square(20 + k, x, y) for k, (x, y) in enumerate(MARKS))
    slide = (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sld {NS}><p:cSld>{tree(shapes)}</p:cSld>"
             '<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>')
    rel_xml = "".join(f'<Relationship Id="rId{n + 1}" Type="http://schemas.openxmlformats.org/officeDocument/2006/'
                      f'relationships/image" Target="../media/orientation{n}.jpeg"/>' for n in FRAMES)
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
        for n in FRAMES:
            dst.writestr(f"ppt/media/orientation{n}.jpeg", jpeg(n))
    return out.getvalue()


def frame_pixels(image: np.ndarray, left: float, top: float, scale: float, box: tuple) -> np.ndarray:
    x, y, w, h = box
    x0, y0 = round(left + x * scale), round(top + y * scale)
    return image[y0:y0 + round(h * scale), x0:x0 + round(w * scale), :3]


def main() -> int:
    data = deck()
    with oracle.session() as ppt:
        shot = ppt.capture_window(tp.SHOW, data, name="exif-orientation")
        if not shot:
            print(shot.outcome, shot.detail)
            return 1
        pdf = ppt.export_pdf(data, name="exif-orientation")
    screen = np.asarray(Image.open(shot.path).convert("RGB"))
    left, top, scale = origin(screen)
    page = None
    if pdf:
        import pypdfium2 as pdfium

        page = np.asarray(pdfium.PdfDocument(str(pdf.path))[0].render(scale=2).to_pil().convert("RGB"))
    rows = {}
    for n, box in FRAMES.items():
        wants = expected(n)
        row = {"expected": wants, "screen": corners(frame_pixels(screen, left, top, scale, box))}
        row["screen_reads"] = verdict(row["screen"], wants)
        if page is not None:
            row["pdf"] = corners(frame_pixels(page, 0, 0, page.shape[1] / 960, box))
            row["pdf_reads"] = verdict(row["pdf"], wants)
        rows[str(n)] = row
        print(n, row)
    reads = {r["screen_reads"] for r in rows.values() if r["expected"]["applied"] != r["expected"]["ignored"]}
    answer = ("PowerPoint turns a JPEG by its EXIF orientation: every orientation 2 to 8 draws as the EXIF says."
              if reads == {"applied"} else
              "PowerPoint draws a JPEG's stored pixels, its EXIF orientation not applied." if reads == {"ignored"} else
              f"Mixed: {sorted(reads)} (see the frames).")
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/exif_orientation_probe.py.",
           "decision": DECISION, "answer": answer, "powerpoint": version, "platform": "macOS",
           "date": date.today().isoformat(), "capture": shot.path.name,
           "pdf": pdf.path.name if pdf else None, "frames": rows}
    (OBSERVATIONS / "exif-orientation.json").write_text(json.dumps(out, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
