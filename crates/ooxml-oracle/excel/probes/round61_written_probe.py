#!/usr/bin/env python3
"""Whether Excel for Mac (en_US) opens the workbooks round 61's tools wrote without a repair
prompt, and what it keeps of them (round 61, r61-close3; was resave_r61.py).

The tools tests of crates/ooxml-session-sheets keep the made-up workbooks they write in
``CARGO_TARGET_TMPDIR`` as ``r61-*.xlsx``:

* sheet_marks.rs: ``r61-split``, ``r61-merged``, ``r61-merged-borders`` (merge and unmerge),
  ``r61-protected`` (protection with a password and allowances), ``r61-hidden`` (hidden rows
  and columns);
* sheet_ops.rs: ``r61-ops-notes``, ``r61-ops-properties``, ``r61-ops-pivot-refresh``
  (sheetops_probe.py measures what Excel keeps of those);
* append.rs: ``r61-append-totals`` (rows appended to a table with a totals row),
  ``r61-append-many`` (twelve appends).

Each is opened by Excel and saved again (``Session.resave``: a repair prompt is an outcome of
its own); from the first sheet of the saved file the merged areas, protection, hidden rows and
columns are kept, so a mark Excel drops shows.

    cargo test -p ooxml-session-sheets --test integration -- sheet_marks sheet_ops append
    caffeinate -d -i -u python3 crates/ooxml-oracle/excel/probes/round61_written_probe.py <dir>

``<dir>`` is the Cargo target's ``tmp`` folder; writes
crates/ooxml-oracle/excel/observations/round61-written-excel.json.
"""

from __future__ import annotations

import json
import re
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "round61-written-excel.json"
LOCALE = "en_US"


def marks(path: Path) -> dict:
    """The first sheet's merged areas, protection, hidden rows and hidden columns."""
    with zipfile.ZipFile(path) as archive:
        sheet = archive.read("xl/worksheets/sheet1.xml").decode("utf-8")
    out: dict = {"merged": re.findall(r'<mergeCell ref="([^"]+)"', sheet)}
    found = re.search(r"<sheetProtection\b[^>]*>", sheet)
    if found:
        # the hash and salt differ each save: only which attributes Excel keeps
        out["protection"] = sorted(re.findall(r'(\w+)="', found.group(0)))
    out["hidden_rows"] = [int(r) for r in re.findall(r'<row r="(\d+)"[^>]*\bhidden="1"', sheet)]
    out["hidden_columns"] = [f"{a}:{b}" for a, b in re.findall(r'<col min="(\d+)" max="(\d+)"[^>]*\bhidden="1"',
                                                                sheet)]
    return out


def main() -> int:
    folder = Path(sys.argv[1]) if len(sys.argv) > 1 else Path.home() / "Documents/agent-work/targets/ph4-e2/tmp"
    paths = sorted(folder.glob("r61-*.xlsx"))
    if not paths:
        print(f"no r61-*.xlsx in {folder}: run the tools tests first", file=sys.stderr)
        return 2
    cases: dict = {}
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        for path in paths:
            name = path.stem
            got = excel.resave(path.read_bytes(), name=name)
            case: dict = {"outcome": got.outcome, "written": marks(path)}
            if got.detail:
                case["detail"] = got.detail
            if got.saved is not None:
                case["saved"] = marks(got.saved)
            cases[name] = case
            print(name, got.outcome, got.detail, flush=True)
    OUT.write_text(json.dumps({
        "probe": "excel/probes/round61_written_probe.py (round 61, r61-close3)",
        "excel": oracle_version(), "locale": LOCALE, "cases": cases,
    }, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print("wrote", OUT)
    return 0


if __name__ == "__main__":
    sys.exit(main())
