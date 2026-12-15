"""Date patterns (round 6, R9): ``d mmmm yyyy`` and the other tokens as text in each locale's
measured names, and as a number format code a chart keeps.  The names are those measured in
Excel for Mac, 2026-10-16; every date and figure here is made up.
"""

from __future__ import annotations

import datetime as dt
import pickle

import pytest

from ooxml_edit import dates
from ooxml_edit.dates import DateCategory, PatternError

MONDAY = dt.date(2026, 3, 2)
CHRISTMAS = dt.date(2026, 12, 25)          # a Friday


# -- names, per measured locale ------------------------------------------------------------------


@pytest.mark.parametrize("language, months, short, days, short_days", [
    ("en-US", ("January", "December"), ("Jan", "Dec"), ("Monday", "Sunday"), ("Mon", "Sun")),
    ("en-GB", ("January", "December"), ("Jan", "Dec"), ("Monday", "Sunday"), ("Mon", "Sun")),
    ("nl-NL", ("januari", "december"), ("jan", "dec"), ("maandag", "zondag"), ("ma", "zo")),
    ("nl-BE", ("januari", "december"), ("jan", "dec"), ("maandag", "zondag"), ("ma", "zo")),
    ("de-DE", ("Januar", "Dezember"), ("Jan", "Dez"), ("Montag", "Sonntag"), ("Mo", "So")),
    ("fr-FR", ("janvier", "décembre"), ("janv.", "déc."), ("lundi", "dimanche"),
     ("lun.", "dim.")),
    ("es-ES", ("enero", "diciembre"), ("ene.", "dic."), ("lunes", "domingo"), ("lu.", "do.")),
    ("it-IT", ("gennaio", "dicembre"), ("gen", "dic"), ("lunedì", "domenica"),
     ("lun", "dom")),
])
def test_each_measured_locale_has_twelve_months_and_seven_days(language, months, short, days,
                                                               short_days):
    names = dates.names_for(language)
    assert len(names.months) == len(names.short_months) == 12
    assert len(names.days) == len(names.short_days) == 7
    assert (names.months[0], names.months[-1]) == months
    assert (names.short_months[0], names.short_months[-1]) == short
    assert (names.days[0], names.days[-1]) == days
    assert (names.short_days[0], names.short_days[-1]) == short_days


@pytest.mark.parametrize("language, written", [
    ("en-US", "2 March 2026"), ("en-GB", "2 March 2026"), ("nl-NL", "2 maart 2026"),
    ("nl-BE", "2 maart 2026"), ("de-DE", "2 März 2026"), ("fr-FR", "2 mars 2026"),
    ("es-ES", "2 marzo 2026"), ("it-IT", "2 marzo 2026"),
])
def test_d_mmmm_yyyy_as_measured(language, written):
    assert dates.format_date(MONDAY, "d mmmm yyyy", language) == written


@pytest.mark.parametrize("language, written", [
    ("en-US", "Mon Mar M · Fri Dec D"), ("nl-BE", "ma mrt m · vr dec d"),
    ("de-DE", "Mo Mär M · Fr Dez D"), ("fr-FR", "lun. mars m · ven. déc. d"),
    ("es-ES", "lu. mar. m · vi. dic. d"), ("it-IT", "lun mar m · ven dic d"),
])
def test_abbreviations_and_first_letters(language, written):
    pattern = "ddd mmm mmmmm"
    assert " · ".join(dates.format_date(day, pattern, language)
                      for day in (MONDAY, CHRISTMAS)) == written


def test_the_numeric_tokens_and_literals():
    assert dates.format_date(MONDAY, "d/m/yy", None) == "2/3/26"
    assert dates.format_date(MONDAY, "dd.mm.yyyy", "de-DE") == "02.03.2026"
    assert dates.format_date(MONDAY, "yyyy-mm-dd", "ja-JP") == "2026-03-02"
    assert dates.format_date(MONDAY, 'd "de" mmmm "de" yyyy', "es-ES") == "2 de marzo de 2026"
    assert dates.format_date(MONDAY, r"d\h", None) == "2h"
    assert dates.format_date(MONDAY, "DDDD, D MMMM YYYY", "en-GB") == "Monday, 2 March 2026"
    assert dates.format_date(dt.datetime(2026, 3, 2, 23, 59), "dd/mm/yyyy") == "02/03/2026"


def test_a_locale_is_read_by_its_language_tag():
    class Settings:
        language = "nl-BE"

    assert dates.format_date(MONDAY, "mmmm", Settings()) == "maart"
    assert dates.format_date(MONDAY, "mmmm", "nl_be") == "maart"
    assert dates.format_date(MONDAY, "mmmm") == "March"                 # en-US, the default


@pytest.mark.parametrize("language", ["pt-BR", "ja-JP", "sv", "zh-Hant-TW", "es-AR"])
def test_a_language_without_measured_names_refuses_name_tokens_only(language):
    with pytest.raises(PatternError, match=f"no month or day names are measured for "
                                           f"{language} \\(they are for the languages en, nl, "
                                           "de, fr and it, in any region, and for es-ES, es-MX "
                                           "and es\\)"):
        dates.format_date(MONDAY, "d mmm yyyy", language)
    assert dates.format_date(MONDAY, "dd/mm/yyyy", language) == "02/03/2026"


@pytest.mark.parametrize("language, written", [
    # Measured on Office for Mac, 2026-10-17: these regions show their language's names.
    ("en-BE", "Monday 2 Mar 2026"), ("en-IE", "Monday 2 Mar 2026"),
    ("fr-BE", "lundi 2 mars 2026"), ("fr-CH", "lundi 2 mars 2026"),
    ("de-BE", "Montag 2 Mär 2026"), ("de-CH", "Montag 2 Mär 2026"),
    # By the same rule: any region, or none, of a language with measured names.
    ("en-AU", "Monday 2 Mar 2026"), ("nl", "maandag 2 mrt 2026"),
    ("it-CH", "lunedì 2 mar 2026"), ("it", "lunedì 2 mar 2026"),
])
def test_a_region_shows_its_languages_names(language, written):
    assert dates.format_date(MONDAY, "dddd d mmm yyyy", language) == written
    assert dates.names_for(language) == dates.NAMES[dates.LANGUAGES[language[:2]]]


#: Measured on Office for Mac's charts, 2026-10-17: Spanish regions abbreviate otherwise.
@pytest.mark.parametrize("language, written", [
    ("es-ES", "lu. 2 mar. 2026 · mi. 2 sep. 2026"),
    ("es-MX", "lun. 2 mar. 2026 · mié. 2 sep. 2026"),
    ("es", "lun 2 mar 2026 · mié 2 set 2026"),
])
def test_spanish_names_are_each_regions_own(language, written):
    assert " · ".join(dates.format_date(day, "ddd d mmm yyyy", language)
                      for day in (MONDAY, dt.date(2026, 9, 2))) == written
    assert dates.format_date(MONDAY, "dddd d mmmm", language) == "lunes 2 marzo"


def test_names_tag():
    assert dates.names_tag("nl-BE") == "nl-BE" and dates.names_tag("en-GB") == "en-GB"
    assert dates.names_tag("fr_be") == "fr-FR" and dates.names_tag("en") == "en-US"
    assert dates.names_tag("pt-BR") is None and dates.names_for("pt-BR") is None
    assert all(tag in dates.NAMES for tag in dates.LANGUAGES.values())


@pytest.mark.parametrize("pattern, message", [
    ("", "a date pattern is text"),
    ("hh:mm", "'h' is no date token"),
    ("ddddd", "'ddddd' is no date token"),
    ("mmmmmm yyyy", "'mmmmmm' is no date token"),
    ("d m y", "'y' is no date token"),
    ("yyy", "'yyy' is no date token"),
    ("--", "has no date token"),
    ('d "de mmmm', "is not closed"),
    ("d mmmm yyyy week", "'w' is no date token"),
])
def test_a_pattern_that_is_none_is_refused_listing_the_tokens(pattern, message):
    with pytest.raises(PatternError, match=message):
        dates.parse(pattern)


# -- the code a chart keeps ----------------------------------------------------------------------


@pytest.mark.parametrize("language, code", [
    ("en-US", r"[$-409]d\ mmmm\ yyyy"), ("en-GB", r"[$-809]d\ mmmm\ yyyy"),
    ("nl-NL", r"[$-413]d\ mmmm\ yyyy"), ("nl-BE", r"[$-813]d\ mmmm\ yyyy"),
    ("de-DE", r"[$-407]d\ mmmm\ yyyy"), ("fr-FR", r"[$-40C]d\ mmmm\ yyyy"),
    ("es-ES", r"[$-C0A]d\ mmmm\ yyyy"), ("it-IT", r"[$-410]d\ mmmm\ yyyy"),
])
def test_the_code_is_stored_as_excel_stores_it(language, code):
    assert dates.format_code("d mmmm yyyy", language) == code


def test_the_codes_escapes():
    assert dates.format_code("dd/mm/yyyy", "nl-NL") == "[$-413]dd/mm/yyyy"
    assert dates.format_code("d-m-yy", "de-DE") == "[$-407]d-m-yy"
    assert dates.format_code("dd.mm.yyyy", "de-DE") == "[$-407]dd.mm.yyyy"
    assert dates.format_code("mmmm d, yyyy", "en-US") == r"[$-409]mmmm\ d\,\ yyyy"
    assert dates.format_code('d "de" mmmm', "es-ES") == r'[$-C0A]d\ "de"\ mmmm'
    assert dates.format_code("DD/MM/YYYY", "en-GB") == "[$-809]dd/mm/yyyy"
    # No measured names for the language: no prefix, and a name token is refused as in text.
    assert dates.format_code("dd/mm/yyyy", "pt-BR") == "dd/mm/yyyy"
    with pytest.raises(PatternError, match="pt-BR"):
        dates.format_code("mmmm", "pt-BR")


@pytest.mark.parametrize("language, code", [
    # The ids Office for Mac stored for these prefixes, 2026-10-17 ([$-fr-BE] -> [$-80C]).
    ("fr-BE", r"[$-80C]d\ mmmm\ yyyy"), ("en-IE", r"[$-1809]d\ mmmm\ yyyy"),
    ("fr-CH", r"[$-100C]d\ mmmm\ yyyy"), ("en", r"[$-9]d\ mmmm\ yyyy"),
    ("fr", r"[$-C]d\ mmmm\ yyyy"), ("de", r"[$-7]d\ mmmm\ yyyy"),
    ("nl", r"[$-13]d\ mmmm\ yyyy"),
    # No id measured for the region: the id of the tag whose names it shows.
    ("en-BE", r"[$-409]d\ mmmm\ yyyy"), ("de-BE", r"[$-407]d\ mmmm\ yyyy"),
    ("de-CH", r"[$-407]d\ mmmm\ yyyy"), ("en-AU", r"[$-409]d\ mmmm\ yyyy"),
    ("it-SM", r"[$-410]d\ mmmm\ yyyy"),
    # Measured on re-saving [$-es-MX], [$-it-CH]; [$-A], [$-10] honoured.
    ("es-MX", r"[$-80A]d\ mmmm\ yyyy"), ("it-CH", r"[$-810]d\ mmmm\ yyyy"),
    ("es", r"[$-A]d\ mmmm\ yyyy"), ("it", r"[$-10]d\ mmmm\ yyyy"),
])
def test_a_regions_code_takes_its_own_measured_id_else_its_languages(language, code):
    assert dates.format_code("d mmmm yyyy", language) == code


def test_serials_are_the_1900_systems():
    assert dates.serial(MONDAY) == 46083
    assert dates.serial(dt.date(1900, 3, 1)) == 61
    assert dates.serial(dt.datetime(2026, 3, 2, 12, 0)) == 46083.5
    assert dates.from_serial(46083) == MONDAY
    assert dates.from_serial(46083.5) == dt.datetime(2026, 3, 2, 12, 0)
    assert dates.from_serial(60) is None and dates.from_serial(True) is None
    with pytest.raises(ValueError, match="before 1 March 1900"):
        dates.serial(dt.date(1900, 2, 28))


def test_a_date_category_is_a_date_that_pickles():
    day = DateCategory(MONDAY, "[$-413]d\\ mmmm\\ yyyy")
    assert day == MONDAY and day.format_code == "[$-413]d\\ mmmm\\ yyyy"
    again = pickle.loads(pickle.dumps(day))
    assert again == MONDAY and again.format_code == day.format_code
    with pytest.raises(ValueError):
        DateCategory(MONDAY, "")


# -- a kept code ---------------------------------------------------------------------------------


@pytest.mark.parametrize("code, is_date", [
    (r"[$-413]d\ mmmm\ yyyy", True), ("m/d/yyyy", True), ("dd/mm/yy;@", True), ("h:mm", True),
    ("[h]:mm", True), ("General", False), ("@", False), ("#,##0.0", False), ('"days" 0', False),
    (r"\d0", False), ("[Red]0.0", False), ("[$€-413] #,##0.0", False), ("", False), (None, False),
])
def test_a_date_code_is_told_from_a_number_code(code, is_date):
    assert dates.is_date_code(code) is is_date


def test_the_tables_and_the_reading_are_ooxml_commons():
    # One copy for every library: the measured names and the reading of a kept code.
    from ooxml_common import dates as common_dates, numfmt
    assert dates.is_date_code is numfmt.is_date_code
    assert dates.NAMES is common_dates.NAMES and dates.LANGUAGES is common_dates.LANGUAGES
    assert dates.LCIDS is common_dates.LCIDS and dates.DateNames is common_dates.DateNames


def test_a_kept_code_reads_as_excel_showed_it():
    # numfmt.MEASURED: what Excel for Mac showed each code as (2026-10-25).  Its first
    # section decides: 0;[Red]d shows a positive serial as a number.
    from ooxml_common import numfmt
    for code, kind, shown in numfmt.MEASURED:
        assert dates.is_date_code(code) is (kind in numfmt.DATE_KINDS), (code, shown)
    assert not dates.is_date_code("0;[Red]d") and dates.is_date_code("0;[Red]d", 1)
