"""Datasets (``d:<id>``): defined by one call, named by later ones on any document, kept
past ``close_document``, and marked stale -- never refreshed -- when their source changes."""

from __future__ import annotations

import datetime as dt
import pickle
from collections.abc import Mapping

import pytest

from ooxml_edit.tools import (DATASET_PREFIX, Dataset, DatasetEntry, ToolError, dataset_id, shared)


# -- toy producers and consumers -----------------------------------------------------------------


# -- the value type ------------------------------------------------------------------------------


def test_a_dataset_is_columns_rows_and_opaque_sources():
    data = Dataset(["k", "v"], [{"k": "a", "v": 1}, ("b", 2)], sources=[["x!1", "y"], [(), ("z",)]],
                   keys=1)
    assert data.columns == ("k", "v") and data.rows == (("a", 1), ("b", 2))
    assert data.sources == ((("x!1",), ("y",)), ((), ("z",)))
    assert data.cells == 4 and data.column("v") == (1, 2)
    assert data.records() == [{"k": "a", "v": 1}, {"k": "b", "v": 2}]
    assert pickle.loads(pickle.dumps(data)) == data      # it may go to a worker process
    with pytest.raises(ToolError) as caught:
        data.column("w")
    assert caught.value.code == "not_found" and caught.value.valid_options == ["k", "v"]


@pytest.mark.parametrize("kwargs", [
    {"columns": [], "rows": []},
    {"columns": ["a", "a"], "rows": []},
    {"columns": ["a"], "rows": [(1, 2)]},
    {"columns": ["a"], "rows": [{"b": 1}]},
    {"columns": ["a"], "rows": [(1,)], "sources": [[("s",)], [("t",)]]},
    {"columns": ["a"], "rows": [(1,)], "sources": [[(1,)]]},
    {"columns": ["a"], "rows": [], "keys": 2},
    {"columns": ["a"], "rows": [], "types": ("x", "y")},
])
def test_a_malformed_dataset_is_refused(kwargs):
    with pytest.raises(ValueError):
        Dataset(**kwargs)


def test_a_dataset_counts_the_formula_caches_its_values_came_from():
    data = Dataset(["k"], [(1,)], cache={"external": 1, "invalidated": 0,
                                         "cached_unverified": 2})
    assert data.cache == {"cached_unverified": 2, "external": 1}    # in order, zeros dropped
    assert not data.invalidated and Dataset(["k"], [(1,)], cache={}).cache is None
    assert Dataset(["k"], [(1,)], cache={"invalidated": 1}).invalidated
    assert data == Dataset(["k"], [(1,)])                 # not compared, as detail is not
    assert data.row_slice(1).cache == data.cache
    for bad in ({"fresh": 1}, {"absent": -1}, {"absent": True}, {"absent": 1.5}, [1]):
        with pytest.raises(ValueError):
            Dataset(["k"], [(1,)], cache=bad)


def test_a_dataset_keeps_the_markdown_of_its_rich_text_values():
    """Round 48: a text value whose source holds more than its characters (a cell's bold
    runs, its list lines) carries its Markdown beside it, by (row, column) from 0; a slice
    keeps its rows' own, renumbered; it is not compared and pickles (sent to workers)."""
    rows = [("a", "Plain"), ("b", "• one\n    • two"), ("c", "Bold note")]
    data = Dataset(["k", "body"], rows, keys=1,
                   markdown={(1, 1): "- one\n  - two", (2, 1): "**Bold** note"})
    assert data.markdown_at(1, 1) == "- one\n  - two" and data.markdown_at(0, 1) is None
    assert data.rows[1][1] == "• one\n    • two"            # the value itself is unchanged
    assert data == Dataset(["k", "body"], rows, keys=1)        # not compared
    assert data.row_slice(2).markdown == {(0, 1): "- one\n  - two", (1, 1): "**Bold** note"}
    assert data.row_slice(1, 1).markdown is None and data.row_slice(1, 1).markdown_at(0, 1) is None
    assert pickle.loads(pickle.dumps(data)).markdown == data.markdown
    assert Dataset(["k"], [(1,)], markdown={}).markdown is None
    for bad in ([1], {(3, 0): "x"}, {(0, 2): "x"}, {(0,): "x"}, {(0, 0): 1}, {(True, 0): "x"}):
        with pytest.raises(ValueError):
            Dataset(["k", "v"], [(1, 2)], markdown=bad)


class _Lazy(Mapping):
    """A producer's markdown worked out when asked for: counts what it worked out."""

    def __init__(self, places):
        self.places, self.asked = places, []

    def __getitem__(self, place):
        if place not in self.places:
            raise KeyError(place)
        self.asked.append(place)
        return self.places[place]

    def __iter__(self):
        return iter(self.places)

    def __len__(self):
        return len(self.places)

    def __contains__(self, place):
        return place in self.places

    def __reduce__(self):            # pickled as what it works out to
        return dict, ({k: v for k, v in self.places.items() if v is not None},)


def test_a_dataset_keeps_a_lazy_markdown_and_asks_it_only_for_what_is_read():
    """Round 48: a producer may give a mapping that works each value out when asked; the
    dataset keeps it as given, asks only for what is read (a value that turns out to be
    its text is ``None``), and a slice is a view of it."""
    rows = [("a", "x"), ("b", "• one"), ("c", "y"), ("d", "• two")]
    lazy = _Lazy({(1, 1): "- one", (2, 1): None, (3, 1): "- two"})
    data = Dataset(["k", "body"], rows, markdown=lazy)
    assert data.markdown is lazy and lazy.asked == []
    assert data.markdown_at(1, 1) == "- one" and data.markdown_at(2, 1) is None
    assert data.markdown_at(0, 1) is None and lazy.asked == [(1, 1), (2, 1)]
    part = data.row_slice(3, 4)
    assert sorted(part.markdown) == [(0, 1), (1, 1)] and lazy.asked == [(1, 1), (2, 1)]
    assert (1, 1) in part.markdown and (1, 0) not in part.markdown and (2, 1) not in part.markdown
    assert lazy.asked == [(1, 1), (2, 1)]                   # 'in' worked nothing out
    assert part.markdown_at(1, 1) == "- two" and part.markdown_at(0, 1) is None
    assert data.row_slice(1, 1).markdown is None
    again = pickle.loads(pickle.dumps(data))
    assert again.markdown == {(1, 1): "- one", (3, 1): "- two"}
    with pytest.raises(ValueError):
        Dataset(["k"], [(1,)], markdown=_Lazy({(1, 0): "x"}))


def test_an_address_names_its_id_and_the_rest_is_the_formats():
    assert dataset_id("d:by_region") == "by_region"
    assert dataset_id("d:by_region[total]") == "by_region"
    assert dataset_id("d:by_region/North/total") == "by_region"
    assert dataset_id("d1") is None and dataset_id("t:Products") is None


def test_no_shared_definition_takes_a_dataset_yet():
    """O2 adds the store, not consumers: every deck and document definition is unchanged."""
    assert all(not spec.datasets for spec in shared.SPECS.values())


# -- defining and naming -------------------------------------------------------------------------


# -- stale, never refreshed ----------------------------------------------------------------------


# -- batches -------------------------------------------------------------------------------------


# -- limits --------------------------------------------------------------------------------------


# -- concurrency ---------------------------------------------------------------------------------


def test_a_dataset_entry_names_its_address():
    entry = DatasetEntry("x", Dataset(["a"], [(1,)]))
    assert entry.address == DATASET_PREFIX + "x" and not entry.stale and not entry.closed


# -- from_records ----------------------------------------------------------------------------------


def test_from_records_reads_mappings_by_name_in_the_order_first_met():
    data = Dataset.from_records([{"region": "North", "opened": dt.date(2026, 3, 1)},
                                 {"opened": "2026-04-15", "total": 0.13}],
                                types={"opened": "date"})
    assert data.columns == ("region", "opened", "total")
    assert data.rows == (("North", dt.date(2026, 3, 1), None), (None, "2026-04-15", 0.13))
    assert data.types == (None, "date", None) and data.sources is None and data.keys == 0


def test_from_records_takes_columns_and_a_label_per_column():
    data = Dataset.from_records([("North", 3), ("South", 5)], ("text", "number"),
                                columns=("region", "units"), keys=1)
    assert data.rows == (("North", 3), ("South", 5)) and data.keys == 1
    assert data.types == ("text", "number")
    picked = Dataset.from_records([{"a": 1, "b": 2, "c": 3}], columns=["c", "a"])
    assert picked.columns == ("c", "a") and picked.rows == ((3, 1),)


@pytest.mark.parametrize("rows, options, words", [
    ([("North", 3)], {}, "need columns"),
    ([{"a": 1}], {"columns": ["a", "b"]}, "no record has 'b'"),
    ([{"a": 1}], {"types": {"b": "date"}}, "'b', which is no column"),
    ([{"a": 1}], {"types": {"a": "Date"}}, "'Date' is not a type label"),
    ([{"a": 1}], {"types": ("date", "text")}, "2 type labels for 1 columns"),
    ([{"a": 1}], {"types": "date"}, "types is a mapping"),
    ([("North",)], {"columns": ["a", "b"]}, "1 values for 2 columns"),
    ([], {}, "give columns"),
])
def test_from_records_refuses_what_it_cannot_read(rows, options, words):
    with pytest.raises(ValueError, match=words):
        Dataset.from_records(rows, **options)


def test_the_type_labels():
    from ooxml_edit.tools import TYPE_LABELS
    assert TYPE_LABELS == ("number", "percent", "date", "time", "datetime", "text", "bool",
                           "error")
    data = Dataset.from_records([{"when": dt.datetime(2026, 3, 1, 14, 5)}])
    assert pickle.loads(pickle.dumps(data)) == data


# -- several sources (round 25: a join) ----------------------------------------------------------


