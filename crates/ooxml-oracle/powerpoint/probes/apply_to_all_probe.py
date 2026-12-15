#!/usr/bin/env python3
"""What does Format Background's Apply to All write (Phase 5 lane p5-c1all, the slide background
tool's target ``all``)?  Which parts get the background (slides, layouts, masters), which own
backgrounds of other slides and layouts go, what Hide Background Graphics does, and what becomes of
a deck with two masters.

Each case is a new deck PowerPoint makes itself (its default theme; slide 1 on the master's first
layout, slides 2 to 4 on its second), the case's steps taken through PowerPoint's object model
(``CASES``: AppleScript on presentation ``p``, master ``m``, layouts ``L1`` ``L2`` and slides
``s1`` to ``s4``), slide ``n`` gone to, and then -- through the user interface, as a person does it
-- Format > Slide Background... opened and its pane's Apply to All clicked; the deck saved.  The same
deck is saved once more without the click (``before``), so the saved parts say what the click
changed: each slide's, layout's and master's ``p:bg`` and ``showMasterSp``.  The pane needs an
unlocked screen (System Events sees no window of PowerPoint's while it is locked).

    ~/Documents/agent-work/venvs/ph4-final/bin/python crates/ooxml-oracle/powerpoint/probes/apply_to_all_probe.py
"""

from __future__ import annotations

import io
import json
import plistlib
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

import oracle  # noqa: E402

OBSERVATION = "slide-background-apply-all-powerpoint-2026-12-15"
OBSERVATIONS = HERE.parent / "observations"
APP = Path("/Applications/Microsoft PowerPoint.app/Contents/Info.plist")

#: A deck (``{deck}``: ``NEW`` or ``OPEN``), the case's ``{body}`` run on it, slide ``item 4`` gone
#: to, Apply to All clicked when ``item 3`` is ``yes``, and the deck saved.
MAKE = r'''
on clickNamed(w, roleName, wanted)
  tell application "System Events"
    set everything to entire contents of w
    repeat with e in everything
      try
        if role of e is roleName then
          if (name of e is wanted) or (description of e is wanted) then
            click e
            return true
          end if
        end if
      end try
    end repeat
  end tell
  return false
end clickNamed

on run argv
  set inFile to POSIX file (item 1 of argv)
  set outFile to POSIX file (item 2 of argv)
  set doClick to item 3 of argv
  set slideNumber to (item 4 of argv) as integer
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      activate
{deck}
      set m to slide master of p
      set L1 to custom layout 1 of m
      set L2 to custom layout 2 of m
      set s1 to slide 1 of p
      set s2 to slide 2 of p
      set s3 to slide 3 of p
      set s4 to slide 4 of p
{body}
      set view type of document window 1 to normal view
      go to slide (view of document window 1) number slideNumber
      set deckName to name of p
    end tell
  end timeout
  delay 2
  if doClick is "yes" then
    tell application "System Events"
      tell process "Microsoft PowerPoint"
        set frontmost to true
        click menu item "Slide Background..." of menu 1 of menu bar item "Format" of menu bar 1
        delay 3
        set found to false
        repeat with tries from 1 to 5
          repeat with w in windows
            if my clickNamed(w, "AXButton", "Apply to All") then
              set found to true
              exit repeat
            end if
          end repeat
          if found then exit repeat
          delay 2
        end repeat
        if not found then error "no Apply to All button in " & (name of windows as text)
      end tell
    end tell
    delay 3
  end if
  tell application "Microsoft PowerPoint"
    save p in outFile as save as Open XML presentation
    close p saving no
  end tell
end run
'''


#: A new deck: slide 1 on the master's first layout, slides 2-4 on its second.
NEW = """      set p to make new presentation
      make new slide at end of p with properties {custom layout:custom layout 1 of slide master of p}
      repeat 3 times
        make new slide at end of p with properties {custom layout:custom layout 2 of slide master of p}
      end repeat"""

#: The deck given (``item 1``), matched by its full path.
OPEN = """      open inFile
      set p to missing value
      repeat with i from 1 to count of presentations
        if (full name of presentation i as text) is (item 1 of argv) then set p to presentation i
      end repeat
      if p is missing value then error "no presentation matched " & (item 1 of argv)"""


def fill(owner: str, steps: str) -> str:
    """``steps`` on the fill of ``owner``'s background."""
    return f"      tell fill format of background of {owner}\n{steps}\n      end tell\n"


RED = "        set fore color to {255, 0, 0}\n        solid"
GREEN = "        set fore color to {0, 176, 80}\n        solid"
ACCENT1 = "        solid\n        set fore color theme index to first accent theme color"
HIDDEN = "        set visible to false"
GRADIENT = "        two color gradient style horizontal gradient variant 1"
OWN = "      set follow master background of {} to false\n"
NO_GRAPHICS = "      set display master shapes of {} to false\n"

#: Around every case: slide 3 has a background of its own (accent1) and layout 1 one (green),
#: so what Apply to All does to other own backgrounds shows.
OTHERS = OWN.format("s3") + fill("s3", ACCENT1) + OWN.format("L1") + fill("L1", GREEN)

#: name -> (steps, the slide gone to and applied from).
CASES = {
    "red-from-slide2": (OTHERS + OWN.format("s2") + fill("s2", RED), 2),
    "accent1-from-slide2": (OTHERS + OWN.format("s2") + fill("s2", ACCENT1), 2),
    "gradient-from-slide2": (OTHERS + OWN.format("s2") + fill("s2", GRADIENT), 2),
    "nofill-from-slide2": (OTHERS + OWN.format("s2") + fill("s2", HIDDEN), 2),
    "follows-from-slide2": (OTHERS, 2),
    "from-slide1-layout-green": (OTHERS, 1),
    "hidden-graphics-red-from-slide2": (OTHERS + OWN.format("s2") + fill("s2", RED) + NO_GRAPHICS.format("s2"), 2),
    "hidden-graphics-elsewhere-red-from-slide2": (
        OTHERS + OWN.format("s2") + fill("s2", RED) + NO_GRAPHICS.format("s4"), 2),
    "layout-hidden-graphics-red-from-slide2": (
        OTHERS + OWN.format("s2") + fill("s2", RED) + NO_GRAPHICS.format("(custom layout 3 of m)"), 2),
    "two-masters-red-from-slide2": (OWN.format("s4") + fill("s4", ACCENT1) + OWN.format("s2") + fill("s2", RED), 2),
    "two-masters-red-from-slide4": (OWN.format("s4") + fill("s4", RED) + OWN.format("s2") + fill("s2", ACCENT1), 4),
}


#: The cases on a deck of two masters (``two_masters``), opened rather than made.
TWO_MASTERS = {"two-masters-red-from-slide2", "two-masters-red-from-slide4"}


def two_masters(data: bytes, moved: int = 4) -> bytes:
    """The deck PowerPoint made (``NEW``, nothing else done) with a second master: a copy of the
    first and its theme, with copies of its first two layouts (their own backgrounds dropped),
    and slide ``moved`` moved onto the copy of the second layout.  The Add Design of PowerPoint's
    object model gives no design one can reach (measured: ``designs`` counts 0 after it)."""
    rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        files = {name: z.read(name) for name in z.namelist()}
    text = {name: body.decode() for name, body in files.items() if name.endswith((".xml", ".rels"))}
    layouts = sum(1 for name in files if re.fullmatch(r"ppt/slideLayouts/slideLayout\d+\.xml", name))
    first, second = layouts + 1, layouts + 2
    for new, old in ((first, 1), (second, 2)):
        body = re.sub(r"<p:bg>.*?</p:bg>", "", text[f"ppt/slideLayouts/slideLayout{old}.xml"], flags=re.S)
        files[f"ppt/slideLayouts/slideLayout{new}.xml"] = body.encode()
        files[f"ppt/slideLayouts/_rels/slideLayout{new}.xml.rels"] = text[
            f"ppt/slideLayouts/_rels/slideLayout{old}.xml.rels"].replace("slideMaster1.xml", "slideMaster2.xml").encode()
    files["ppt/theme/theme2.xml"] = files["ppt/theme/theme1.xml"]
    ids = [int(found) for found in re.findall(r'<p:sld(?:Master|Layout)Id id="(\d+)"', "".join(text.values()))]
    top = max(ids)
    master = re.sub(r"<p:sldLayoutIdLst>.*?</p:sldLayoutIdLst>",
                    f'<p:sldLayoutIdLst><p:sldLayoutId id="{top + 2}" r:id="rId1"/>'
                    f'<p:sldLayoutId id="{top + 3}" r:id="rId2"/></p:sldLayoutIdLst>',
                    text["ppt/slideMasters/slideMaster1.xml"], flags=re.S)
    files["ppt/slideMasters/slideMaster2.xml"] = master.encode()
    files["ppt/slideMasters/_rels/slideMaster2.xml.rels"] = (
        '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        f'<Relationship Id="rId1" Type="{rel}/slideLayout" Target="../slideLayouts/slideLayout{first}.xml"/>'
        f'<Relationship Id="rId2" Type="{rel}/slideLayout" Target="../slideLayouts/slideLayout{second}.xml"/>'
        f'<Relationship Id="rId3" Type="{rel}/theme" Target="../theme/theme2.xml"/></Relationships>').encode()
    moved_rels = f"ppt/slides/_rels/slide{moved}.xml.rels"
    files[moved_rels] = re.sub(r"slideLayout\d+\.xml", f"slideLayout{second}.xml", text[moved_rels]).encode()
    presentation_rels = text["ppt/_rels/presentation.xml.rels"]
    rid = f"rId{max(int(n) for n in re.findall(r'Id=\"rId(\d+)\"', presentation_rels)) + 1}"
    files["ppt/_rels/presentation.xml.rels"] = presentation_rels.replace(
        "</Relationships>", f'<Relationship Id="{rid}" Type="{rel}/slideMaster" '
        'Target="slideMasters/slideMaster2.xml"/></Relationships>').encode()
    files["ppt/presentation.xml"] = text["ppt/presentation.xml"].replace(
        "</p:sldMasterIdLst>", f'<p:sldMasterId id="{top + 1}" r:id="{rid}"/></p:sldMasterIdLst>').encode()
    kinds = "application/vnd.openxmlformats-officedocument"
    overrides = "".join([
        f'<Override PartName="/ppt/slideMasters/slideMaster2.xml" ContentType="{kinds}.presentationml.slideMaster+xml"/>',
        f'<Override PartName="/ppt/theme/theme2.xml" ContentType="{kinds}.theme+xml"/>',
        *(f'<Override PartName="/ppt/slideLayouts/slideLayout{n}.xml" '
          f'ContentType="{kinds}.presentationml.slideLayout+xml"/>' for n in (first, second))])
    files["[Content_Types].xml"] = text["[Content_Types].xml"].replace("</Types>", overrides + "</Types>").encode()
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name, body in files.items():
            z.writestr(name, body)
    return out.getvalue()


def parts(data: bytes) -> dict:
    """Each slide's, layout's and master's ``p:bg`` (``None``: none) and its ``showMasterSp``,
    and each slide's layout and each layout's master."""
    out = {}
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        names = sorted(z.namelist(), key=lambda n: (re.sub(r"\d+", "", n), int(re.sub(r"\D", "", n) or 0)))
        for name in names:
            if not re.fullmatch(r"ppt/(slides/slide|slideLayouts/slideLayout|slideMasters/slideMaster)\d+\.xml", name):
                continue
            xml = z.read(name).decode()
            found = re.search(r"<p:bg>.*?</p:bg>", xml, re.S)
            root = re.search(r"<p:(sld|sldLayout|sldMaster)\b[^>]*>", xml).group(0)
            show = re.search(r'showMasterSp="(\w+)"', root)
            entry = {"bg": found.group(0) if found else None, "showMasterSp": show.group(1) if show else None}
            rels = re.sub(r"(ppt/\w+)/(\w+\.xml)", r"\1/_rels/\2.rels", name)
            if rels in z.namelist():
                parent = re.search(r'Type="[^"]*/(slideLayout|slideMaster)"[^>]*Target="\.\./([^"]+)"|'
                                   r'Target="\.\./([^"]+)"[^>]*Type="[^"]*/(slideLayout|slideMaster)"',
                                   z.read(rels).decode())
                if parent and not name.startswith("ppt/slideMasters/"):
                    entry["parent"] = parent.group(2) or parent.group(3)
            out[name] = entry
    return out


def changes(before: dict, after: dict) -> dict:
    """The parts whose background or ``showMasterSp`` the click changed: ``[before, after]``."""
    out = {}
    for name in sorted(set(before) | set(after)):
        b, a = before.get(name, {}), after.get(name, {})
        for key in ("bg", "showMasterSp"):
            if b.get(key) != a.get(key):
                out.setdefault(name, {})[key] = [b.get(key), a.get(key)]
    return out


def main() -> int:
    if oracle.screen_locked():
        print("the screen is locked: Apply to All is a pane button and cannot be reached")
        return 1
    only = set(sys.argv[1:])
    saved = {}
    with oracle.session() as ppt:
        ppt.launch()
        base = None
        for name, (body, number) in CASES.items():
            if only and name not in only:
                continue
            if name in TWO_MASTERS and base is None:
                made = ppt.run_script(MAKE.format(deck=NEW, body=""), None, name="apply-all-base", tag="before",
                                      args=["no", "1"], timeout=300)
                if not made:
                    print("base", made.outcome, made.detail)
                    return 1
                base = two_masters(made.path.read_bytes())
            deck, data = (OPEN, base) if name in TWO_MASTERS else (NEW, None)
            for click in ("no", "yes"):
                for _ in range(3):  # a call PowerPoint did not answer is tried again, in en_US
                    done = ppt.run_script(MAKE.format(deck=deck, body=body), data, name=f"apply-all-{name}",
                                          tag="applied" if click == "yes" else "before",
                                          args=[click, str(number)], timeout=300)
                    if done:
                        break
                    if not oracle.running():
                        ppt.launch()
                if not done:
                    print(name, click, done.outcome, done.detail)
                    return 1
                saved[(name, click)] = done.path
    cases = {}
    for name, (body, number) in CASES.items():
        if (name, "yes") not in saved:
            continue
        before = parts(saved[(name, "no")].read_bytes())
        after = parts(saved[(name, "yes")].read_bytes())
        cases[name] = {"steps": body, "applied_from_slide": number, "before_saved": saved[(name, "no")].name,
                       "saved": saved[(name, "yes")].name, "changed": changes(before, after)}
    version = plistlib.loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/apply_to_all_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "cases": cases}
    if not only:
        (OBSERVATIONS / "slide-background-apply-all-powerpoint.json").write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps({k: {"changed": v["changed"]} for k, v in cases.items()}, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
