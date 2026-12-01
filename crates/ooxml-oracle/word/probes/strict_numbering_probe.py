#!/usr/bin/env python3
"""Measure what Word writes for a list's numbering in a Strict Open XML document (phase 3 PJ3):
its picture bullets, level alignments and legal numbering.

Word -- through ``crates/ooxml-oracle/word/oracle.py``'s machine-wide lock -- opens
``corpus/make_picture_bullet_probe/picture-bullet-14.docx`` (picture bullets) and saves it twice:
as a Word Document (``transitional.docx``) and as a Strict Open XML Document (``strict.docx``),
both written to ``tests/data/word-probes/make_strict_numbering_probe/`` for the layout tests.
Recorded, of each twin's numbering part:

* ``bullets``: each ``w:numPicBullet``'s elements as qualified names (``{namespace}local``),
  and the attributes naming its picture (``{namespace}local`` and value);
* ``levels``: the values Word writes for ``w:lvlJc`` and ``w:isLgl``;
* ``images``: how many images Word draws on each twin's PDF page by page.

    python crates/ooxml-oracle/word/probes/strict_numbering_probe.py   # writes crates/ooxml-oracle/word/observations/strict-numbering-word.json

Only the facts read from Word's answers are recorded, and the two documents Word made.
"""

from __future__ import annotations

import json
import plistlib
import shutil
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402
from probe_paths import ORACLE  # noqa: E402

import oracle  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "strict-numbering-word.json"
SOURCE = ORACLE / "corpus" / "make_picture_bullet_probe" / "picture-bullet-14.docx"
TWINS = ORACLE / "tests" / "data" / "word-probes" / "make_strict_numbering_probe"
STRICT_FORMAT = "format strict open xmldocument"


def _numbering(path: Path) -> dict:
    root = ElementTree.fromstring(zipfile.ZipFile(path).read("word/numbering.xml"))
    bullets = []
    levels: dict[str, set] = {"lvlJc": set(), "isLgl": set()}
    for element in root.iter():
        local = element.tag.rsplit("}", 1)[-1]
        if local == "numPicBullet":
            names = sorted({e.tag for e in element.iter()})
            pictures = sorted({f"{k}={v}" for e in element.iter() for k, v in e.attrib.items()
                               if k.rsplit("}", 1)[-1] in ("id", "embed") and v.startswith("rId")})
            bullets.append({"names": names, "pictures": pictures})
        if local in levels:
            levels[local].update(f"{k}={v}" for k, v in element.attrib.items())
    return {"bullets": bullets, "levels": {k: sorted(v) for k, v in levels.items()}}


def _images(pdf: Path) -> list[int]:
    import pypdfium2
    import pypdfium2.raw as raw

    document = pypdfium2.PdfDocument(str(pdf))
    try:
        return [sum(1 for o in page.get_objects(max_depth=5) if o.type == raw.FPDF_PAGEOBJ_IMAGE)
                for page in document]
    finally:
        document.close()


def main() -> None:
    source = SOURCE.read_bytes()
    strict = oracle.word_script([f"save as d file name outputPath file format {STRICT_FORMAT}",
                                 "close d saving no", "quit saving no", "return"])
    TWINS.mkdir(parents=True, exist_ok=True)
    found: dict = {}
    with oracle.session() as word:
        made = {"transitional.docx": word.resave(source, name="strict-numbering-twin"),
                "strict.docx": word.run_script(strict, source, name="strict-numbering-made", tag="strict")}
        for name, outcome in made.items():
            if not outcome:
                raise SystemExit(f"Word did not save {name}: {outcome.outcome} {outcome.detail}")
            shutil.copy(outcome.path, TWINS / name)
        for name in made:
            entry = _numbering(TWINS / name)
            pdf = word.export_pdf((TWINS / name).read_bytes(), name=f"strict-numbering-{Path(name).stem}")
            entry["images"] = _images(pdf.path) if pdf else pdf.outcome
            found[name] = entry
    info = plistlib.loads((oracle.WORD_APP / "Contents" / "Info.plist").read_bytes())
    observed = {
        "_about": "Word's Save As Strict of picture-bullet-14.docx beside its Save As Word Document: each "
                  "twin's picture bullets (their qualified names and the attributes naming their picture), "
                  "the values of w:lvlJc and w:isLgl, and the images Word draws per PDF page. Regenerate "
                  "with crates/ooxml-oracle/word/probes/strict_numbering_probe.py.",
        "word": f"Word {info.get('CFBundleShortVersionString')}",
        "twins": found,
    }
    OBSERVATIONS.write_text(json.dumps(observed, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(OBSERVATIONS)


if __name__ == "__main__":
    main()
