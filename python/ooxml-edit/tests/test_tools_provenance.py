"""Provenance records: the record format, the holders a call notes, and ``edit_chart``'s
definition.  Every figure is made up.
"""

from __future__ import annotations

import pytest

from ooxml_edit import provenance
from ooxml_edit.tools import shared, strict_problems

PLACED = {"source": "d2/t:sales", "doc": "d2", "version": 3,
          "categories": {"column": "quarter", "rows": "1-4", "sources": ["G!A2:A5"]},
          "series": [{"name": "north", "column": "north", "rows": "1-4",
                      "sources": ["G!B2:B5"]}]}


# -- the record format ---------------------------------------------------------------------------


def test_a_record_is_the_placement_without_what_only_the_session_knows():
    found = provenance.record(PLACED, document="made-up-budget.ods")
    assert found == {"v": 1, "source": "t:sales", "document": "made-up-budget.ods",
                     "version": 3, "categories": PLACED["categories"],
                     "series": PLACED["series"]}
    assert list(found)[:3] == ["v", "source", "document"]


def test_a_record_leaves_out_none_and_keeps_a_dataset_source_as_it_is():
    found = provenance.record({"source": "d:by_region", "doc": None, "version": None,
                               "stale": True, "header_row": None, "first_row": 0,
                               "columns": [{"col": 0, "column": "k", "rows": "1"}]})
    assert found == {"v": 1, "source": "d:by_region", "stale": True, "first_row": 0,
                     "columns": [{"col": 0, "column": "k", "rows": "1"}]}


def test_dumps_is_compact_and_loads_reads_it_back():
    found = provenance.record(PLACED, document="begroting — made-up.ods")
    text = provenance.dumps(found)
    assert " " not in text.replace("made-up", "").replace("begroting — ", "")
    assert text.startswith('{"v":1,"source":"t:sales","document":"begroting — made-up.ods"')
    assert provenance.loads(text) == found
    assert provenance.loads(text.encode()) == found


@pytest.mark.parametrize("text", ["", "not json", "[1]", '{"source":"t:a"}', '{"v":0}',
                                  '{"v":"1"}', '{"v":true}', '{"v":1.5}'])
def test_loads_refuses_what_is_not_a_record(text):
    with pytest.raises(provenance.RecordError):
        provenance.loads(text)


def test_a_later_version_is_read_as_it_is():
    assert provenance.loads('{"v":2,"x":1}') == {"v": 2, "x": 1}


def test_a_placement_names_its_source():
    with pytest.raises(provenance.RecordError):
        provenance.record({"doc": "d2"})


# -- holders -------------------------------------------------------------------------------------


def _holder(key, kept):
    return provenance.Holder(key, store=lambda found: kept.__setitem__(key, found),
                             read=lambda: kept.get(key))


def test_watch_collects_each_holder_once_and_note_outside_does_nothing():
    kept: dict = {}
    provenance.note(_holder("a", kept))  # nobody watching
    with provenance.watch() as used:
        provenance.note(_holder("a", kept))
        provenance.note(_holder("b", kept))
        provenance.note(_holder("a", kept))
    assert [holder.key for holder in used] == ["a", "b"]


def test_an_inner_watch_collects_for_itself_and_for_the_outer_one():
    kept: dict = {}
    with provenance.watch() as outer:
        provenance.note(_holder("a", kept))
        with provenance.watch() as inner:
            provenance.note(_holder("b", kept))
    assert [h.key for h in inner] == ["b"]
    assert [h.key for h in outer] == ["a", "b"]


# -- definitions ---------------------------------------------------------------------------------


def test_edit_chart_definition_is_unchanged_by_reading_the_record():
    chart = shared.definition("edit_chart")
    assert "provenance" not in str(chart.schema).lower()
    assert strict_problems([chart]) == []
