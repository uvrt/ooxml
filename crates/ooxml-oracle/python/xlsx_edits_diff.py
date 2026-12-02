#!/usr/bin/env python3
"""The workbook writer's differential harness (Phase 4 E1b): ooxml-edit's `sheets` writer (as
xlsx-agent 0.1 runs it) and the Rust writer (`ooxml-sheets`' `WorkbookWriter`) make the same
edits to the same workbooks, and the packages they save are compared part by part, bytes and
all; each side's footprint check (`outside_footprint`) must find nothing outside the cells
written.

The edits (`edits`, made for each workbook from what its first worksheet holds):

* a number, a text with spaces around it, a boolean, a formula with a saved number and one
  with a saved text written over cells there and cells made for them (a new row too);
* a blank written over a cell, and a format set alone;
* the master of a shared formula group taken out of its group (its members keeping their
  formulas: the translator is ``(text)+0*{rows}+0*{columns}``, the same on both sides, a
  formula Excel reads whatever the text) and then
  written; a write to a master still in its group, refused by both;
* ``fullCalcOnLoad`` asked for.

    python xlsx_edits_diff.py edits FILE...            > edits.jsonl   # any Python
    python xlsx_edits_diff.py reference edits.jsonl OUT_DIR             # the reference's venv
    python xlsx_edits_diff.py compare REF_DIR RUST_DIR                  # any Python
    python xlsx_edits_diff.py freeze                                    # the reference's venv

``freeze`` writes ``crates/ooxml-oracle/frozen/xlsx-agent/edits.jsonl`` for every workbook in the
repository: the edits, ooxml-edit's outcomes, and the SHA-256 of each part it saved, which the
oracle test ``xlsx_edits`` holds the Rust writer to (with its footprint check).

``reference`` and the Rust bin ``xlsx-edits edits.jsonl OUT_DIR`` write, per workbook, the
saved package (``<n>.xlsx``) or the refusal (``<n>.json``).
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
from pathlib import Path

MAIN = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"


def _first_sheet(data: bytes) -> tuple[str, str] | None:
    """The first worksheet's name and part (read with zipfile and regular expressions: this
    side needs no library)."""
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        names = set(archive.namelist())
        book = next((n for n in ("xl/workbook.xml",) if n in names), None)
        rels = "xl/_rels/workbook.xml.rels"
        if book is None or rels not in names:
            return None
        text = archive.read(book).decode("utf-8", "replace")
        targets = dict(re.findall(r'<Relationship[^>]*Id="([^"]+)"[^>]*Target="([^"]+)"',
                                  archive.read(rels).decode("utf-8", "replace")))
        targets.update({k: v for v, k in re.findall(r'<Relationship[^>]*Target="([^"]+)"[^>]*Id="([^"]+)"',
                                                    archive.read(rels).decode("utf-8", "replace"))})
        for name, rid in re.findall(r'<sheet\b[^>]*name="([^"]*)"[^>]*r:id="([^"]+)"', text):
            target = targets.get(rid, "")
            part = target.lstrip("/") if target.startswith("/") else "xl/" + target
            if "worksheets/" in part and part in names:
                return name.replace("&amp;", "&").replace("&apos;", "'").replace("&quot;", '"').replace("&lt;", "<").replace("&gt;", ">"), part
    return None


def _shared_master(data: bytes, part: str) -> str | None:
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        text = archive.read(part).decode("utf-8", "replace")
    found = re.search(r'<c r="([A-Z]+[0-9]+)"[^>]*>(?:(?!</c>).)*?<f t="shared" ref="[^"]+" si="[0-9]+"', text)
    return found.group(1) if found else None


def edits(paths: list[Path]) -> None:
    for path in paths:
        data = path.read_bytes()
        try:
            found = _first_sheet(data)
        except (zipfile.BadZipFile, KeyError):
            found = None
        if found is None:
            continue
        sheet, part = found
        ops = [
            {"op": "write", "sheet": sheet, "cell": "A1", "value": {"number": 42}},
            {"op": "write", "sheet": sheet, "cell": "B2", "value": {"text": "  Héllo, edit  "}},
            {"op": "write", "sheet": sheet, "cell": "C3", "value": {"bool": True}},
            {"op": "write", "sheet": sheet, "cell": "D4", "value": {"formula": "=SUM(A1:A3)", "cached": {"number": 6.5}}},
            {"op": "write", "sheet": sheet, "cell": "E5", "value": {"formula": "A1&\"x\"", "cached": {"text": "42x"}}},
            {"op": "write", "sheet": sheet, "cell": "AB200", "value": {"number": 1e-7}},
            {"op": "write", "sheet": sheet, "cell": "A2", "value": None},
            {"op": "set_style", "sheet": sheet, "cell": "F6", "style": 1},
            {"op": "write", "sheet": sheet, "cell": "G7", "value": {"number": 3}, "style": 0},
        ]
        master = _shared_master(data, part)
        if master is not None:
            ops.append({"op": "write", "sheet": sheet, "cell": master, "value": {"number": 1}})
            ops.append({"op": "release", "sheet": sheet, "cell": master})
            ops.append({"op": "write", "sheet": sheet, "cell": master, "value": {"number": 1}})
        ops.append({"op": "full_calc"})
        print(json.dumps({"file": str(path), "ops": ops}, ensure_ascii=False))


def _value(spec):
    from ooxml_edit.sheets import Formula

    if spec is None:
        return None
    if "formula" in spec:
        cached = spec.get("cached")
        return Formula(spec["formula"], None if cached is None else next(iter(cached.values())))
    return next(iter(spec.values()))


def reference(edits_path: Path, out: Path) -> None:
    from ooxml_edit.sheets import Cell, Workbook

    out.mkdir(parents=True, exist_ok=True)
    for n, line in enumerate(edits_path.read_text(encoding="utf-8").splitlines()):
        case = json.loads(line)
        wb = Workbook.open(Path(case["file"]).read_bytes())
        outcome: list = []
        for op in case["ops"]:
            try:
                if op["op"] == "full_calc":
                    outcome.append(wb.request_full_calculation())
                    continue
                sheet = wb.sheet(op["sheet"])
                cell = Cell.parse(op["cell"])
                if op["op"] == "write":
                    outcome.append(sheet.write(cell, _value(op["value"]), style=op.get("style")))
                elif op["op"] == "set_style":
                    outcome.append(sheet.set_style(cell, op["style"]))
                elif op["op"] == "release":
                    changed = sheet.release_shared(cell, lambda text, rows, columns: f"({text})+0*{rows}+0*{columns}")
                    outcome.append([c.ref for c in changed])
            except Exception as error:   # noqa: BLE001 -- the refusal is what is compared
                outcome.append({"refused": type(error).__name__})
        (out / f"{n}.json").write_text(json.dumps({"file": case["file"], "outcome": outcome}))
        (out / f"{n}.xlsx").write_bytes(wb.to_bytes())


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
FROZEN = ROOT / "crates" / "ooxml-oracle" / "frozen" / "xlsx-agent" / "edits.jsonl"


def freeze() -> None:
    import contextlib
    import hashlib
    import tempfile

    sys.path.insert(0, str(HERE))
    from xlsx_reads_diff import repository_workbooks

    with tempfile.TemporaryDirectory() as scratch:
        listing = Path(scratch) / "edits.jsonl"
        with open(listing, "w", encoding="utf-8") as out, contextlib.redirect_stdout(out):
            edits(repository_workbooks())
        reference(listing, Path(scratch) / "out")
        lines = []
        for n, line in enumerate(listing.read_text(encoding="utf-8").splitlines()):
            case = json.loads(line)
            outcome = json.loads((Path(scratch) / "out" / f"{n}.json").read_text())["outcome"]
            with zipfile.ZipFile(Path(scratch) / "out" / f"{n}.xlsx") as archive:
                parts = {name: hashlib.sha256(archive.read(name)).hexdigest() for name in archive.namelist()}
            lines.append(json.dumps({"file": str(Path(case["file"]).resolve().relative_to(ROOT)),
                                     "ops": case["ops"], "outcome": [_kind(x) for x in outcome],
                                     "parts": parts}, ensure_ascii=False, sort_keys=True))
    FROZEN.write_text("".join(line + "\n" for line in lines), encoding="utf-8")
    print(f"wrote {FROZEN.relative_to(ROOT)}: {len(lines)} workbooks")


def compare(ref: Path, rust: Path) -> int:
    from collections import Counter

    counts: Counter = Counter()
    failed = 0
    for outcome in sorted(ref.glob("*.json"), key=lambda p: int(p.stem)):
        expected = json.loads(outcome.read_text())
        actual_path = rust / outcome.name
        counts["workbooks"] += 1
        problems = []
        if not actual_path.exists():
            problems.append("no Rust outcome")
        else:
            actual = json.loads(actual_path.read_text())
            if [_kind(x) for x in expected["outcome"]] != [_kind(x) for x in actual["outcome"]]:
                problems.append(f"outcomes {expected['outcome']} != {actual['outcome']}")
            a = zipfile.ZipFile(ref / f"{outcome.stem}.xlsx")
            b = zipfile.ZipFile(rust / f"{outcome.stem}.xlsx")
            names_a, names_b = a.namelist(), b.namelist()
            if names_a != names_b:
                problems.append(f"parts {sorted(set(names_a) ^ set(names_b))} differ")
            for name in names_a:
                if name in names_b:
                    counts["parts"] += 1
                    if a.read(name) != b.read(name):
                        problems.append(f"{name}: bytes differ")
        if problems:
            failed += 1
            print(f"{expected['file']}:")
            for line in problems[:10]:
                print(f"  {line}")
        else:
            counts["equal"] += 1
    print(json.dumps(dict(counts)))
    return 1 if failed else 0


def _kind(outcome):
    """An outcome as compared: a refusal by kind only (the classes differ by language)."""
    return "refused" if isinstance(outcome, dict) else outcome


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    if argv[:1] == ["edits"]:
        edits([Path(p) for p in argv[1:]])
        return 0
    if argv[:1] == ["reference"] and len(argv) == 3:
        reference(Path(argv[1]), Path(argv[2]))
        return 0
    if argv[:1] == ["freeze"]:
        freeze()
        return 0
    if argv[:1] == ["compare"] and len(argv) == 3:
        return compare(Path(argv[1]), Path(argv[2]))
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main())
