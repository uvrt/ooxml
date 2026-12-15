"""Numbers in text no value holds: ``check``'s ``include: ["numbers"]`` (round 36).

The toys: a board (kind ``pptx``) whose slides hold texts and give them to a check of
numbers (``number_texts``), each with the spans written by reference; a grid (kind
``xlsx``) whose tables resolve ``t:<name>`` and ``t:<name>/<key>`` and are listed as values
(``value_sources``), each column with a number format.  Every figure is made up.
"""

from __future__ import annotations

import dataclasses
from decimal import Decimal

import pytest
from ooxml_common.locales import Locale

from ooxml_edit.tools import (Dataset, Result, shared)
from ooxml_edit.tools import numbers
from ooxml_edit.tools.numbers import NumberRules, find_numbers, shown

NL_BE = dataclasses.replace(Locale(), decimal_separator=",", thousands_separator=".",
                            date_order="dmy", language="nl-BE", list_separator=";")
EN = Locale()


# -- the toys ------------------------------------------------------------------------------------


CHECKED: list[dict] = []


@shared.handler("check", kind="pptx")
def board_check(call, doc, slides=None, pages=None, include=None, boxes=False, spacing=None,
                contrast=None):
    CHECKED.append({"include": include, "slides": slides})
    if include and "design" in include:
        # A kind's result that says where its time went (docx-agent's check, round 47).
        return Result(summary="0 fit fact(s)", data={"slides": slides or "all", "timing": {"facts": 0.5}})
    return Result(summary="0 fit fact(s)", data={"slides": slides or "all", "overflows": []})


# -- reading numbers -----------------------------------------------------------------------------


def _read(text, locale=EN, **rules):
    found, aside = find_numbers(text, locale, NumberRules(**rules))
    return [(f.text, f.value, f.decimals, f.percent, f.negative) for f in found], aside


def test_decimals_and_percentages_are_read_in_the_locale():
    found, aside = _read("Gemiddeld 2,7/5 voor 1.234,5 klanten (85 %), daling van −2,5.", NL_BE)
    assert found == [("2,7", Decimal("2.7"), 1, None, False),
                     ("1.234,5", Decimal("1234.5"), 1, None, False),
                     ("85 %", Decimal("85"), 0, 100, False),
                     ("−2,5", Decimal("2.5"), 1, None, True)]
    assert aside == {"whole": 1}                       # the /5
    found, _ = _read("Rated 2.7/5 by 1,234.5 users; 85% said yes; 0.5‰ left")
    assert [f[0] for f in found] == ["2.7", "1,234.5", "85%", "0.5‰"]
    assert found[3][3] == 1000


def test_a_space_groups_thousands_only_where_the_locale_does():
    assert [f[0] for f in _read("123.4 567.8 and 12.5")[0]] == ["123.4", "567.8", "12.5"]
    fr = dataclasses.replace(Locale(), decimal_separator=",", thousands_separator="\u202f",
                             language="fr-FR", date_order="dmy", list_separator=";")
    assert _read("soit 1\u202f234,5 et 2,5", fr)[0] == [
        ("1\u202f234,5", Decimal("1234.5"), 1, None, False), ("2,5", Decimal("2.5"), 1, None, False)]


def test_the_other_conventions_decimal_is_read_as_a_reader_would():
    found, aside = _read("Prijs 2.7 euro voor 2.500 stuks", NL_BE)
    assert found == [("2.7", Decimal("2.7"), 1, None, False)]
    assert aside == {"whole": 1}                       # 2.500 is two thousand five hundred
    found, _ = _read("rated 2,7 here")
    assert found == [("2,7", Decimal("2.7"), 1, None, False)]


def test_a_range_is_two_numbers_and_a_sign_only_before_a_number():
    found, _ = _read("between 2.5-3.5 days, down -1.25")
    assert found == [("2.5", Decimal("2.5"), 1, None, False),
                     ("3.5", Decimal("3.5"), 1, None, False),
                     ("-1.25", Decimal("1.25"), 2, None, True)]


def test_dates_times_years_list_numbers_and_ids_are_left_aside():
    _, aside = _read("On 12/03/2026, 2026-03-12 and 12.03.2026 at 14:05 (or 14.30 uur), "
                     "3 March, in 2024: Q3, CO2, 2.1.3", whole_numbers=True)
    assert aside == {"dates": 12, "years": 1}
    found, aside = _read("1. First 2.5\n2.3 Results were 4.25\n(4) last")
    assert [f[0] for f in found] == ["2.5", "4.25"]
    assert aside == {"list numbers": 3}
    found, aside = _read("v2.1 build, 3D view at #4.5, 2nd and 1.5x")
    assert found == [] and aside == {"ids": 3}          # 3D, 2nd, 1.5x


def test_a_number_named_by_the_word_before_it_is_an_id():
    found, aside = _read("see section 4.2, page 12.5 and version 2.1; hoofdstuk 3.4 holds 4.25")
    assert [f[0] for f in found] == ["4.25"]
    assert aside == {"ids": 4}


# Round 49 (R93): an identifier's digits are text.


def test_an_identifiers_digits_are_text_not_a_number():
    found, aside = _read("K7-12.3, DOC-004.2 and ab-cd-3.4 hold M.4-2.7, x-1.5 and Lv2-0.8 "
                         "(NET\u201112.5, SEC\u20109.75)", whole_numbers=True)
    assert found == [] and aside == {"ids": 8}
    found, aside = _read("Tickets PR-77 and BX-40 closed", whole_numbers=True)
    assert found == [] and aside == {"ids": 2}


def test_numbers_beside_an_identifier_are_still_read():
    found, aside = _read("K7-12.3 rose to 12.5 % from 9.8 %; RQ-3.5 is 3.4 against 3.9")
    assert [f[0] for f in found] == ["12.5 %", "9.8 %", "3.4", "3.9"]
    assert aside == {"ids": 2}


def test_a_hyphen_between_numbers_is_still_a_range_and_a_word_after_keeps_a_number():
    found, aside = _read("between 2-3.5 and 3.4-3.9, a 12.5-hour shift, a 1.5-fold rise, "
                         "-2.5 % and v2 with 3 items", whole_numbers=True)
    assert [f[0] for f in found] == ["2", "3.5", "3.4", "3.9", "12.5", "1.5", "-2.5 %", "3"]
    assert aside == {}                                 # v2: a letter's digits, never read


def test_an_identifiers_digits_are_text_with_a_decimal_comma_too():
    found, aside = _read("Le point K7-12.3 obtient 2,7 sur 5 ; x-1.5 baisse de -2,5 %", NL_BE)
    assert [f[0] for f in found] == ["2,7", "-2,5 %"]
    assert aside == {"ids": 2, "whole": 1}


def test_a_scores_scale_is_left_aside_with_whole_numbers_on():
    found, aside = _read("rated 2,7/5 and 3,8 op 5, kost van 12.500", NL_BE, whole_numbers=True)
    assert [f[0] for f in found] == ["2,7", "3,8", "12.500"]
    assert aside == {"scales": 2}


def test_a_scale_word_comes_with_its_number():
    found, _ = _read("revenue 2.5m and 1,2 mln", NL_BE)
    assert [(f[0], f[1]) for f in found] == [("2.5m", Decimal("2.5")), ("1,2 mln", Decimal("1.2"))]


def test_whole_numbers_only_when_the_application_asks():
    assert _read("41 items, 85%")[0] == [("85%", Decimal("85"), 0, 100, False)]
    assert [f[0] for f in _read("41 items, 85%", whole_numbers=True)[0]] == ["41", "85%"]


def test_the_ignore_list_takes_numbers_and_phrases():
    found, aside = _read("ISO 9001.2 and WCAG 2.1, 4.5 and 4.25",
                         ignore=("iso 9001.2", "WCAG 2.1", 4.5))
    assert [f[0] for f in found] == ["4.25"]
    assert aside == {"ignored": 3}


def test_written_spans_are_left_out():
    text = "Average 2.66 across 3.5 items"
    found, _ = find_numbers(text, EN, NumberRules(), written=[(8, 12)])
    assert [f.text for f in found] == ["3.5"]


def test_a_number_format_says_its_shown_rounding():
    assert shown("0.0") == (1, False, 1)
    assert shown("0.00%") == (2, True, 1)
    assert shown("#,##0") == (0, False, 1)
    assert shown('0.0,,"m"') == (1, False, 1_000_000)
    assert shown("[Red]0.0;-0.0") == (1, False, 1)
    assert shown("#,##0.00_);(#,##0.00)") == (2, False, 1)
    for code in ("General", "@", "0.00E+00", "d/m/yyyy", None, ""):
        assert shown(code) is None


# -- matching ------------------------------------------------------------------------------------


def _index(rows, types=None, formats=None):
    columns = tuple(f"c{i}" for i in range(len(rows[0])))
    return numbers.Index([numbers.Source("d:x", "d:x", Dataset(columns, rows, types=types,
                                                                formats=formats))])


def _matches(index, text, locale=EN):
    found, _ = find_numbers(text, locale, NumberRules(whole_numbers=True))
    return [sorted(index.values[i].number for i, _ in index.matches(number))
            for number in found]


def test_a_number_matches_every_value_that_rounds_to_it():
    index = _index([("a", 2.66), ("b", 2.75), ("c", 2.751), ("d", 2.64)])
    assert _matches(index, "2,7", NL_BE) == [[2.66, 2.75]]
    assert _matches(index, "2.66 and 2.6") == [[2.66], [2.64]]


def test_a_value_shown_rounded_matches_as_shown():
    index = _index([("a", 2.649)], formats=(None, "0.00"))
    assert _matches(index, "2.7") == [[2.649]]          # shown as 2.65, rounded again
    assert _matches(index, "2.6") == [[2.649]]          # rounded from the value itself


def test_percentages_match_fractions_and_points():
    index = _index([("a", 0.853, 85.3), ("b", 0.12, 3)], types=(None, "percent", None))
    assert _matches(index, "85%") == [[0.853, 85.3]]
    assert _matches(index, "85.3 %") == [[0.853, 85.3]]
    assert _matches(index, "12.0 %") == [[0.12]]


def test_a_percentage_matches_only_when_written_as_one():
    index = _index([("a", 0.27, 0.27), ("b", 0.31, 0.31), ("c", 0.3, 30.0)],
                   types=(None, "percent", None))
    # written as a percentage: the percentage's fraction, and plain points or fractions
    assert _matches(index, "30 %") == [[0.3, 30.0]]
    assert _matches(index, "27 procent", NL_BE) == [[0.27, 0.27]]
    assert _matches(index, "300‰") == [[0.3]]
    # bare: plain values only, never a percentage's fraction nor it times 100
    assert _matches(index, "0,3 gemiddeld", NL_BE) == [[0.27, 0.31]]
    assert _matches(index, "0.30 and 30.0 and 27.0") == [[], [30.0], []]


def test_a_percent_format_marks_a_percentage_too():
    index = _index([("a", 0.31, 0.31)], formats=(None, "0%", None))
    assert _matches(index, "0.31 and 31%") == [[0.31], [0.31, 0.31]]


def test_a_bare_number_is_unverified_against_a_percentage_and_its_nearest_are_plain():
    index = _index([("a", 0.27, 2.5)], types=(None, "percent", None))
    found, _ = find_numbers("0.3", EN, NumberRules(whole_numbers=True))
    assert index.matches(found[0]) == []
    assert [index.values[i].number for i, _, _ in index.nearest(found[0])] == [2.5]


def test_a_written_sign_must_agree():
    index = _index([("a", -1.25), ("b", 1.3)])
    assert _matches(index, "-1.25 and 1.25 and -1.30") == [[-1.25], [-1.25], []]


def test_a_scaled_number_matches_the_value_as_it_is_and_scaled():
    index = _index([("a", 2_500_000.0), ("b", 2.5)])
    assert _matches(index, "2.5m") == [[2.5, 2_500_000.0]]


# -- the check -----------------------------------------------------------------------------------


def test_decks_and_documents_are_offered_numbers():
    sent = shared.SPECS["check"].make({"pptx": board_check.handlers["pptx"]}).canonical
    assert "numbers" in sent["properties"]["include"]["items"]["enum"]
    word = shared.SPECS["check"].make({"docx": lambda call, **a: None}).canonical
    assert "numbers" in word["properties"]["include"]["items"]["enum"]


def test_a_datasets_formats_are_checked_and_kept_by_a_slice():
    found = Dataset(("a", "b"), [("x", 1.5), ("y", 2.5)], formats=(None, "0.0"))
    assert found.row_slice(2).formats == (None, "0.0")
    with pytest.raises(ValueError):
        Dataset(("a", "b"), [("x", 1.5)], formats=("0.0",))


