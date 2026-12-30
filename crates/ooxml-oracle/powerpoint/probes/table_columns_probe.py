#!/usr/bin/env python3
"""How little wider than its text a table's column can be before PowerPoint breaks the line (round 86, decision
table-columns-2026-12-30): what ``ppt_edit_table``'s ``fit_columns`` has to add.

Twelve made-up terms (Calibri, Open Sans, Arial; kerned pairs; a bold header; a word over two merged
columns), each alone in a table of one row, on five slides: the column as wide as our layout needs to keep it on
one line, to an EMU, that less a fifth of a point, that and 0.05 pt, that and 0.16 pt, and as ``fit_columns``
makes it. Kept are the widths, our row heights and those of PowerPoint's object model, points: a row of two
lines is a term that broke.

    python crates/ooxml-oracle/powerpoint/probes/table_columns_probe.py [--deck PATH]

writes crates/ooxml-oracle/powerpoint/observations/table-columns.json; with ``--deck`` only the deck, to be
measured elsewhere. ``windows`` is that: how many lines each term has in the PDF PowerPoint for Windows made of
the same deck, counted in its text; a new run keeps it.
"""

from __future__ import annotations

import json
import plistlib
import re
import sys
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

EMU = 12700
LIST = "0–3 months"
#: Each term: its text, face, size and whether it is bold; ``over``: in a cell merged over two columns.
CASES = {
    "calibri-12": (LIST, "Calibri", 12, False),
    "calibri-14-kerned": ("Tobin Ferrow", "Calibri", 14, False),
    "calibri-11": ("6–12 months", "Calibri", 11, False),
    "calibri-12-bold": ("Responsible owner", "Calibri", 12, True),
    "open-sans-12": (LIST, "Open Sans", 12, False),
    "open-sans-14-kerned": ("Tobin Ferrow", "Open Sans", 14, False),
    "open-sans-10.5-bold": ("Responsible owner", "Open Sans", 10.5, True),
    "arial-12": (LIST, "Arial", 12, False),
    "arial-14-kerned": ("Tobin Ferrow", "Arial", 14, False),
    "arial-9": ("Depot south, 6–12 months", "Arial", 9, False),
    "arial-12-kerned": ("AVATAR Way To", "Arial", 12, False),
    "calibri-12-over": ("Harbourmaster", "Calibri", 12, False),
}
#: What each slide's columns are wider than needed, points; ``None``: as ``fit_columns`` makes them.
SLIDES = {"less": -0.2, "need": 0.0, "need+0.05": 0.05, "need+0.16": 0.16, "fitted": None}
HEIGHTS = r'''
on run argv
  set report to ""
  set inFile to POSIX file (item 1 of argv)
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      open inFile
      delay 3
      set opened to active presentation
      repeat with s from 1 to count of slides of opened
        repeat with n from 1 to count of shapes of slide s of opened
          set t to table object of shape n of slide s of opened
          set report to report & (height of row 1 of t) & " "
        end repeat
        set report to report & linefeed
      end repeat
      close opened saving no
    end tell
  end timeout
  do shell script "printf %s " & quoted form of report & " > " & quoted form of (item 2 of argv)
end run
'''


class Desk:
    """A made-up deck and the calls that make it."""

    def __init__(self) -> None:
        import pptx_agent.tools as tools
        from ooxml_edit.tools import Toolbox

        self.box = Toolbox(tools.TOOLS, formats=[tools.FORMAT], groups=tools.GROUPS, workers=0)
        self.session = self.box.session()
        self.call("new_document", kind="pptx", name="table-columns.pptx")

    def call(self, name: str, /, **arguments: object) -> object:
        given = arguments if name == "new_document" else {"doc": "d1", **arguments}
        reply = self.box.dispatch(self.session, name, given)
        assert reply.ok, (name, given, reply.error)
        return reply

    def slide(self) -> str:
        return self.call("ppt_add_slide", layout="Blank").data["slide"]

    def term(self, slide: str, case: str, nth: int = 0) -> str:
        """The table of ``case``, ``nth`` on the slide: its address."""
        text, face, size, bold = CASES[case]
        over = case.endswith("-over")
        box = {"x": 40 + 320 * (nth % 2), "y": 30 + 80 * (nth // 2), "w": 280, "h": 0}
        data = [[text, ""] if over else [text]]
        table = self.call("ppt_add_table", slide=slide, box=box, size=size, data=data).created[0]
        self.call("ppt_edit_table", target=table, action="set_flags", flags={"first_row": False})
        self.call("ppt_format_text", items=[{"target": table, "font": face, "bold": bold}])
        if over:
            self.call("ppt_edit_table", target=table, action="merge", span={"row": 0, "col": 0, "to_col": 1})
        self.call("ppt_edit_table", target=table, action="fit_rows")
        return table

    def widen(self, table: str, width: int) -> None:
        """``table`` ``width`` EMU wide, its row as tall as its text."""
        count = 2 if self.over(table) else 1
        first = width // count
        sizes = [part / EMU for part in ([first, width - first] if count == 2 else [width])]
        self.call("ppt_edit_table", target=table, action="set_widths", sizes=sizes)
        self.call("ppt_edit_table", target=table, action="fit_rows")

    def shape(self, table: str) -> dict:
        def tables(value: object) -> list:
            if isinstance(value, dict):
                own = [value] if value.get("id") == table and "table" in value else []
                return own + [found for item in value.values() for found in tables(item)]
            return [found for item in value for found in tables(item)] if isinstance(value, list) else []

        read = self.call("ppt_read_slides", slides=[f"s:{table.split('.')[0]}"], detail="geometry")
        return tables(read.data)[0]["table"]

    def over(self, table: str) -> bool:
        return self.shape(table)["columns"] == 2

    def height(self, table: str) -> float:
        top, below = self.shape(table)["row_y"]
        return round(below - top, 2)

    def width(self, table: str) -> float:
        edges = self.shape(table)["column_x"]
        return round(edges[-1] - edges[0], 3)


def needs() -> dict[str, int]:
    """The least width of each case's column, EMU, at which its row has one line."""
    desk, found = Desk(), {}
    for case in CASES:
        table = desk.term(desk.slide(), case)
        one, low, high = desk.height(table), 15 * EMU, 280 * EMU
        while high - low > 1:
            middle = (low + high) // 2
            desk.widen(table, middle)
            low, high = (low, middle) if desk.height(table) <= one else (middle, high)
        found[case] = high
    return found


def made() -> tuple[bytes, dict]:
    """The deck, and each case's need, widths and our row heights, a slide each."""
    desk, needed = Desk(), needs()
    cases: dict[str, dict] = {case: {"need": round(needed[case] / EMU, 4), "widths": [], "ours": []} for case in CASES}
    for more in SLIDES.values():
        slide = desk.slide()
        for nth, (case, told) in enumerate(cases.items()):
            table = desk.term(slide, case, nth)
            if more is None:
                desk.call("ppt_edit_table", target=table, action="fit_columns")
                desk.call("ppt_edit_table", target=table, action="fit_rows")
            else:
                desk.widen(table, needed[case] + round(more * EMU))
            told["widths"].append(desk.width(table))
            told["ours"].append(desk.height(table))
    return desk.session.save("d1").data, cases


def main() -> int:
    deck, cases = made()
    if "--deck" in sys.argv:
        Path(sys.argv[sys.argv.index("--deck") + 1]).write_bytes(deck)
        print(json.dumps(cases, indent=1, ensure_ascii=False))
        return 0
    import oracle
    from table_insert_probe import APP, OBSERVATIONS

    with oracle.session() as session:
        session.launch("en_US", "en-US")
        seen = session.run_script(HEIGHTS, deck, name="table-columns", tag="heights", suffix=".txt")
        assert seen, seen.detail
        slides = [[round(float(n.replace(",", ".")), 2) for n in re.findall(r"[\d.,]+", line)]
                  for line in seen.path.read_text().splitlines()]
    target = OBSERVATIONS / "table-columns.json"
    before = json.loads(target.read_text()) if target.exists() else {"cases": {}}
    for nth, (case, (text, face, size, bold)) in enumerate(CASES.items()):
        windows = before["cases"].get(case, {}).get("windows")
        own = {"text": text, "face": face, "size": size, "bold": bold}
        cases[case] = {**own, **cases[case], "model": [slide[nth] for slide in slides],
                       **({"windows": windows} if windows else {})}
        print(case, cases[case], flush=True)
    version = plistlib.loads(APP.read_bytes())["CFBundleShortVersionString"]
    about = " ".join(__doc__.split("\n\n    python")[0].split()) + (
        " Generated by probes/table_columns_probe.py; ``windows``: how many lines each term has in the PDF "
        "PowerPoint for Windows made of the same deck, counted in its text.")
    kept = {"_about": about, "decision": "table-columns-2026-12-30", "powerpoint": version, "date": str(date.today()),
            "windows": before.get("windows"), "slides": list(SLIDES)}
    head = ",\n".join(f" {json.dumps(key)}: {json.dumps(value)}" for key, value in kept.items())
    rows = ",\n".join(f"  {json.dumps(case)}: {json.dumps(told, ensure_ascii=False)}" for case, told in cases.items())
    target.write_text(f'{{\n{head},\n "cases": {{\n{rows}\n }}\n}}\n')
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
