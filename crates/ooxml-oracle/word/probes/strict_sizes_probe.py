#!/usr/bin/env python3
"""Measure how Word reads a run's sizes written as universal measures (phase 3 PJ2b): ISO/IEC
29500 Strict allows ``w:sz``, ``w:szCs`` and ``w:kern`` (half-point measures), ``w:position``
(a signed half-point measure) and ``w:spacing`` (a signed twips measure) to be written as a
decimal number and a unit (``10.3pt``, ``0.5cm``, ``-2.3pt``).

Word -- through ``crates/ooxml-oracle/word/oracle.py``'s machine-wide lock -- opens the
transitional twin of the strict probe (``tests/data/word-probes/make_strict_probe/transitional.docx``,
made by ``strict_probe.py``) with one paragraph added per case, its run's ``w:rPr`` written in
universal measures, and saves it as a Word Document, which writes each value as an integer
(half-points, or twips for ``w:spacing``).  ``cases`` records, per case, what was written and
what Word saved (``null`` where Word dropped the property).

    python crates/ooxml-oracle/word/probes/strict_sizes_probe.py   # writes crates/ooxml-oracle/word/observations/strict-sizes-word.json

Only the facts read from Word's answers are recorded.
"""

from __future__ import annotations

import io
import json
import plistlib
import re
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402
from probe_paths import ORACLE  # noqa: E402

import oracle  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "strict-sizes-word.json"
TWIN = ORACLE / "tests" / "data" / "word-probes" / "make_strict_probe" / "transitional.docx"
#: The properties, in ``CT_RPr``'s order.
ORDER = ("spacing", "kern", "position", "sz", "szCs")
#: One run per case: each property written as a universal measure.
CASES = [
    {"spacing": "1.33pt", "kern": "10.75pt", "position": "-2.3pt", "sz": "10.3pt", "szCs": "9.9pt"},
    {"spacing": "-0.7pt", "kern": "1pc", "position": "2.3pt", "sz": "11pt", "szCs": "0.5cm"},
    {"spacing": "0.1in", "kern": "3mm", "position": "-0.1cm", "sz": "0.15in", "szCs": "1.5pi"},
    {"spacing": "2.5mm", "kern": "8.99pt", "position": "1.74pt", "sz": "12.74pt", "szCs": "7.2mm"},
    {"spacing": "-1.5pt", "kern": "2pt", "position": "-3.25mm", "sz": "9pt", "szCs": "9.25pt"},
    {"spacing": "-1in", "kern": "4pt", "position": "-1.5pt", "sz": "13pt", "szCs": "13pt"},
    {"spacing": "-0.5in", "kern": "6pt", "position": "-2pt", "sz": "14.5pt", "szCs": "0.2in"},
    {"spacing": "-2.75cm", "kern": "0.5pc", "position": "-0.75pc", "sz": "1pc", "szCs": "1.01pc"},
]


def _with_cases(data: bytes) -> bytes:
    paragraphs = []
    for k, case in enumerate(CASES):
        props = "".join(f'<w:{name} w:val="{case[name]}"/>' for name in ORDER)
        paragraphs.append(f"<w:p><w:r><w:rPr>{props}</w:rPr><w:t>Size probe {k}</w:t></w:r></w:p>")
    added = "".join(paragraphs)
    source = zipfile.ZipFile(io.BytesIO(data))
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as target:
        for item in source.infolist():
            content = source.read(item.filename)
            if item.filename == "word/document.xml":
                xml = content.decode("utf-8")
                at = xml.rindex("<w:sectPr")
                content = (xml[:at] + added + xml[at:]).encode("utf-8")
            target.writestr(item, content)
    return out.getvalue()


def _saved(xml: str, k: int) -> dict:
    """The ``w:rPr`` Word saved for case ``k``'s run: each property's value, ``None`` if gone."""
    run = re.search(r"<w:r(?:\s[^>]*)?>((?:(?!</w:r>).)*?)<w:t(?:\s[^>]*)?>Size probe " + str(k) + "</w:t>",
                    xml, re.S)
    if run is None:
        raise SystemExit(f"case {k}: its run is not in Word's document")
    found = {}
    for name in ORDER:
        value = re.search(rf'<w:{name} w:val="([^"]*)"/>', run.group(1))
        found[name] = value.group(1) if value else None
    return found


def main() -> None:
    probe = _with_cases(TWIN.read_bytes())
    with oracle.session() as word:
        saved = word.resave(probe, name="strict-sizes")
        if not saved:
            raise SystemExit(f"Word did not save the probe: {saved.outcome} {saved.detail}")
        xml = zipfile.ZipFile(saved.path).read("word/document.xml").decode("utf-8")
    cases = [{"written": case, "word": _saved(xml, k)} for k, case in enumerate(CASES)]
    info = plistlib.loads((oracle.WORD_APP / "Contents" / "Info.plist").read_bytes())
    observed = {
        "_about": "A run's w:spacing, w:kern, w:position, w:sz and w:szCs written as universal measures, "
                  "and what Word saved for each (half-points; twips for w:spacing; null where dropped). "
                  "Regenerate with crates/ooxml-oracle/word/probes/strict_sizes_probe.py.",
        "word": f"Word {info.get('CFBundleShortVersionString')}",
        "cases": cases,
    }
    OBSERVATIONS.write_text(json.dumps(observed, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(OBSERVATIONS)


if __name__ == "__main__":
    main()
