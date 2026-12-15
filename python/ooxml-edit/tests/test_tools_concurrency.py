"""The order of document ids (the calls on documents run on the Rust host: the agents' suites
hold their concurrency)."""

from __future__ import annotations

from ooxml_edit.tools import doc_order


def test_locks_are_taken_in_numeric_order():
    assert sorted(["d10", "d2", "d1"], key=doc_order) == ["d1", "d2", "d10"]
