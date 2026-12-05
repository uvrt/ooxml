#!/usr/bin/env python3
"""What colours does Word draw a CMYK JPEG in (Phase 4 R3, the CMYK JPEG defect)? PowerPoint's
answer is ``powerpoint/probes/cmyk_jpeg_probe.py``'s; the pictures are theirs
(``powerpoint/probes/cmyk_pictures.py``).

One made-up document of two paragraphs, each with two inline pictures (160 x 80 pt), the four
variants in order. Word's PDF of it: each picture's image object (its colour space, filter and
whether the JPEG is carried as it is), and each patch's colour on the page drawn at 2 x against
the candidate conversions. Writes ``crates/ooxml-oracle/word/observations/cmyk-jpeg-word.json``.

    python crates/ooxml-oracle/word/probes/cmyk_jpeg_probe.py --profile PATH

``--profile``: the CMYK profile the adobe-icc variant embeds (such as Adobe's EuroscaleCoated.icc).

Needs Pillow, NumPy and pypdfium2 in the Python running it.
"""

from __future__ import annotations

import functools
import importlib.util
import io
import json
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "cmyk-jpeg-word.json"
DECISION = "cmyk-jpeg-2026-12-05"
EMU = 12700
W, H = 160, 80

W_NS = ('xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" '
        'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
        'xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" '
        'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
        'xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"')


@functools.cache
def cmyk_pictures():
    """PowerPoint's probe's pictures (``powerpoint/probes/cmyk_pictures.py``), loaded by its path
    when the probe runs: PowerPoint's probes stay off this folder's import path (their names
    would shadow Word's), and importing this probe needs neither NumPy nor Pillow."""
    path = probe_paths.ORACLE / "powerpoint" / "probes" / "cmyk_pictures.py"
    spec = importlib.util.spec_from_file_location("powerpoint_cmyk_pictures", path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def flipped(ink):
    c, m, y, k = ink
    return tuple(round(v * k / 255) for v in (c, m, y))


def candidates(cp) -> dict:
    """The conversions a drawn patch is told apart by."""
    return {"naive": cp.naive, "profiled": cp.profiled, "embedded": cp.embedded, "flipped": flipped}


def inline(n: int, variant: str) -> str:
    cx, cy = W * EMU, H * EMU
    return (f'<w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0"><wp:extent cx="{cx}" cy="{cy}"/>'
            f'<wp:docPr id="{n}" name="{variant}"/><a:graphic><a:graphicData '
            'uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr>'
            f'<pic:cNvPr id="{n}" name="{variant}.jpeg"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill>'
            f'<a:blip r:embed="rId{n + 10}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr>'
            f'<a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect">'
            '<a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>')


def document() -> bytes:
    cp = cmyk_pictures()
    v = cp.VARIANTS
    paragraphs = "".join(f"<w:p>{inline(n + 1, v[n])}<w:r><w:t xml:space=\"preserve\"> </w:t></w:r>"
                         f"{inline(n + 2, v[n + 1])}</w:p>" for n in (0, 2))
    body = (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<w:document {W_NS}><w:body>{paragraphs}"
            '<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" '
            'w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>')
    rels = ("<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n"
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
            + "".join(f'<Relationship Id="rId{n + 11}" Type="http://schemas.openxmlformats.org/officeDocument/'
                      f'2006/relationships/image" Target="media/{variant}.jpeg"/>' for n, variant in enumerate(v))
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
        for variant in v:
            z.writestr(f"word/media/{variant}.jpeg", cp.jpeg(variant))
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


def images(pdf: Path) -> list[dict]:
    """Each image XObject's dictionary entries that say how its samples are read."""
    data = pdf.read_bytes()
    out = []
    for match in re.finditer(rb"<<(?:(?!>>).)*?/Subtype\s*/Image(?:(?!stream).)*?>>", data, re.S):
        head = match.group(0)
        pick = lambda key: (m.group(1).decode(errors="replace").strip()  # noqa: E731
                            if (m := re.search(rb"/" + key + rb"\s*((?:\[[^\]]*\])|(?:/\w+)|(?:\d+ \d+ R)|\d+)", head)) else None)
        out.append({k: pick(k.encode()) for k in ("Width", "Height", "ColorSpace", "Filter", "Decode", "BitsPerComponent")})
    return out


def main() -> int:
    import argparse

    parser = argparse.ArgumentParser()
    parser.add_argument("--profile", type=Path, required=True,
                        help="the CMYK profile the adobe-icc variant embeds (such as Adobe's EuroscaleCoated.icc)")
    cmyk_pictures().use_embedded(parser.parse_args().profile)
    with oracle.session() as word:
        pdf = word.export_pdf(document(), name="cmyk-jpeg")
    if not pdf:
        print(pdf.outcome, pdf.detail)
        return 1
    cp = cmyk_pictures()
    kinds = candidates(cp)
    cut = cut_pictures(pdf.path)
    objects = images(pdf.path)
    rows = {}
    for variant, image in zip(cp.VARIANTS, cut):
        seen = cp.read(image)
        patches = []
        for ink, colour in zip(cp.INKS, seen):
            wants = {name: f(ink) for name, f in kinds.items()}
            best = cp.nearest(colour, wants)
            gap = round(sum((a - b) ** 2 for a, b in zip(colour, wants[best])) ** 0.5, 1)
            patches.append({"ink": list(ink), "pdf": colour, "reads": best, "distance": gap})
        telling = [j for j, ink in enumerate(cp.INKS) if len({f(ink) for f in kinds.values()}) == len(kinds)]
        rows[variant] = {"reads": sorted({patches[j]["reads"] for j in telling}), "patches": patches}
        print(variant, rows[variant]["reads"], [(p["pdf"], p["reads"], p["distance"]) for p in patches])
    print(objects)
    plist = Path("/Applications/Microsoft Word.app/Contents/Info.plist")
    version = __import__("plistlib").loads(plist.read_bytes()).get("CFBundleShortVersionString") \
        if plist.exists() else None
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/cmyk_jpeg_probe.py.",
           "decision": DECISION, "answer": {v: r["reads"] for v, r in rows.items()}, "word": version,
           "platform": "macOS", "date": date.today().isoformat(), "pdf": pdf.path.name,
           "note": "The page is drawn by pdfium: where Word carries a CMYK JPEG into the PDF as it is, its "
                   "colours here are pdfium's reading of it, not Word's (the image objects say which).",
           "image_objects": objects, "pictures_found": len(cut), "pictures": rows}
    OBSERVATIONS.write_text(json.dumps(out, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
