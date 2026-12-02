#!/usr/bin/env python3
"""The workbook read model's differential harness (Phase 4 E1a): xlsx-agent 0.1's reader and
the Rust read model (``ooxml-sheets``) on the same workbooks, field by field.

For each workbook, what each side reads of it, as one JSON line (``reference`` for 0.1, in the
frozen reference's environment; the Rust bin ``xlsx-reads`` writes the same shape):

* ``sheets``: each sheet's name, id, state and type, in the workbook's order;
* ``date1904``, ``calculation`` (``full_calc_on_load``, ``manual_calculation``);
* ``names``: each defined name's name, scope, hidden, builtin, range (canonical address) or
  reason, and formula text;
* ``tables``: each table part's name, object name, id, sheet, area, header and totals rows,
  columns, totals functions, AutoFilter, kind and flags;
* ``cells``: per sheet that holds cells, the used range, the merged areas, and every cell the
  sheet stores (blanks with a style too), each as ``[a, v, t, issue, formula, cache, format,
  serial, formula_text, shared_from, array, volatile, hidden, at_limit]``.

A workbook 0.1 refuses is ``{"file", "refused": code}``.  ``external`` (a formula that refers to
another workbook) is not compared: it needs the formula lexer, which E1 does not port.

    python xlsx_reads_diff.py reference FILE... > ref.jsonl          # in the reference's venv
    python xlsx_reads_diff.py compare ref.jsonl rust.jsonl           # any Python
    python xlsx_reads_diff.py freeze                                 # the repo's frozen dump

``freeze`` writes ``crates/ooxml-oracle/frozen/xlsx-agent/reads.jsonl.gz`` from every workbook in
the repository (the frozen streams' inputs, the host inputs, the sheets crate's golden), which
the oracle test ``xlsx_reads`` replays against the Rust model.
"""

from __future__ import annotations

import gzip
import json
import math
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
FROZEN = ROOT / "crates" / "ooxml-oracle" / "frozen" / "xlsx-agent" / "reads.jsonl.gz"
FIELDS = ("a", "v", "t", "issue", "formula", "cache", "format", "serial", "formula_text",
          "shared_from", "array", "volatile", "hidden", "at_limit")


def _number(value):
    """A value as JSON holds it: a float that is not finite as text (none is read so)."""
    if isinstance(value, float) and not math.isfinite(value):
        return repr(value)
    return value


def _ref(area) -> str | None:
    return None if area is None else area.ref


def read_reference(path: Path) -> dict:
    from xlsx_agent import Workbook
    from xlsx_agent.package import OpenError

    name = path.name
    try:
        wb = Workbook.open(path.read_bytes())
    except OpenError as error:
        return {"file": name, "refused": error.code}
    out: dict = {"file": name}
    out["sheets"] = [{"name": s.name, "id": s.id, "state": s.state, "type": s.type} for s in wb.sheets]
    out["date1904"] = wb.date1904
    out["calculation"] = wb.calculation
    out["names"] = [{"name": n.name, "scope": n.scope, "hidden": n.hidden, "builtin": n.builtin,
                     "range": None if n.range is None else n.range.text, "reason": n.reason,
                     "formula": n.formula} for n in wb.names]
    out["tables"] = [{"name": t.name, "object_name": t.object_name, "id": t.id, "sheet": t.sheet,
                      "area": _ref(t.area), "header_rows": t.header_rows, "totals_rows": t.totals_rows,
                      "columns": list(t.columns), "totals": list(t.totals),
                      "auto_filter": _ref(t.auto_filter), "kind": t.kind,
                      "flags": [[f.code, f.address] for f in t.flags]} for t in wb._table_parts()]
    cells = {}
    for sheet in wb.sheets:
        if sheet.type not in ("worksheet", "macrosheet") or sheet.part is None:
            continue
        values = []
        for value in wb.cells(sheet, formats=True):
            values.append([value.a, _number(value.v), value.t, value.issue, value.formula, value.cache,
                           value.format, value.serial, value.formula_text, value.shared_from,
                           value.array, value.volatile, value.hidden, value.at_limit])
        cells[sheet.name] = {"used": _ref(wb.used_range(sheet)),
                             "merges": [m.ref for m in wb.merges(sheet)], "values": values}
    out["cells"] = cells
    return out


def differences(expected: dict, actual: dict, path: str = "") -> list[str]:
    """Each difference between two dumps, with its JSON path."""
    out: list[str] = []
    if isinstance(expected, dict) and isinstance(actual, dict):
        for key in sorted(set(expected) | set(actual)):
            if key not in actual:
                out.append(f"{path}/{key}: missing")
            elif key not in expected:
                out.append(f"{path}/{key}: unexpected")
            else:
                out.extend(differences(expected[key], actual[key], f"{path}/{key}"))
        return out
    if isinstance(expected, list) and isinstance(actual, list):
        if path.endswith("/values"):
            for k in range(max(len(expected), len(actual))):
                a = expected[k] if k < len(expected) else None
                b = actual[k] if k < len(actual) else None
                if a != b:
                    fields = [f"{name}: {x!r} != {y!r}" for name, x, y in zip(FIELDS, a or [], b or [])
                              if x != y or type(x) is not type(y)]
                    out.append(f"{path}[{k}] {a[0] if a else b[0]}: {'; '.join(fields) or 'missing'}")
            return out
        if len(expected) != len(actual):
            return [f"{path}: {len(expected)} != {len(actual)} items"]
        for k, (a, b) in enumerate(zip(expected, actual)):
            out.extend(differences(a, b, f"{path}[{k}]"))
        return out
    if expected != actual or type(expected) is not type(actual):
        out.append(f"{path}: {expected!r} != {actual!r}")
    return out


def compare(reference: Path, rust: Path) -> int:
    ours = {line["file"]: line for line in map(json.loads, _lines(rust))}
    counts = {"workbooks": 0, "equal": 0, "sheets": 0, "cells": 0, "names": 0, "tables": 0}
    failed = 0
    for expected in map(json.loads, _lines(reference)):
        counts["workbooks"] += 1
        actual = ours.get(expected["file"], {"file": expected["file"], "missing": True})
        found = differences(expected, actual)
        counts["sheets"] += len(expected.get("sheets", []))
        counts["names"] += len(expected.get("names", []))
        counts["tables"] += len(expected.get("tables", []))
        counts["cells"] += sum(len(s["values"]) for s in expected.get("cells", {}).values())
        if found:
            failed += 1
            print(f"{expected['file']}: {len(found)} differences")
            for line in found[:20]:
                print(f"  {line}")
        else:
            counts["equal"] += 1
    print(json.dumps(counts))
    return 1 if failed else 0


def _lines(path: Path):
    opener = gzip.open if path.suffix == ".gz" else open
    with opener(path, "rt", encoding="utf-8") as handle:
        yield from (line for line in handle if line.strip())


def repository_workbooks() -> list[Path]:
    found = [p for p in (ROOT / "crates").rglob("*") if p.suffix.lower() in (".xlsx", ".xlsm")
             and "target" not in p.parts]
    return sorted(found)


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    if not argv:
        print(__doc__)
        return 2
    command, rest = argv[0], argv[1:]
    if command == "reference":
        for path in map(Path, rest):
            print(json.dumps(read_reference(path), ensure_ascii=False, sort_keys=True))
        return 0
    if command == "compare" and len(rest) == 2:
        return compare(Path(rest[0]), Path(rest[1]))
    if command == "freeze":
        FROZEN.parent.mkdir(parents=True, exist_ok=True)
        with gzip.open(FROZEN, "wt", encoding="utf-8", compresslevel=9) as out:
            for path in repository_workbooks():
                line = read_reference(path)
                line["file"] = str(path.relative_to(ROOT))
                out.write(json.dumps(line, ensure_ascii=False, sort_keys=True) + "\n")
        print(f"wrote {FROZEN.relative_to(ROOT)}")
        return 0
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main())
