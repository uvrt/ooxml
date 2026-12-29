"""short_batches.unheld: a short reply that leaves out what it may holds, any other fault is named.
Made-up replies."""

from __future__ import annotations

import copy
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import short_batches  # noqa: E402

WHOLE = {"ok": True, "doc": "d1", "version": 2, "summary": "Ran 3 of 4 ops", "changed": ["256.3"], "removed": [],
         "created": ["256.3", "s:257"], "warnings": ["ops[0]: read as"], "checks": {"slides": ["s:256"]}, "refs": {"t": "256.3"},
         "data": {"applied": 3, "failed": [2], "ops": [
             {"op": 0, "tool": "ppt_add_table", "summary": "Added", "data": {"rows": 5, "heights": [24.0, 40.8]}},
             {"op": 1, "tool": "ppt_manage_slides", "summary": "Duplicated", "data": {"order": ["s:256"]}},
             {"op": 2, "tool": "ppt_set_text", "error": {"code": "not_found"}},
             {"op": 3, "tool": "check", "summary": "0 facts", "data": {"slides": ["s:256"]}}]}}
SHORT = {"ok": True, "doc": "d1", "version": 2, "summary": "Ran 3 of 4 ops; the rest did as asked", "created": ["s:257"],
         "warnings": ["ops[0]: read as"], "checks": {"slides": ["s:256"]}, "refs": {"t": "256.3"},
         "data": {"applied": 3, "failed": [2], "ops": [
             {"op": 0, "data": {"frame_h": 64.8, "heights": [24.0, 40.8]}}, *WHOLE["data"]["ops"][2:]]}}


def test_a_short_reply_holds_and_each_fault_is_named():
    assert short_batches.unheld(SHORT, WHOLE) == [] and short_batches.unheld(WHOLE, WHOLE) == []
    ops = SHORT["data"]["ops"]
    for path, value, named in [
            (("warnings",), [], "warnings"), (("checks",), {}, "checks"), (("created",), [], "created"),
            (("changed",), ["256.9"], "changed"), (("data", "failed"), [], "data.failed"),
            (("data", "ops"), [ops[0], ops[2]], "data.ops 2"),
            (("data", "ops"), [{"op": 0, "data": {"heights": [24.0, 24.0]}}, *ops[1:]], "data.ops 0"),
            (("data", "ops"), [{"op": 0, "data": {"height": 24.0}}, *ops[1:]], "data.ops 0"),
            (("data", "ops"), [*ops, {"op": 7, "data": {"note": "x"}}], "data.ops 7, which the whole reply has not")]:
        short = copy.deepcopy(SHORT)
        at = short
        for key in path[:-1]:
            at = at[key]
        at[path[-1]] = value
        assert short_batches.unheld(short, WHOLE) == [named], path


def test_only_a_batch_is_asked_for_whole():
    batch = {"event": "call", "tool": "batch", "arguments": {"ops": []}}
    assert short_batches.asked_whole(batch)["arguments"] == {"ops": [], "detail": "full"}
    assert batch["arguments"] == {"ops": []}
    for other in ({"event": "call", "tool": "describe", "arguments": {}}, {"event": "save", "doc": "d1"}):
        assert short_batches.asked_whole(other) is other
