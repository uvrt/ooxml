#!/usr/bin/env python3
"""How PowerPoint opens SmartArt the Rust `edit_smartart` changed (Phase 4 T6d).

The decks are test_chart_cases' smartart.pptx (a three-node list on slide 1, frame 256.3; a
two-level list on slide 2, frame 257.3) after one `edit_smartart` call each, made by the Rust
host through pptx-agent's toolbox: a text set (the cached drawing patched), a node added at the
top level or under a node, a node removed (the cached drawing dropped, with its relationship,
part and content type).  Each is opened by PowerPoint: exported to PDF (a deck PowerPoint would
repair gives no PDF), its slide captured on screen at 100 % (``capture_window``, the display kept
awake: the reference R3c-4 lays SmartArt out against), and saved again, to see whether
PowerPoint writes the cached drawing back.

    <lane venv>/bin/python smartart_probe.py make DIR       # the decks, on the Rust host
    python3 smartart_probe.py measure DIR                    # PowerPoint, under its lock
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

OBSERVATION = "smartart-edits-2026-12-05"
#: test_chart_cases' smartart.pptx (frozen pptx-agent stream input).
DECK = (Path(__file__).resolve().parents[2] / "frozen" / "pptx-agent" / "streams" / "inputs"
        / "e1258408478858ac17395b476a206a3b81bc83a2f77531076c4e5cd3a9009fe5.pptx")
#: Each case: its name, the slide it shows and its `edit_smartart` call (none: the deck as given).
CASES = [
    ("original", 1, None),
    ("original-slide-2", 2, None),
    ("set-text", 1, {"target": "256.3", "action": "set_text", "node": 0, "text": "First"}),
    ("set-text-lines", 1, {"target": "256.3", "action": "set_text", "node": 1, "text": "Build\nand test"}),
    ("set-text-two-level", 2, {"target": "257.3", "action": "set_text", "node": 1, "text": "Quicker edits"}),
    ("add-node", 1, {"target": "256.3", "action": "add_node", "text": "New"}),
    ("add-child", 2, {"target": "257.3", "action": "add_child", "node": 0, "text": "Clearer replies"}),
    ("remove-node", 1, {"target": "256.3", "action": "remove_node", "node": 1}),
    ("remove-branch", 2, {"target": "257.3", "action": "remove_node", "node": 0}),
]


def make(folder: Path) -> int:
    """Each case's deck, edited by the Rust host (run in the lane's environment)."""
    from ooxml_edit.tools import Toolbox
    from pptx_agent.tools import FORMAT, GROUPS, TOOLS

    toolbox = Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS)
    folder.mkdir(parents=True, exist_ok=True)
    for name, _, call in CASES:
        session = toolbox.session()
        doc = session.open(DECK.read_bytes(), "smartart.pptx")
        if call is not None:
            result = toolbox.dispatch(session, "edit_smartart", {"doc": doc, **call})
            assert result.ok, (name, result.to_json())
        (folder / f"{name}.pptx").write_bytes(session.save(doc).data)
    return 0


def drawings(data: bytes) -> list[str]:
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        return sorted(n for n in z.namelist() if re.match(r"^ppt/diagrams/drawing\d+\.xml$", n))


def measure(folder: Path) -> int:
    """Each deck opened by PowerPoint: its PDF, its slide on screen, and its save."""
    import oracle
    import text_probe as tp
    from placeholder_probe import APP, OBSERVATIONS

    show = tp.SHOW.replace("number 1", "number ((item 3 of argv) as integer)")
    assert show != tp.SHOW
    rows = []
    with oracle.session() as ppt:
        ppt.launch()
        for name, slide, call in CASES:
            data = (folder / f"{name}.pptx").read_bytes()
            pdf = ppt.export_pdf(data, name=f"smartart-{name}")
            shot = ppt.capture_window(show, data, name=f"smartart-{name}", args=[str(slide)])
            saved = ppt.save_as(data, name=f"smartart-{name}")
            rows.append({
                "case": name, "slide": slide, "call": call,
                "deck_sha256": hashlib.sha256(data).hexdigest(),
                "drawings": drawings(data),
                "opens_without_repair": bool(pdf),
                "pdf": pdf.path.name if pdf else f"{pdf.outcome}: {pdf.detail}",
                "capture": shot.path.name if shot else f"{shot.outcome}: {shot.detail}",
                "saved_drawings": drawings(saved.path.read_bytes()) if saved else f"{saved.outcome}: {saved.detail}",
            })
    every = all(r["opens_without_repair"] for r in rows)
    redrawn = all(r["saved_drawings"] == drawings(DECK.read_bytes()) for r in rows if isinstance(r["saved_drawings"], list))
    answer = (("Every deck opens without repair. " if every else "A deck did not open cleanly: see the rows. ")
              + ("PowerPoint's save writes each cached drawing back, the dropped ones included."
                 if redrawn else "PowerPoint's save does not write every dropped drawing back: see saved_drawings."))
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/smartart_probe.py.",
           "observation": OBSERVATION, "answer": answer, "opens_without_repair": every,
           "dropped_drawings_written_back": redrawn, "powerpoint": version, "platform": "macOS",
           "locale": "en_US", "date": date.today().isoformat(),
           "deck_sha256": hashlib.sha256(DECK.read_bytes()).hexdigest(),
           "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": rows}
    (OBSERVATIONS / "smartart-edits.json").write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps(out, indent=1))
    return 0 if every else 1


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("make", "measure"):
        raise SystemExit(__doc__)
    raise SystemExit((make if sys.argv[1] == "make" else measure)(Path(sys.argv[2])))
