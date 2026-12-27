#!/usr/bin/env python3
"""Do the formulas beside a lying dot chart's table (`ooxml_chart::dots`) give in Excel what the chart holds, and
move with a value changed there (round 80, lane hdot-b)?

The workbook inside the deck ``LYING_DOTS_OUT`` names (written by the integration test
``the_workbook_is_linked_and_its_formulas_give_what_the_chart_holds``) is opened by Excel through its oracle Session,
unchanged and with one value changed and one cleared, and saved: a repair prompt or another number fails.

    python crates/ooxml-oracle/powerpoint/probes/chart_lying_dots_linked.py <written.pptx>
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
sys.path.insert(0, str(HERE.parents[1] / "excel"))

import oracle  # noqa: E402

#: What is done to the workbook, and what the columns E (places), F (lines from) and G (lengths) then hold, for the
#: values 12.5, 9, 4 and 8, 11, 6.5.
STEPS = {
    "as written": ([], {"E": (1 / 6, 0.5, 5 / 6), "F": (8, 9, 4), "G": (4.5, 2, 2.5)}),
    "B2 changed to 3": (["text|Sheet1|B2|3"], {"E": (1 / 6, 0.5, 5 / 6), "F": (3, 9, 4), "G": (5, 2, 2.5)}),
    "row 3 cleared": (["clear|Sheet1|B3:C3"], {"E": (1 / 6, 0.5, 5 / 6), "F": (8, 4, 4), "G": (4.5, 0, 2.5)}),
}


def book(deck: bytes) -> bytes:
    with zipfile.ZipFile(io.BytesIO(deck)) as parts:
        names = [n for n in parts.namelist() if n.startswith("ppt/embeddings/") and n.endswith(".xlsx")]
        return next(data for data in map(parts.read, names)
                    if b"ROWS(" in zipfile.ZipFile(io.BytesIO(data)).read("xl/worksheets/sheet1.xml"))


def held(saved: Path) -> dict[str, tuple[float, ...]]:
    with zipfile.ZipFile(saved) as parts:
        sheet = parts.read("xl/worksheets/sheet1.xml").decode()
    cells = {at: value for at, inside in re.findall(r'<c r="([A-Z]+\d+)"[^>]*>(.*?)</c>', sheet, re.S)
             for value in re.findall(r"<v>(.*?)</v>", inside)}
    return {column: tuple(float(cells[f"{column}{row}"]) for row in (2, 3, 4)) for column in "EFG"}


def main() -> int:
    data, answer, failed = book(Path(sys.argv[1]).read_bytes()), {}, False
    with oracle.session() as excel:
        for name, (steps, wanted) in STEPS.items():
            done = (excel.operate(data, steps, name="lying-dots", script=oracle.WRITE_SCRIPT) if steps
                    else excel.resave(data, name="lying-dots"))
            found = held(done.saved) if done.ok else None
            same = found is not None and all(abs(a - b) < 1e-12 for c in wanted for a, b in zip(found[c], wanted[c]))
            failed |= not same
            answer[name] = {"outcome": done.outcome, "found": found, "as_stored": same}
            print(name, done.outcome, done.detail, found, same, flush=True)
    path = HERE.parent / "observations" / "chart-lying-dots.json"
    kept = json.loads(path.read_text())
    kept["excel"] = {"date": date.today().isoformat(), "by": "probes/chart_lying_dots_linked.py", **answer}
    path.write_text(json.dumps(kept, indent=1) + "\n")
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
