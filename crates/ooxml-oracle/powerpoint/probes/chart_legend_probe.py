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

The legend each saved file holds is written to ``observations/chart-legend-moves.json``: its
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
on clickNamed(w, roleNames, wanted)
  tell application "System Events"
    repeat with e in (entire contents of w)
      try
        if (role of e) is in roleNames then
          if (name of e is wanted) or (description of e is wanted) or (title of e is wanted) then
            click e
            return true
          end if
        end if
      end try
    end repeat
  end tell
  return false
end clickNamed

on moveLegend(processName)
  tell application "System Events"
    tell process processName
      set frontmost to true
      set w to front window
    end tell
  end tell
  if not my clickNamed(w, {"AXRadioButton"}, "Chart Design") then error "no Chart Design tab"
  delay 1
  if not my clickNamed(w, {"AXMenuButton", "AXButton"}, "Add Chart Element") then error "no Add Chart Element"
  delay 1
  tell application "System Events"
    tell process processName
      set m to menu 1 of front window
    end tell
  end tell
  if not my clickNamed(m, {"AXMenuItem"}, "Legend") then error "no Legend item"
  delay 1
  if not my clickNamed(m, {"AXMenuItem"}, "Top") then error "no Top item"
  delay 2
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
      if has chart of shape i of slide 1 of p then set found to i
    end repeat
    if found is 0 then error "no chart on slide 1"
    select shape found of slide 1 of p
  end tell
  delay 1
  my moveLegend("Microsoft PowerPoint")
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
    select (inline shape 1 of d)
  end tell
  delay 1
  my moveLegend("Microsoft Word")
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


def measured(run, original: bytes, part: str, name: str) -> dict:
    out = {}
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
                              DECK.read_bytes(), DECK_CHART, "pptx")
    word_module = word_oracle()
    with word_module.session("en_US") as word:
        word_cases = measured(lambda data, name: word.run_script(WORD, data, name=name, tag="legend-top"),
                              DOC.read_bytes(), DOC_CHART, "docx")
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
