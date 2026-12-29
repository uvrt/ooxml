"""A deck batch's short reply held to its whole one (decision short-batch-replies-2026-12-29).

0.1 answered every batch whole.  ``frozen_streams.py replay pptx-agent`` therefore asks each recorded
one for its whole reply (:func:`asked_whole`) and compares that with the recording; then it replays the
cases with a batch as they were recorded, answered short, and lists what a short reply says
otherwise than its whole one, or leaves out that it may not (:func:`unheld`).  The Rust test
``slides_batch_replies`` holds made-up batches the same way on every pull request."""

from __future__ import annotations

import json
from typing import Any

#: The envelope's fields a short reply gives as the whole one does, but for one with nothing in it.
SAME = ("ok", "doc", "version", "renamed", "warnings", "refs", "datasets", "images", "app")
#: The fields only a short reply has: what the whole answer tells in its summary, or not at all, what a layout's
#: slides share, and what an edit of a chart did beside.
OWN = frozenset(("row_h", "frame_h", "rows_left_out", "boxes_left_out", "note", "cell", "columns", "rows", "name",
                 "layouts", "matched", "values", "second_axis", "data_labels", "gone"))


def asked_whole(event: dict) -> dict:
    """``event`` with a ``batch`` it calls asked for its whole reply."""
    if event.get("event") != "call" or event.get("tool") != "batch" or not isinstance(event.get("arguments"), dict):
        return event
    return {**event, "arguments": {**event["arguments"], "detail": "full"}}


def _part(short: Any, whole: Any, top: bool = False) -> bool:
    if isinstance(short, dict) and isinstance(whole, dict):
        return all(_part(value, whole[key]) if key in whole else top and key in OWN for key, value in short.items())
    if isinstance(short, list) and isinstance(whole, list):
        return len(short) == len(whole) and all(map(_part, short, whole))
    return short == whole


def _checks(short: dict, whole: dict, ops: list[dict]) -> list[str]:
    """What the checks ``short`` tell of ``whole`` neither here nor in the ops they name, or in both; and what else
    they say otherwise than they may: each document's own."""
    if whole and "slides" not in whole:
        return [f"{doc}.{name}" for doc, own in whole.items() for name in _checks(short.get(doc) or {}, own, ops)]
    here = json.dumps(short)
    there = json.dumps([op for op in ops if op["op"] in (short.get("told_by_ops") or [])])
    lists = {name: sum((held for held in value.values() if isinstance(held, list)), []) if isinstance(value, dict)
             else value for name, value in whole.items() if name not in ("slides", "affects") and value}
    found = {name: value for name, value in lists.items() if isinstance(value, list) and value}
    out = [name for name, facts in found.items()
           if any((json.dumps(fact) in here) == (json.dumps(fact) in there) for fact in facts)]
    slides = len(whole.get("slides") or [])
    said = {"slides": slides, "found": None if found else 0} if slides or found else {"slides": None, "found": None}
    return out + [name for name, value in said.items() if short.get(name) != value] + (
        ["a field with nothing in it"] if [] in short.values() or {} in short.values() else [])


def unheld(short: dict, whole: dict) -> list[str]:
    """What the reply ``short`` says otherwise than ``whole``, or leaves out that it may not: a failed or
    stopped op, a warning, a check, an id made.  Both the same: no op has a short form."""
    if short == whole:
        return []
    told, every = short.get("data") or {}, whole.get("data") or {}
    out = [key for key in SAME if (short.get(key) or None) != (whole.get(key) or None)]
    checks = _checks(short.get("checks") or {}, whole.get("checks") or {}, told.get("ops") or [])
    out += [f"checks: {name}" for name in checks]
    out += [f"data.{key}" for key in ("applied", "failed", "not_run") if told.get(key) != every.get(key)]
    entries = {entry["op"]: entry for entry in told.get("ops") or []}
    pages = [page for entry in entries.values() if "tool" not in entry
             for page in (entry.get("data") or {}).get("pages") or []]
    made = whole.get("created") or []
    ids = [*(short.get("created") or []), *(whole.get("refs") or {}).values(), *(page["table"] for page in pages),
           *(page["slide"] for page in pages if page["slide"] in made)]
    if sorted(set(ids)) != sorted(set(made)) or len(short.get("created") or []) != len(set(short.get("created") or [])):
        out.append("created")
    out += [key for key in ("changed", "removed") if not set(short.get(key) or []) <= set(whole.get(key) or [])]
    for outcome in every.get("ops") or []:
        entry = entries.pop(outcome["op"], None)
        if entry is None:
            held = "error" not in outcome
        elif "error" in outcome or "tool" in entry:
            held = entry == outcome
        else:
            held = _part(entry.get("data") or {}, outcome.get("data") or {}, True) and (
                entry.get("unchanged") in (None, outcome.get("unchanged"))) and len(entry) > 1
        if not held:
            out.append(f"data.ops {outcome['op']}")
    return out + [f"data.ops {op}, which the whole reply has not" for op in entries]
