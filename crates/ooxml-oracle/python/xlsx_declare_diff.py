#!/usr/bin/env python3
"""Declared tables' differential harness (Phase 4 e2a-1a): xlsx-agent 0.1's ``declare_tables`` and
the Rust declaration (``ooxml_sheets::declare::declare_tables``) on the same workbooks and
declarations.

For each workbook, declarations are made from what 0.1 reads of it: on each of its first sheets
holding cells, a table at its used range's first row; one with a key, an id, a description and a
hidden column; a key-value table; a header found by its text; a capacity; a field derived from
another; one with no header row and its rows given; and once per workbook a table over every
sheet, a sheet withheld beside a table, a sheet that is not there and a name an Excel table has.
Each declaration is one JSON line: the tables declared (kind, name, sheet, area, rows, columns,
key, flags, headers, notes, description, shape, capacity, derived fields, span, where it lies),
the Excel tables shown and the sheets withheld; or the refusal's code, path, message and options.

    python xlsx_declare_diff.py reference FILE... > ref.jsonl     # the frozen reference's environment
    ooxml-oracle xlsx-declare ref.jsonl > rust.jsonl              # the same declarations in Rust
    python xlsx_declare_diff.py compare ref.jsonl rust.jsonl      # any Python
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

SHEETS = 4


def _area(area) -> list:
    return [area.first.row, area.first.column, area.last.row, area.last.column]


def _region(region) -> dict:
    span = None
    if region.span is not None:
        s = region.span
        span = {"parts": [[p.sheet, p.header, p.first, p.last, p.end] for p in s.parts],
                "columns": list(s.columns), "header_rows": s.header_rows, "left": s.left,
                "right": s.right, "hidden": list(s.hidden)}
    return {"kind": region.kind, "name": region.name, "sheet": region.sheet,
            "area": _area(region.area), "header_rows": region.header_rows,
            "columns": list(region.columns), "key": region.key,
            "flags": [[f.code, f.address] for f in region.flags],
            "headers": list(region.headers), "notes": list(region.notes), "about": region.about,
            "shape": region.shape, "capacity": region.capacity,
            "derived": list(region.derived), "span": span, "where": region.where}


def _declare(data: bytes, declarations) -> dict:
    from xlsx_agent import Workbook

    workbook = Workbook.open(data)
    try:
        regions = workbook.declare_tables(declarations)
    except Exception as error:  # noqa: BLE001 -- every refusal is compared
        return {"error": type(error).__name__, "code": getattr(error, "code", None),
                "path": getattr(error, "path", None), "message": str(error),
                "valid_options": list(getattr(error, "valid_options", ()) or ())[:50]}
    return {"regions": [_region(r) for r in regions],
            "tables": [t.name for t in workbook.tables],
            "withheld": sorted(workbook._withheld_sheets)}


def _texts(workbook, sheet, row: int, left: int, right: int) -> list:
    from xlsx_agent.address import RangeAddress, SheetRef
    from ooxml_edit.sheets import Area, Cell

    values = next(iter(workbook.read(RangeAddress(SheetRef(name=sheet.name),
                                                  Area(Cell(row, left), Cell(row, right))))))
    return [v.v if v.t == "text" and isinstance(v.v, str) else "" for v in values]


def _letters(column: int) -> str:
    from ooxml_edit.sheets import column_letters
    return column_letters(column)


def _sheet_declarations(workbook, sheet, n: int) -> list:
    used = workbook.used_range(sheet)
    if used is None:
        return []
    top, left, right = used.first.row, used.first.column, used.last.column
    texts = _texts(workbook, sheet, top, left, right)
    named = [t for t in texts if t]
    out = [[{"name": f"d{n}a", "sheets": sheet.name, "header_row": top}]]
    fields = []
    if len(texts) >= 2 and texts[1]:
        fields.append({"header": texts[1], "id": f"second_{n}", "description": "The second"})
    if len(texts) >= 3 and texts[-1]:
        fields.append({"header": texts[-1], "hidden": True})
    keyed = {"name": f"d{n}b", "sheets": sheet.name, "header_row": top,
             "description": "A table", "fields": fields}
    if named:
        keyed["key"] = named[0]
    out.append([keyed])
    if right > left:
        out.append([{"name": f"d{n}c", "sheets": sheet.name, "type": "key_value",
                     "header_row": 0, "first_row": top,
                     "columns": f"{_letters(left)}:{_letters(left + 1)}"}])
    if named:
        out.append([{"name": f"d{n}d", "sheets": sheet.name, "header_row": {"match": [named[0]]}}])
        out.append([{"name": f"d{n}f", "sheets": sheet.name, "header_row": top,
                     "fields": [{"from_field": named[0], "id": f"derived_{n}"}]}])
    out.append([{"name": f"d{n}e", "sheets": sheet.name, "header_row": top, "capacity": 5000}])
    if n == 0:
        out += _probes(sheet.name, top, left, right, texts, named, used.last.row)
    out.append([{"name": f"d{n}g", "sheets": sheet.name, "header_row": 0, "first_row": top,
                 "last_row": top + 5, "columns": f"{_letters(left)}:{_letters(right)}"}])
    return out


def _probes(sheet: str, top: int, left: int, right: int, texts: list, named: list,
            last: int) -> list:
    """Declarations each made to meet one refusal or flag, on the first sheet."""
    base = {"sheets": sheet, "header_row": top}
    out = [[{"name": "p_below", "sheets": sheet, "header_row": last + 1}],
           [{"name": "p_kv", "type": "key_value", "sheets": sheet,
             "columns": f"{_letters(left)}:{_letters(left)}"}]]
    if named:
        first = named[0]
        out += [
            [{"name": "p_dup", **base, "fields": [{"header": first}, {"header": first}]}],
            [{"name": "p_none", **base, "fields": [{"header": t, "hidden": True} for t in named]}],
            [{"name": "p_hidkey", **base, "key": first, "fields": [{"header": first, "hidden": True}]}],
            [{"name": "p_cleankey", **base, "key": first,
              "fields": [{"header": first, "clean": {"collapse_space": True}}]}],
            [{"name": "p_derkey", **base, "key": "dk",
              "fields": [{"from_field": first, "id": "dk", "clean": {"collapse_space": True}}]}],
            [{"name": "p_nocol", **base, "key": "No such column"}],
            [{"name": "p_nohead", **base, "fields": [{"header": "No such header"}]}],
            [{"name": "p_match", "sheets": sheet, "header_row": {"match": ["No such text"]}}],
            [{"name": "p_within", "sheets": sheet,
              "header_row": {"match": [first], "rows": f"{top}:{top + 3}"}}],
        ]
    if len(named) >= 2:
        one, two = named[0], named[1]
        out += [
            [{"name": "p_idtaken", **base, "fields": [{"header": one, "id": two}]}],
            [{"name": "p_hidsrc", **base, "fields": [
                {"header": one, "hidden": True},
                {"from_field": one, "id": "src", "clean": {"collapse_space": True}}]}],
            [{"name": "p_chain", **base, "fields": [
                {"from_field": one, "id": "c1", "clean": {"collapse_space": True}},
                {"from_field": "c1", "id": "c2", "clean": {"collapse_space": True}}]}],
            [{"name": "p_hide", **base, "fields": [{"header": two, "hidden": True}]},
             {"name": "p_show", **base}],
            [{"name": "p_derived", **base, "fields": [
                {"header": two, "hidden": True},
                {"from_field": one, "id": "d1", "description": "derived",
                 "clean": {"collapse_space": True}}]}],
        ]
    return out


def declarations_for(workbook) -> list:
    sheets = [s for s in workbook.sheets if s.part is not None
              and s.type in ("worksheet", "macrosheet")]
    out = []
    for n, sheet in enumerate(sheets[:SHEETS]):
        out += _sheet_declarations(workbook, sheet, n)
    if sheets:
        out.append([{"name": "d_all", "sheets": "*"}])
        out.append([{"name": "d_nowhere", "sheets": "No such sheet"}])
        out.append([{"name": "d_maybe", "sheets": "No such sheet", "optional": True},
                    {"name": "d_first", "sheets": sheets[0].name}])
    if len(workbook.sheets) >= 2 and sheets:
        out.append([{"sheets": workbook.sheets[-1].name, "hidden": True},
                    {"name": "d_beside", "sheets": sheets[0].name}])
    if workbook.tables:
        table = workbook.tables[0]
        out.append([{"name": table.name, "sheets": table.sheet}])
        out.append([{"name": "d_over", "sheets": table.sheet,
                     "header_row": table.area.first.row}])
    return out


def reference(paths: list[Path]) -> int:
    from xlsx_agent import Workbook

    for path in paths:
        data = path.read_bytes()
        try:
            workbook = Workbook.open(data)
            made = declarations_for(workbook)
        except Exception as error:  # noqa: BLE001 -- a refused workbook declares nothing
            print(json.dumps({"file": str(path), "refused": type(error).__name__}))
            continue
        for declarations in made:
            line = {"file": str(path), "declarations": declarations, **_declare(data, declarations)}
            print(json.dumps(line, ensure_ascii=False))
    return 0


def _lines(path: Path):
    with path.open(encoding="utf-8") as handle:
        for line in handle:
            if line.strip():
                yield json.loads(line)


def _key(line: dict) -> tuple:
    return line["file"], json.dumps(line["declarations"], sort_keys=True)


FIELDS = ("code", "path", "message", "valid_options")


def compare(reference_path: Path, rust_path: Path) -> int:
    rust = {_key(r): r for r in _lines(rust_path) if "declarations" in r}
    counts = {"declarations": 0, "equal": 0, "different": 0, "refusals equal": 0,
              "tables declared": 0, "spans": 0}
    shown = 0
    for ref in _lines(reference_path):
        if "declarations" not in ref:
            continue
        counts["declarations"] += 1
        got = rust.get(_key(ref), {})
        if "error" in ref:
            same = "error" in got and all(ref.get(f) == got.get(f) for f in FIELDS)
            counts["refusals equal"] += same
        else:
            same = all(ref.get(f) == got.get(f) for f in ("regions", "tables", "withheld"))
            counts["tables declared"] += len(ref["regions"])
            counts["spans"] += sum(1 for r in ref["regions"] if r["span"] is not None)
        if same:
            counts["equal"] += 1
            continue
        counts["different"] += 1
        if shown < 10:
            shown += 1
            print(json.dumps({"file": ref["file"], "declarations": ref["declarations"]},
                             ensure_ascii=False)[:400])
            for f in ("error", *FIELDS, "regions", "tables", "withheld"):
                if ref.get(f) != got.get(f):
                    print(f"  {f}:\n    0.1:  {json.dumps(ref.get(f), ensure_ascii=False)[:600]}"
                          f"\n    rust: {json.dumps(got.get(f), ensure_ascii=False)[:600]}")
    print(json.dumps(counts))
    return 1 if counts["different"] else 0


def main(argv: list[str]) -> int:
    if len(argv) >= 2 and argv[0] == "reference":
        return reference([Path(p) for p in argv[1:]])
    if len(argv) == 3 and argv[0] == "compare":
        return compare(Path(argv[1]), Path(argv[2]))
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
