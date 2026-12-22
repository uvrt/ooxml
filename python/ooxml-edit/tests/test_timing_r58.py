"""Round 58: where a call's time went (``Result.timing``, :mod:`ooxml_edit.tools.timing`), and
the process's memory.  The toy tools only (a document's locks, closing and history are the
Rust host's)."""

from __future__ import annotations

import time

import tools_toys
from ooxml_edit.tools import Result, Toolbox, tool
from ooxml_edit.tools.memory import process_memory


@tool("toy_wait", "Take a while.", {}, documents=())
def toy_wait(call):
    time.sleep(0.01)    # well past the tenth of a millisecond the times are rounded to
    return Result(summary="Waited")


def test_a_result_says_where_its_time_went_and_the_model_never_sees_it():
    with Toolbox([*tools_toys.TOOLS, toy_wait], groups=tools_toys.GROUPS, workers=0) as box:
        result = box.dispatch(box.session(), "toy_wait", {})
        assert result.ok
        timing = result.timing
        assert set(timing) == {"total", "lock_wait", "work", "cpu", "held"}
        assert 0 < timing["work"] == timing["total"]
        assert timing["lock_wait"] == timing["held"] == 0.0     # an own tool takes no document lock
        assert "timing" not in result.to_json()


def test_the_process_memory_is_a_figure_in_megabytes():
    found = process_memory()
    assert all(isinstance(value, float) and value > 0 for value in found.values())
