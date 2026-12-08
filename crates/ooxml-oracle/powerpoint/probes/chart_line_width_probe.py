#!/usr/bin/env python3
"""How wide does PowerPoint draw a chart series' line that states no width (ph4-ch, slide
charts)?  pptx2svg 0.3.10 drew a chart's `a:ln` without `@w` at 1 pt; a shape's is 0.75 pt in
PowerPoint (line-default-width-2026-12-02).

The deck is the VRT's ``authoring-integration.pptx`` (one clustered column chart on slide 1, its
series' `c:spPr` filling and outlining the bars).  Three variants fill the bars white and outline
them black: with no `@w`, `w="9525"` and `w="12700"`.  Each is drawn by PowerPoint -- slide 1's
PDF page, the stroke width of each black-stroked path read from the PDF, and slide 1's window
at 400 % zoom, the chart moved left so the view's middle falls on a bar (``capture_window``, the display kept
awake) -- and the window without `@w` is compared pixel
for pixel with those of 0.75 pt and 1 pt.

    python crates/ooxml-oracle/powerpoint/probes/chart_line_width_probe.py
"""

from __future__ import annotations

import io
import json
import sys
import zipfile
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import oracle  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS, SHOW  # noqa: E402

import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402

OBSERVATION = "chart-line-default-width-2026-12-08"
DECK = Path(__file__).resolve().parents[2] / "frozen/pptx2svg/decks/vrt/authoring-integration.pptx"
CHART = "ppt/charts/chart1.xml"
#: The series' `c:spPr` as written, and as each variant writes it (`{w}` the width attribute).
SERIES = (b'<c:spPr><a:solidFill><a:srgbClr val="F97316"></a:srgbClr></a:solidFill><a:ln><a:solidFill>'
          b'<a:srgbClr val="F97316"></a:srgbClr></a:solidFill></a:ln></c:spPr>')
VARIANT = ('<c:spPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:ln{w}><a:solidFill>'
           '<a:srgbClr val="000000"/></a:solidFill></a:ln></c:spPr>')
#: The chart's frame as written, and moved 2,000,000 EMU left so the 400 % view's middle falls on a bar.
FRAME = b'<a:off x="4700000" y="1200000"/><a:ext cx="3800000" cy="2900000"/>'
MOVED = b'<a:off x="2700000" y="1200000"/><a:ext cx="3800000" cy="2900000"/>'
WIDTHS = {"no-w": "", "w-9525": ' w="9525"', "w-12700": ' w="12700"'}
#: The window's title bar and ribbon, in device pixels at 100 % (chart_parts_probe's).
CHROME = 200


def variant(data: bytes, width: str) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for info in source.infolist():
            text = source.read(info.filename)
            if info.filename == CHART:
                assert text.count(SERIES) == 1, "the series' spPr as the probe knows it"
                text = text.replace(SERIES, VARIANT.format(w=width).encode())
            elif info.filename == "ppt/slides/slide1.xml":
                assert text.count(FRAME) == 1, "the chart's frame as the probe knows it"
                text = text.replace(FRAME, MOVED)
            made.writestr(info, text)
    return out.getvalue()


def black_strokes(pdf: Path) -> list[float]:
    """The stroke widths of slide 1's paths stroked black, sorted, once each: EMU, as PowerPoint's
    PDF scales its page by 1/12700 (line-default-width's reading)."""
    import pypdfium2 as pdfium
    import pypdfium2.raw as raw
    import ctypes

    page = pdfium.PdfDocument(str(pdf))[0]
    widths = set()
    for obj in page.get_objects(max_depth=8):
        if obj.type != raw.FPDF_PAGEOBJ_PATH:
            continue
        r, g, b, a = (ctypes.c_uint() for _ in range(4))
        raw.FPDFPageObj_GetStrokeColor(obj.raw, r, g, b, a)
        width = ctypes.c_float()
        raw.FPDFPageObj_GetStrokeWidth(obj.raw, width)
        if (r.value, g.value, b.value) == (0, 0, 0) and a.value and width.value > 0:
            widths.add(round(width.value, 3))
    return sorted(widths)


def main() -> int:
    original = DECK.read_bytes()
    answers = {}
    with oracle.session() as ppt:
        ppt.launch()
        for name, width in WIDTHS.items():
            data = variant(original, width)
            shot = ppt.capture_window(SHOW, data, name=f"chart-line-{name}")
            pdf = ppt.export_pdf(data, name=f"chart-line-{name}")
            if not shot or not pdf:
                print(name, shot.outcome, shot.detail, pdf.outcome, pdf.detail)
                return 1
            answers[name] = (shot.path, pdf.path)
    screens = {k: np.asarray(Image.open(v[0]).convert("RGB"))[CHROME:] for k, v in answers.items()}
    strokes = {k: black_strokes(v[1]) for k, v in answers.items()}

    def differing(a: str, b: str) -> int:
        return int(np.any(screens[a] != screens[b], axis=2).sum())

    screen = {"pixels_differing_no-w_w-9525": differing("no-w", "w-9525"),
              "pixels_differing_no-w_w-12700": differing("no-w", "w-12700"),
              "pixels_differing_w-9525_w-12700": differing("w-9525", "w-12700")}
    quarter = screen["pixels_differing_no-w_w-9525"] == 0 and screen["pixels_differing_no-w_w-12700"] > 0
    pdf_quarter = 9525.0 in strokes["no-w"] and 12700.0 not in strokes["no-w"]
    answer = ("A chart series' line that states no width is 0.75 pt in PowerPoint, as a shape's: its window equals "
              "the w=9525 variant's pixel for pixel and differs from the w=12700 one, and its PDF strokes it 0.75 pt."
              if quarter and pdf_quarter else "See the strokes and the screen comparison: not 0.75 pt on both.")
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/chart_line_width_probe.py.",
           "observation": OBSERVATION, "answer": answer, "quarter_point_less": quarter and pdf_quarter,
           "powerpoint": version, "platform": "macOS", "date": date.today().isoformat(),
           "pdf_black_stroke_widths_emu": strokes, "screen": screen, "screen_chrome_rows": CHROME,
           "captures": [answers[k][0].name for k in answers], "pdfs": [answers[k][1].name for k in answers]}
    (OBSERVATIONS / "chart-line-default-width.json").write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps(out, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
