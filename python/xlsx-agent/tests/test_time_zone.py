"""``TODAY()`` and ``NOW()`` in the session's ``time_zone``: the zone the application gives, its
clock read once for a call, a batch and all the pages of one ``read_rows``; without a zone, the
reason, and never a guess.  The clock is always given.  Made-up data."""

from __future__ import annotations

import datetime as dt
import io
import zipfile
import zoneinfo

import pytest

from ooxml_edit.tools import Toolbox

from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS, read_cells, read_rows

UTC = dt.timezone.utc
AMSTERDAM = "Europe/Amsterdam"
#: Days since 1 January 2026, and the hour of the day.
DAY, HOUR = "=TODAY()-DATE(2026,1,1)", "=INT((NOW()-TODAY())*24)"


class Clock:
    """A clock the test sets; it counts how often it is read, and moves ``step`` each time."""

    def __init__(self, at: dt.datetime, step: dt.timedelta = dt.timedelta()) -> None:
        self.at, self.step, self.read = at, step, 0

    def __call__(self) -> dt.datetime:
        self.read += 1
        now, self.at = self.at, self.at + self.step
        return now


@pytest.fixture(scope="module")
def box():
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as toolbox:
        yield toolbox


def _book(box, session, *formulas):
    assert box.dispatch(session, "new_document", {"kind": "xlsx", "name": "days.xlsx"}).ok
    cells = [{"address": f"Sheet1!A{r}", "formula": text} for r, text in enumerate(formulas, 1)]
    wrote = box.dispatch(session, "xlsx_set_cells", {"doc": "d1", "cells": cells})
    assert wrote.ok, wrote.error


def _read(box, session, rows=2):
    found = box.dispatch(session, "xlsx_read", {"doc": "d1", "target": f"Sheet1!A1:A{rows}", "cells_only": True})
    assert found.ok, found.error
    return [row[0].get("v") for row in found.data["rows"]], found.data.get("not_calculated")


@pytest.mark.parametrize("utc, day, hour", [
    ((3, 28, 22, 30), 86, 23),      # winter: 23:30, the 28th
    ((3, 28, 23, 30), 87, 0),
    ((3, 29, 0, 59), 87, 1),        # the clocks go from 02:00 to 03:00
    ((3, 29, 1, 0), 87, 3),
    ((3, 29, 22, 0), 88, 0),        # summer: midnight an hour earlier in UTC
    ((10, 24, 22, 30), 297, 0),
    ((10, 25, 0, 30), 297, 2),      # the hour from 02:00 that comes twice
    ((10, 25, 1, 30), 297, 2),
    ((10, 25, 22, 30), 297, 23),    # winter again
    ((10, 25, 23, 0), 298, 0),
])
def test_the_day_and_the_hour_are_the_zones_on_both_sides_of_a_change(box, utc, day, hour):
    clock = Clock(dt.datetime(2026, *utc, tzinfo=UTC))
    session = box.session(clock=clock, time_zone=AMSTERDAM)
    _book(box, session, DAY, HOUR)
    assert _read(box, session) == ([day, hour], None)


def test_without_a_zone_nothing_is_guessed_and_the_reason_says_the_setting(box):
    session = box.session(clock=Clock(dt.datetime(2026, 6, 1, 12, tzinfo=UTC)))
    _book(box, session, DAY, HOUR)
    values, why = _read(box, session)
    assert values == [None, None]
    assert [(w["reason"], w["name"], w["count"]) for w in why] == [("time_zone", "TODAY", 1), ("time_zone", "NOW", 1)]
    page = next(read_rows(session, "d1", "Sheet1!A1:A2"))
    assert page.rows == [[None], [None]] and page.not_calculated[0]["reason"] == "time_zone"


def test_the_applications_save_writes_the_day_of_the_zone(box):
    clock = dt.datetime(2026, 1, 11, 12, tzinfo=UTC)
    for zone, held in [("Pacific/Kiritimati", b"<v>11</v>"), (None, None)]:
        session = box.session(clock=clock, time_zone=zone)
        _book(box, session, DAY)
        with zipfile.ZipFile(io.BytesIO(session.save("d1").data)) as file:
            sheet = file.read("xl/worksheets/sheet1.xml")
        assert (held in sheet) if held else (b"</f><v>" not in sheet), sheet


def test_the_zone_is_the_toolboxs_unless_the_session_gives_its_own():
    clock = dt.datetime(2026, 1, 11, 12, tzinfo=UTC)
    with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0,
                 time_zone="Pacific/Kiritimati") as box:
        for given, expected in [({}, 11), ({"time_zone": "Pacific/Pago_Pago"}, 10),
                                ({"time_zone": dt.timezone(dt.timedelta(hours=-13))}, 9), ({"time_zone": None}, None)]:
            session = box.session(clock=clock, **given)
            _book(box, session, DAY)
            assert _read(box, session, 1)[0] == [expected], given


def test_a_zone_unknown_or_without_data_is_refused_at_once(box, monkeypatch):
    for name in ("Europe/Amsterdm", "", "../etc", "Europe"):
        with pytest.raises(ValueError, match="no IANA time zone name"):
            box.session(time_zone=name)
        with pytest.raises(ValueError, match="time_zone"):
            Toolbox([*TOOLS], formats=[FORMAT], groups=GROUPS, workers=0, time_zone=name)
    with pytest.raises(TypeError, match="IANA time zone name"):
        box.session(time_zone=2)
    # a machine without time zone data: said, not taken for UTC

    def missing(name):
        raise zoneinfo.ZoneInfoNotFoundError(name)

    monkeypatch.setattr(zoneinfo, "ZoneInfo", missing)
    monkeypatch.setattr(zoneinfo, "available_timezones", set)
    with pytest.raises(ValueError, match="no time zone data here.*tzdata"):
        box.session(time_zone=AMSTERDAM)


def test_a_call_a_batch_and_a_bulk_read_each_have_one_moment(box):
    clock = Clock(dt.datetime(2026, 6, 1, 6, tzinfo=UTC), dt.timedelta(hours=1))
    session = box.session(clock=clock, time_zone="UTC")
    _book(box, session, *[HOUR] * 6)
    before = clock.read
    first, _ = _read(box, session, 6)
    assert clock.read == before + 1 and len(set(first)) == 1
    reads = [{"tool": "xlsx_read", "arguments": {"doc": "d1", "target": f"Sheet1!A{r}", "cells_only": True}} for r in (1, 4)]
    batch = box.dispatch(session, "read_batch", {"ops": reads})
    assert batch.ok, batch.error
    assert clock.read == before + 2
    pages = read_rows(session, "d1", "Sheet1!A1:A6", page_rows=2)
    told = [next(pages).rows]
    assert _read(box, session, 1)[0] != told[0][0]          # another call between two pages
    told += [page.rows for page in pages]
    assert clock.read == before + 4 and len({row[0] for page in told for row in page}) == 1
    cells = read_cells(session, "d1", "Sheet1!A1:A6", cells_only=True)["data"]["rows"]
    assert clock.read == before + 5 and len({row[0]["v"] for row in cells}) == 1


def test_a_placed_table_has_the_day_of_its_call_and_a_dataset_the_day_it_was_made():
    docx = pytest.importorskip("docx_agent.tools")
    clock = Clock(dt.datetime(2026, 1, 11, 12, tzinfo=UTC))
    with Toolbox([*TOOLS, NEW_DOCUMENT, *docx.TOOLS], formats=[FORMAT, docx.FORMAT],
                 groups=[*GROUPS, *docx.GROUPS[1:]], workers=0) as box:
        session = box.session(clock=clock, time_zone=AMSTERDAM)

        def done(tool, **arguments):
            result = box.dispatch(session, tool, arguments)
            assert result.ok, (tool, result.error)
            return result

        done("new_document", kind="xlsx", name="due.xlsx")
        done("new_document", kind="docx")
        done("xlsx_write_table", doc="d1", at="Sheet1!A1", name="Due", headers=["Bill", "Days"],
             rows=[[{"text": "b-1"}, {"formula": DAY}]])
        done("xlsx_derive", doc="d1", **{"from": "t:Due"}, id="due", where=[{"column": "Bill", "op": "not_blank"}])
        placed = done("word_insert_markdown", doc="d2", at="end", **{"from": "t:Due"})
        table = next(block for block in placed.data["blocks"] if block.startswith("t:"))
        done("word_insert_markdown", doc="d2", at="end", markdown="Due in {{t:Due/#1/Days}} or {{d:due/#1/Days}} days")
        clock.at += dt.timedelta(days=5)
        # the workbook unchanged: a sync from the dataset changes nothing and says nothing of it
        kept = done("word_edit_table", doc="d2", table=table, action="sync", key="Bill", **{"from": "d:due"})
        assert "nothing to change" in kept.summary and "stale" not in str(kept.to_json()), kept.to_json()
        # and one from the workbook's table reads it again: the day of this call
        read = done("word_edit_table", doc="d2", table=table, action="sync", key="Bill", **{"from": "t:Due"})
        assert read.data["changed"]["cells"] == 1, read.to_json()
        done("word_insert_markdown", doc="d2", at="end", markdown="Now {{t:Due/#1/Days}} or {{d:due/#1/Days}} days")
        text = str(done("word_read", doc="d2").data)
        assert "Due in 10 or 10 days" in text and "Now 15 or 10 days" in text, text


def test_a_check_of_numbers_compares_with_the_day_of_its_call():
    docx = pytest.importorskip("docx_agent.tools")
    clock = Clock(dt.datetime(2026, 1, 11, 12, tzinfo=UTC))
    with Toolbox([*TOOLS, NEW_DOCUMENT, *docx.TOOLS], formats=[FORMAT, docx.FORMAT],
                 groups=[*GROUPS, *docx.GROUPS[1:]], workers=0) as box:
        session = box.session(clock=clock, time_zone=AMSTERDAM, numbers={"whole_numbers": True})

        def done(tool, **arguments):
            result = box.dispatch(session, tool, arguments)
            assert result.ok, (tool, result.error)
            return result

        done("new_document", kind="xlsx", name="due.xlsx")
        done("new_document", kind="docx")
        done("xlsx_write_table", doc="d1", at="Sheet1!A1", name="Due", headers=["Bill", "Days"],
             rows=[[{"text": "b-1"}, {"formula": f"{DAY}+400"}]])
        done("word_insert_markdown", doc="d2", at="end", markdown="It is due in 415 days")

        def unknown():
            return done("check", doc="d2", include=["numbers"]).data["numbers"]["unverified"] == 1

        assert unknown() and unknown()
        clock.at += dt.timedelta(days=5)        # neither document changed: the index was kept
        assert not unknown()
        clock.at += dt.timedelta(days=1)
        assert unknown()
