#!/usr/bin/env python3
"""How PowerPoint numbers slides around a hidden one, and does it open a deck a session saved with
a redline (round 68 PR3)?

Made-up decks, written by two ignored tests:

- ``q5-middle``, ``q5-end`` (Q5): four slides, each with a text box named ``Number`` holding a
  slide number field (``a:fld type="slidenum"``, its cached text ``#``, so that a digit read back
  is PowerPoint's own); the second slide hidden, or the last. Read back through PowerPoint's
  object model: each slide's ``slide number``, whether it is hidden, and the field's text as
  PowerPoint lays it out.
- ``session-saved``: a deck a session opened with ``redline="hidden-slides"`` saved after a slide
  was changed, one added and one deleted: three copies at the end, hidden and marked.
- ``brought``: a removed slide's copy that brought a layout (by name the saved deck lacks) and a
  notes master (it had none), both tagged ``UVRT_REDLINE`` (``p:cSld/p:custDataLst``): does
  PowerPoint keep the tag on them as it saves?

PowerPoint opens each through the oracle's Session (its lock, en_US); a deck it would repair gives
no save (``rejected``), which is recorded.

    OOXML_REDLINE_DECKS=<dir> cargo test -p ooxml-session-slides --test integration -- --ignored redline_decks_for_the_session_probe
    OOXML_REDLINE_DECKS=<dir> cargo test -p ooxml-slides --lib -- --ignored redline_brought_deck_for_the_probe
    python3 crates/ooxml-oracle/powerpoint/probes/redline_session_probe.py <dir>

writes crates/ooxml-oracle/powerpoint/observations/redline-session.json.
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

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
from redline_copies_probe import TAG, deck_of, rels, unescaped  # noqa: E402

OBSERVATIONS = HERE.parent / "observations"
APP = Path("/Applications/Microsoft PowerPoint.app/Contents/Info.plist")
OBSERVATION = "redline-session-2026-12-17"

#: Each slide: its index, ``slide number``, whether it is hidden, and the text of its shape named
#: ``Number`` as PowerPoint lays it out ("-" where PowerPoint gives none).
NUMBERS = r'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set report to ""
  set inFile to POSIX file inputPath
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      activate
      open inFile
      set opened to missing value
      repeat with i from 1 to count of presentations
        if (full name of presentation i as text) is inputPath then set opened to presentation i
      end repeat
      if opened is missing value then error "no presentation matched " & inputPath
      repeat with i from 1 to count of slides of opened
        set s to slide i of opened
        set report to report & i & tab & (slide number of s)
        try
          set report to report & tab & ((hidden of slide show transition of s) as text)
        on error
          set report to report & tab & "-"
        end try
        set shown to "-"
        repeat with j from 1 to count of shapes of s
          set sh to shape j of s
          if name of sh is "Number" then set shown to content of text range of text frame of sh
        end repeat
        set report to report & tab & shown & linefeed
      end repeat
      close opened saving no
    end tell
  end timeout
  do shell script "printf %s " & quoted form of report & " > " & quoted form of outputPath
end run
'''


def numbers(text: str) -> list[dict]:
    """The script's report, one row per slide."""
    out = []
    for line in text.splitlines():
        index, number, hidden, shown = (line.split("\t") + ["-"] * 4)[:4]
        out.append({"index": int(index), "slide_number": int(number), "hidden": hidden, "field": shown})
    return out


def numbered(data: bytes) -> list[dict]:
    """Each slide as given: hidden or not."""
    return [{"index": k + 1, "hidden": s["show"] == "0"} for k, s in enumerate(deck_of(data)["slides"])]


def templates_tagged(data: bytes) -> list[dict]:
    """The layouts, masters and notes masters of the deck carrying the tag, and its value."""
    out = []
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        for part in sorted(z.namelist()):
            if not re.match(r"ppt/(slideLayouts|slideMasters|notesMasters)/[^/]+\.xml$", part):
                continue
            xml = z.read(part).decode()
            common = re.search(r"</p:spTree>(.*?)</p:cSld>", xml, re.S)
            holder = common and re.search(r'<p:custDataLst>.*?<p:tags r:id="([^"]+)"', common.group(1), re.S)
            if not holder:
                continue
            tags = z.read(rels(z, part)[holder.group(1)]).decode()
            found = re.search(rf'<p:tag name="{TAG}" val="([^"]*)"', tags)
            if found:
                out.append({"kind": part.split("/")[1], "tag": unescaped(found.group(1))})
    return out


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    decks = Path(sys.argv[1])
    version = APP.exists() and __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": "How PowerPoint numbers slides around a hidden one (Q5), and decks a session saved with a "
                     "redline as PowerPoint opens and saves them (round 68 PR3). Generated by "
                     "probes/redline_session_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": {}}
    with oracle.session() as session:
        session.launch()
        for case in ("q5-middle", "q5-end"):
            data = (decks / f"{case}.pptx").read_bytes()
            read = session.run_script(NUMBERS, data, name=f"redline-{case}", tag="numbers", suffix=".txt")
            row = {"deck_sha256": hashlib.sha256(data).hexdigest(), "given": numbered(data),
                   "opens_without_repair": bool(read)}
            row["read"] = numbers(read.path.read_text()) if read else f"{read.outcome}: {read.detail}"
            out["cases"][case] = row
        for case in ("session-saved", "brought"):
            data = (decks / f"{case}.pptx").read_bytes()
            saved = session.save_as(data, name=f"redline-{case}")
            row = {"deck_sha256": hashlib.sha256(data).hexdigest(), "given": deck_of(data),
                   "given_templates": templates_tagged(data), "opens_without_repair": bool(saved)}
            if saved:
                kept = saved.path.read_bytes()
                row["saved"] = deck_of(kept)
                row["saved_templates"] = templates_tagged(kept)
            else:
                row["saved"] = f"{saved.outcome}: {saved.detail}"
            out["cases"][case] = row
    OBSERVATIONS.mkdir(exist_ok=True)
    (OBSERVATIONS / "redline-session.json").write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps(out["cases"], indent=1)[:4000])
    return 0


if __name__ == "__main__":
    sys.exit(main())
