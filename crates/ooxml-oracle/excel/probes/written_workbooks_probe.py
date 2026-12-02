#!/usr/bin/env python3
"""Whether Excel opens the workbooks the Rust writer wrote without a repair prompt (Phase 4
E1b): each workbook given ``xlsx_edits_diff.py``'s edits by ``xlsx-edits`` (numbers, text,
booleans, formulas with saved values, a blank, formats, a shared formula's master released
and written, ``fullCalcOnLoad``), opened and saved again by Excel through the oracle's lock
(``Session.resave``).

    python crates/ooxml-oracle/excel/probes/written_workbooks_probe.py EDITS.jsonl RUST_DIR [N...]

``N`` picks cases by their number (all when none). Writes
crates/ooxml-oracle/excel/observations/written-workbooks-excel.json: per case the edits' kinds
and Excel's outcome; no file names or content.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

import oracle  # noqa: E402

OUT = HERE.parent / "observations" / "written-workbooks-excel.json"


def main(argv: list[str]) -> int:
    edits, rust, *picked = argv
    cases = [json.loads(line) for line in Path(edits).read_text(encoding="utf-8").splitlines()]
    numbers = [int(n) for n in picked] or list(range(len(cases)))
    observed: dict = {
        "_about": ("Excel for Mac opening workbooks the Rust writer (ooxml-sheets' WorkbookWriter) "
                   "edited with xlsx_edits_diff.py's edits, and saving them again (Session.resave): "
                   "'ok' is no repair prompt. Regenerate with python "
                   "crates/ooxml-oracle/excel/probes/written_workbooks_probe.py."),
    }
    with oracle.session() as excel:
        for n in numbers:
            data = (Path(rust) / f"{n}.xlsx").read_bytes()
            outcome = excel.resave(data, name=f"written-{n}")
            ops = sorted({op["op"] for op in cases[n]["ops"]})
            observed[f"case {n}"] = {"edits": ops, "outcome": outcome.outcome,
                                     **({"detail": outcome.detail} if outcome.detail else {})}
            print(n, outcome.outcome, outcome.detail)
    OUT.write_text(json.dumps(observed, indent=1) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
