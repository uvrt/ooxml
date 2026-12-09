"""Date serials printed in their format code (``ooxml_common.dates``).

Measured on PowerPoint and Word for Mac, 16 October 2026: date categories kept as serials
46027, 46063 and 46096 (5 January, 10 February and 15 March 2026) under three codes; the
names are Excel's for each listed locale.
"""

from __future__ import annotations

import datetime as dt

import pytest

from ooxml_common import dates
from ooxml_common.locales import EN_US, Locale

C = "http://schemas.openxmlformats.org/drawingml/2006/chart"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
SERIALS = (46027, 46063, 46096)
DUTCH = Locale(decimal_separator=",", thousands_separator=".", date_order="dmy",
               language="nl-BE", list_separator=";")


@pytest.mark.parametrize("code, shown", [
    (r"[$-413]d\ mmmm\ yyyy", ["5 januari 2026", "10 februari 2026", "15 maart 2026"]),
    (r"[$-407]d\ mmm\ yyyy", ["5 Jan 2026", "10 Feb 2026", "15 Mär 2026"]),
    ("[$-409]dd/mm/yyyy", ["05/01/2026", "10/02/2026", "15/03/2026"]),
])
def test_the_measured_codes_print_as_office_drew_them(code, shown):
    for locale in (EN_US, DUTCH):
        assert [dates.format_serial(value, code, locale) for value in SERIALS] == shown


def test_a_prefix_names_the_language_and_its_spelling_as_a_tag_too():
    assert dates.language_of_code(r"[$-413]d\ mmmm") == "nl-NL"
    assert dates.language_of_code("[$-nl-NL]d mmmm") == "nl-NL"
    assert dates.language_of_code("[$-10407]d mmmm") == "de-DE"   # a calendar's upper bits
    assert dates.language_of_code("[$-411]d mmmm") is None        # no measured names
    assert dates.language_of_code("d mmmm") is None
    assert dates.format_serial(46083, "[$-nl-NL]d mmmm yyyy") == "2 maart 2026"
    assert [dates.format_serial(46083, f"[$-{lcid:X}]mmmm") for lcid in
            (0x409, 0x809, 0x413, 0x813, 0x407, 0x40C, 0xC0A, 0x410)] == [
        "March", "March", "maart", "maart", "März", "mars", "marzo", "marzo"]


@pytest.mark.parametrize("code, shown", [
    # What Excel for Mac stored for a region's or a language's prefix, 2026-10-17, and
    # the names it showed there: the language's.
    ("[$-80C]", "lundi 2 mars"), ("[$-100C]", "lundi 2 mars"), ("[$-C]", "lundi 2 mars"),
    ("[$-1809]", "Monday 2 March"), ("[$-9]", "Monday 2 March"), ("[$-7]", "Montag 2 März"),
    ("[$-13]", "maandag 2 maart"),
    # A tag in the code, as a file may have it ([$-en-BE] measured: English).
    ("[$-en-BE]", "Monday 2 March"), ("[$-fr-BE]", "lundi 2 mars"),
    ("[$-de-BE]", "Montag 2 März"), ("[$-de]", "Montag 2 März"),
    # Measured on PowerPoint and Word for Mac, 2026-10-17 (Office's re-saved ids too).
    ("[$-80A]", "lunes 2 marzo"), ("[$-A]", "lunes 2 marzo"), ("[$-es-MX]", "lunes 2 marzo"),
    ("[$-810]", "lunedì 2 marzo"), ("[$-10]", "lunedì 2 marzo"),
    ("[$-it-CH]", "lunedì 2 marzo"),
])
def test_a_regions_prefix_names_the_date_in_its_language(code, shown):
    for locale in (EN_US, DUTCH):
        assert dates.format_serial(46083, code + r"dddd\ d\ mmmm", locale) == shown


@pytest.mark.parametrize("code, shown", [
    ("[$-C0A]", "lu. 2 mar. · mi. 2 sep."),
    ("[$-80A]", "lun. 2 mar. · mié. 2 sep."),
    ("[$-A]", "lun 2 mar · mié 2 set"),
])
def test_spanish_abbreviations_are_each_regions_own(code, shown):
    assert " · ".join(dates.format_serial(value, code + r"ddd\ d\ mmm")
                      for value in (46083, 46267)) == shown


def test_another_spanish_region_is_not_given_es_es_names():
    assert dates.language_of_code("[$-es-AR]mmmm") is None
    assert dates.names_tag("es-AR") is None
    assert dates.format_serial(46083, "[$-es-AR]mmmm", DUTCH) == "maart"   # the locale's


def test_a_regions_prefix_says_which_names_it_took():
    assert dates.language_of_code("[$-80C]mmmm") == "fr-BE"
    assert dates.names_language("[$-80C]mmmm") == "fr-FR"
    assert dates.names_language("[$-en-BE]mmmm", DUTCH) == "en-US"
    assert dates.language_of_code("[$-pt-BR]mmmm") is None       # no measured names
    assert dates.names_tag("de-CH") == "de-DE" and dates.names_tag("ja-JP") is None
    assert all(tag in dates.NAMES for tag in dates.LANGUAGES.values())


def test_a_code_without_a_prefix_is_named_in_the_locales_language():
    # Excel's unprefixed codes and PowerPoint's date axis took the interface language.
    assert dates.format_serial(46083, "d mmm yyyy") == "2 Mar 2026"
    assert dates.format_serial(46083, "d mmm yyyy", DUTCH) == "2 mrt 2026"
    assert dates.format_serial(46083, "dddd", Locale(language="fr-FR")) == "lundi"
    # A language with no measured names falls back to en-US's, and says which it took.
    japanese = Locale(language="ja-JP")
    assert dates.format_serial(46083, "mmmm", japanese) == "March"
    assert dates.names_language("mmmm", japanese) == "en-US"
    assert dates.names_language("[$-411]mmmm", DUTCH) == "nl-BE"
    # A region of a language with names takes that language's, as a prefix does; a bare
    # [$] (Excel: the machine's language) is the locale's too.
    belgian_french = Locale(language="fr-BE")
    assert dates.format_serial(46083, "dddd d mmmm", belgian_french) == "lundi 2 mars"
    assert dates.format_serial(46083, "[$]mmmm", belgian_french) == "mars"
    assert dates.names_language("mmmm", Locale(language="en-BE")) == "en-US"


# Measured in PowerPoint for Mac's charts, 2026-10-17, under each interface language
# (region Dutch (Belgium)): 5 January, 17 March, 20 May and 31 December 2026.
INTERFACE_DAYS = (46027, 46098, 46162, 46387)


@pytest.mark.parametrize("language, shown", [
    ("fr-FR", "lun. 5 janv · mar. 17 mars · mer. 20 mai · jeu. 31 déc"),
    ("fr-BE", "lun. 5 janv · mar. 17 mars · mer. 20 mai · jeu. 31 déc"),
    ("es-ES", "lun 5 ene · mar 17 mar · mié 20 may · jue 31 dic"),
    ("es-MX", "lun 5 ene · mar 17 mar · mié 20 may · jue 31 dic"),
    ("en-GB", "Mon 5 Jan · Tue 17 Mar · Wed 20 May · Thu 31 Dec"),
    ("de-DE", "Mo 5 Jan · Di 17 Mär · Mi 20 Mai · Do 31 Dez"),
    ("nl-NL", "ma 5 jan · di 17 mrt · wo 20 mei · do 31 dec"),
])
def test_an_unprefixed_code_takes_the_interface_languages_own_names(language, shown):
    locale = Locale(language=language)
    assert " · ".join(dates.format_serial(value, r"ddd\ d\ mmm", locale)
                      for value in INTERFACE_DAYS) == shown


@pytest.mark.parametrize("language, shown", [
    ("fr-FR", "lundi 5 janvier · mardi 17 mars · mercredi 20 mai · jeudi 31 décembre"),
    ("es-MX", "lunes 5 enero · martes 17 marzo · miércoles 20 mayo · jueves 31 diciembre"),
])
def test_an_unprefixed_codes_full_names_are_the_languages(language, shown):
    assert " · ".join(dates.format_serial(value, r"dddd\ d\ mmmm", Locale(language=language))
                      for value in INTERFACE_DAYS) == shown


def test_a_prefix_keeps_its_own_names_under_any_interface_language():
    for language in ("fr-FR", "es-ES", "nl-BE", "en-US"):
        locale = Locale(language=language)
        assert dates.format_serial(46027, r"[$-40C]ddd\ d\ mmm", locale) == "lun. 5 janv."
        assert dates.format_serial(46027, r"[$-80C]d\ mmm", locale) == "5 janv."
        assert dates.format_serial(46027, r"[$-C0A]ddd\ d\ mmm", locale) == "lu. 5 ene."
        assert dates.format_serial(46027, r"[$-80A]ddd\ d\ mmm", locale) == "lun. 5 ene."


# Measured in PowerPoint for Mac's charts and Excel, 2026-10-17, under each interface
# language: the 15th of every month of 2026, and 5 to 11 January 2026.
MONTHS_15TH = [(dt.date(2026, month, 15) - dt.date(1899, 12, 30)).days for month in range(1, 13)]
WEEK = range(46027, 46034)


@pytest.mark.parametrize("language, months, days", [
    ("fr-FR", "janv févr mars avr mai juin juil août sept oct nov déc",
     "lun. mar. mer. jeu. ven. sam. dim."),
    ("es-ES", "ene feb mar abr may jun jul ago sept oct nov dic", "lun mar mié jue vie sáb dom"),
    ("it-IT", "gen feb mar apr mag giu lug ago set ott nov dic", "lun mar mer gio ven sab dom"),
    ("nl-NL", "jan feb mrt apr mei jun jul aug sep okt nov dec", "ma di wo do vr za zo"),
    ("en-GB", "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec", "Mon Tue Wed Thu Fri Sat Sun"),
])
def test_every_unprefixed_month_and_day_as_measured(language, months, days):
    locale = Locale(language=language)
    assert " ".join(dates.format_serial(v, "mmm", locale) for v in MONTHS_15TH) == months
    assert " ".join(dates.format_serial(v, "ddd", locale) for v in WEEK) == days


def test_the_interface_sets_against_the_prefixed_ones():
    french, spanish, italian = (dates.INTERFACE_NAMES[k] for k in ("fr", "es", "it"))
    # French: fr-FR's abbreviated months without their dots, its days (PowerPoint) as is.
    assert french.short_months == tuple(n.removesuffix(".") for n in dates.NAMES["fr-FR"].short_months)
    assert french.short_days == dates.NAMES["fr-FR"].short_days
    assert french.months == dates.NAMES["fr-FR"].months
    # Spanish: neither es-ES's nor [$-A]'s (``set``); full names es-ES's.
    assert spanish.short_months[8] == "sept" and dates.NAMES["es"].short_months[8] == "set"
    assert spanish.short_days == dates.NAMES["es"].short_days
    assert (spanish.months, spanish.days) == (dates.NAMES["es-ES"].months, dates.NAMES["es-ES"].days)
    # Italian: it-IT's own names, listed as measured.
    assert italian == dates.NAMES["it-IT"]
    # A [$-A] prefix keeps its own September under a Spanish interface.
    assert dates.format_serial(46280, "[$-A]mmm", Locale(language="es-ES")) == "set"
    assert dates.format_serial(46280, "mmm", Locale(language="es-AR")) == "sept"
    assert dates.names_language("mmm", Locale(language="fr-CA")) == "fr-FR"
    assert dates.names_language("[$-40C]mmm", Locale(language="es-ES")) == "fr-FR"
    assert dates.date_names("[$-411]mmm", Locale(language="fr-BE")) == french
    # A bare [$] (a re-saved chart's Fallback) is the interface language's, as no prefix.
    assert dates.format_serial(46387, "[$]d mmm", Locale(language="fr-BE")) == "31 déc"


def test_m_d_yy_is_printed_as_written():
    # A known limit: Office shows the viewer's short date here (module notes).
    for language in ("nl-BE", "fr-FR", "en-GB", "es-ES", "it-IT"):
        assert dates.format_serial(46027, "m/d/yy", Locale(language=language)) == "1/5/26"


def test_every_token_and_literal():
    day = 46083   # Monday 2 March 2026
    assert dates.format_serial(day, "d dd ddd dddd") == "2 02 Mon Monday"
    assert dates.format_serial(day, "m mm mmm mmmm mmmmm") == "3 03 Mar March M"
    assert dates.format_serial(day, "yy yyyy") == "26 2026"
    assert dates.format_serial(day, "[$-413]mmmmm") == "m"
    assert dates.format_serial(day, 'd "de" mmmm "de" yyyy', Locale(language="es-ES")) == \
        "2 de marzo de 2026"
    assert dates.format_serial(day, r"d\.m\.yyyy") == "2.3.2026"
    assert dates.format_serial(day, "[Blue]dd-mm-yyyy;@") == "02-03-2026"
    assert dates.format_serial(day, "DD/MM/YYYY") == "02/03/2026"
    assert dates.format_serial(day + 0.75, "d mmm") == "2 Mar"   # the time of day dropped


def test_a_slash_is_written_as_the_code_writes_it():
    # Office shows the viewer's region separator; Locale states none, so `/` stays `/`
    # whatever the number separators are.
    german = Locale(decimal_separator=",", thousands_separator=".", date_order="dmy",
                    language="de-DE", list_separator=";")
    assert dates.format_serial(46083, "dd/mm/yyyy", german) == "02/03/2026"
    assert dates.format_serial(46083, "dd-mm-yyyy", german) == "02-03-2026"


@pytest.mark.parametrize("code", ["h:mm", "d/m/yy h:mm", "[h]:mm", "mm:ss", "d mmm AM/PM",
                                  "ddddd", "mmmmmm", "y", "yyy", "0.00", "General", "@",
                                  "[<100]d mmm", "e"])
def test_what_is_not_printed(code):
    assert dates.format_serial(46083, code) is None


def test_serials_that_name_no_day():
    for value in (-1, 0, 60, 2958466, float("nan"), float("inf")):
        assert dates.date_of_serial(value) is None
    assert dates.date_of_serial(1) == dt.date(1900, 1, 1)
    assert dates.date_of_serial(59) == dt.date(1900, 2, 28)
    assert dates.date_of_serial(61) == dt.date(1900, 3, 1)
    assert dates.date_of_serial(2958465) == dt.date(9999, 12, 31)
    assert dates.date_of_serial(0, date1904=True) == dt.date(1904, 1, 1)
    assert dates.date_of_serial(44565, date1904=True) == dt.date(2026, 1, 5)


def test_is_date_code():
    assert dates.is_date_code(r"[$-413]d\ mmmm\ yyyy")
    assert dates.is_date_code("h:mm")
    for code in (None, "", "General", "@", "0.00", '"d" 0', r"\d0", "[$€-413] #,##0.0"):
        assert not dates.is_date_code(code)
