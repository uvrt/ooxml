"""The frozen streams' recorder as a pytest plugin (``pytest -p frozen_recorder``, with this folder
on ``PYTHONPATH``, ``FROZEN_STREAMS_OUT`` naming the package's staging folder and
``FROZEN_PACKAGE`` the package): every session a test of the frozen reference's suite makes is
recorded (frozen_streams.FreezingRecorder), each test file's into
``$FROZEN_STREAMS_OUT/tests/<file>@<worker>.jsonl``.  ``frozen_streams.py record`` runs a suite
with it; ``frozen_streams.py bless`` keeps what replays.

Installed when the plugin is imported, before the suite's conftest: the faces and the time zone
are pinned (frozen_streams.pin_slide_faces) for everything the suite renders and measures.
Each test's name and whether it made a tool call are written beside the streams
(``calls/<worker>.json``), so the tests the recorder cannot see -- those of the Python API alone
-- are counted.
"""

from __future__ import annotations

import json
import os
from pathlib import Path

import pytest

import frozen_streams
import host_goldens

OUT = Path(os.environ["FROZEN_STREAMS_OUT"])
PACKAGE = os.environ["FROZEN_PACKAGE"]
_current = {"test": ""}
RECORDER = frozen_streams.install(OUT, lambda: _current["test"])
_FILE_OF: dict[str, str] = {}
#: Each test run: its id and the number of cases it made with calls so far.
_TESTS: dict[str, int] = {}


def _calls() -> int:
    return sum(case.calls for case in RECORDER.cases)


@pytest.hookimpl(tryfirst=True)
def pytest_runtest_setup(item) -> None:
    _current["test"] = f"{Path(item.path).stem}::{item.name}"
    _FILE_OF[_current["test"]] = Path(item.path).stem
    _TESTS[_current["test"]] = -_calls()


@pytest.hookimpl(hookwrapper=True)
def pytest_runtest_call(item):  # noqa: ARG001 -- pytest's hook
    """A concurrent case's final state, once the test's calls have ended (its fixtures not yet
    torn down)."""
    yield
    RECORDER.settle()


@pytest.hookimpl(trylast=True)
def pytest_runtest_teardown(item) -> None:  # noqa: ARG001 -- pytest's hook
    _TESTS[_current["test"]] += _calls()


def pytest_sessionfinish(session) -> None:  # noqa: ARG001 -- pytest's hook
    RECORDER.uninstall()
    worker = os.environ.get("PYTEST_XDIST_WORKER", "main")

    def stream(case) -> str:
        return "tests/" + _FILE_OF.get(case.test, case.test.split("::")[0] or "_import")

    found, skipped = RECORDER.finished(frozen_streams.source(PACKAGE), stream)
    for name, lines in found.items():
        host_goldens.write_stream(OUT / f"{name}@{worker}.jsonl", lines)
    host_goldens.write_skipped(OUT, f"tests@{worker}", skipped)
    (OUT / "calls").mkdir(parents=True, exist_ok=True)
    (OUT / "calls" / f"{worker}.json").write_text(json.dumps(_TESTS, indent=1, sort_keys=True), encoding="utf-8")
