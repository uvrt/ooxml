"""Sources (O3): ``edit_chart`` takes its categories and series from a dataset (``d:<id>``) or
from a table of another open document (``t:<name>``) by column name, and reports where every
placed value came from.

The toys: a chart handler for the toy deck kind that keeps charts in a dict and records the
literal arguments it was given, and a toy grid format whose documents are named tables of
cells, resolving ``t:<name>`` to rows with a source per cell (``G!B2``) and merging runs of
cells in one column into ranges (``G!B2:B4``).
"""

from __future__ import annotations

import dataclasses
import datetime as dt

import pytest
from ooxml_common.locales import Locale

from ooxml_edit.tools import (Dataset, shared, strict_problems)
from ooxml_edit.tools.datasets import row_range
from ooxml_edit.tools.sources import first_rows, label, merged, moment_of, runs



# -- the toy grid: tables of cells ---------------------------------------------------------------


def _column_letter(index: int) -> str:
    return chr(ord("A") + index)


def _merge(addresses):
    """Runs of cells in one column, rows in a row, as ranges: G!B2, G!B3 -> G!B2:B3."""
    out: list[list] = []
    for address in addresses:
        sheet, cell = address.split("!")
        column, row = cell[0], int(cell[1:])
        last = out[-1] if out else None
        if last and last[0] == sheet and last[1] == column and last[3] == row - 1:
            last[3] = row
        else:
            out.append([sheet, column, row, row])
    return [f"{s}!{c}{a}" if a == b else f"{s}!{c}{a}:{c}{b}" for s, c, a, b in out]


SALES = (("region", "units", "note", "year"),
         [("North", 3, "ok", 2024), ("South", 5, "late", 2025), ("East", 2.5, "", 2026)])


def ok(result):
    assert result.ok, result.to_json()
    return result


# -- the definition ------------------------------------------------------------------------------


def test_edit_chart_declares_from_and_columns():
    chart = shared.definition("edit_chart")
    properties = chart.schema["properties"]
    assert properties["from"]["type"] == "string"
    assert properties["columns"] == {"type": "array", "description": properties["columns"][
        "description"], "items": {"type": "string"}}
    assert "from" not in chart.schema.get("required", [])
    assert tuple(chart.sources) == ("from",) and not chart.datasets
    assert strict_problems([chart]) == []


# -- add -----------------------------------------------------------------------------------------


@pytest.mark.parametrize("address, found", [
    ("d:x/#9:#16", ("x", 9, 16)), ("d:x/#16:#9", ("x", 9, 16)), ("d:x/#9:", ("x", 9, None)),
    ("d:x/#9", ("x", 9, 9)), ("d:x", None), ("d:x[a]", None), ("d:x/#0:#2", None),
    ("d:x/#2:3", None), ("d:x/North", None), ("d:x/#2/a", None), ("t:x/#2:#3", None),
])
def test_row_range_reads_a_run_of_rows(address, found):
    assert row_range(address) == found


@pytest.mark.parametrize("address, count, found", [
    ("t:sales", 9, "t:sales/#1:#9"), ("d2/t:sales", 1, "d2/t:sales/#1"),
    ("d:by_region/#10:", 5, "d:by_region/#10:#14"), ("t:sales/#9:#40", 2, "t:sales/#9:#10"),
    ("t:Stock!A1", 3, "t:Stock!A1/#1:#3"), ("t:sales[units]", 3, None),
    ("t:sales/{a,b}", 1, None), ("d:by_region/North", 2, None), ("t:sales", 0, None),
])
def test_first_rows_offers_a_row_range_of_a_source(address, count, found):
    assert first_rows(address, count) == found


def test_a_row_slice_keeps_sources_and_refuses_past_the_end():
    header, rows = SALES
    sources = [[(f"G!{_column_letter(c)}{r + 2}",) for c in range(4)] for r in range(3)]
    dataset = Dataset(header, rows, sources=sources, keys=1, types=("text",) * 4)
    part = dataset.row_slice(2)
    assert part.rows == tuple(tuple(row) for row in rows[1:])
    assert part.sources[0][0] == ("G!A3",) and part.keys == 1 and part.types == dataset.types
    assert dataset.row_slice(1, 1).rows == (tuple(rows[0]),)
    with pytest.raises(ValueError, match="has 3 rows"):
        dataset.row_slice(2, 4)
    with pytest.raises(ValueError):
        dataset.row_slice(3, 2)


# -- refusals ------------------------------------------------------------------------------------


# -- set_values and add_series: matched to the chart's categories --------------------------------


# -- the session: stale datasets, batches, limits, parallel calls --------------------------------


# -- the format's hint for a source that names nothing -------------------------------------------


# -- the helpers ---------------------------------------------------------------------------------


def test_runs_merging_and_labels():
    assert runs([0, 1, 2, 4, 6, 7]) == "1-3,5,7-8" and runs([]) == "" and runs([3]) == "4"
    assert merged(["a", "b", "a"]) == ["a", "b"]
    assert merged(["G!A2", "G!A3"], _merge) == ["G!A2:A3"]
    assert label(2024.0) == "2024" and label(0.1 + 0.2) == "0.3" and label("") is None
    assert label(True) == "TRUE" and label(None) is None and label(float("inf")) is None


# -- dates -----------------------------------------------------------------------------------------

DUTCH = Locale(decimal_separator=",", thousands_separator=".", date_order="dmy",
                      language="nl-BE", list_separator=";")
#: Made-up days: March the first, and a day whose day number is over 12.
DAYS = (dt.date(2026, 3, 1), dt.date(2026, 4, 15))


@pytest.mark.parametrize("locale, first, second", [
    (None, "3/1/2026", "4/15/2026"),             # en-US, the default
    (DUTCH, "1/3/2026", "15/4/2026"),
    (dataclasses.replace(DUTCH, date_order="ymd"), "2026-03-01", "2026-04-15"),
])
def test_a_date_is_written_in_the_locales_day_order(locale, first, second):
    assert [label(day, locale) for day in DAYS] == [first, second]


def test_a_datetime_and_a_time():
    when = dt.datetime(2026, 3, 1, 14, 5)
    assert label(when) == "3/1/2026 14:05" and label(when, DUTCH) == "1/3/2026 14:05"
    assert label(dt.time(9, 5, 30)) == "09:05:30" and label(dt.time(23, 0)) == "23:00"
    aware = dt.datetime(2026, 3, 1, 14, 5, tzinfo=dt.timezone(dt.timedelta(hours=2)))
    assert label(aware) == "3/1/2026 14:05"              # the wall clock, no zone


# -- ISO text in a date column (T18b) --------------------------------------------------------------

#: A workbook's date column, as a ``t:`` address or a derive gives it: ISO 8601 text, typed.
ISO_DAYS = Dataset(("day", "units"), (("2026-03-01", 3), ("2026-04-15", 5)),
                   types=("date", "number"))


@pytest.mark.parametrize("locale, first, second", [
    (None, "3/1/2026", "4/15/2026"),
    (DUTCH, "1/3/2026", "15/4/2026"),
    (dataclasses.replace(DUTCH, date_order="ymd"), "2026-03-01", "2026-04-15"),
])
def test_iso_text_in_a_date_column_is_written_as_a_date_is(locale, first, second):
    assert [label(day, locale, type="date") for day in ISO_DAYS.rows[0][:1] +
            ISO_DAYS.rows[1][:1]] == [first, second]
    assert label("2026-03-01", locale) == "2026-03-01"          # unlabelled: text
    assert label("2026-03-01", locale, type="text") == "2026-03-01"


def test_iso_datetime_and_time_text_by_their_types():
    assert label("2026-03-01T14:05:00", type="datetime") == "3/1/2026 14:05"
    assert label("2026-03-01T14:05:30.250", DUTCH, type="datetime") == "1/3/2026 14:05:30"
    assert label("14:05:00", type="time") == "14:05"
    assert label("09:05:30.500", DUTCH, type="time") == "09:05:30"
    # Not ISO 8601, or no such day: as written.
    assert label("PT25H30M0S", type="time") == "PT25H30M0S"
    assert label("2026-02-30", type="date") == "2026-02-30"
    assert label("soon", type="date") == "soon" and label("", type="date") is None


def test_moment_of_reads_iso_and_with_written_the_locales_text():
    assert moment_of("2026-03-01") == dt.date(2026, 3, 1)
    assert moment_of("2026-03-01 14:05") == dt.datetime(2026, 3, 1, 14, 5)
    assert moment_of("1/3/2026") is None                         # not without written
    assert moment_of("1/3/2026", DUTCH, written=True) == dt.date(2026, 3, 1)
    assert moment_of("1/3/2026", written=True) == dt.date(2026, 1, 3)          # en-US
    assert moment_of("1/3/2026 14:05", DUTCH, written=True) == dt.datetime(2026, 3, 1, 14, 5)
    assert moment_of("15/4/2026", written=True) is None          # no month 15
    assert moment_of(3) is None and moment_of("2026-03-01+02:00") is None


# -- date_format (round 6, R9) ------------------------------------------------------------------


def _in(language):
    return dataclasses.replace(DUTCH, language=language)


def test_label_writes_a_date_in_a_date_format_and_leaves_the_rest():
    assert label(DAYS[0], date_format="d mmmm yyyy") == "1 March 2026"
    assert label(DAYS[0], _in("de-DE"), date_format="d. mmmm yyyy") == "1. März 2026"
    assert label("2026-04-15", DUTCH, type="date", date_format="dd/mm/yyyy") == "15/04/2026"
    assert label("2026-04-15T09:30:00", type="datetime", date_format="d mmm") == "15 Apr"
    assert label("2026-04-15", date_format="dd/mm/yyyy") == "2026-04-15"   # unlabelled text
    assert label(dt.time(9, 30), date_format="dd/mm/yyyy") == "09:30"      # no date
    assert label(2.5, DUTCH, date_format="dd/mm/yyyy") == "2,5"


