#!/usr/bin/env python3
"""Where PowerPoint ends the tables ``ppt_edit_table`` fits to an ``end``, and what a size given to a cell
without text writes (round 84, decision table-end-2026-12-29).

Made-up tables, made and fitted by this library's tools (the ``ooxml_core`` on the path, built from this
checkout). Of each case are kept its calls, the heights the reply tells, each table's top and the row heights
of PowerPoint's object model, points. ``empty-cell-sized`` asks something else: a table of two cells, one
without text, each given 12 pt through the object model; kept is what PowerPoint then saves of the empty one.

    python crates/ooxml-oracle/powerpoint/probes/table_end_probe.py

writes crates/ooxml-oracle/powerpoint/observations/table-end.json.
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
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
from table_insert_probe import APP, OBSERVATIONS  # noqa: E402

KEYS = ("Two of the nine keys were not in the box when the depot opened, and no one had written down who took them "
        "home the evening before")
ROWS = [["Point", "What we saw", "What we do"], ["Keys", KEYS, "Write each key down when it leaves"],
        ["Lamps", "All lamps work", "None"],
        ["Doors", "The north door closes slowly in cold weather and stays open for about a minute",
         "Oil the hinge before winter, then look again in March"],
        ["Bins", "Emptied late on Mondays", "Ask for an earlier round"]]
COSTS = [["Point", "Cost"], ["Keys", "12"], ["Lamps", "0"], ["Doors", KEYS], ["Bins", "4"]]
HOLES = [["Depot", "Vans", "Note"], ["North", "12", ""], ["South", "9", "One in repair until Friday"], ["East", "15", ""]]


def table(data: list, x: int = 40, w: int = 640, size: float | None = 12, ref: str = "t") -> tuple:
    given = {"slide": "$s", "data": data, "box": {"x": x, "y": 100, "w": w, "h": 0}, "ref": ref}
    return "ppt_add_table", {**given, **({"size": size} if size else {})}


def form(*items: dict) -> tuple:
    return "ppt_format_text", {"items": list(items)}


def fit(end: float, **more: object) -> tuple:
    return "ppt_edit_table", {"target": "$t", "action": "fit_rows", "end": end, **more}


#: Each case's calls after a blank slide ``$s`` is made.
CASES = {
    "as-it-is": [table(ROWS), fit(354)],
    "smaller": [table(ROWS), fit(262)],
    "lowest": [table(ROWS), fit(205)],
    "arial": [table(ROWS), form({"target": "$t", "font": "Arial"}), fit(262)],
    "sizes-and-space": [table(ROWS), form({"target": "$t/row0", "size": 14}, {"target": "$t/cell2,1", "size": 7},
                                          {"target": "$t/col2", "size": 11, "space_after": 6}), fit(260)],
    "merged-over-rows": [table(ROWS), ("ppt_edit_table", {"target": "$t", "action": "merge",
                                                          "span": {"row": 1, "col": 1, "to_row": 2}}), fit(230)],
    "cells-without-text": [table(HOLES, w=400, size=None),
                           form(*({"target": f"$t/cell{r},{c}", "size": 12} for r, row in enumerate(HOLES)
                                  for c, text in enumerate(row) if text)), fit(188)],
    "side-by-side": [table(ROWS, w=420), table(COSTS, x=480, w=200, size=11, ref="u"), fit(400, targets=["$u"])],
}
HEIGHTS = r'''
on run argv
  set report to ""
  set inFile to POSIX file (item 1 of argv)
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      open inFile
      delay 3
      set opened to active presentation
      repeat with n from 1 to count of shapes of slide 1 of opened
        set t to table object of shape n of slide 1 of opened
        repeat with i from 1 to count of rows of t
          set report to report & (height of row i of t) & " "
        end repeat
        set report to report & linefeed
      end repeat
      close opened saving no
    end tell
  end timeout
  do shell script "printf %s " & quoted form of report & " > " & quoted form of (item 2 of argv)
end run
'''
SIZED = r'''
on run argv
  set inFile to POSIX file (item 1 of argv)
  set outFile to POSIX file (item 2 of argv)
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      open inFile
      delay 3
      set opened to active presentation
      set t to table object of shape 1 of slide 1 of opened
      repeat with c from 1 to 2
        set font size of font of text range of text frame of shape of (get cell from t row 1 column c) to 12
      end repeat
      save opened in outFile as save as Open XML presentation
      close opened saving no
    end tell
  end timeout
end run
'''


def made(calls: list) -> tuple[bytes, dict]:
    """The deck the calls make, and the last one's data with each table's top."""
    import pptx_agent.tools as tools
    from ooxml_edit.tools import Toolbox

    box = Toolbox(tools.TOOLS, formats=[tools.FORMAT], groups=tools.GROUPS, workers=0)
    session = box.session()
    data = None
    for name, arguments in [("new_document", {"kind": "pptx", "name": "table-end.pptx"}),
                            ("ppt_add_slide", {"layout": "Blank", "ref": "s"}), *calls]:
        reply = box.dispatch(session, name, arguments if name == "new_document" else {"doc": "d1", **arguments})
        assert reply.ok, (name, reply.error)
        data = reply.data
    return session.save("d1").data, data


def lines(value: object, depth: int = 0) -> str:
    """``value`` as JSON, a line for each thing kept of a case."""
    if depth > 2 or not isinstance(value, dict):
        return json.dumps(value, ensure_ascii=False)
    inner = ",\n".join(f"{' ' * (depth + 1)}{json.dumps(key)}: {lines(item, depth + 1)}" for key, item in value.items())
    return f"{{\n{inner}\n{' ' * depth}}}"


def main() -> int:
    numbers = re.compile(r"[\d.,]+")
    cases = {}
    with oracle.session() as session:
        session.launch("en_US", "en-US")
        for name, calls in CASES.items():
            deck, told = made(calls)
            seen = session.run_script(HEIGHTS, deck, name=f"table-end-{name}", tag="heights", suffix=".txt")
            model = [[round(float(n.replace(",", ".")), 2) for n in numbers.findall(line)]
                     for line in seen.path.read_text().splitlines()] if seen else seen.detail
            cases[name] = {"calls": calls, "told": told, "model": model}
            print(name, told, model, flush=True)
        deck, _ = made([table([["North", ""]], w=200, size=None)])
        seen = session.run_script(SIZED, deck, name="table-end-empty", tag="sized")
        xml = zipfile.ZipFile(io.BytesIO(seen.path.read_bytes())).read("ppt/slides/slide1.xml").decode() if seen else ""
        cells = re.findall(r"<a:txBody>.*?</a:txBody>", xml)
        cases["empty-cell-sized"] = {"written": cells[1] if len(cells) > 1 else seen.detail}
        print(cases["empty-cell-sized"], flush=True)
    version = plistlib.loads(APP.read_bytes())["CFBundleShortVersionString"]
    about = " ".join(__doc__.split("\n\n    python")[0].split()) + " Generated by probes/table_end_probe.py."
    kept = {"_about": about, "decision": "table-end-2026-12-29", "powerpoint": version, "date": str(date.today()),
            "cases": cases}
    (OBSERVATIONS / "table-end.json").write_text(lines(kept) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
