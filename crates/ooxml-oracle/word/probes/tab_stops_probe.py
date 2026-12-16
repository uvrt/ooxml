#!/usr/bin/env python3
"""Measure where Word puts the text after a right, centre or decimal tab, and where it wraps
the line that follows (lane p5-w11, Phase 5 F1 cause B of lane p5-w10).  Lane p5-w10 found a
made-up legal-style numbered paragraph -- a right tab at 1985 twips, a hanging indent of 2098
(left 2098), "TAB label TAB long text" -- whose first line the layout let run some 85 pt past
the right margin, where Word wrapped it as it wraps the paragraph without the right tab.

Each case is one made-up paragraph (``cases/wf_cases.py``'s A4 page, 72 pt margins, Calibri
11 pt, default stops every 708 twips, compatibility mode 15): tabs, a label and a long run of
numbered words ``w01xx w02xx ...`` under custom stops of each alignment before, at and after
the hanging indent's position, without a hanging indent (the default stops), a label wider
than its stop's room, a stop past the right margin, and a left stop as the control.  Word --
through ``oracle.py``'s machine-wide lock, started in ``en_US`` -- exports each to PDF; every
character's pen x (``FPDFText_GetCharOrigin``) is read off it, line by line.

    python crates/ooxml-oracle/word/probes/tab_stops_probe.py [case...]
    # writes crates/ooxml-oracle/word/observations/tab-stops-word.json
    python crates/ooxml-oracle/word/probes/tab_stops_probe.py --freeze
    # writes each case's document (no Word) to
    # crates/ooxml-oracle/tests/data/word-probes/tab_stops_probe/, which the layout's test
    # (tests/integration/word_observed/tab_stops.rs) lays out

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from xml.sax.saxutils import escape

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import wf_cases as wf  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "tab-stops-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "tab_stops_probe"
#: Two characters whose baselines are within this (pt) are on one line.
SAME_LINE = 1.0
#: The long text after the label: numbered words, so a line's last word says where it wrapped.
LONG = " ".join(f"w{k:02}xx" for k in range(1, 40))
#: A hanging indent of 2098 twips (the paragraph's lines from 2098, its first from 0).
HANGING = '<w:ind w:left="2098" w:hanging="2098"/>'
SPACING = '<w:spacing w:before="0" w:after="240" w:line="240" w:lineRule="auto"/>'
TAB = "\t"


def stops(*tabs: tuple[str, int]) -> str:
    return "<w:tabs>" + "".join(f'<w:tab w:val="{val}" w:pos="{pos}"/>' for val, pos in tabs) + "</w:tabs>"


def runs(text: str) -> str:
    """``text`` as runs, each tab a ``w:tab`` of its own run."""
    out = []
    for k, part in enumerate(text.split(TAB)):
        if k:
            out.append("<w:r><w:tab/></w:r>")
        if part:
            out.append(f'<w:r><w:t xml:space="preserve">{escape(part)}</w:t></w:r>')
    return "".join(out)


def paragraph(tabs: str, ind: str, text: str) -> str:
    return f"<w:p><w:pPr>{tabs}{SPACING}{ind}</w:pPr>{runs(text)}</w:p>"


#: name -> (the custom stops, the indent, the text).
CASES: dict[str, tuple[str, str, str]] = {
    # The stop before the hanging indent's position (1985 < 2098): lane p5-w10's case.
    "right_before": (stops(("right", 1985)), HANGING, f"{TAB}nnu{TAB}{LONG}"),
    "center_before": (stops(("center", 1985)), HANGING, f"{TAB}nnu{TAB}{LONG}"),
    "decimal_before": (stops(("decimal", 1985)), HANGING, f"{TAB}1.2{TAB}{LONG}"),
    "left_before": (stops(("left", 1000)), HANGING, f"{TAB}nnu{TAB}{LONG}"),
    "none_hanging": ("", HANGING, f"nnu{TAB}{LONG}"),
    # At and after it: the first tab goes to the hanging stop.
    "right_at": (stops(("right", 2098)), HANGING, f"{TAB}nnu{TAB}{LONG}"),
    "right_after": (stops(("right", 2500)), HANGING, f"{TAB}nnu{TAB}{LONG}"),
    "center_after": (stops(("center", 2500)), HANGING, f"{TAB}nnu{TAB}{LONG}"),
    "decimal_after": (stops(("decimal", 2500)), HANGING, f"{TAB}1.2{TAB}{LONG}"),
    # The long text itself after the right stop, no second tab.
    "right_only": (stops(("right", 1985)), HANGING, f"{TAB}{LONG}"),
    "right_label_only": (stops(("right", 1985)), HANGING, f"{TAB}nnu {LONG}"),
    # A label wider than the stop's room: ending before, and past, the hanging indent.
    "right_wide": (stops(("right", 1985)), HANGING, f"{TAB}{'nnu' * 5}{TAB}{LONG}"),
    "right_wider": (stops(("right", 1985)), HANGING, f"{TAB}{'nnu' * 8}{TAB}{LONG}"),
    "center_wide": (stops(("center", 1985)), HANGING, f"{TAB}{'nnu' * 8}{TAB}{LONG}"),
    # Two stops after the label: the hanging stop or a later custom one.
    "right_then_left": (stops(("right", 1985), ("left", 3000)), HANGING, f"{TAB}nnu{TAB}{LONG}"),
    "right_right": (stops(("right", 1985), ("right", 4000)), HANGING, f"{TAB}nnu{TAB}nnu{TAB}{LONG}"),
    # No hanging indent: the next stop after the label is a default one (708, 1416, 2124...).
    "right_default": (stops(("right", 1985)), "", f"{TAB}nnu{TAB}{LONG}"),
    "center_default": (stops(("center", 1985)), "", f"{TAB}nnu{TAB}{LONG}"),
    "decimal_default": (stops(("decimal", 1985)), "", f"{TAB}1.2{TAB}{LONG}"),
    "right_default_left": (stops(("right", 1985)), '<w:ind w:left="2098"/>', f"{TAB}nnu{TAB}{LONG}"),
    "right_default_wider": (stops(("right", 1985)), "", f"{TAB}{'nnu' * 8}{TAB}{LONG}"),
    # A stop past the right margin (the column is 9026 twips wide).
    "right_past": (stops(("right", 9500)), "", f"{TAB}nnu{TAB}{LONG}"),
    "right_past_hanging": (stops(("right", 9500)), HANGING, f"{TAB}nnu{TAB}{LONG}"),
    "right_past_long": (stops(("right", 9500)), "", f"nnu{TAB}{LONG}"),
    "right_past_short": (stops(("right", 9500)), "", f"{TAB}nnu{TAB}w01xx w02xx"),
    "right_past_label": (stops(("right", 9500)), "", f"{TAB}nnu"),
    "right_margin": (stops(("right", 9026)), "", f"{TAB}nnu{TAB}w01xx w02xx"),
    "center_past": (stops(("center", 9500)), "", f"{TAB}nnu{TAB}w01xx w02xx"),
    "left_past": (stops(("left", 9500)), "", f"nnu{TAB}{LONG}"),
    "decimal_past": (stops(("decimal", 9500)), "", f"{TAB}1.2{TAB}w01xx w02xx"),
    "left_past_short": (stops(("left", 9500)), "", f"nnu{TAB}w01xx"),
    # Compatibility mode 14 (Word 2010).
    "left_past_14": (stops(("left", 9500)), "", f"nnu{TAB}{LONG}"),
    "right_past_14": (stops(("right", 9500)), "", f"{TAB}nnu{TAB}{LONG}"),
    "right_before_14": (stops(("right", 1985)), HANGING, f"{TAB}nnu{TAB}{LONG}"),
}


def document(name: str) -> bytes:
    return wf.package(paragraph(*CASES[name]), mode=14 if name.endswith("_14") else 15)


# --- reading Word's answers ------------------------------------------------------------

def lines(pdf: Path) -> list[dict]:
    """Every line of the first page, top to bottom: its text without white space and each
    character's pen x, in pt from the column's left edge (one string, a line of the recording)."""
    import ctypes

    import pypdfium2
    import pypdfium2.raw as raw

    document = pypdfium2.PdfDocument(str(pdf))
    try:
        textpage = document[0].get_textpage()
        found: list[list] = []
        for index in range(textpage.count_chars()):
            ch = textpage.get_text_range(index, 1)
            if not ch.strip():
                continue
            x, y = ctypes.c_double(), ctypes.c_double()
            raw.FPDFText_GetCharOrigin(textpage.raw, index, x, y)
            if not found or abs(found[-1][0] - y.value) > SAME_LINE:
                found.append([y.value, "", []])
            found[-1][1] += ch
            found[-1][2].append(round(x.value - 72.0, 3))
    finally:
        document.close()
    return [{"text": text, "pens": " ".join(f"{pen:.3f}" for pen in pens)} for _, text, pens in found]


def freeze() -> int:
    FROZEN.mkdir(parents=True, exist_ok=True)
    for name in CASES:
        (FROZEN / f"{name}.docx").write_bytes(document(name))
    print("froze", FROZEN)
    return 0


def main() -> int:
    args = sys.argv[1:]
    if "--freeze" in args:
        return freeze()
    only = [a for a in args if not a.startswith("-")]
    observed: dict = {
        "_about": "Where Word draws the text after right, centre and decimal tabs and where it wraps the line: per "
                  "case, each line of the paragraph's text (white space dropped) and each character's pen x in pt "
                  "from the column's left edge (space-separated), read off Word's PDF; cases ending _14 in "
                  "compatibility mode 14, the rest in 15. Regenerate with "
                  "crates/ooxml-oracle/word/probes/tab_stops_probe.py.",
        "cases": {},
    }
    if OBSERVATIONS.exists() and only:
        observed = json.loads(OBSERVATIONS.read_text())
    with oracle.session(locale="en_US") as word:
        observed["word"] = "Word for Mac, en_US"
        for name in CASES:
            if only and name not in only:
                continue
            result = word.export_pdf(document(name), name=f"tabs-{name}")
            if not result:
                print(name, "failed:", result.outcome, result.detail, flush=True)
                observed["cases"][name] = {"failed": True}
                continue
            drawn = lines(result.path)
            observed["cases"][name] = {"lines": drawn}
            print(name, [(line["text"][:12], line["text"][-6:], line["pens"].split()[0]) for line in drawn], flush=True)
    OBSERVATIONS.write_text(wf.compact_json(observed) + "\n")
    print("wrote", OBSERVATIONS)
    return 0


if __name__ == "__main__":
    sys.exit(main())
