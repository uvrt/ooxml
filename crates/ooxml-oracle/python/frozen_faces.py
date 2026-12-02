"""The faces a deck embeds as pptx2svg 0.3.10 reads them, frozen for the Rust differential
(``ooxml-oracle``'s ``faces-diff``): per ``<p:embeddedFont>`` and slot the decoded TrueType
file's SHA-256 and length, or the problem 0.3.10 reports for it, and per family the measure
table 0.3.10 builds from its faces (``metrics_from_faces``); and the tables 0.3.10 lays an
absent Symbol or Wingdings out with (``recorded_font_metrics``).

Run with the frozen reference's Python::

    PHASE4_REFERENCE_SHA=... python frozen_faces.py write                       # frozen/pptx2svg/faces
    PHASE4_REFERENCE_SHA=... python frozen_faces.py write --decks DIR --out OUT  # any corpus

Every deck below the frozen decks (or DIR) that embeds a font gives faces/<its path>.json (or
OUT/...); recorded.json holds the symbol tables.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import frozen_reference  # noqa: E402
import frozen_renders  # noqa: E402

import pptx2svg  # noqa: E402
from ooxml_common.fonts import embedded  # noqa: E402
from ooxml_common.fonts.eot import EotError  # noqa: E402
from ooxml_common.fonts.sfnt import SfntError, read_sfnt  # noqa: E402
from ooxml_common.fonts.eot import embedding_refusal  # noqa: E402
from ooxml_common.text import recorded_symbol_faces  # noqa: E402
from ooxml_common.text.fontmap import family_key  # noqa: E402
from ooxml_common.text.symbol_fonts import recorded_font_metrics  # noqa: E402
from pptx2svg.parse.parts import read_presentation  # noqa: E402

SLOTS = (("regular", "regular", False, False), ("bold", "bold", True, False),
         ("italic", "italic", False, True), ("boldItalic", "bold_italic", True, True))


def table(metrics) -> dict:
    """A measure table as JSON: code points in hex, pairs as ``"left right"``."""
    def chars(widths):
        return {f"{ord(c):x}": w for c, w in sorted(widths.items())}

    def pairs(found):
        return {f"{ord(p[0]):x} {ord(p[1]):x}": v for p, v in sorted(found.items())}

    legacy = metrics.legacy_kerning
    return {
        "units_per_em": metrics.units_per_em, "ascender": metrics.ascender,
        "descender": metrics.descender, "line_gap": metrics.line_gap,
        "default_width": metrics.default_width, "cjk_width": metrics.cjk_width,
        "bold_default_width": metrics.bold_default_width, "bold_cjk_width": metrics.bold_cjk_width,
        "variable": bool(metrics.variable), "widths": chars(metrics.widths),
        "bold_widths": chars(metrics.bold_widths),
        "legacy_pairs": pairs(legacy.pairs) if legacy is not None else None,
        "legacy_bold_pairs": pairs(legacy.bold_pairs) if legacy is not None else None,
    }


def deck_json(path: str) -> dict:
    package = pptx2svg._open_package(path)
    presentation = read_presentation(package, [])
    fonts = []
    for entry in presentation.embedded_fonts:
        family = (entry.typeface or "").strip()
        if not family:
            continue
        slots, decoded = {}, {}
        for slot, field, bold, italic in SLOTS:
            rel = getattr(entry, field)
            if not rel:
                continue
            payload = embedded._read_font_part(package, entry.part_path, rel)
            if payload is None:
                slots[slot] = {"error": "font-embedded-unreadable"}
                continue
            try:
                font = embedded._decode(payload)
                refusal = embedding_refusal(read_sfnt(font).fs_type)
            except (EotError, SfntError) as error:
                slots[slot] = {"error": embedded._problem_code(error), "message": str(error)}
                continue
            if refusal is not None:
                slots[slot] = {"error": "font-embedded-restricted"}
                continue
            decoded[(bold, italic)] = font
            slots[slot] = {"sha256": hashlib.sha256(font).hexdigest(), "length": len(font)}
        metrics = table(embedded.metrics_from_faces(decoded)) if decoded else None
        fonts.append({"typeface": entry.typeface, "key": family_key(family), "slots": slots,
                      "metrics": metrics})
    return {"fonts": fonts}


def write(decks: str, out: str) -> None:
    for root, _, files in os.walk(decks):
        for name in sorted(files):
            if not name.endswith(".pptx"):
                continue
            path = os.path.join(root, name)
            target = os.path.join(out, os.path.relpath(path, decks))[: -len(".pptx")] + ".json"
            os.makedirs(os.path.dirname(target), exist_ok=True)
            try:
                found = deck_json(path)
            except Exception as error:  # noqa: BLE001 -- a deck 0.3.10 cannot open is recorded so
                found = {"error": f"{type(error).__name__}: {error}"}
            if not found.get("fonts") and "error" not in found:
                continue  # nothing embedded: nothing to compare
            with open(target, "w", encoding="utf-8") as handle:
                json.dump(found, handle, indent=1, sort_keys=True)
            print(f"{os.path.relpath(path, decks)}: {len(found.get('fonts', []))} embedded font(s)")
    recorded = {face: table(recorded_font_metrics(face)) for face in sorted(recorded_symbol_faces.METRICS)
                if recorded_font_metrics(face) is not None}
    with open(os.path.join(out, "recorded.json"), "w", encoding="utf-8") as handle:
        json.dump(recorded, handle, indent=1, sort_keys=True)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)
    w = sub.add_parser("write")
    w.add_argument("--decks", help="every .pptx below this folder instead of the frozen decks")
    w.add_argument("--out", help="where to write (with --decks)")
    args = parser.parse_args(argv)
    frozen_reference.check()
    if args.decks is not None and args.out is None:
        parser.error("--decks needs --out")
    decks = args.decks or str(frozen_renders.FROZEN / "decks")
    write(decks, args.out or str(frozen_renders.FROZEN / "faces"))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
