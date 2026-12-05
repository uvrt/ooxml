#!/usr/bin/env python3
"""Whether PowerPoint opens a deck whose end-of-central-directory record points one byte short
of its central directory (a byte inserted just before it), as the BetterOffice fuzz-corpus decks
``fuzz/corpus/pptx-package-parse/{custom-geometry,line-ends,modern-comments,slide-number-fields}``
are; ``Deck::read`` refuses them, Python's ``zipfile`` and Info-ZIP compensate (Phase 4 T1, lane
ph4-t1).

The frozen ``sample.pptx`` (``frozen/pptx2svg/decks/vrt``) as it is (the control) and with one
byte inserted at its central directory's offset, each opened and saved by PowerPoint
(``oracle.py``, its lock, the deck staged in ~) within 90 s; a save that does not return is a
dialog the driver cancels. While the shifted deck was blocked its windows were captured once by
hand (``oracle.capture_tool()``): PowerPoint's repair prompt; what it said is recorded in the JSON,
the capture is not kept.

    python crates/ooxml-oracle/powerpoint/probes/shifted_zip_probe.py

writes crates/ooxml-oracle/powerpoint/observations/shifted-zip.json.
"""
from __future__ import annotations

import json
import plistlib
import struct
import sys
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import oracle  # noqa: E402

SAMPLE = HERE.parents[1] / "frozen/pptx2svg/decks/vrt/sample.pptx"
OBSERVATIONS = HERE.parent / "observations"
APP = Path("/Applications/Microsoft PowerPoint.app/Contents/Info.plist")
#: The repair prompt the shifted deck raised (Dutch PowerPoint, 2026-12-02), read from the capture.
DIALOG = ("PowerPoint heeft in <deck> een probleem met de inhoud aangetroffen. PowerPoint kan "
          "proberen om de presentatie te repareren. Klik op Repareren als u de bron van deze "
          "presentatie vertrouwt. [Annuleren] [Herstellen]")


def shifted(data: bytes) -> tuple[bytes, int]:
    """``data`` with one byte inserted where its end record says the central directory starts."""
    end = data.rfind(b"PK\x05\x06")
    offset = struct.unpack("<I", data[end + 16:end + 20])[0]
    return data[:offset] + b"\x00" + data[offset:], offset


def main() -> None:
    data = SAMPLE.read_bytes()
    broken, offset = shifted(data)
    runs = []
    with oracle.session() as session:
        for name, deck in (("sample", data), ("sample-shifted", broken)):
            outcome = session.save_as(deck, name=f"shifted-zip-{name}", timeout=90)
            runs.append({"deck": name, "opened": outcome.ok, "outcome": outcome.outcome,
                         "detail": oracle.recorded(outcome.detail), "seconds": round(outcome.seconds, 1)})
    version = plistlib.loads(APP.read_bytes()).get("CFBundleShortVersionString")
    record = {
        "decision": "shifted-zip-refused-2026-12-02",
        "date": date.today().isoformat(), "powerpoint": version,
        "shift": f"one byte inserted at the central directory's offset {offset}",
        "runs": runs,
        "dialog": DIALOG,
        "earlier_runs": "the same day the shifted deck blocked the save for 90 s twice (the prompt up, "
                        "captured once, then cancelled by the driver); a later run's open returned "
                        "after about 70 s with no presentation open. Either way it is not opened.",
        "fuzz_decks": "custom-geometry.pptx blocks the same way; rezipped well-formed it still "
                      "blocks (its content needs repair too, apart from the shift)",
        "verdict": "PowerPoint does not open the shifted zip silently: it offers a repair. "
                   "Deck::read's refusal stands.",
    }
    OBSERVATIONS.mkdir(exist_ok=True)
    path = OBSERVATIONS / "shifted-zip.json"
    path.write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
    print(path.read_text())


if __name__ == "__main__":
    main()
