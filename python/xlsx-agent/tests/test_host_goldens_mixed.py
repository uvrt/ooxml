"""The host goldens' mixed streams (crates/ooxml-oracle/host/mixed): a workbook beside a Word
document -- datasets, sources and facts across them -- replayed through the Toolbox's facade, both on
the Rust host (Phase 4 S3), with no unlisted difference, and no stale one: an entry of
host/known-differences.toml naming a mixed stream must still admit a difference.  The oracle's own
tests replay the docx streams; these need xlsx-agent, which only this suite installs
(crates/ooxml-oracle/python/host_goldens.py)."""

from __future__ import annotations

import functools
import sys
from pathlib import Path

import pytest

pytest.importorskip("docx_agent.tools")

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "crates" / "ooxml-oracle" / "python"))

import host_goldens  # noqa: E402

STREAMS = {name: path for name, path in host_goldens.streams().items() if name.startswith("mixed/")}
CASES = [(name, case, events) for name, path in STREAMS.items()
         for case, events in host_goldens.cases_of(host_goldens.read_stream(path)).items()]


def test_there_are_mixed_streams() -> None:
    assert CASES


@functools.cache
def _replayed(stream: str, case: str) -> tuple[list[dict], frozenset[int]]:
    """A case's differences no known entry admits, and the entries it used (each case replayed
    once, for both tests)."""
    events = next(e for n, c, e in CASES if (n, c) == (stream, case))
    found = host_goldens.differences(host_goldens.expected_of(events), host_goldens.replay_case(events))
    left, used = host_goldens.unlisted(stream, case, found, host_goldens.known_entries())
    return left, frozenset(used)


@pytest.mark.parametrize("stream,case", [(n, c) for n, c, _e in CASES], ids=[f"{n}::{c}" for n, c, _e in CASES])
def test_a_mixed_case_replays_with_no_unlisted_difference(stream: str, case: str) -> None:
    left, _used = _replayed(stream, case)
    assert left == [], left[:3]


def test_every_known_difference_of_a_mixed_stream_still_admits_one() -> None:
    """A stale admission -- an entry whose call now answers as recorded -- would hide that call's
    next difference: each entry naming a mixed stream (by its ``stream``) admits a difference of
    some mixed case, or goes."""
    entries = host_goldens.known_entries()
    used = set().union(*(_replayed(n, c)[1] for n, c, _e in CASES))
    ours = [i for i, entry in enumerate(entries) if entry.get("stream", "").startswith("mixed/")]
    stale = [entries[i] for i in ours if i not in used]
    assert stale == [], [{k: e.get(k) for k in ("stream", "case", "case_glob", "tool", "at")} for e in stale[:5]]
