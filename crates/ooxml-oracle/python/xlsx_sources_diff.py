#!/usr/bin/env python3
"""A workbook source's differential harness (Phase 4 X1): xlsx-agent 0.1's ``table_dataset`` and
the Rust reader (``ooxml_sheets::source::read_source``) on the same workbooks and addresses.

For each workbook, each Excel table is read through several addresses -- the whole table, its
first column, a row by position, a row range, a row by key and a key set (where the table has a
key column), a row past the last and a column that is not there -- and once per workbook a table
that is not there.  So is each table the application declares (e2a-1b), for each set of
declarations ``xlsx_declare_diff.py`` makes and a few more whose columns clean their values
(strip, extract, after, split, collapse_space, on shown) or derive a field from another; those
reads also compare the ``cleaned`` detail and the ``CleanedWarning``s.  Each read is one JSON line: the columns, rows, sources, whether the key
column comes first, each column's type and number format, the formula caches counted; or the
refusal's kind, code, message and options.  For the whole table, ``shown`` holds what 0.1's
``shown_text`` (``clean on: "shown"``) gives each number and percent in en-US, ``None`` where it
refuses as unmeasured: compared where 0.1 gives text.

    python xlsx_sources_diff.py reference FILE... > ref.jsonl     # the frozen reference's environment
    ooxml-oracle xlsx-sources ref.jsonl > rust.jsonl              # the same reads in Rust
    python xlsx_sources_diff.py compare ref.jsonl rust.jsonl      # any Python

``regions FILE...`` dumps, in place of the tables, each sheet's blocks as 0.1's
``Regions.find`` gives them (each region's address, kind, range, columns, key, shape, title and
flags; each unclear block's address and reason), then reads each detected region and each
defined name over a range through the same addresses (E2): a name local to a sheet also without
its sheet and with a name it does not have, a name that is not a range, and every sheet's
``A1`` as a region.

With ``XLSX_SOURCES_REDACT`` set to declarations (``[{"redact": [...], "with": ...}]``), both
sides read every workbook with those terms redacted (e2a-2).

The Rust side reads saved values Excel would not keep too (``stale`` counts them, where the
reader serves none: ``SourceRows::trusted``); 0.1 read them as they are, so the rows compare.
"""

from __future__ import annotations

import json
import math
import os
import sys
from pathlib import Path


def _value(v):
    if isinstance(v, float) and not math.isfinite(v):
        return repr(v)
    return v


def _error(error: BaseException) -> dict:
    return {"error": type(error).__name__, "code": getattr(error, "code", None),
            "what": getattr(error, "what", None),
            "reason": getattr(error, "reason", None), "message": getattr(error, "message", str(error)),
            "valid_options": list(getattr(error, "valid_options", ()) or ())[:50]}


def _dataset(workbook, address: str) -> dict:
    import warnings

    from xlsx_agent.dataset import table_dataset

    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        try:
            ds = table_dataset(workbook, address)
        except Exception as error:  # noqa: BLE001 -- every refusal is compared
            return _error(error)
    detail = ds.detail if isinstance(ds.detail, dict) else None
    return {"cleaned": {k: v.as_dict() for k, v in detail.items()} if detail else None,
            "warnings": [str(w.message) for w in caught
                         if type(w.message).__name__ == "CleanedWarning"],
            "columns": list(ds.columns),
            "rows": [[_value(v) for v in row] for row in ds.rows],
            "sources": [[s[0] if s else None for s in row] for row in (ds.sources or ())],
            "key_first": bool(ds.keys), "types": list(ds.types or ()),
            "formats": list(ds.formats or ()), "cache": dict(ds.cache or {})}


def _shown(workbook, region) -> list:
    from xlsx_agent.shown import shown_text

    out = []
    for row in workbook.read(region.address.text, formats=True):
        out.append([shown_text(v.v, v.format, workbook.locale) if v.t in ("number", "percent")
                    else None for v in row])
    return out


def _addresses(workbook, region) -> list[str]:
    whole = region.address.text
    out = [whole]
    if region.columns:
        out.append(f"{whole}[{region.columns[0]}]")
        out.append(f"{whole}[No such column]")
    if region.rows:
        out.append(f"{whole}/#1")
        out.append(f"{whole}/#{region.rows + 1}")
    if region.rows >= 2:
        out.append(f"{whole}/#1:#2")
        out.append(f"{whole}/#2:")
    try:
        index = workbook.regions.key_index(region)
    except Exception:  # noqa: BLE001 -- no key column: no address by key
        index = None
    keys = [k for k in (index.keys if index is not None else []) if k is not None]
    from xlsx_agent.address import TableAddress
    if keys:
        try:
            out.append(TableAddress(name=region.name, key=keys[0]).text)
            if len(set(keys[:2])) == 2:
                out.append(TableAddress(name=region.name, keys=tuple(keys[:2])).text)
            out.append(TableAddress(name=region.name, key=keys[0] + "~").text)
        except Exception:  # noqa: BLE001 -- a key an address cannot hold
            pass
    return out


def _cleaning(workbook) -> list:
    """Declarations whose columns clean their values, on each of the first two sheets holding
    cells: fields derived from the first named column by each rule, and named columns cleaned
    in place (a list, a number as shown)."""
    from xlsx_declare_diff import _texts

    sheets = [s for s in workbook.sheets if s.part is not None
              and s.type in ("worksheet", "macrosheet")]
    out = []
    for n, sheet in enumerate(sheets[:2]):
        used = workbook.used_range(sheet)
        if used is None:
            continue
        top = used.first.row
        named = [t for t in _texts(workbook, sheet, top, used.first.column, used.last.column) if t]
        if not named:
            continue
        base = {"sheets": sheet.name, "header_row": top}
        first = named[0]
        out.append([{"name": f"c{n}a", **base, "fields": [
            {"from_field": first, "id": f"x{n}", "clean": {"extract": r"(\w+)\s*$"}},
            {"from_field": first, "id": f"s{n}", "clean": {"split": " ", "collapse_space": True}},
            {"from_field": first, "id": f"a{n}", "clean": {"after": ["a", "e"],
                                                          "extract": r"^\s*(\S+)"}},
            {"from_field": first, "id": f"t{n}", "clean": {"strip": r"^\W*\w"}},
            {"from_field": first, "id": f"l{n}", "clean": {"extract": r"(?i)the\s+(\w+)"}}]}])
        for m, text in enumerate(named[1:4]):
            out.append([{"name": f"c{n}h{m}", **base, "fields": [
                {"header": text, "clean": {"split": ",", "collapse_space": True}}]}])
            out.append([{"name": f"c{n}n{m}", **base, "fields": [
                {"header": text, "clean": {"on": "shown", "extract": r"(\d+)"}}]}])
    return out


def _declared(path: Path, data: bytes, workbook) -> None:
    """Each table declared by each set of declarations, read through its addresses."""
    from xlsx_agent import Workbook
    from xlsx_declare_diff import declarations_for

    for declarations in declarations_for(workbook) + _cleaning(workbook):
        declaring = _opened(data)
        try:
            regions = declaring.declare_tables(declarations)
        except Exception:  # noqa: BLE001 -- refusals are the declare differential's
            continue
        for region in regions:
            for address in _addresses(declaring, region):
                line = {"file": str(path), "declarations": declarations, "address": address,
                        **_dataset(declaring, address)}
                print(json.dumps(line, ensure_ascii=False))


def _opened(data: bytes):
    """The workbook of ``data``, every text redacted by the declarations in
    ``XLSX_SOURCES_REDACT`` when set (the differential with redaction on)."""
    from xlsx_agent import Workbook

    workbook = Workbook.open(data)
    given = os.environ.get("XLSX_SOURCES_REDACT")
    if given:
        workbook.redact(json.loads(given))
    return workbook


def _region_addresses(workbook, region) -> list[str]:
    """The addresses a detected region or a defined name is read through: as a table's, its
    rows by key built from its own address."""
    from dataclasses import replace

    whole = region.address
    out = [whole.text]
    if region.columns:
        out.append(replace(whole, column=region.columns[0]).text)
        out.append(replace(whole, column="No such column").text)
    if region.rows:
        out.append(replace(whole, position=1).text)
        out.append(replace(whole, position=region.rows + 1).text)
    if region.rows >= 2:
        out.append(replace(whole, row_range=(1, 2)).text)
        out.append(replace(whole, row_range=(2, None)).text)
    try:
        index = workbook.regions.key_index(region)
    except Exception:  # noqa: BLE001 -- no key column: no address by key
        index = None
    keys = [k for k in (index.keys if index is not None else []) if k is not None]
    if keys:
        try:
            out.append(replace(whole, key=keys[0]).text)
            if len(set(keys[:2])) == 2:
                out.append(replace(whole, keys=tuple(keys[:2])).text)
            out.append(replace(whole, key=keys[0] + "~").text)
        except Exception:  # noqa: BLE001 -- a key an address cannot hold
            pass
    return out


def _block(block) -> list:
    if hasattr(block, "reason") and not hasattr(block, "columns"):
        return [block.address, block.reason]
    flags = [[p.code, p.address, p.count] for p in block.flags]
    return [block.address.text, block.kind, block.where, list(block.columns), block.key,
            block.shape, block.title, flags, block.rows]


def regions(paths: list[Path]) -> int:
    """Each workbook's blocks per sheet, then reads of its detected regions and names."""
    from xlsx_agent.address import format_sheet

    def read(path, address):
        print(json.dumps({"file": str(path), "address": address, **_dataset(workbook, address)},
                         ensure_ascii=False))

    for path in paths:
        try:
            workbook = _opened(path.read_bytes())
        except Exception as error:  # noqa: BLE001 -- a refused workbook has no sources
            print(json.dumps({"file": str(path), "refused": type(error).__name__}))
            continue
        found = []
        for sheet in workbook.sheets:
            if sheet.part is None or sheet.type not in ("worksheet", "macrosheet"):
                continue
            try:
                blocks = workbook.regions.find(sheet)
            except Exception as error:  # noqa: BLE001
                print(json.dumps({"file": str(path), "sheet": sheet.name, **_error(error)},
                                 ensure_ascii=False))
                continue
            print(json.dumps({"file": str(path), "sheet": sheet.name,
                              "blocks": [_block(b) for b in blocks]}, ensure_ascii=False))
            found += [b for b in blocks if hasattr(b, "columns")]
            read(path, "t:" + format_sheet(sheet.name, sheet.id) + "!A1")
        for region in found:
            for address in _region_addresses(workbook, region):
                read(path, address)
        for name in workbook.regions.names:
            if name.address is None:
                continue
            if not name.is_range:
                read(path, name.address.text)
                continue
            try:
                region = workbook.regions.region(name.address)
            except Exception:  # noqa: BLE001 -- refused: read once, for the refusal
                read(path, name.address.text)
                continue
            for address in _region_addresses(workbook, region):
                read(path, address)
            if name.scope is not None:
                read(path, "t:" + name.name)
                read(path, f"t:{format_sheet(name.scope, None)}!NoSuchName")
    return 0


def reference(paths: list[Path]) -> int:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    for path in paths:
        try:
            data = path.read_bytes()
            workbook = _opened(data)
        except Exception as error:  # noqa: BLE001 -- a refused workbook has no sources
            print(json.dumps({"file": str(path), "refused": type(error).__name__}))
            continue
        tables = workbook.tables
        for region in tables:
            for address in _addresses(workbook, region):
                line = {"file": str(path), "address": address, **_dataset(workbook, address)}
                if address == region.address.text and "error" not in line:
                    try:
                        line["shown"] = _shown(workbook, region)
                    except Exception:  # noqa: BLE001
                        pass
                print(json.dumps(line, ensure_ascii=False))
        try:
            _declared(path, data, workbook)
        except Exception as error:  # noqa: BLE001 -- a workbook 0.1 cannot declare on
            print(json.dumps({"file": str(path), "declare_failed": type(error).__name__}))
        if tables:
            address = "t:NoSuchTable"
            print(json.dumps({"file": str(path), "address": address, **_dataset(workbook, address)},
                             ensure_ascii=False))
    return 0


def _lines(path: Path):
    with path.open(encoding="utf-8") as handle:
        for line in handle:
            if line.strip():
                yield json.loads(line)


def _same(a, b) -> bool:
    if isinstance(a, bool) or isinstance(b, bool):
        return a is b
    if isinstance(a, (int, float)) and isinstance(b, (int, float)):
        return float(a) == float(b)
    return a == b


def _recalculated(ref_cache, got) -> bool:
    """0.1's ``cached_unverified`` counted ``invalidated`` here, and only that: the workbook's
    saved values are ones Excel recalculates on open (stale-saved-values-refused-2026-12-02)."""
    if got.get("stale_reason") != "recalculated_on_open" or not ref_cache:
        return False
    moved = dict(ref_cache)
    moved["invalidated"] = moved.get("invalidated", 0) + moved.pop("cached_unverified", 0)
    return moved == got.get("cache")


def _key(line: dict) -> tuple:
    declared = line.get("declarations")
    return (line["file"], json.dumps(declared, sort_keys=True) if declared is not None else None,
            line.get("address"), line.get("sheet"))


def compare(reference_path: Path, rust_path: Path) -> int:
    rust = {_key(r): r for r in _lines(rust_path) if "address" in r or "sheet" in r}
    counts = {"reads": 0, "declared reads": 0, "cleaned reads": 0, "equal": 0, "different": 0,
              "refusals equal": 0, "rows": 0, "cells": 0,
              "shown compared": 0, "shown equal": 0, "shown where 0.1 refuses": 0, "stale reads": 0,
              "cache admitted": 0, "sheets": 0, "sheets equal": 0, "blocks": 0}
    shown_differ = []
    for ref in _lines(reference_path):
        if "sheet" in ref and "address" not in ref:
            counts["sheets"] += 1
            got = rust.get(_key(ref)) or {}
            counts["blocks"] += len(ref.get("blocks") or [])
            same = all(ref.get(k) == got.get(k) for k in ("blocks", "code", "message"))
            if same:
                counts["sheets equal"] += 1
            else:
                counts["different"] += 1
                print(f"{ref['file']} {ref['sheet']}: blocks {str(ref.get('blocks') or ref.get('message'))[:600]} != "
                      f"{str(got.get('blocks') or got.get('message'))[:600]}")
            continue
        if "address" not in ref:
            continue
        counts["reads"] += 1
        counts["declared reads"] += "declarations" in ref
        counts["cleaned reads"] += bool(ref.get("cleaned"))
        got = rust.get(_key(ref))
        problems = []
        if got is None:
            problems.append("no Rust line")
        elif "error" in ref or "error" in got:
            keys = ("code", "what", "reason", "message", "valid_options")
            for key in keys:
                if ref.get(key) != got.get(key):
                    problems.append(f"{key}: {ref.get(key)!r} != {got.get(key)!r}")
            if not problems:
                counts["refusals equal"] += 1
        else:
            for key in ("columns", "sources", "key_first", "types", "formats", "cache", "cleaned",
                        "warnings"):
                if key == "cache" and _recalculated(ref.get(key), got):
                    counts["cache admitted"] += 1
                    continue
                if ref.get(key) != got.get(key):
                    problems.append(f"{key}: {str(ref.get(key))[:200]} != {str(got.get(key))[:200]}")
            rows_ref, rows_got = ref["rows"], got["rows"]
            if len(rows_ref) != len(rows_got):
                problems.append(f"rows: {len(rows_ref)} != {len(rows_got)}")
            else:
                for n, (a, b) in enumerate(zip(rows_ref, rows_got)):
                    if len(a) != len(b) or not all(_same(x, y) for x, y in zip(a, b)):
                        problems.append(f"row {n + 1}: {str(a)[:160]} != {str(b)[:160]}")
                        break
            counts["rows"] += len(rows_ref)
            counts["cells"] += sum(len(r) for r in rows_ref)
            if got.get("stale"):
                counts["stale reads"] += 1
            for a_row, b_row in zip(ref.get("shown") or [], got.get("shown") or []):
                for a, b in zip(a_row, b_row):
                    if a is None:
                        if b is not None:
                            counts["shown where 0.1 refuses"] += 1
                        continue
                    counts["shown compared"] += 1
                    if a == b:
                        counts["shown equal"] += 1
                    elif len(shown_differ) < 20:
                        shown_differ.append(f"{ref['file']} {ref['address']}: {a!r} != {b!r}")
        if problems:
            counts["different"] += 1
            declared = json.dumps(ref["declarations"], ensure_ascii=False)[:300] \
                if "declarations" in ref else ""
            print(f"{ref['file']} {declared} {ref['address']}: " + "; ".join(problems[:4]))
        elif got is not None:
            counts["equal"] += 1
    for line in shown_differ:
        print("shown:", line)
    print(json.dumps(counts))
    return 1 if counts["different"] or counts["shown compared"] != counts["shown equal"] else 0


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    if args[:1] == ["reference"]:
        return reference([Path(a) for a in args[1:]])
    if args[:1] == ["regions"]:
        return regions([Path(a) for a in args[1:]])
    if args[:1] == ["compare"] and len(args) == 3:
        return compare(Path(args[1]), Path(args[2]))
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main())
