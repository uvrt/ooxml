#!/usr/bin/env python3
"""Whether Excel opens the workbooks ``new_document`` makes without a repair prompt (Phase 4
ph4-xf PR3): each made through xlsx-agent's ``NEW_DOCUMENT`` on the Rust core, saved by
``save_document``, opened and saved again by Excel through the oracle's lock
(``Session.resave``).

* ``blank``: a new workbook, no properties;
* ``blank_properties``: with a title and an author (characters XML escapes among them);
* ``blank_written``: a new workbook with a table written into it (``xlsx_write_table``);
* ``from_template``: the blank one saved as ``.xltx``, then a new workbook made from it.

Run with the lane's environment (ooxml-core and xlsx-agent of this checkout installed)::

    caffeinate -d -i -u python crates/ooxml-oracle/excel/probes/new_workbook_probe.py

writes crates/ooxml-oracle/excel/observations/new-workbook-excel.json: per case Excel's outcome;
no file names or content.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "new-workbook-excel.json"


def made_workbooks() -> dict[str, bytes]:
    """Each case's workbook as ``save_document`` hands it over."""
    from ooxml_edit.tools import Toolbox
    from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS

    out: dict[str, bytes] = {}
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
        session = box.session()

        def ok(result):
            assert result.ok, result.error
            return result

        def saved(doc: str, fmt: str = "xlsx") -> bytes:
            ok(box.dispatch(session, "save_document", {"doc": doc, "name": f"made.{fmt}", "format": fmt}))
            return session.take_outputs()[-1].data

        blank = ok(box.dispatch(session, "new_document", {"kind": "xlsx"})).created[0]
        out["blank"] = saved(blank)
        named = ok(box.dispatch(session, "new_document",
                                {"kind": "xlsx", "title": "Q1 & <plan>", "author": "Ann \"A\" Smith"})).created[0]
        out["blank_properties"] = saved(named)
        written = ok(box.dispatch(session, "new_document", {"kind": "xlsx"})).created[0]
        ok(box.dispatch(session, "xlsx_write_table", {
            "doc": written, "at": "Sheet1!B2", "headers": ["Item", "Qty"], "table": True, "name": "Stock",
            "rows": [[{"text": "Lamp"}, {"number": 3}], [{"text": "Fan"}, {"number": 1}]]}))
        out["blank_written"] = saved(written)
        blob = session.add_blob(saved(blank, "xltx"), name="made.xltx")
        templated = ok(box.dispatch(session, "new_document", {"kind": "xlsx", "template_blob": blob})).created[0]
        out["from_template"] = saved(templated)
    return out


def main() -> int:
    workbooks = made_workbooks()
    observed: dict = {
        "_about": ("Excel for Mac opening the workbooks new_document makes (blank, with properties, with a table "
                   "written, from a .xltx template), saved by save_document, and saving them again "
                   "(Session.resave): 'ok' is no repair prompt. Regenerate with python "
                   "crates/ooxml-oracle/excel/probes/new_workbook_probe.py."),
        "excel": oracle_version(),
    }
    with oracle.session() as excel:
        for name, data in workbooks.items():
            outcome = excel.resave(data, name=f"new-{name}")
            observed[name] = {"outcome": outcome.outcome, **({"detail": outcome.detail} if outcome.detail else {})}
            print(name, outcome.outcome, outcome.detail)
    OUT.write_text(json.dumps(observed, indent=1) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
