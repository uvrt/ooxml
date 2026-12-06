#!/usr/bin/env python3
"""A family PowerPoint does not have, under an Aptos theme (Phase 4 CS1c, decision
missing-face-calibri-2026-12-02, measured under Calibri and Arial themes by text_probe.py's
pitch cases).

The deck is pptx-agent 0.1.27's frozen input of ``test_font_dirs`` (its streams' inputs): the
Office 2023 theme (Aptos), one text box 252 x 72 pt, noAutofit, in "Fontdirs Probe Mono" (no
such family anywhere) at 18 pt. 0.1 measured it with no table for the family and found a line
0.0 pt from its wrap; the tools measure it in Calibri. PowerPoint's object model gives its
lines, its PDF export the faces it drew them in; written to observations/missing-face.json.
Through ``oracle.py`` and its lock, under en_US.

    python3 crates/ooxml-oracle/powerpoint/probes/missing_face_probe.py
"""

from __future__ import annotations

import json
import sys
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402
from text_probe import DUMP, faces, model, page_text  # noqa: E402

INPUT = (HERE.parents[1] / "frozen/pptx-agent/streams/inputs"
         / "a5862418645eda0a1b87f3a2eb93f59feb8b71ac9ba779c983853baafecb1b08.pptx")


def main() -> int:
    version = APP.exists() and __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    data = INPUT.read_bytes()
    with oracle.session() as ppt:
        ppt.launch("en_US", "en-US")
        done = ppt.run_script(DUMP, data, name="missing-face", tag="model", suffix=".txt")
        answered = model(done.path.read_text()) if done else f"{done.outcome}: {done.detail}"
        pdf = ppt.export_pdf(data, name="missing-face")
        drawn = faces(pdf.path.read_bytes()) if pdf else f"{pdf.outcome}: {pdf.detail}"
        text = page_text(pdf.path) if pdf else None
    record = {
        "_about": "missing-face: pptx-agent 0.1.27's frozen test_font_dirs deck (Aptos theme; a 252 x 72 pt "
                  "noAutofit box in 'Fontdirs Probe Mono', no such family, 18 pt). 'model': the object model's "
                  "answer per shape (points; frame, auto size, first character's size, text bounds, per line its "
                  "bounds, size and text). 'pdf_faces': the fonts PowerPoint's PDF export names; 'pdf_text': its "
                  "text by line. Regenerate with crates/ooxml-oracle/powerpoint/probes/missing_face_probe.py.",
        "decision": "missing-face-calibri-2026-12-02",
        "powerpoint": version,
        "date": date.today().isoformat(),
        "input": INPUT.name,
        "model": answered,
        "pdf_faces": drawn,
        "pdf_text": text,
    }
    (OBSERVATIONS / "missing-face.json").write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
    print(json.dumps(record, ensure_ascii=False)[:800])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
