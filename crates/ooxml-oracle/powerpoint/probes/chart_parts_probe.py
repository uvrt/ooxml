#!/usr/bin/env python3
"""Does a chart without its chartStyle and chartColorStyle parts draw the same in PowerPoint
(Phase 4 T6c)?  pptx-agent 0.1 and the Rust `edit_chart add` write a chart part, its embedded
workbook and nothing else; PowerPoint's own Insert > Chart also writes `style<n>.xml` and
`colors<n>.xml`, related from the chart part, and declares `xmlns:r` on the slide frame's
`c:chart`.

The deck is one PowerPoint for Mac made with Insert > Chart (one chart per slide), given as the
argument.  Its variant drops each chart's style and colors parts (their relationships and
content types too) and the frame's own `xmlns:r` (the slide root declares it).  Both are drawn by
PowerPoint -- each slide's PDF page, and slide 1's window at 100 % zoom (``capture_window``,
the display kept awake) -- and compared pixel for pixel.

    python crates/ooxml-oracle/powerpoint/probes/chart_parts_probe.py DECK.pptx
"""

from __future__ import annotations

import hashlib
import io
import json
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
sys.path.insert(0, str(Path(__file__).resolve().parent))

import oracle  # noqa: E402
import text_probe as tp  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402

OBSERVATION = "chart-style-parts-2026-12-05"
#: What follows from the answer: the parts and the declaration change nothing PowerPoint draws.
OUTCOME = ("a new chart follows 0.1: no chartStyle or colors part, no xmlns:r on the frame's c:chart (the "
           "slide root declares r)")
#: The window's title bar and ribbon, in device pixels at 100 % (measured on this Mac's display,
#: 2026-12-05): they show the staged file's name, which differs between the two decks.
CHROME = 200
STYLE = re.compile(r"^ppt/charts/(style|colors)\d+\.xml$")


def without_parts(data: bytes) -> bytes:
    """The deck with no chart style or colors part, nothing naming one, and no `xmlns:r` on
    the frames' `c:chart`."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for info in source.infolist():
            if STYLE.match(info.filename):
                continue
            text = source.read(info.filename)
            if info.filename.startswith("ppt/charts/_rels/"):
                text = re.sub(rb'<Relationship [^>]*chart(Color)?Style"[^>]*/>', b"", text)
            elif info.filename == "[Content_Types].xml":
                text = re.sub(rb'<Override PartName="/ppt/charts/(style|colors)\d+\.xml"[^>]*/>', b"", text)
            elif info.filename.startswith("ppt/slides/slide") and info.filename.endswith(".xml"):
                text = text.replace(
                    b' xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id=',
                    b" r:id=",
                ).replace(
                    b'<c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" '
                    b'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"',
                    b'<c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"',
                )
            made.writestr(info, text)
    return out.getvalue()


def pages(pdf: Path) -> list[np.ndarray]:
    import pypdfium2 as pdfium

    document = pdfium.PdfDocument(str(pdf))
    return [np.asarray(page.render(scale=2).to_pil().convert("RGB")) for page in document]


def differing(a: np.ndarray, b: np.ndarray) -> int:
    if a.shape != b.shape:
        return -1
    return int(np.any(a != b, axis=2).sum())


def main() -> int:
    original = Path(sys.argv[1]).read_bytes()
    variant = without_parts(original)
    with zipfile.ZipFile(io.BytesIO(variant)) as z:
        assert not [n for n in z.namelist() if STYLE.match(n)]
    with zipfile.ZipFile(io.BytesIO(original)) as z:
        names = z.namelist()
        slides = b"".join(z.read(n) for n in names if re.match(r"^ppt/slides/slide\d+\.xml$", n))
        app = z.read("docProps/app.xml").decode()
    # what PowerPoint's own Insert > Chart wrote into the deck given
    inserted = {"application": re.search(r"<Application>([^<]*)", app).group(1),
                "charts": sum(bool(re.match(r"^ppt/charts/chart\d+\.xml$", n)) for n in names),
                "style_parts": sum(bool(re.match(r"^ppt/charts/style\d+\.xml$", n)) for n in names),
                "colors_parts": sum(bool(re.match(r"^ppt/charts/colors\d+\.xml$", n)) for n in names),
                "frames_declaring_r": slides.count(b'<c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/'
                                                   b'2006/chart" xmlns:r=')}
    answers = {}
    with oracle.session() as ppt:
        ppt.launch()
        for name, data in (("with-parts", original), ("without-parts", variant)):
            shot = ppt.capture_window(tp.SHOW, data, name=f"chart-parts-{name}")
            pdf = ppt.export_pdf(data, name=f"chart-parts-{name}")
            if not shot or not pdf:
                print(name, shot.outcome, shot.detail, pdf.outcome, pdf.detail)
                return 1
            answers[name] = (shot.path, pdf.path)
    shots = [np.asarray(Image.open(answers[k][0]).convert("RGB")) for k in ("with-parts", "without-parts")]
    pdfs = [pages(answers[k][1]) for k in ("with-parts", "without-parts")]
    page_diffs = [differing(a, b) for a, b in zip(*pdfs)]
    screen_diff = differing(*(shot[CHROME:] for shot in shots))
    chrome_diff = differing(*(shot[:CHROME] for shot in shots))
    same = screen_diff == 0 and len(pdfs[0]) == len(pdfs[1]) and all(d == 0 for d in page_diffs)
    answer = ("A chart without its chartStyle and colors parts (and without xmlns:r on the frame's c:chart) draws "
              "the same in PowerPoint: slide 1's window below its title bar and ribbon (which name the file) and every PDF page pixel-equal." if same else
              "The two draw differently: see the differing pixels per page and on screen.")
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/chart_parts_probe.py.",
           "observation": OBSERVATION, "answer": answer, "same": same,
           "outcome": OUTCOME if same else None, "powerpoint": version, "platform": "macOS",
           "date": date.today().isoformat(), "deck_sha256": hashlib.sha256(original).hexdigest(),
           "powerpoint_inserted": inserted,
           "captures": [str(answers[k][0].name) for k in answers],
           "pdfs": [str(answers[k][1].name) for k in answers],
           "screen_pixels_differing": screen_diff,
           "screen_chrome_rows": CHROME, "screen_chrome_pixels_differing": chrome_diff, "pdf_pages": len(pdfs[0]),
           "pdf_pixels_differing": page_diffs}
    (OBSERVATIONS / "chart-style-parts.json").write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps(out, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
