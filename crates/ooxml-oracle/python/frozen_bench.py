"""The speeds of 0.1 (Phase 4 F0): pptx-agent 0.1.27 and xlsx-agent 0.1.43, measured in the frozen
reference (frozen_reference.py) on a quiet machine, as the baseline main sets Phase 4's
performance budgets from.

Each operation runs through the tools, as the team calls them (a Toolbox with the library's
``TOOLS``, ``FORMAT`` and ``GROUPS``, its defaults), on each document given: the largest
fixture deck and corpus decks and workbooks.  An operation is timed ``--repeat`` times after one
untimed warm-up; the data file keeps every time and the median.

* **pptx-agent**: ``open`` (``Session.open``), ``ppt_read_slides`` (outline, every slide), one
  text edit (``ppt_set_text`` on a text box the bench adds), one table edit (``ppt_edit_table``
  ``set_cells`` on a table it adds), one slide rendered as SVG (pptx2svg's
  ``convert_pptx_to_svg`` of that slide, as 0.1's render reads the deck) and as PNG (the
  ``render`` tool, a new version each time so no cached image answers); and ``--writers``
  writers on one deck, each editing its own text box through its own view, every edit's
  time kept (p50, p99).
* **xlsx-agent**: ``open``, ``xlsx_read`` of the largest table or region's every row and of
  the largest sheet's used range (its first page, as the tool pages it), an
  ``xlsx_query`` of it, an ``xlsx_derive`` (a count grouped by its first column), one
  ``xlsx_set_cells`` and ``save_document``.

The machine's 1-minute load is read before and after (``os.getloadavg``); a run waits for it to
fall under ``--quiet`` (4 by default) first, for ``--wait`` seconds at most, and records it.

    python frozen_bench.py --decks a.pptx b.pptx --workbooks c.xlsx --out baseline.json
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import statistics
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Any, Callable

sys.path.insert(0, str(Path(__file__).resolve().parent))

import frozen_reference  # noqa: E402
import frozen_streams  # noqa: E402


def load() -> float:
    return round(os.getloadavg()[0], 2)


def wait_quiet(limit: float, seconds: int) -> float:
    """The 1-minute load once it is under ``limit`` (or after ``seconds``, whatever it is)."""
    end = time.monotonic() + seconds
    while load() >= limit and time.monotonic() < end:
        time.sleep(10)
    return load()


def timed(run: Callable[[], Any], repeat: int) -> dict:
    """``run`` once untimed, then ``repeat`` times: each time (ms) and the median."""
    run()
    times = []
    for _ in range(repeat):
        start = time.perf_counter()
        run()
        times.append(round((time.perf_counter() - start) * 1000, 2))
    return {"median_ms": round(statistics.median(times), 2), "ms": times}


def _ok(result: Any, what: str) -> Any:
    if not result.ok:
        raise RuntimeError(f"{what}: {result.to_json()}")
    return result


def _percentile(values: list[float], share: float) -> float:
    ordered = sorted(values)
    return round(ordered[min(len(ordered) - 1, int(round(share * (len(ordered) - 1))))], 2)


# -- pptx-agent --------------------------------------------------------------------------------


def _deck_box():
    from ooxml_edit.tools import Toolbox
    from pptx_agent.tools import FORMAT, GROUPS, TOOLS

    return Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS)


def _first_slide(box: Any, session: Any, doc: str) -> str:
    found = _ok(box.dispatch(session, "describe", {"doc": doc}), "describe").data
    return found["slides"][0]["id"]


def _added(result: Any) -> str:
    """The id of the one shape (or table) a call added: its result's ``created``, else the
    table's ``address``."""
    found = result.to_json()
    if found.get("created"):
        return found["created"][0]
    if isinstance(result.data, dict) and isinstance(result.data.get("address"), str):
        return result.data["address"]
    raise RuntimeError(f"no shape id in {str(found)[:300]}")


def bench_deck(path: Path, repeat: int) -> dict:
    """One deck's operations (the module's notes)."""
    from pptx2svg import ConvertOptions, convert_pptx_to_svg

    data = path.read_bytes()
    out: dict = {"file": path.name, "sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)}
    with _deck_box() as box:
        def opened() -> None:
            session = box.session()
            session.close(session.open(data, path.name))

        out["open"] = timed(opened, repeat)
        session = box.session()
        doc = session.open(data, path.name)
        slide = _first_slide(box, session, doc)
        out["slides"] = len(_ok(box.dispatch(session, "describe", {"doc": doc}), "describe").data["slides"])
        out["ppt_read_slides"] = timed(lambda: _ok(box.dispatch(session, "ppt_read_slides",
                                                                {"doc": doc, "detail": "outline"}), "read"), repeat)
        shape = _added(_ok(box.dispatch(session, "ppt_add_shape", {
            "doc": doc, "slide": slide,
            "items": [{"preset": "textbox", "box": {"x": 40, "y": 40, "w": 300, "h": 60}, "text": "Bench"}]}),
            "add shape"))
        edits = iter(range(10 ** 6))
        out["ppt_set_text"] = timed(lambda: _ok(box.dispatch(session, "ppt_set_text", {
            "doc": doc, "items": [{"target": shape, "text": f"Bench text {next(edits)}"}]}), "set text"), repeat)
        table = _added(_ok(box.dispatch(session, "ppt_add_table", {
            "doc": doc, "slide": slide, "box": {"x": 40, "y": 120, "w": 400, "h": 120}, "rows": 4, "columns": 4,
            "data": [[f"r{r}c{c}" for c in range(4)] for r in range(4)]}), "add table"))
        out["ppt_edit_table"] = timed(lambda: _ok(box.dispatch(session, "ppt_edit_table", {
            "doc": doc, "target": table, "action": "set_cells",
            "cells": [{"row": 1, "col": 1, "text": f"cell {next(edits)}"}]}), "edit table"), repeat)
        options = ConvertOptions(slide_numbers=[1], host_fonts=False)
        saved = session.save(doc).data
        out["svg_one_slide"] = timed(lambda: convert_pptx_to_svg(saved, options), repeat)

        def png() -> None:
            # a new version first, untimed: a render of a version rendered before is the cache's
            _ok(box.dispatch(session, "ppt_set_text", {"doc": doc, "items": [
                {"target": shape, "text": f"Render {next(edits)}"}]}), "set text")
            start = time.perf_counter()
            _ok(box.dispatch(session, "render", {"doc": doc, "slides": [1]}), "render")
            times.append(round((time.perf_counter() - start) * 1000, 2))

        times: list[float] = []
        for _ in range(repeat + 1):
            png()
        times = times[1:]
        out["render_png_one_slide"] = {"median_ms": round(statistics.median(times), 2), "ms": times}
    return out


def bench_writers(path: Path, writers: int, edits: int) -> dict:
    """``writers`` threads on one deck, each with its own view and text box, ``edits`` edits each."""
    data = path.read_bytes()
    with _deck_box() as box:
        session = box.session()
        doc = session.open(data, path.name)
        slide = _first_slide(box, session, doc)
        shapes = []
        for index in range(writers):
            shapes.append(_added(_ok(box.dispatch(session, "ppt_add_shape", {
                "doc": doc, "slide": slide, "items": [{"preset": "textbox", "text": f"Writer {index}", "box": {
                    "x": 20 + (index % 4) * 220, "y": 20 + (index // 4) * 80, "w": 200, "h": 60}}]}), "add shape")))
        times: list[float] = []
        failed: list[str] = []
        lock = threading.Lock()
        start_all = threading.Barrier(writers)

        def writer(index: int) -> None:
            view = session.view(context={"agent": f"writer-{index}"})
            start_all.wait()
            for number in range(edits):
                start = time.perf_counter()
                result = box.dispatch(view, "ppt_set_text", {
                    "doc": doc, "items": [{"target": shapes[index], "text": f"Writer {index} edit {number}"}]})
                took = (time.perf_counter() - start) * 1000
                with lock:
                    times.append(took)
                    if not result.ok:
                        failed.append(json.dumps(result.to_json())[:200])

        threads = [threading.Thread(target=writer, args=(i,)) for i in range(writers)]
        wall = time.perf_counter()
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
        wall = (time.perf_counter() - wall) * 1000
    return {"file": path.name, "writers": writers, "edits_each": edits, "p50_ms": _percentile(times, 0.5),
            "p99_ms": _percentile(times, 0.99), "max_ms": round(max(times), 2), "wall_ms": round(wall, 2),
            "failed": len(failed), "failures": failed[:3]}


# -- xlsx-agent --------------------------------------------------------------------------------


def _largest_table(box: Any, session: Any, doc: str) -> tuple[dict, list[str], str]:
    """The largest table or region the workbook's describe lists (``tables`` and ``regions``):
    its address, range and rows, the columns describe names, and the first sheet's name."""
    found = _ok(box.dispatch(session, "describe", {"doc": doc}), "describe").data
    best = None
    for item in [*(found.get("tables") or []), *(found.get("regions") or [])]:
        rows = item.get("rows") or 0
        if best is None or rows > best[2]:
            columns = [c.get("name") if isinstance(c, dict) else c for c in item.get("columns", [])]
            best = ({"address": item["address"], "range": item.get("range"), "rows": rows}, columns, rows)
    if best is None:
        raise RuntimeError(f"no table or region in {json.dumps(found)[:300]}")
    return best[0], best[1], found["sheets"][0]["name"]


def _cells(used: str) -> int:
    """The cells of a range such as ``A1:BU130``."""
    import re

    def at(ref: str) -> tuple[int, int]:
        letters, digits = re.match(r"\$?([A-Z]+)\$?(\d+)", ref).groups()
        column = 0
        for letter in letters:
            column = column * 26 + ord(letter) - 64
        return column, int(digits)

    first, _, last = used.partition(":")
    (c1, r1), (c2, r2) = at(first), at(last or first)
    return (abs(c2 - c1) + 1) * (abs(r2 - r1) + 1)


def bench_workbook(path: Path, repeat: int) -> dict:
    from ooxml_edit.tools import Toolbox
    from xlsx_agent.tools import FORMAT, GROUPS, TOOLS

    data = path.read_bytes()
    out: dict = {"file": path.name, "sha256": hashlib.sha256(data).hexdigest(), "bytes": len(data)}
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS) as box:
        def opened() -> None:
            session = box.session()
            session.close(session.open(data, path.name))

        out["open"] = timed(opened, repeat)
        session = box.session()
        doc = session.open(data, path.name)
        out["table"], columns, sheet = _largest_table(box, session, doc)
        table = out["table"]["address"]
        out["xlsx_read"] = timed(lambda: _ok(box.dispatch(session, "xlsx_read", {"doc": doc, "target": table}),
                                             "read"), repeat)
        sheets = _ok(box.dispatch(session, "describe", {"doc": doc}), "describe").data["sheets"]
        used = max((s for s in sheets if s.get("used")), key=lambda s: _cells(s["used"]))
        target = "'" + used["name"].replace("'", "''") + "'!" + used["used"]
        reply = _ok(box.dispatch(session, "xlsx_read", {"doc": doc, "target": target}), "read used")
        out["used_range"] = {"target": target, "cells": _cells(used["used"]),
                             "next_cursor": bool((reply.data or {}).get("next_cursor"))}
        out["xlsx_read_used_range"] = timed(lambda: _ok(box.dispatch(session, "xlsx_read", {
            "doc": doc, "target": target}), "read used"), repeat)
        out["xlsx_query"] = timed(lambda: _ok(box.dispatch(session, "xlsx_query", {
            "doc": doc, "table": table, "limit": 50}), "query"), repeat)
        ids = iter(range(10 ** 6))
        out["xlsx_derive"] = timed(lambda: _ok(box.dispatch(session, "xlsx_derive", {
            "doc": doc, "from": table, "id": f"bench_{next(ids)}", "group_by": columns[:1],
            "measures": [{"fn": "count"}]}), "derive"), repeat)
        quoted = "'" + sheet.replace("'", "''") + "'"
        out["xlsx_set_cells"] = timed(lambda: _ok(box.dispatch(session, "xlsx_set_cells", {
            "doc": doc, "cells": [{"address": f"{quoted}!ZZ1", "number": next(ids)}]}), "set cells"), repeat)
        out["save_document"] = timed(lambda: _ok(box.dispatch(session, "save_document", {
            "doc": doc, "name": "bench.xlsx", "format": "xlsx"}), "save"), repeat)
    return out


# -- the run -----------------------------------------------------------------------------------


def machine() -> dict:
    def sysctl(name: str) -> str | None:
        found = subprocess.run(["sysctl", "-n", name], capture_output=True, text=True)
        return found.stdout.strip() or None if found.returncode == 0 else None

    return {"platform": platform.platform(), "machine": platform.machine(), "cpu": sysctl("machdep.cpu.brand_string"),
            "cores": os.cpu_count(), "memory_bytes": int(sysctl("hw.memsize") or 0) or None,
            "python": sys.version.split()[0]}


def main(argv: list[str] | None = None) -> int:
    import importlib.metadata

    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--decks", nargs="*", type=Path, default=[])
    parser.add_argument("--workbooks", nargs="*", type=Path, default=[])
    parser.add_argument("--writers-deck", type=Path, help="the deck the writers edit (default the first deck)")
    parser.add_argument("--writers", type=int, default=12)
    parser.add_argument("--edits", type=int, default=10)
    parser.add_argument("--repeat", type=int, default=5)
    parser.add_argument("--quiet", type=float, default=4.0)
    parser.add_argument("--wait", type=int, default=900)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args(argv)
    sha = frozen_reference.check()
    frozen_streams.pin_slide_faces()
    before = wait_quiet(args.quiet, args.wait)
    found: dict = {"reference": sha, "versions": {name: importlib.metadata.version(name)
                                                  for name in ("pptx-agent", "pptx2svg", "xlsx-agent", "ooxml-edit")},
                   "machine": machine(), "repeat": args.repeat, "load_1min_before": before,
                   "pptx-agent": {"decks": [], "writers": None}, "xlsx-agent": {"workbooks": []}}
    def measured(bench: Callable[..., dict], path: Path, *more: Any) -> dict:
        try:
            return bench(path, *more)
        except Exception as exc:  # noqa: BLE001 -- a document 0.1 refuses is recorded with why
            return {"file": path.name, "error": f"{type(exc).__name__}: {exc}"[:500]}

    for deck in args.decks:
        print(f"deck {deck.name}", flush=True)
        found["pptx-agent"]["decks"].append(measured(bench_deck, deck, args.repeat))
    if args.decks or args.writers_deck:
        deck = args.writers_deck or args.decks[0]
        print(f"{args.writers} writers on {deck.name}", flush=True)
        found["pptx-agent"]["writers"] = bench_writers(deck, args.writers, args.edits)
    for book in args.workbooks:
        print(f"workbook {book.name}", flush=True)
        found["xlsx-agent"]["workbooks"].append(measured(bench_workbook, book, args.repeat))
    found["load_1min_after"] = load()
    args.out.write_text(json.dumps(found, indent=1) + "\n", encoding="utf-8")
    print(json.dumps(found, indent=1)[:4000])
    return 0


if __name__ == "__main__":
    sys.exit(main())
