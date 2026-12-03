#!/usr/bin/env python3
"""How much wider PowerPoint lays out bold text in a face with no bold cut (Phase 4 R2b):
``ooxml-render``'s measure widens such text by ``BOLD_FACTOR`` (1.05, Latin) or by
``EAST_ASIAN_SYNTHETIC_BOLD_PT`` (0.125 pt a character from 16 pt, East Asian), neither
measured.

Per face and size, two one-line text boxes from the frozen ``sample.pptx``
(``text_probe.deck``; ``wrap="none"``, no insets): the same text upright and with ``b="1"``.
Faces with no bold cut, Latin (from PowerPoint's DFonts and Office's cloud) and East Asian;
controls with a bold cut (Calibri, Yu Gothic). Texts: Latin ``LATIN`` and, for the East Asian
faces, ``HAN`` (ten ideographs). Sizes ``SIZES``.

Readings: the object model's line width (``text_probe.DUMP``) for each, so the bold's extra
width per character; the faces PowerPoint's PDF export names; and with ``--capture`` the ink
on screen at 100 % zoom at the largest size (each line's ink rows and columns, device pixels
at 2 a point), so the extra width is seen, not only reported. ``oracle.py`` and its lock drive
PowerPoint; the decks are staged in ~. Writes ``observations/synthetic-bold.json``.

    python crates/ooxml-oracle/powerpoint/probes/synthetic_bold_probe.py [--capture]
"""

from __future__ import annotations

import json
import sys
from datetime import date
from pathlib import Path
from xml.sax.saxutils import quoteattr

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
import text_probe as tp  # noqa: E402

LATIN = "Hamburgefonstiv Pitch 0123"
HAN = "漢字漢字漢字漢字漢字"
SIZES = [10, 12, 14, 15, 16, 17, 18, 28, 44]
#: Face -> (text kind, whether it has a bold cut): Latin with no bold cut, East Asian with
#: none, and controls that have one.
FACES = {
    "Calibri Light": ("latin", False), "Segoe UI Light": ("latin", False), "Poppins Light": ("latin", False),
    "Anton": ("latin", False), "Bebas Neue": ("latin", False), "Abril Fatface": ("latin", False),
    "Lobster": ("latin", False), "Arial Black": ("latin", False), "Calibri": ("latin", True),
    "MS Gothic": ("han", False), "MS Mincho": ("han", False), "SimSun": ("han", False),
    "PMingLiU": ("han", False), "Yu Gothic": ("han", True), "Malgun Gothic": ("han", True),
    # East Asian faces with no bold cut, with embedded bitmaps (EBDT) and without: which widen
    "MS PGothic": ("han", False), "NSimSun": ("han", False), "Batang": ("han", False), "Gulim": ("han", False),
    "Dotum": ("han", False), "MingLiU": ("han", False), "SimHei": ("han", False), "KaiTi": ("han", False),
    "FangSong": ("han", False),
}
#: What the readings say (decision synthetic-bold-2026-12-03).
ANSWER = ("A Latin face with no bold cut is laid out bold as wide as upright (1.000 to 1.0057 times, mean "
          "1.0013; Arial Black 1.000), not 5 % wider. An East Asian face with no bold cut widens 0.125 pt "
          "a character from 16 pt (none at 15 pt and below) where it is a Japanese or Simplified Chinese "
          "face (OS/2 code pages JIS or GB2312: MS Gothic, MS PGothic, MS Mincho, SimSun, NSimSun, SimHei,"
          " KaiTi, FangSong), and not at all where it is a Korean or Traditional Chinese one (Wansung or "
          "Big5: Batang, Gulim, Dotum, MingLiU, PMingLiU), with ja-JP text alike.")


def boxes(size: int, faces: list[str]) -> tuple[str, list[tuple[str, int]]]:
    """Per face two lines, one under the other: upright, then ``b="1"``."""
    out, keys = [], []
    step = size * 1.3
    for i, face in enumerate(faces):
        kind = FACES[face][0]
        text = LATIN if kind == "latin" else HAN
        for b in (0, 1):
            name = quoteattr(face)
            run = (f'<a:r><a:rPr lang="{"en-US" if kind == "latin" else "ja-JP"}" sz="{size * 100}" b="{b}" '
                   f'dirty="0"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:latin typeface={name}/>'
                   f'<a:ea typeface={name}/></a:rPr><a:t>{text}</a:t></a:r>')
            body = '<a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0"><a:noAutofit/></a:bodyPr>'
            k = 2 * i + b
            out.append(tp.box(k + 2, f"s{k}", 5, 5 + step * k, 940, step * 0.95, body, f"<a:p>{run}</a:p>"))
            keys.append((face, b))
    return "".join(out), keys


def main() -> int:
    capture = "--capture" in sys.argv
    record: dict = {}
    with oracle.session() as ppt:
        for size in SIZES:
            per = max(1, int(530 // (2 * size * 1.3)))
            names = list(FACES)
            for start in range(0, len(names), per):
                shapes_xml, keys = boxes(size, names[start:start + per])
                data = tp.deck(tp.slide(shapes_xml))
                tag = f"synthetic-bold-{size}-{start}"
                done = ppt.run_script(tp.DUMP, data, name=tag, tag="model", suffix=".txt", timeout=300)
                if not done:
                    print(size, done.outcome, done.detail)
                    return 1
                shapes = {s["name"]: s for s in tp.model(done.path.read_text())}
                pdf = ppt.export_pdf(data, name=tag)
                fonts = tp.faces(pdf.path.read_bytes()) if pdf else f"{pdf.outcome}: {pdf.detail}"
                ink: dict = {}
                if capture and size == SIZES[-1]:
                    shot = ppt.capture_window(tp.SHOW, data, name=tag)
                    lines = tp.bands(shot.path) if shot else []
                    if len(lines) == len(keys):
                        ink = {key: line for key, line in zip(keys, lines)}
                for k, (face, b) in enumerate(keys):
                    shape = shapes.get(f"s{k}", {})
                    width = shape["lines"][0]["width"] if shape.get("lines") else None
                    entry = record.setdefault(face, {"text": FACES[face][0], "bold_cut": FACES[face][1], "sizes": {}})
                    cell = entry["sizes"].setdefault(str(size), {})
                    cell["bold_pt" if b else "upright_pt"] = width
                    cell["pdf_faces"] = fonts
                    if (face, b) in ink:
                        cell["bold_ink_px" if b else "upright_ink_px"] = ink[(face, b)]
    for face, entry in record.items():
        count = len(LATIN if entry["text"] == "latin" else HAN)
        for size, cell in entry["sizes"].items():
            if cell.get("upright_pt") and cell.get("bold_pt"):
                extra = cell["bold_pt"] - cell["upright_pt"]
                cell["extra_pt_per_char"] = round(extra / count, 4)
                cell["ratio"] = round(cell["bold_pt"] / cell["upright_pt"], 4)
            print(f"{face:16} {size:>3} up {cell.get('upright_pt')} bold {cell.get('bold_pt')} "
                  f"extra/char {cell.get('extra_pt_per_char')} ratio {cell.get('ratio')}")
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/synthetic_bold_probe.py.",
           "decision": "synthetic-bold-2026-12-03",
           "answer": ANSWER,
           "powerpoint": version, "date": date.today().isoformat(), "latin": LATIN, "han": HAN,
           "faces": record}
    (tp.OBSERVATIONS / "synthetic-bold.json").write_text(json.dumps(out, indent=1, ensure_ascii=False) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
