#!/usr/bin/env python3
"""What does PowerPoint write for a slide's, a layout's and a master's background (Phase 5 lane
p5-c1, the slide background tool)?  A solid colour, a theme colour, no fill, following the master
again, on one slide, a layout or the master; and what becomes of a gradient or a picture (texture)
background a solid colour replaces.

Each case is a new deck PowerPoint makes itself (its default theme, three slides on the second
layout), the case's steps taken through PowerPoint's object model (``CASES``: the AppleScript
that acts on presentation ``p``), and the deck saved: what PowerPoint writes is read from the
saved parts (each part's ``p:bg``, the media parts and the relationships).  The object model is
what a locked screen allows; Format Background's Apply to All is a pane button, not in it.
Some cases are also drawn by PowerPoint (``SHOWN``), their window captured at 100 % and the
screen's colour read at a point of the slide clear of its placeholders (``POINT``).  Screen only: screenshots over PDF.

    ~/Documents/agent-work/venvs/ph4-ch/bin/python crates/ooxml-oracle/powerpoint/probes/slide_background_probe.py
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
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

import numpy as np  # noqa: E402
from PIL import Image  # noqa: E402

OBSERVATION = "slide-background-powerpoint-2026-12-15"

#: A new deck of three slides on the master's second layout, the case's ``{body}`` run on it,
#: then saved where the session asks.
MAKE = r'''
on run argv
  set outFile to POSIX file (item 2 of argv)
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      set p to make new presentation
      repeat 3 times
        make new slide at end of p with properties {{custom layout:custom layout 2 of slide master of p}}
      end repeat
      set m to slide master of p
      set L to custom layout 2 of m
      set s to slide 2 of p
{body}
      save p in outFile as save as Open XML presentation
      close p saving no
    end tell
  end timeout
end run
'''


def fill(owner: str, steps: str) -> str:
    """``steps`` on the fill of ``owner``'s background."""
    return f"      tell fill format of background of {owner}\n{steps}\n      end tell"


RED = "        set fore color to {255, 0, 0}\n        solid"
ACCENT1 = "        solid\n        set fore color theme index to first accent theme color"
BG2 = "        solid\n        set fore color theme index to second background theme color"
DK2 = "        solid\n        set fore color theme index to second dark theme color"
HIDDEN = "        set visible to false"
GRADIENT = "        two color gradient style horizontal gradient variant 1"
TEXTURE = "        preset textured texture texture canvas"
OWN = "      set follow master background of {} to false\n"

CASES = {
    "new-deck": "",
    "slide-red": OWN.format("s") + fill("s", RED),
    "slide-red-no-unfollow": fill("s", RED),
    "slide-accent1": OWN.format("s") + fill("s", ACCENT1),
    "slide-bg2": OWN.format("s") + fill("s", BG2),
    "slide-dk2": OWN.format("s") + fill("s", DK2),
    "slide-hidden": OWN.format("s") + fill("s", HIDDEN),
    "slide-red-then-follow": OWN.format("s") + fill("s", RED) + "\n      set follow master background of s to true",
    "slide-gradient": OWN.format("s") + fill("s", GRADIENT),
    "slide-gradient-then-red": OWN.format("s") + fill("s", GRADIENT) + "\n" + fill("s", RED),
    "slide-texture": OWN.format("s") + fill("s", TEXTURE),
    "slide-texture-then-red": OWN.format("s") + fill("s", TEXTURE) + "\n" + fill("s", RED),
    "layout-red": OWN.format("L") + fill("L", RED),
    "layout-red-then-follow": OWN.format("L") + fill("L", RED) + "\n      set follow master background of L to true",
    "master-red": fill("m", RED),
    "master-accent1": fill("m", ACCENT1),
    "master-hidden": fill("m", HIDDEN),
    "master-red-slide-own": OWN.format("s") + fill("s", ACCENT1) + "\n" + fill("m", RED),
}

#: The cases drawn by PowerPoint (their saved deck shown, slide ``n`` read).
SHOWN = {"slide-red": 2, "slide-accent1": 2, "slide-hidden": 2, "master-hidden": 1, "master-red": 1,
         "layout-red": 2, "new-deck": 1}


def backgrounds(data: bytes) -> dict:
    """Each part's ``p:bg`` (``None``: none), the media parts, and each slide's, layout's and
    master's relationships to images."""
    out = {"bg": {}, "media": [], "image_rels": {}}
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        names = sorted(z.namelist(), key=lambda n: (re.sub(r"\d+", "", n), int(re.sub(r"\D", "", n) or 0)))
        for name in names:
            if re.fullmatch(r"ppt/(slides/slide|slideLayouts/slideLayout|slideMasters/slideMaster)\d+\.xml", name):
                found = re.search(r"<p:bg>.*?</p:bg>", z.read(name).decode(), re.S)
                out["bg"][name] = found.group(0) if found else None
            elif name.startswith("ppt/media/"):
                out["media"].append(name)
            elif re.fullmatch(r"ppt/(slides|slideLayouts|slideMasters)/_rels/.*\.rels", name):
                images = re.findall(r'<Relationship [^>]*Type="[^"]*/image"[^>]*/>', z.read(name).decode())
                if images:
                    out["image_rels"][name] = images
    return out


#: Where the screen is read: a pixel of the slide clear of its placeholders, bottom left, in the
#: window ``SHOW`` sizes (1300 x 820 points at a pointPixelScale of 2).
POINT = (650, 1390)


def colour(screen: np.ndarray) -> str:
    r, g, b = screen[POINT[1], POINT[0]][:3]
    return f"{r:02X}{g:02X}{b:02X}"


def main() -> int:
    only = set(sys.argv[1:])
    saved, shots = {}, {}
    with oracle.session() as ppt:
        ppt.launch()
        for name, body in CASES.items():
            if only and name not in only:
                continue
            for _ in range(3):  # a call PowerPoint did not answer is tried again, in en_US
                done = ppt.run_script(MAKE.format(body=body), None, name=f"slide-background-{name}", tag="saved")
                if done:
                    break
                if not oracle.running():
                    ppt.launch()
            if not done:
                print(name, done.outcome, done.detail)
                return 1
            saved[name] = done.path
        for name, number in SHOWN.items():
            if name not in saved:
                continue
            show = SHOW.replace("number 1", f"number {number}")
            for _ in range(3):
                shot = ppt.capture_window(show, saved[name].read_bytes(), name=f"slide-background-{name}")
                if shot:
                    break
                if not oracle.running():
                    ppt.launch()
            if not shot:
                print(name, shot.outcome, shot.detail)
                return 1
            shots[name] = shot.path
    cases = {}
    for name, path in saved.items():
        cases[name] = {"steps": CASES[name], "saved": path.name, **backgrounds(path.read_bytes())}
        if name in shots:
            screen = np.asarray(Image.open(shots[name]).convert("RGB"))
            cases[name]["capture"] = shots[name].name
            cases[name]["screen_bottom_left"] = colour(screen)
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/slide_background_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "cases": cases}
    if not only:
        (OBSERVATIONS / "slide-background-powerpoint.json").write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps(cases, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
