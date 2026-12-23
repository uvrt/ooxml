#!/usr/bin/env python3
"""Does PowerPoint open decks with ``ppt_tiles``' shapes, made and filled, without a repair, and
what does it make of an animation by paragraph whose paragraph is gone (round 74)?

Made-up decks from ooxml-oracle's ignored test ``slides_targets::tiles_decks_for_the_probe``:

- ``made``: 45 tiles in two groups, coloured by their score; ``filled``: the same shapes given
  other lines. PowerPoint opens and saves each, and shows it: the window's picture is kept in the
  oracle's folder, to be looked at beside our render.
- ``animated``: a shape of three paragraphs, each with its own entrance effect;
  ``animated-filled``: that shape filled with two lines, its animation as it was. PowerPoint opens
  and saves each, and says the effects its main sequence has. ``animated`` also with its last
  paragraph deleted in PowerPoint (its object model): what PowerPoint writes of the animation then.

The test also writes our picture of each deck's slide beside it.

    OOXML_TILES_DECKS=<dir> cargo test -p ooxml-oracle --test integration -- --ignored tiles_decks_for_the_probe
    python3 crates/ooxml-oracle/powerpoint/probes/tiles_probe.py <dir>

writes crates/ooxml-oracle/powerpoint/observations/tiles.json.
"""

from __future__ import annotations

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
from chart_rules_probe import SHOW  # noqa: E402

OBSERVATION = "tiles-powerpoint-2026-12-23"
APP = Path("/Applications/Microsoft PowerPoint.app/Contents/Info.plist")

#: The deck opened, ``{body}`` run on it as ``p``, what it leaves in ``said`` written out, or the
#: deck saved (``item 3``: ``say`` or ``save``).
ACT = r'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set inFile to POSIX file inputPath
  set outFile to POSIX file outputPath
  set said to ""
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      activate
      open inFile
      set p to missing value
      repeat with i from 1 to count of presentations
        if (full name of presentation i as text) is inputPath then set p to presentation i
      end repeat
{body}
      if (item 3 of argv) is "save" then
        save p in outFile as save as Open XML presentation
      end if
      close p saving no
    end tell
  end timeout
  if (item 3 of argv) is "say" then
    do shell script "printf %s " & quoted form of said & " > " & quoted form of outputPath
  end if
end run
'''
#: Each effect of the main sequence: the paragraph it is on (0: none) and that text's place.
EFFECTS = '''      set q to main sequence of timeline of slide 1 of p
      repeat with i from 1 to count of effects of q
        set e to effect i of q
        set said to said & (target paragraph of e) & " at " & (text range start of e) & "+" & (text range length of e) & "|"
      end repeat'''
#: The slide shown in a window and advanced: which slide it is on after each click.
PLAY = '''      set show to slide show settings of p
      set show type of show to slide show type window
      run slide show show
      delay 2
      set v to slide show view of slide show window of p
      repeat with i from 1 to 5
        go to next slide v
        delay 1
        set said to said & (current show position of v) & "|"
        if (current show position of v) > 1 then exit repeat
      end repeat
      exit slide show v'''
#: The last paragraph, and the paragraph mark before it, emptied as the keyboard empties them.
DELETE = '''      repeat with i from 1 to count of shapes of slide 1 of p
        if name of shape i of slide 1 of p is "Card" then
          set r to text range of text frame of shape i of slide 1 of p
          set content of paragraph 3 of r to ""
          set n to text length of r
          set content of character n of r to ""
        end if
      end repeat'''


def animation(data: bytes) -> dict:
    """Slide 1's paragraphs of the shape ``Card``, and what its timing names of it."""
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        xml = z.read("ppt/slides/slide1.xml").decode()
    card = next(s for s in xml.split("<p:sp>") if 'name="Card"' in s).split("</p:sp>")[0]
    timing = re.search(r"<p:timing\b.*?</p:timing>", xml, re.S)
    timing = timing.group(0) if timing else ""
    return {"paragraphs": len(re.findall(r"<a:p[ >/]", card)),
            "effects_on": re.findall(r'<p:pRg st="(\d+)" end="\d+"/>', timing),
            "effects": len(re.findall(r"\bpresetClass=", timing)),
            "build": re.findall(r"<p:bldP\b[^>]*>", timing)}


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    decks = Path(sys.argv[1])
    version = APP.exists() and __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": "Decks with ppt_tiles' shapes as PowerPoint opens, saves and shows them, and an animation by "
                     "paragraph whose paragraph is gone (round 74). Generated by probes/tiles_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": {}}
    with oracle.session() as session:
        session.launch()
        for case in ("made", "filled", "animated", "animated-filled"):
            data = (decks / f"{case}.pptx").read_bytes()
            saved = session.save_as(data, name=f"tiles-{case}")
            row = out["cases"][case] = {"opens_without_repair": bool(saved)}
            if not saved:
                row["saved"] = f"{saved.outcome}: {saved.detail}"
                break
            if case.startswith("animated"):
                row.update(given=animation(data), saved=animation(saved.path.read_bytes()))
                for key, body in (("effects_in_its_sequence", EFFECTS), ("slide_after_each_click", PLAY)):
                    said = session.run_script(ACT.replace("{body}", body), data, name=f"tiles-{case}", tag=key,
                                              suffix=".txt", args=["say"])
                    row[key] = said.path.read_text().split("|")[:-1] if said else said.detail
                if case == "animated":
                    deleted = session.run_script(ACT.replace("{body}", DELETE), data, name=f"tiles-{case}",
                                                 tag="deleted", args=["save"])
                    out["cases"]["animated, its last paragraph deleted in PowerPoint"] = {
                        "saved": animation(deleted.path.read_bytes()) if deleted else deleted.detail}
            else:
                show = SHOW.replace("(view of w) number 1", "(view of w) number 3").replace("to 100", "to 90")
                seen = session.capture_window(show, data, name=f"tiles-{case}")
                row["window"] = seen.path.name if seen else f"{seen.outcome}: {seen.detail}"
    text = json.dumps(out, indent=1, ensure_ascii=False) + "\n"
    (HERE.parent / "observations" / "tiles.json").write_text(text, encoding="utf-8")
    print(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
