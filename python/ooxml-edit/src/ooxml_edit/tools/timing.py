"""Where a call's time went (round 58): waiting for its documents, or working.

The dispatcher reports a call's :attr:`~.results.Result.timing` (for the application; never
in the model's JSON) with the same keys whichever runs it:

* ``total`` -- the call, as :attr:`~.results.Result.duration`;
* ``lock_wait`` -- waiting for its documents' locks;
* ``work`` -- the rest: ``total - lock_wait``;
* ``cpu`` -- the thread's own CPU in that time (``time.thread_time``), so ``work - cpu`` is what
  the call worked without running: waiting for the pool's answer (:mod:`.worker`), for files, or
  for the interpreter while other threads held it;
* ``held`` -- how long the call held its documents' locks: what it made other edits of them
  wait for.

A call on a document is the Rust host's, which measures its own locks
(:mod:`.hosted`).  An own tool's call (:class:`CallClock`) names no document and takes no
document lock, so its ``lock_wait`` and ``held`` are 0 and its ``work`` is its ``total``.
"""

from __future__ import annotations

import time


class CallClock:
    """An own tool's call's :attr:`~.results.Result.timing`, measured from its start to
    :meth:`timing` (the module's notes)."""

    __slots__ = ("_wall", "_cpu")

    def __init__(self) -> None:
        self._wall = time.perf_counter()
        self._cpu = time.thread_time()

    def timing(self) -> dict[str, float]:
        total = round(time.perf_counter() - self._wall, 4)
        return {"total": total, "lock_wait": 0.0, "work": total,
                "cpu": round(time.thread_time() - self._cpu, 4), "held": 0.0}
