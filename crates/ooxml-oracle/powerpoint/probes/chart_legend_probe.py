#!/usr/bin/env python3
"""What does Office write when a person moves a chart's shown legend (decision
chart-legend-moves-2026-12-10, lane ph4-ch)?  ``edit_chart``'s ``set_legend`` on a chart whose
legend is shown writes ``c:legendPos`` at the new position and keeps the rest of the legend
(its ``c:layout``, ``c:overlay``, ``c:spPr``, ``c:txPr``).  This probe asks PowerPoint and Word
whether they do the same, through each application's oracle Session (no AppleScript object
reaches a chart's legend in either: the ribbon is driven, as ``oracle.insert_row`` drives it).

Each case is a chart whose legend is shown, its frame selected and the legend moved to the top
with Chart Design > Add Chart Element > Legend > Top, then saved:

- ``plain``: the chart as the fixture has it (PowerPoint: the VRT's
  ``authoring-integration.pptx``, legend at the bottom with an empty ``c:layout``; Word:
  ``fixtures/generated/charts/charts.docx``, its first chart, legend at the bottom);
- ``manual``: the same with a manual legend layout (``c:manualLayout`` x 0.1, y 0.1, w 0.3,
  h 0.1) and ``c:overlay val="1"``.

A control, ``manual_saved_unmoved``: the ``manual`` file opened and saved again, the legend not
moved, tells what the save alone changes.  The legend each saved file holds is written to ``observations/chart-legend-moves.json``: its
``c:legendPos``, whether it keeps a ``c:manualLayout``, and its children in order. Needs an
unlocked screen (``rejected`` otherwise).

    ~/Documents/agent-work/venvs/ph4-ch/bin/python crates/ooxml-oracle/powerpoint/probes/chart_legend_probe.py
"""

from __future__ import annotations

import importlib.util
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
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

OBSERVATION = "chart-legend-moves-2026-12-10"
ORACLE = HERE.parents[1]
DECK = ORACLE / "frozen/pptx2svg/decks/vrt/authoring-integration.pptx"
DECK_CHART = "ppt/charts/chart1.xml"
DOC = ORACLE / "fixtures/generated/charts/charts.docx"
DOC_CHART = "word/charts/chart1.xml"
MANUAL = ('<c:layout><c:manualLayout><c:xMode val="edge"/><c:yMode val="edge"/><c:x val="0.1"/>'
          '<c:y val="0.1"/><c:w val="0.3"/><c:h val="0.1"/></c:manualLayout></c:layout>')

#: The ribbon steps, the same in both applications once the chart is selected.
RIBBON = r'''
on isNamed(e, wanted)
  tell application "System Events"
    try
      if (title of e as text) is wanted then return true
    end try
    try
      if (name of e as text) is wanted then return true
    end try
    try
      if (description of e as text) is wanted then return true
    end try
  end tell
  return false
end isNamed

-- the first element of one of roleNames named wanted, depth levels down from c at most, clicked
on clickNamed(c, roleNames, wanted, depth)
  tell application "System Events"
    set kids to {}
    try
      set kids to UI elements of c
    end try
    repeat with e in kids
      set r to ""
      try
        set r to role of e
      end try
      if r is in roleNames and my isNamed(e, wanted) then
        click e
        return true
      end if
    end repeat
    if depth > 1 then
      repeat with e in kids
        if my clickNamed(e, roleNames, wanted, depth - 1) then return true
      end repeat
    end if
  end tell
  return false
end clickNamed

-- what c holds, depth levels down: role:title, for an error
on described(c, depth)
  set out to {}
  tell application "System Events"
    try
      repeat with e in UI elements of c
        set t to ""
        try
          set t to (title of e) as text
        end try
        try
          if t is "" or t is "missing value" then set t to (description of e) as text
        end try
        set end of out to ((role of e) as text) & ":" & t
        if depth > 1 then set end of out to "[" & my described(e, depth - 1) & "]"
      end repeat
    end try
  end tell
  set AppleScript's text item delimiters to ", "
  return out as text
end described

on moveLegend(processName)
  tell application "System Events"
    tell process processName
      set frontmost to true
      set w to front window
      set tabs to (first UI element of w whose role is "AXTabGroup")
    end tell
  end tell
  if not my clickNamed(tabs, {"AXRadioButton"}, "Chart Design", 1) then error "no Chart Design tab"
  delay 1
  if not my clickNamed(tabs, {"AXMenuButton", "AXButton", "AXPopUpButton"}, "Add Chart Element", 6) then error "no Add Chart Element"
  delay 1
  tell application "System Events"
    tell process processName
      set m to window "Add Chart Element"
    end tell
  end tell
  set wantedRoles to {"AXMenuItem", "AXButton", "AXMenuButton", "AXRadioButton", "AXCheckBox", "AXStaticText"}
  if not my clickNamed(m, wantedRoles, "Legend", 8) then error "no Legend item in " & my described(m, 4)
  delay 1
  -- the Legend gallery opens as a window of its own
  tell application "System Events"
    tell process processName
      set shown to windows
    end tell
  end tell
  set seen to {}
  repeat with candidate in shown
    if my clickNamed(candidate, wantedRoles, "Top", 8) then return
    tell application "System Events"
      set end of seen to (title of candidate as text) & " [" & my described(candidate, 3) & "]"
    end tell
  end repeat
  set AppleScript's text item delimiters to "; "
  error "no Top item in " & (seen as text)
end moveLegend
'''

POWERPOINT = RIBBON + r'''
on run argv
  set inFile to POSIX file (item 1 of argv)
  set outFile to POSIX file (item 2 of argv)
  tell application "Microsoft PowerPoint"
    activate
    open inFile
    delay 4
    set p to active presentation
    set found to 0
    repeat with i from 1 to count of shapes of slide 1 of p
      if shape type of shape i of slide 1 of p is shape type chart then set found to i
    end repeat
    if found is 0 then error "no chart on slide 1"
    select shape found of slide 1 of p
  end tell
  delay 1
  my moveLegend("Microsoft PowerPoint")
  delay 2
  tell application "Microsoft PowerPoint"
    save p in outFile as save as Open XML presentation
    close p saving no
  end tell
end run
'''

WORD = RIBBON + r'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  tell application "Microsoft Word"
    activate
    open (POSIX file inputPath)
    delay 4
    set d to active document
    select (text object of inline shape 1 of d)
  end tell
  delay 1
  my moveLegend("Microsoft Word")
  delay 2
  tell application "Microsoft Word"
    save as d file name outputPath file format format document
    close d saving no
  end tell
end run
'''


def word_oracle():
    """The Word oracle (``crates/ooxml-oracle/word/oracle.py``), loaded beside PowerPoint's."""
    spec = importlib.util.spec_from_file_location("word_oracle", ORACLE / "word/oracle.py")
    module = importlib.util.module_from_spec(spec)
    sys.modules["word_oracle"] = module
    sys.path.insert(0, str(ORACLE / "word"))
    spec.loader.exec_module(module)
    return module


def variant(data: bytes, part: str, manual: bool) -> bytes:
    """``data`` with its chart part's legend given a manual layout and overlay (``manual``)."""
    if not manual:
        return data
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as zin, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as zout:
        for item in zin.infolist():
            body = zin.read(item.filename)
            if item.filename == part:
                text = body.decode()
                legend = re.search(r"<c:legend>.*?</c:legend>", text).group(0)
                position = re.search(r'<c:legendPos val="[a-z]+"/>', legend).group(0)
                text = text.replace(legend, f'<c:legend>{position}{MANUAL}<c:overlay val="1"/></c:legend>')
                body = text.encode()
            zout.writestr(item, body)
    return out.getvalue()


def legend(data: bytes, part: str) -> dict:
    """The chart part's legend as ``data`` holds it."""
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        text = z.read(part).decode()
    found = re.search(r"<c:legend>.*?</c:legend>", text)
    if found is None:
        return {"shown": False}
    body = found.group(0)
    return {
        "shown": True,
        "legendPos": (re.search(r'<c:legendPos val="([a-z]+)"', body) or [None, None])[1],
        "manual_layout": "<c:manualLayout>" in body,
        "overlay": (re.search(r'<c:overlay val="([a-z0-9]+)"', body) or [None, None])[1],
        "children": re.findall(r"<c:([A-Za-z]+)[ />]", body[len("<c:legend>"):])[:12],
    }


def measured(run, original: bytes, part: str, name: str, saved_only=None) -> dict:
    out = {}
    if saved_only is not None:
        # the control: the manual case opened and saved again, the legend not moved
        data = variant(original, part, True)
        saved = saved_only(data, f"chart-legend-{name}-saved")
        out["manual_saved_unmoved"] = ({"after": legend(saved.path.read_bytes(), part)} if saved
                                       else {"outcome": saved.outcome, "detail": saved.detail})
    for case in ("plain", "manual"):
        data = variant(original, part, case == "manual")
        saved = run(data, f"chart-legend-{name}-{case}")
        if not saved:
            out[case] = {"outcome": saved.outcome, "detail": saved.detail}
            continue
        out[case] = {"before": legend(data, part), "after": legend(saved.path.read_bytes(), part)}
    return out


def main() -> int:
    if oracle.screen_locked():
        print("the screen is locked: the ribbon cannot be reached", file=sys.stderr)
        return 1
    with oracle.session() as ppt:
        ppt.launch()
        powerpoint = measured(lambda data, name: ppt.run_script(POWERPOINT, data, name=name, tag="legend-top"),
                              DECK.read_bytes(), DECK_CHART, "pptx",
                              lambda data, name: ppt.save_as(data, name=name))
    word_module = word_oracle()
    with word_module.session("en_US") as word:
        word_cases = measured(lambda data, name: word.run_script(WORD, data, name=name, tag="legend-top"),
                              DOC.read_bytes(), DOC_CHART, "docx",
                              lambda data, name: word.resave(data, name=name))
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/chart_legend_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "moved_to": "top (Chart Design > Add Chart Element > Legend > Top)",
           "powerpoint_cases": powerpoint, "word_cases": word_cases}
    (OBSERVATIONS / "chart-legend-moves.json").write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps(out, indent=1))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
