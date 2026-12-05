#!/usr/bin/env python3
"""Does Word turn a JPEG by its EXIF orientation (Phase 4 R3, picture item 4)? PowerPoint's
answer is ``powerpoint/probes/exif_orientation_probe.py``'s; the picture is theirs
(``powerpoint/probes/exif_pictures.py``).

One made-up document of four paragraphs, each with two inline pictures (180 x 120 pt, the
stored pixels' 3 : 2), one an orientation 1 to 8, in order. Word's PDF of it: each picture's
place from the PDF's image objects (in reading order), the page drawn at 2 x, and in each picture
the colour at the centre of each quadrant, compared with the stored pixels' (``ignored``) and the
pixels turned as the EXIF says (``applied``). Writes
``crates/ooxml-oracle/word/observations/exif-orientation-word.json``.

    python crates/ooxml-oracle/word/probes/exif_orientation_probe.py

Needs Pillow, NumPy and pypdfium2 in the Python running it.
"""

from __future__ import annotations

import importlib.util
import io
import json
import sys
import zipfile
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402


def exif_pictures():
    """PowerPoint's probe's pictures (``powerpoint/probes/exif_pictures.py``), loaded by its path
    when the probe runs: PowerPoint's probes stay off this folder's import path (their names
    would shadow Word's), and importing this probe needs neither NumPy nor Pillow."""
    path = probe_paths.ORACLE / "powerpoint" / "probes" / "exif_pictures.py"
    spec = importlib.util.spec_from_file_location("powerpoint_exif_pictures", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module

OBSERVATIONS = probe_paths.OBSERVATIONS / "exif-orientation-word.json"
DECISION = "exif-orientation-2026-12-05"
EMU = 12700
W, H = 180, 120

W_NS = ('xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" '
        'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
        'xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" '
        'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
        'xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"')


def inline(n: int) -> str:
    cx, cy = W * EMU, H * EMU
    return (f'<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/>'
            f'<wp:docPr id="{n}" name="orientation{n}"/><a:graphic><a:graphicData '
            'uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr>'
            f'<pic:cNvPr id="{n}" name="orientation{n}.jpeg"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill>'
            f'<a:blip r:embed="rId{n + 10}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr>'
            f'<a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect">'
            '<a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>')


def document() -> bytes:
    paragraphs = "".join(f"<w:p>{inline(n)}<w:r><w:t xml:space=\"preserve\"> </w:t></w:r>{inline(n + 1)}</w:p>"
                         for n in range(1, 9, 2))
    body = (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<w:document {W_NS}><w:body>{paragraphs}"
            '<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" '
            'w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>')
    rels = ("<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n"
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            + "".join(f'<Relationship Id="rId{n + 10}" Type="http://schemas.openxmlformats.org/officeDocument/'
                      f'2006/relationships/image" Target="media/orientation{n}.jpeg"/>' for n in range(1, 9))
            + "</Relationships>")
    types = ("<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n"
             '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
             '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
             '<Default Extension="xml" ContentType="application/xml"/>'
             '<Default Extension="jpeg" ContentType="image/jpeg"/>'
             '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.'
             'wordprocessingml.document.main+xml"/></Types>')
    root = ("<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n"
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
            'officeDocument" Target="word/document.xml"/></Relationships>')
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", types)
        z.writestr("_rels/.rels", root)
        z.writestr("word/document.xml", body)
        z.writestr("word/_rels/document.xml.rels", rels)
        pictures = exif_pictures()
        for n in range(1, 9):
            z.writestr(f"word/media/orientation{n}.jpeg", pictures.jpeg(n))
    return out.getvalue()


def cut_pictures(pdf: Path) -> list:
    """Each image the PDF's first page draws, in reading order, cut from the page drawn at 2 x."""
    import numpy as np
    import pypdfium2 as pdfium
    import pypdfium2.raw as raw

    page = pdfium.PdfDocument(str(pdf))[0]
    drawn = np.asarray(page.render(scale=2).to_pil().convert("RGB"))
    height = page.get_height()
    boxes = []
    for obj in page.get_objects():
        if obj.type == raw.FPDF_PAGEOBJ_IMAGE:
            left, bottom, right, top = obj.get_bounds()
            boxes.append((round(height - top), round(left), round(height - bottom), round(right)))
    boxes.sort()
    return [drawn[2 * t:2 * b, 2 * l:2 * r] for t, l, b, r in boxes]


def main() -> int:
    with oracle.session() as word:
        pdf = word.export_pdf(document(), name="exif-orientation")
    if not pdf:
        print(pdf.outcome, pdf.detail)
        return 1
    cut = cut_pictures(pdf.path)
    pictures = exif_pictures()
    rows = {}
    for n, image in zip(range(1, 9), cut):
        wants = pictures.expected(n)
        seen = pictures.corners(image)
        rows[str(n)] = {"expected": wants, "pdf": seen, "pdf_reads": pictures.verdict(seen, wants),
                        "drawn_px": [image.shape[1], image.shape[0]]}
        print(n, rows[str(n)])
    reads = {r["pdf_reads"] for r in rows.values() if r["expected"]["applied"] != r["expected"]["ignored"]}
    answer = ("Word turns a JPEG by its EXIF orientation: every orientation 2 to 8 draws as the EXIF says."
              if reads == {"applied"} else
              "Word draws a JPEG's stored pixels, its EXIF orientation not applied." if reads == {"ignored"} else
              f"Mixed: {sorted(reads)} (see the pictures).")
    plist = Path("/Applications/Microsoft Word.app/Contents/Info.plist")
    version = __import__("plistlib").loads(plist.read_bytes()).get("CFBundleShortVersionString") \
        if plist.exists() else None
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/exif_orientation_probe.py.",
           "decision": DECISION, "answer": answer, "word": version, "platform": "macOS", "date": date.today().isoformat(),
           "pdf": pdf.path.name, "pictures_found": len(cut), "pictures": rows}
    OBSERVATIONS.write_text(json.dumps(out, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
