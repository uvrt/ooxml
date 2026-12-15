"""Toy tools and worker functions for the tool-layer tests.

Every format's documents are the Rust host's (pptx-agent, docx-agent and xlsx-agent test
those); what runs here is an application's own tools (decision D1), which name no document,
and the worker pool they run work in.  The worker functions are module-level so a spawned
worker process can import them.

* ``toy_draw`` draws a PNG in a worker (``call.run``), stalled or held at a gate on request;
* ``toy_note`` (the core group's) keeps a note: a quick changing call;
* ``toy_spin`` draws with work that holds the GIL, as a rasteriser does;
* ``toy_pages`` says how many pages there are.
"""

from __future__ import annotations

import os
import struct
import time
import zlib

from ooxml_edit.tools import (Result, ToolError, ToolGroup, array, boolean, integer, string, tool,
                              worker_task)

#: What a worker is handed as a document's bytes: the toy "deck" of :data:`PAGES` pages.
DATA = b"toy deck"
PAGES = 3

GROUPS = [ToolGroup("toy_render", "Rendering pages to images."),
          ToolGroup("toy_read", "Notes.")]


# -- the worker's side -------------------------------------------------------------------------


def png(width: int, height: int, rgb: tuple[int, int, int] = (40, 90, 160)) -> bytes:
    """A solid-colour PNG, written with the standard library."""
    row = b"\x00" + bytes(rgb) * width
    raw = zlib.compress(row * height, 9)

    def chunk(kind: bytes, body: bytes) -> bytes:
        return (struct.pack(">I", len(body)) + kind + body
                + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF))

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", raw)
            + chunk(b"IEND", b""))


def _page(number: int) -> None:
    if not 1 <= number <= PAGES:
        raise IndexError(f"no page {number}; the pages are 1 to {PAGES}")


@worker_task
def render_page(data: bytes, number: int, width: int, seconds: float = 0.0,
                gate: str | None = None) -> tuple[bytes, int, int]:
    """What a renderer does in a worker: draw a page of the bytes.  ``seconds`` stalls it;
    ``gate`` (a :class:`gates.Gate`'s folder) holds it there as ``render`` until it opens."""
    _page(number)
    if seconds:
        time.sleep(seconds)
    if gate:
        import gates
        gates.Gate(gate).hold("render")
    height = width * 9 // 16
    return png(width, height), width, height


@worker_task
def worker_pid() -> int:
    import os
    return os.getpid()


#: What :func:`keep_value` left in this process: a worker's own state, for affinity.
_KEPT: dict = {}


@worker_task
def keep_value(key: str, value: object, seconds: float = 0.0, gate: str | None = None,
               name: str = "keep") -> tuple[int, object]:
    """Keep ``value`` under ``key`` in this process, after ``seconds``; the pid, and what
    was kept there before (``None``: nothing -- this worker never held ``key``).  ``gate``
    (a :class:`gates.Gate`'s folder) holds it there first, as ``name``, until it opens."""
    import os
    if seconds:
        time.sleep(seconds)
    if gate:
        import gates
        gates.Gate(gate).hold(name)
    before = _KEPT.get(key)
    _KEPT[key] = value
    return os.getpid(), before


@worker_task
def forget_value(key: str, gate: str | None = None) -> None:
    """Drop what :func:`keep_value` kept under ``key`` here (a note to every worker, round
    58); with ``gate``, note ``forget`` there first (tests/gates.py)."""
    if gate:
        import gates
        gates.Gate(gate).note("forget")
    _KEPT.pop(key, None)


@worker_task
def failing_note() -> None:
    """A note that fails: logged, and the worker serves on."""
    raise ValueError("a note that fails")


@worker_task
def at_gate(gate: str, name: str, hold: bool = True) -> int:
    """In a worker: note ``<name> runs`` at a gate (tests/gates.py), holding there as
    ``name`` until it opens when ``hold``; the worker's pid."""
    import os

    import gates
    if hold:
        gates.Gate(gate).hold(name)
    else:
        gates.Gate(gate).note(f"{name} runs")
    return os.getpid()


@worker_task
def fonts_seen(font_dirs) -> tuple[int, object]:
    """What a renderer in a worker is handed as its font folders, and the worker's pid."""
    import os
    return os.getpid(), font_dirs


@worker_task
def locale_seen(locale) -> tuple[int, object]:
    """What a renderer in a worker is handed as its locale, and the worker's pid."""
    import os
    return os.getpid(), locale


# -- the toy tools: an application's own (no document) -------------------------------------------


@tool("toy_draw", "Draw a page as an image.",
      {"page": integer("Page number, from 1.", minimum=1),
       "width": integer("Width in pixels.", minimum=16, maximum=2576, optional=True),
       "stall": integer("Test only: seconds the renderer stalls.", minimum=0, optional=True),
       "gate": string("Test only: the gate the renderer holds at.", optional=True)},
      group="toy_render", documents=())
def toy_draw(call, page, width=1280, stall=0, gate=None):
    image, w, h = call.run(render_page, DATA, page, width, stall, gate)
    call.image(image, w, h, label=f"page {page}")
    return Result(summary=f"Drew page {page}")


@tool("toy_note", "Keep a note on a page.",
      {"page": integer("Page number, from 1.", minimum=1),
       "text": string("The note.", max_length=200)},
      mutates=True, documents=())
def toy_note(call, page, text):
    return Result(summary=f"Noted {text!r}", changed=["note"])


@worker_task
def hold_the_gil(data: bytes, page: int, count: int) -> tuple[bytes, int, int]:
    """Hold the GIL for ``count`` additions: ``sum(range(...))`` runs in C with no bytecode in
    between, so no other thread of this process runs meanwhile."""
    _page(page)
    sum(range(count))
    return png(16, 9), 16, 9


@tool("toy_spin", "Test only: draw a page with a renderer that holds the GIL.",
      {"page": integer("Page number, from 1.", minimum=1),
       "count": integer("Additions the renderer makes.", minimum=0)},
      group="toy_render", documents=())
def toy_spin(call, page, count):
    image, w, h = call.run(hold_the_gil, DATA, page, count)
    call.image(image, w, h, label=f"page {page}")
    return Result(summary=f"Drew page {page}")


@tool("toy_pages", "Say how many pages the toy deck has.", {}, group="toy_read", documents=())
def toy_pages(call):
    return Result(summary=f"{PAGES} pages", data={"pages": PAGES})


TOOLS = [toy_pages, toy_draw, toy_note, toy_spin]

# ``boolean`` and ``array`` are re-exported for the tests that build tools of their own.
__all__ = ["TOOLS", "GROUPS", "DATA", "png", "render_page", "worker_pid", "boolean", "array"]


@worker_task
def raise_tool_error() -> None:
    raise ToolError("refused", "not this way", valid_options=["a", "b"])


# -- a daemonic parent (a Celery prefork worker's child, say) ----------------------------------


def render_in_a_daemonic_process(queue, fallback=True, stall: int = 0) -> None:
    """In a daemonic process, which may not start multiprocessing children: a toolbox
    draws a page, then (after a timeout, say) another.

    Puts ``(ok, error code or exception text, in_process, message, runner, then_ok)`` on
    ``queue``.  With ``fallback=False`` the pool behaves as it did before 0.12:
    ``Process.start`` fails."""
    from ooxml_edit.tools import Limits, Toolbox, WorkerPool

    try:
        limits = Limits(render_timeout=1.5)
        runner = WorkerPool(1, fallback=fallback)
        with Toolbox(TOOLS, limits=limits, runner=runner) as box:
            session = box.session(limits=limits)
            result = box.dispatch(session, "toy_draw", {"page": 1, "width": 32, "stall": stall})
            then = box.dispatch(session, "toy_draw", {"page": 2, "width": 32})
            queue.put((result.ok, None if result.ok else result.error.code,
                       runner.in_process, result.error.message if result.error else "",
                       runner.runner, then.ok))
    except BaseException as exc:  # noqa: BLE001 -- reported to the test
        queue.put((False, f"{type(exc).__name__}: {exc}", None, "", None, None))


def concurrency_in_a_daemonic_process(queue, workers: int, count: int) -> None:
    """In a daemonic process: one GIL-holding drawing alone, then two at once, then a note
    while one runs.  Puts ``{"runner", "pids", "one", "two", "edit", "ok"}`` (seconds) on
    ``queue``, or ``{"error": text}``."""
    import threading
    import time as clock

    from ooxml_edit.tools import Toolbox

    try:
        with Toolbox(TOOLS, workers=workers) as box:
            session = box.session()
            results: list = []

            def spin(page: int, record: dict | None = None) -> None:
                started = clock.perf_counter()
                results.append(box.dispatch(session, "toy_spin", {"page": page, "count": count}))
                if record is not None:
                    record["done"] = clock.perf_counter() - started

            def both() -> float:
                started = clock.perf_counter()
                threads = [threading.Thread(target=spin, args=(page,)) for page in (1, 2)]
                for thread in threads:
                    thread.start()
                for thread in threads:
                    thread.join()
                return clock.perf_counter() - started

            both()                                      # starts both workers
            started = clock.perf_counter()
            spin(1)
            one = clock.perf_counter() - started
            two = both()
            record: dict = {}
            render = threading.Thread(target=spin, args=(1, record))
            render.start()
            # The note is asked for once the drawing is under way.  Timed from when it is
            # asked for: where the drawing holds this process's GIL, even the sleep's return
            # waits for it.
            pause = min(0.2, one / 5)
            asked = clock.perf_counter() + pause
            clock.sleep(pause)
            edit = box.dispatch(session, "toy_note", {"page": 1, "text": "Edited"})
            edit_time = clock.perf_counter() - asked
            render.join()
            queue.put({"runner": getattr(box.pool, "runner", None), "pids": box.pool.pids(),
                       "one": one, "two": two, "edit": edit_time, "render": record["done"],
                       "ok": all(result.ok for result in results) and edit.ok})
    except BaseException as exc:  # noqa: BLE001 -- reported to the test
        queue.put({"error": f"{type(exc).__name__}: {exc}"})


def overlap_in_a_daemonic_process(queue, workers: int, gate: str) -> None:
    """In a daemonic process: two drawings held at ``gate`` (tests/gates.py) at once, and a
    note while they are held, noted ``edited``; then the gate opened.  Puts ``{"runner",
    "pids", "pid", "ran", "ok"}`` on ``queue`` (``ran``: the pid a task ran in), or
    ``{"error": text}``.  Drawings that cannot run side by side leave the second one out of
    the gate until the first's hold timed out: the order says so."""
    import threading

    import gates
    from ooxml_edit.tools import Toolbox

    try:
        held = gates.Gate(gate)
        with Toolbox(TOOLS, workers=workers) as box:
            session = box.session()
            results: list = []

            def render(page: int) -> None:
                results.append(box.dispatch(session, "toy_draw",
                                            {"page": page, "width": 32, "gate": gate}))

            threads = [threading.Thread(target=render, args=(page,)) for page in (1, 2)]
            for thread in threads:
                thread.start()
            try:
                held.wait_noted("render in")
                if workers:
                    ends = time.monotonic() + gates.TIMEOUT
                    while held.order().count("render in") < 2 and time.monotonic() < ends:
                        time.sleep(gates.POLL)
                edit = box.dispatch(session, "toy_note", {"page": 1, "text": "Edited"})
                held.note("edited")
            finally:
                held.open()
            for thread in threads:
                thread.join()
            ran = box.pool.run(worker_pid, timeout=60)
            queue.put({"runner": getattr(box.pool, "runner", None), "pids": box.pool.pids(),
                       "pid": os.getpid(), "ran": ran,
                       "ok": all(result.ok for result in results) and edit.ok})
    except BaseException as exc:  # noqa: BLE001 -- reported to the test
        queue.put({"error": f"{type(exc).__name__}: {exc}"})


# -- the subprocess worker's edge cases ---------------------------------------------------------


@worker_task
def noisy(text: str) -> str:
    """Print to stdout three ways, and read stdin: none of it may reach the protocol."""
    import os
    import sys
    print("noise from print", text)
    sys.stdout.flush()
    os.write(1, b"noise from fd 1\n")
    sys.__stdout__.write("noise from __stdout__\n")
    sys.__stdout__.flush()
    return f"{text}|{sys.stdin.read()!r}"


class Unpicklable(Exception):
    """An exception whose arguments do not round-trip: ``__init__`` wants two."""

    def __init__(self, a, b):
        super().__init__(f"{a} and {b}")


@worker_task
def raise_unpicklable() -> None:
    raise Unpicklable("one", "two")


@worker_task
def exit_hard() -> None:
    import os
    os._exit(3)


def not_registered() -> int:
    import os
    return os.getpid()


@worker_task
def slow_warm_up() -> None:
    """A warm-up that takes longer than the deadlines the tests give their tasks."""
    time.sleep(2.0)
    os.environ["OOXML_EDIT_TOYS_WARMED"] = "1"


#: The environment variable naming the gate (tests/gates.py) :func:`gated_warm_up` holds at.
WARM_GATE = "OOXML_EDIT_TOYS_WARM_GATE"


@worker_task
def gated_warm_up() -> None:
    """A warm-up held, as ``warm``, at the gate the environment names until it opens."""
    import gates
    gates.Gate(os.environ[WARM_GATE]).hold("warm")
    os.environ["OOXML_EDIT_TOYS_WARMED"] = "1"


@worker_task
def gated_value(gate: str, name: str, value: object) -> object:
    """``value``, once held at ``gate`` (tests/gates.py) as ``name`` until it opens."""
    import gates
    gates.Gate(gate).hold(name)
    return value


@worker_task
def warmed() -> str | None:
    return os.environ.get("OOXML_EDIT_TOYS_WARMED")


@worker_task
def sleep_then(seconds: float, value: object) -> object:
    time.sleep(seconds)
    return value


@worker_task
def failing_warm_up() -> None:
    raise RuntimeError("this warm-up fails")
