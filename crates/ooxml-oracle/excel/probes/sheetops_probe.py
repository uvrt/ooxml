#!/usr/bin/env python3
"""What Excel for Mac (en_US) keeps of the notes, document properties and PivotTable refresh
flag the Rust tools write (round 61, r61-sheetops).

The tools tests (crates/ooxml-session-sheets/tests/integration/sheet_ops.rs) keep the made-up
workbooks they write in ``CARGO_TARGET_TMPDIR`` as ``r61-ops-*.xlsx``:

* **notes**: a note with a value written in the same call (``Current: 12`` on B2, author
  ``Review``) and a header note (A1, no author);
* **properties**: title, author and custom properties of each type (integer, number, text,
  bool, date);
* **pivot-refresh**: a PivotTable ``Totals`` whose cache holds a stale 15 where the sheet holds
  25, its cache marked ``refreshOnLoad``; **pivot-plain**: the same without the mark (the
  PivotTable as made, before the call).

Each is opened by Excel and saved again (``Session.resave``: a repair prompt is an outcome of
its own); what the saved file holds is kept: the notes (cell, author, text; the VML shapes;
``legacyDrawing``), the core and custom properties with their types, and the cache's flag,
records and the PivotTable's total, so that a refresh on open shows as 25.

    caffeinate -d -i -u python3 crates/ooxml-oracle/excel/probes/sheetops_probe.py <dir>

writes crates/ooxml-oracle/excel/observations/sheetops-excel.json.
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
from xml.etree import ElementTree
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "sheetops-excel.json"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
LOCALE = "en_US"
NAMES = ("notes", "properties", "pivot-refresh")


def _read(archive: zipfile.ZipFile, name: str) -> str | None:
    return archive.read(name).decode("utf-8") if name in archive.namelist() else None


def facts(path: Path) -> dict:
    """What the workbook at ``path`` holds of notes, properties and pivot caches."""
    out: dict = {}
    with zipfile.ZipFile(path) as archive:
        names = archive.namelist()
        comments = next((n for n in names if re.fullmatch(r"xl/comments\d*\.xml", n)), None)
        if comments:
            root = ElementTree.fromstring(archive.read(comments))
            authors = [a.text or "" for a in root.iter(f"{{{MAIN}}}author")]
            notes = []
            for comment in root.iter(f"{{{MAIN}}}comment"):
                at = int(comment.get("authorId", "0"))
                notes.append({"ref": comment.get("ref"), "author": authors[at] if at < len(authors) else None,
                              "text": "".join(t.text or "" for t in comment.iter(f"{{{MAIN}}}t"))})
            out["notes"] = notes
            vml = next((n for n in names if n.endswith(".vml")), None)
            shapes = (_read(archive, vml) or "") if vml else ""
            out["note_shapes"] = [{"row": int(r), "column": int(c)} for r, c in
                                  re.findall(r"<x:Row>(\d+)</x:Row>\s*<x:Column>(\d+)</x:Column>", shapes)]
            sheet = _read(archive, "xl/worksheets/sheet1.xml") or ""
            out["legacy_drawing"] = "<legacyDrawing" in sheet
        core = _read(archive, "docProps/core.xml") or ""
        out["core"] = {tag: value for tag, value in
                       re.findall(r"<(dc:title|dc:creator|dc:subject)>(.*?)</\1>", core)}
        custom = _read(archive, "docProps/custom.xml")
        if custom is not None:
            out["custom"] = {name: {"type": kind, "value": value} for name, kind, value in
                             re.findall(r'name="([^"]+)"><vt:(\w+)>(.*?)</vt:\2>', custom)}
        cache = _read(archive, "xl/pivotCache/pivotCacheDefinition1.xml")
        if cache is not None:
            start = re.search(r"<pivotCacheDefinition[^>]*>", cache)
            out["pivot"] = {
                "refresh_on_load": bool(start and re.search(r'refreshOnLoad="(1|true)"', start.group(0))),
                "records": re.findall(r'<n v="([^"]+)"/>', _read(archive, "xl/pivotCache/pivotCacheRecords1.xml")
                                      or ""),
                "max_value": (re.search(r'maxValue="([^"]+)"', cache) or [None, None])[1],
            }
    return out


def without_flag(path: Path) -> bytes:
    """The workbook at ``path`` with its cache's ``refreshOnLoad`` taken out (the PivotTable as
    the tools test made it, before the call): whether Excel opens the PivotTable itself."""
    out = io.BytesIO()
    with zipfile.ZipFile(path) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as target:
        for info in source.infolist():
            data = source.read(info)
            if info.filename == "xl/pivotCache/pivotCacheDefinition1.xml":
                data = data.replace(b' refreshOnLoad="1"', b"")
            target.writestr(info, data)
    return out.getvalue()


def main() -> int:
    folder = Path(sys.argv[1]) if len(sys.argv) > 1 else Path.home() / "Documents/agent-work/targets/ph4-e2/tmp"
    cases = {}
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        for name in (*NAMES, "pivot-plain"):
            path = folder / f"r61-ops-{name}.xlsx"
            if name == "pivot-plain":
                path.write_bytes(without_flag(folder / "r61-ops-pivot-refresh.xlsx"))
            got = excel.resave(path.read_bytes(), name=f"r61-ops-{name}")
            case = {"outcome": got.outcome, "written": facts(path)}
            if got.detail:
                case["detail"] = got.detail
            if got.saved is not None:
                case["saved"] = facts(got.saved)
            cases[name] = case
            print(name, got.outcome, got.detail, flush=True)
    OUT.write_text(json.dumps({
        "probe": "excel/probes/sheetops_probe.py (round 61, r61-sheetops)",
        "excel": oracle_version(), "locale": LOCALE, "cases": cases,
    }, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    sys.exit(main())
