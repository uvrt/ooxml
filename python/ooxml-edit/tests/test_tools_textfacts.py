"""Text facts: ``{{d:by_topic/door/mean}}`` in a text argument is written as the value, in the
session's locale, and reported with its sources; the fact helpers keep what an edit leaves
true.

The toys: ``toy_say`` keeps the texts it is given (``items[].text`` and rows of cells,
``rows[]``) and returns what ``call.facts`` said; a grid whose tables resolve ``t:<name>``
and ``t:<name>/<key>`` (one row) with a source per cell.  Every figure is made up.
"""

from __future__ import annotations

import dataclasses

import pytest
from ooxml_common.locales import Locale

from ooxml_edit import provenance
from ooxml_edit.tools import (shared, string, tool)
from ooxml_edit.tools import textfacts


NL_BE = dataclasses.replace(Locale(), decimal_separator=",", thousands_separator=".",
                            date_order="dmy", language="nl-BE", list_separator=";")


# -- writing values ------------------------------------------------------------------------------


def test_rounding_is_half_away_from_zero_on_the_decimal_shown():
    assert textfacts.number_text(2.675, "0.00") == "2.68"
    assert textfacts.number_text(-2.5, "0") == "-3"
    assert textfacts.number_text(-0.04, "0.0") == "0.0"
    assert textfacts.number_text(0.125, "0%") == "13%"
    assert textfacts.number_text(1234.5, "#,##0", NL_BE) == "1.235"


# -- what is no reference ------------------------------------------------------------------------


# -- refusals ------------------------------------------------------------------------------------


# -- the fact helpers ----------------------------------------------------------------------------


def _fact(p, at, text):
    return {"source": "d:x/a/b", "text": text, "p": p, "at": at}


def test_place_and_offset_go_both_ways():
    text = "Title\nAverage 2,2 across\n41"
    assert provenance.place(text, 14) == (1, 8)
    assert provenance.offset(text, 1, 8) == 14
    assert provenance.offset(text, 3, 0) is None
    assert provenance.offset(text, 0, True) is None


def test_facts_found_keeps_only_the_ones_still_where_they_say():
    text = "Average 2,2 across 41"
    facts = [_fact(0, 8, "2,2"), _fact(0, 19, "41"), _fact(0, 8, "9,9"), "junk"]
    assert provenance.facts_found(facts, text) == facts[:2]


def test_an_edit_keeps_untouched_facts_moved_and_drops_touched_or_bordering_ones():
    old = "Average 2,2 across 41 items"
    facts = [_fact(0, 8, "2,2"), _fact(0, 19, "41")]
    new = "Mean 2,2 across 41 items"
    assert provenance.facts_after_edit(facts, old, new) == [_fact(0, 5, "2,2"),
                                                            _fact(0, 16, "41")]
    assert provenance.facts_after_edit(facts, old, "Average 2,2 across 42 items") == [
        _fact(0, 8, "2,2")]
    assert provenance.facts_after_edit(facts, old, "Average 12,2 across 41 items") == [
        _fact(0, 20, "41")]
    assert provenance.facts_after_edit(facts, old, "New\n" + old) == [
        _fact(1, 8, "2,2"), _fact(1, 19, "41")]
    assert provenance.facts_after_edit(facts, old, old) == facts


def test_the_tool_declaration_is_checked():
    with pytest.raises(Exception, match="facts names 'nope'"):
        tool("bad_tool", "x", {"doc": string("d")}, facts=("nope",))(lambda call, doc: None)
    assert shared.definition("replace_text").facts == ("replace",)


# -- a suffix that is no number format (round 6, R5) ----------------------------------------------


# -- date patterns (round 6, R9) -----------------------------------------------------------------


def test_a_date_suffix_is_read_only_after_the_sources_prefix():
    assert textfacts.date_suffix("d:x/#1/when:dd/mm/yyyy") == ("d:x/#1/when", "dd/mm/yyyy")
    assert textfacts.date_suffix("d2/t:c/N-1/when:d mmmm") == ("d2/t:c/N-1/when", "d mmmm")
    assert textfacts.date_suffix("d:dmy") is None                    # a dataset's name
    assert textfacts.date_suffix("d:x/#1/avg:0.0") is None           # a number format
    assert textfacts.date_suffix("d:x/'a:dd'/v") is None             # a quoted key
    assert textfacts.date_suffix("d:x/#1/avg:total") is None
    assert textfacts.strip_format("d:x/#1/when:d mmmm yyyy") == "d:x/#1/when"
    assert textfacts.split("d:x/#1/when:dd/mm/yyyy") == (
        "d:x", [("#1", False), ("when", False)], "dd/mm/yyyy")


