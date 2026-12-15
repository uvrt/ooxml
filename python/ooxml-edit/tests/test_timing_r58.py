"""Round 58: where a call's time went (``Result.timing``, :mod:`ooxml_edit.tools.timing`), and
the process's memory.  The toy tools only (a document's closing and history are the Rust
host's)."""

from __future__ import annotations

import tools_toys
from ooxml_edit.tools import Toolbox
from ooxml_edit.tools.memory import process_memory, reclaim
from ooxml_edit.tools.timing import TimedLock, clock


def test_a_result_says_where_its_time_went_and_the_model_never_sees_it():
    with Toolbox(tools_toys.TOOLS, groups=tools_toys.GROUPS, workers=0) as box:
        result = box.dispatch(box.session(), "toy_note", {"page": 1, "text": "one"})
        assert result.ok
        timing = result.timing
        assert set(timing) == {"total", "lock_wait", "work", "cpu", "held"}
        assert 0 < timing["work"] <= timing["total"]
        assert "timing" not in result.to_json()


def test_a_thread_holding_a_document_lock_is_counted_until_it_lets_go():
    lock = TimedLock()
    _, before = clock()
    with lock:
        with lock:
            assert lock._is_owned()
        inside = clock()[1]
    after = clock()[1]
    assert before <= inside <= after
    assert not lock._is_owned()


def test_the_process_memory_is_a_figure_in_megabytes():
    found = process_memory()
    assert all(isinstance(value, float) and value > 0 for value in found.values())


def test_giving_the_memory_back_runs_anywhere():
    reclaim()                                             # nothing to ask is no error
