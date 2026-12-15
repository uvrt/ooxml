"""Round 39: fast renders (cheaper, approximate pixels of the same SVG, kept apart from the
exact images and said so) and the render lane (rasterising yields to other work, its
deadline counts from when a worker takes it, a worker past it finishes the image)."""

from __future__ import annotations


import pytest

from ooxml_edit.errors import ArgumentError
from ooxml_edit.tools import InProcess, SubprocessPool, WorkerPool
from ooxml_edit.tools.results import ToolError
from ooxml_edit.tools.worker import RENDER_LANE, takes_lane

import tools_toys


POOLS = [pytest.param(lambda size: WorkerPool(size), id="processes"),
         pytest.param(lambda size: SubprocessPool(size), id="subprocesses")]


@pytest.mark.parametrize("make", POOLS)
def test_a_render_task_still_busy_as_long_again_is_stopped(make, gate):
    with make(1) as pool:
        pool.warm(wait=True)
        before = pool.run(tools_toys.worker_pid, timeout=60)
        with pytest.raises(ToolError):                 # held at a gate never opened
            pool.run(tools_toys.keep_value, "stuck", 1, 0, gate.path, timeout=0.3, lane=RENDER_LANE)
        after = pool.run(tools_toys.worker_pid, timeout=60)
        assert after != before and pool.killed == [before]
        assert pool.overruns == {"finished": 0, "stopped": 1}


def test_other_work_is_still_stopped_at_its_deadline(gate):
    with WorkerPool(1) as pool:
        pool.warm(wait=True)
        before = pool.run(tools_toys.worker_pid, timeout=60)
        with pytest.raises(ToolError, match="it was stopped"):   # held at a gate never opened
            pool.run(tools_toys.keep_value, "slow", 1, 0, gate.path, timeout=0.3)
        assert pool.killed == [before]


def test_a_lane_is_one_the_pool_knows():
    with WorkerPool(1) as pool:
        with pytest.raises(ArgumentError, match="lane is one of"):
            pool.run(tools_toys.worker_pid, timeout=60, lane="fast")


def test_runners_of_one_process_take_a_lane_and_need_it_not():
    with InProcess(1) as inline:
        assert inline.run(tools_toys.worker_pid, timeout=60, lane=RENDER_LANE, on_late=print)
    assert takes_lane(inline) and not takes_lane(object())


def test_other_work_asked_to_overrun_is_finished_too():
    """A render's layout (``Call.run(..., queued=True)``): its worker holds layouts worth more
    than the deadline, so it is finished, not stopped."""
    with WorkerPool(1) as pool:
        pool.warm(wait=True)
        before = pool.run(tools_toys.worker_pid, timeout=60)
        with pytest.raises(ToolError, match="finishes it"):
            pool.run(tools_toys.keep_value, "layout", 1, 0.9, timeout=0.6, overrun=True)
        assert pool.run(tools_toys.worker_pid, timeout=60) == before and pool.killed == []


def test_a_pools_run_replaced_by_one_naming_no_lane_is_handed_none():
    with WorkerPool(1) as pool:
        assert takes_lane(pool)
        pool.run = lambda fn, *args, timeout=None, **kwargs: fn(*args, **kwargs)
        assert not takes_lane(pool)
