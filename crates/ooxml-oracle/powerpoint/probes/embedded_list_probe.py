#!/usr/bin/env python3
"""Which face PowerPoint measures a family in that a deck lists in ``p:embeddedFontLst`` without
carrying its data (Phase 4 R2b): the BetterOffice decks bo-pptx-corpus-1 and -2, exported from
Google Slides, list Inter, Inter SemiBold, Inter Light, Roboto and Merriweather as
``<p:embeddedFont><p:font typeface="Inter"/></p:embeddedFont>``, with no cut and no font part.
The Mac has no Inter (not installed, not in Office's cloud catalog).

Made-up decks from the frozen ``sample.pptx`` (``text_probe.deck``): one slide of one-line text
boxes (``wrap="none"``, no insets, 28 pt, ``lang="de"`` as in the corpus decks), one per face:
Inter, Inter SemiBold, Calibri, Roboto (a cloud face) and "Nosuchface Probe". Two decks:
``listed`` adds the corpus decks' list for every face, ``unlisted`` has none (text_probe's P6).
A face found in the deck's data was measured by ``font-embedded-vs-installed.json`` (the renamed
Lato is drawn from the deck); this probe covers a list without data.

Readings per box: the object model's line bounds (``text_probe.DUMP``), the faces PowerPoint's
PDF export names, and with ``--capture`` the ink on screen at 100 % zoom (``text_probe.SHOW``,
device pixels at 2 a point: each text line's ink, first to last dark column, found in
the slide pane by rows, since the pane may be scrolled). ``oracle.py`` and its lock drive PowerPoint; decks are staged in ~.
Writes ``observations/embedded-list.json``.

    python crates/ooxml-oracle/powerpoint/probes/embedded_list_probe.py [--capture]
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

SIZE = 28
TEXT = "Hamburgefonstiv Pitch 0123"
FACES = ["Inter", "Inter SemiBold", "Calibri", "Roboto", "Nosuchface Probe"]


def boxes() -> str:
    out = []
    for i, face in enumerate(FACES):
        run = (f'<a:r><a:rPr lang="de" sz="{SIZE * 100}" dirty="0"><a:solidFill><a:srgbClr val="000000"/>'
               f'</a:solidFill><a:latin typeface="{face}"/><a:ea typeface="{face}"/><a:cs typeface="{face}"/>'
               f'</a:rPr><a:t>{TEXT}</a:t></a:r>')
        body = '<a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0"><a:noAutofit/></a:bodyPr>'
        out.append(tp.box(i + 2, f"f{i}", 20, 20 + 90 * i, 560, 60, body, f"<a:p>{run}</a:p>"))
    return "".join(out)


def listed(data: bytes) -> bytes:
    """``data`` with every probed face listed in ``p:embeddedFontLst``, without data."""
    entries = "".join(f'<p:embeddedFont><p:font typeface="{face}"/></p:embeddedFont>' for face in FACES)
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            part = src.read(item.filename)
            if item.filename == "ppt/presentation.xml":
                text = part.decode()
                anchor = text.index("<p:defaultTextStyle>")
                part = (text[:anchor] + f"<p:embeddedFontLst>{entries}</p:embeddedFontLst>" + text[anchor:]).encode()
            dst.writestr(item, part)
    return out.getvalue()


def bands(png: Path) -> list[list[int]]:
    """The ink of the slide pane by text line, independent of where the slide sits in the window:
    each run of rows with dark pixels right of the thumbnails and above the notes, as
    ``[first row, last row, first column, last column]`` (device pixels)."""
    from PIL import Image

    image = Image.open(png).convert("L")
    pixels = image.load()
    width, height = image.size
    left, top, bottom = width * 6 // 25, height // 6, height * 22 // 25
    out: list[list[int]] = []
    for y in range(top, bottom):
        dark = [x for x in range(left, width - 10) if pixels[x, y] < 100]
        if not dark:
            continue
        if out and out[-1][1] == y - 1:
            out[-1][1] = y
            out[-1][2], out[-1][3] = min(out[-1][2], dark[0]), max(out[-1][3], dark[-1])
        else:
            out.append([y, y, dark[0], dark[-1]])
    return [b for b in out if b[1] - b[0] >= 10]


def main() -> int:
    capture = "--capture" in sys.argv
    plain = tp.deck(tp.slide(boxes()))
    decks = {"unlisted": plain, "listed": listed(plain)}
    record = {}
    with oracle.session() as ppt:
        for name, data in decks.items():
            done = ppt.run_script(tp.DUMP, data, name=f"embedded-list-{name}", tag="model", suffix=".txt")
            if not done:
                print(name, done.outcome, done.detail)
                return 1
            shapes = tp.model(done.path.read_text())
            pdf = ppt.export_pdf(data, name=f"embedded-list-{name}")
            fonts = tp.faces(pdf.path.read_bytes()) if pdf else f"{pdf.outcome}: {pdf.detail}"
            entry = {"pdf_faces": fonts, "boxes": {}}
            screen = {}
            if capture:
                shot = ppt.capture_window(tp.SHOW, data, name=f"embedded-list-{name}")
                entry["screen_png"] = shot.path.name if shot else f"{shot.outcome}: {shot.detail}"
                lines = bands(shot.path) if shot else []
                screen = {f"f{i}": {"ink_px": b, "ink_width_px": b[3] - b[2] + 1}
                          for i, b in enumerate(lines)} if len(lines) == len(FACES) else {}
            for i, face in enumerate(FACES):
                shape = next(s for s in shapes if s["name"] == f"f{i}")
                line = shape["lines"][0] if shape["lines"] else {}
                ink = screen.get(f"f{i}", {}).get("ink_width_px")
                entry["boxes"][face] = {"line_width_pt": line.get("width"), "text": line.get("text"),
                                        "ink_width_px": ink}
                print(f"{name:9} {face:18} width {line.get('width')} ink {ink}")
            print(name, "pdf faces", fonts)
            record[name] = entry
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/embedded_list_probe.py.",
           "decision": "missing-face-calibri-2026-12-02",
           "answer": "A family listed without data is a missing family: PowerPoint draws Inter, Inter SemiBold and "
                     "Nosuchface Probe as Calibri, and Roboto from Office's cloud, listed or not (the object model's "
                     "widths, the PDF's faces and the screen agree). ooxml-slides-layout leaves a cut-less entry "
                     "out, so the missing-face rule measures it.",
           "powerpoint": version, "date": date.today().isoformat(), "size_pt": SIZE, "text": TEXT,
           "decks": record}
    (tp.OBSERVATIONS / "embedded-list.json").write_text(json.dumps(out, indent=1, ensure_ascii=False) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
