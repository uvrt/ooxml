#!/usr/bin/env python3
"""Which face Word draws a character with when the run's face lacks it (Phase 4 R2b,
per-glyph fallback), by script, run language and the run's stated faces: the Word side of
``crates/ooxml-oracle/powerpoint/probes/glyph_fallback_probe.py``, over the same cases
(``powerpoint/probes/glyph_fallback_cases.json``).

One document (no theme; document defaults Calibri, ``w:lang`` en-US / en-US / ar-SA): per case
character one paragraph holding it ``repeat`` times at ``size_pt`` (Arabic copies separated by
U+200C), in a run naming the script's Latin face as ``w:ascii`` / ``w:hAnsi`` (``plain``), or as
``w:eastAsia`` and ``w:cs`` as well (``stated``), with ``w:lang`` ``w:val``, ``w:eastAsia`` and
``w:bidi`` all the case's language. Word exports it to PDF (``oracle.py``, its lock), and pdfium
gives each character's origin and the font it is drawn with: the advance is the distance across
the first ``repeat // 2`` copies, and the face is the font's name. Writes
``crates/ooxml-oracle/word/observations/glyph-fallback.json``.

    python crates/ooxml-oracle/word/probes/glyph_fallback_probe.py
"""

from __future__ import annotations

import ctypes
import json
import sys
from datetime import date
from pathlib import Path
from xml.sax.saxutils import escape

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402,F401  (the driver and the fixture makers on the path)
import oracle  # noqa: E402
from language_probe import document  # noqa: E402

HERE = Path(__file__).resolve().parent
CASES = json.loads((HERE.parents[1] / "powerpoint/probes/glyph_fallback_cases.json").read_text())
OBSERVATIONS = HERE.parent / "observations"
ZWNJ = "‌"


#: The decisions the observation sits under (recorded with it).
EMOJI = ("emoji-follows-windows-2026-12-03: the emoji cases record the Mac's Apple Color Emoji; "
         "the tools do not follow it. Emoji falls back to Segoe UI Emoji, as Windows Office draws "
         "it; Word on Windows is not probed yet, so its advances are unmeasured. The other rows "
         "follow this Mac observation until it is (fallback-follows-windows-2026-12-03 is "
         "PowerPoint's).")


def cases() -> list[dict]:
    out = []
    for script, spec in CASES["scripts"].items():
        for lang in spec["langs"]:
            for run in CASES["runs"]:
                for ch in spec["chars"]:
                    out.append({"script": script, "char": ch, "lang": lang, "run": run})
    return out


def paragraph(case: dict) -> str:
    spec = CASES["scripts"][case["script"]]
    face = escape(spec["latin"], {'"': "&quot;"})
    fonts = f'w:ascii="{face}" w:hAnsi="{face}"' + (f' w:eastAsia="{face}" w:cs="{face}"' if case["run"] == "stated" else "")
    lang = case["lang"]
    size = CASES["size_pt"] * 2
    joiner = ZWNJ if case["script"].startswith("arabic") else ""
    text = joiner.join([case["char"]] * CASES["repeat"])
    return (f'<w:p><w:r><w:rPr><w:rFonts {fonts}/><w:sz w:val="{size}"/><w:szCs w:val="{size}"/>'
            f'<w:lang w:val="{lang}" w:eastAsia="{lang}" w:bidi="{lang}"/></w:rPr>'
            f'<w:t xml:space="preserve">{escape(text)}</w:t></w:r></w:p>')


def characters(pdf: Path) -> list[tuple[str, float, str]]:
    """Every character of the PDF, in order: the character, its origin's x (points) and the
    name of the font it is drawn with."""
    import pypdfium2
    import pypdfium2.raw as raw
    out: list[tuple[str, float, str]] = []
    document_ = pypdfium2.PdfDocument(str(pdf))
    for page in document_:
        text = page.get_textpage()
        for i in range(text.count_chars()):
            code = raw.FPDFText_GetUnicode(text.raw, i)
            x, y = ctypes.c_double(), ctypes.c_double()
            raw.FPDFText_GetCharOrigin(text.raw, i, ctypes.byref(x), ctypes.byref(y))
            buffer = ctypes.create_string_buffer(256)
            flags = ctypes.c_int()
            raw.FPDFText_GetFontInfo(text.raw, i, buffer, 256, ctypes.byref(flags))
            name = buffer.value.decode("latin-1").split("+", 1)[-1]
            if 0xDC00 <= code <= 0xDFFF and out and 0xD800 <= ord(out[-1][0]) <= 0xDBFF:
                high, origin, _ = out.pop()  # a surrogate pair: one character, at the first half
                code = 0x10000 + ((ord(high) - 0xD800) << 10) + (code - 0xDC00)
                out.append((chr(code), origin, name))
                continue
            out.append((chr(code), x.value, name))
    return out


def main() -> int:
    every = cases()
    data = document("".join(paragraph(c) for c in every))
    with oracle.session() as word:
        pdf = word.export_pdf(data, name="glyph-fallback", timeout=300)
    if not pdf:
        print(pdf.outcome, pdf.detail)
        return 1
    drawn = [c for c in characters(pdf.path) if c[0] not in (ZWNJ, "\r", "\n", " ")]
    half = CASES["repeat"] // 2
    result: dict[str, dict] = {}
    at = 0
    for case in every:
        group = []
        while at < len(drawn) and drawn[at][0] != case["char"]:
            at += 1  # what pdfium reads between the cases (a character it splits or adds)
        while at < len(drawn) and drawn[at][0] == case["char"]:
            group.append(drawn[at])
            at += 1
        key = f"{case['script']}/{case['lang']}/{case['run']}"
        row = result.setdefault(key, {"script": case["script"], "lang": case["lang"], "run": case["run"],
                                      "chars": CASES["scripts"][case["script"]]["chars"], "advances_em": [],
                                      "pdf_faces": []})
        if len(group) <= half:
            row["advances_em"].append(None)
            row["pdf_faces"].append(None)
            continue
        advance = abs(group[half][1] - group[0][1]) / half / CASES["size_pt"]
        row["advances_em"].append(round(advance, 4))
        row["pdf_faces"].append(sorted({g[2] for g in group}))
    version = __import__("plistlib").loads(
        Path("/Applications/Microsoft Word.app/Contents/Info.plist").read_bytes()).get("CFBundleShortVersionString")
    record = {"_about": __doc__.split("\n\n")[0] + " Generated by word/probes/glyph_fallback_probe.py.",
              "emoji": EMOJI,
              "word": version, "date": date.today().isoformat(), "cases": result}
    OBSERVATIONS.mkdir(exist_ok=True)
    (OBSERVATIONS / "glyph-fallback.json").write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
    for key, row in result.items():
        print(f"{key:30} {row['advances_em']} {row['pdf_faces']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
