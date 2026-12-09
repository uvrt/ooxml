"""The shared regional settings (:mod:`ooxml_common.locales`).

The Dutch locale below is built here as a caller would build it; the package defines only
the default.
"""

from __future__ import annotations

import dataclasses
import pathlib
import pickle
import re

import pytest

import ooxml_common
from ooxml_common.locales import (
    DATE_ORDERS,
    EN_US,
    Locale,
    canonical_language,
)

DUTCH = Locale(decimal_separator=",", thousands_separator=".", date_order="dmy",
               language="nl-NL", list_separator=";")


# -- the type ----------------------------------------------------------------------------


def test_the_default_is_a_fixed_english_united_states():
    assert Locale() == EN_US
    assert (EN_US.decimal_separator, EN_US.thousands_separator, EN_US.date_order,
            EN_US.language, EN_US.list_separator) == (".", ",", "mdy", "en-US", ",")
    assert EN_US.primary_language == "en"


def test_a_locale_is_frozen_hashable_and_comparable():
    with pytest.raises(dataclasses.FrozenInstanceError):
        EN_US.decimal_separator = ","  # type: ignore[misc]
    same = Locale(decimal_separator=",", thousands_separator=".", date_order="dmy",
                  language="nl-nl", list_separator=";")
    assert same == DUTCH and hash(same) == hash(DUTCH)
    assert len({EN_US, Locale(), DUTCH, same}) == 2


def test_a_locale_survives_pickling_into_a_worker():
    for locale in (EN_US, DUTCH):
        assert pickle.loads(pickle.dumps(locale)) == locale


def test_a_variant_is_built_with_replace_and_validated_again():
    swiss = dataclasses.replace(EN_US, thousands_separator="'", language="de-CH", date_order="dmy")
    assert swiss.language == "de-CH" and swiss.decimal_separator == "."
    with pytest.raises(ValueError):
        dataclasses.replace(EN_US, thousands_separator=".")


@pytest.mark.parametrize("tag, expected", [
    ("en-US", "en-US"),
    ("EN-us", "en-US"),
    ("nl_be", "nl-BE"),
    ("zh-hant-tw", "zh-Hant-TW"),
    ("es-419", "es-419"),
    ("de", "de"),
    ("sl-IT-nedis", "sl-IT-nedis"),
])
def test_a_language_is_kept_in_bcp_47_case(tag, expected):
    assert canonical_language(tag) == expected
    assert Locale(language=tag).language == expected


@pytest.mark.parametrize("tag", ["", "e", "english", "en-", "en-USA1", "en US", "x-private", None, 1033])
def test_a_language_that_is_not_a_tag_is_refused(tag):
    with pytest.raises(ValueError):
        Locale(language=tag)  # type: ignore[arg-type]


@pytest.mark.parametrize("changes", [
    {"decimal_separator": ""},
    {"decimal_separator": ".."},
    {"decimal_separator": "a"},
    {"decimal_separator": "1"},
    {"decimal_separator": " "},
    {"decimal_separator": None},
    {"thousands_separator": "."},          # the decimal separator
    {"thousands_separator": "k"},
    {"list_separator": "."},               # the decimal separator
    {"list_separator": ";;"},
    {"date_order": "dym"},
    {"date_order": "DMY"},
    {"date_order": None},
])
def test_an_impossible_setting_is_refused(changes):
    with pytest.raises(ValueError):
        Locale(**changes)


def test_grouping_may_be_a_space_or_an_apostrophe():
    for grouping in (" ", " ", " ", "'"):
        assert Locale(decimal_separator=",", thousands_separator=grouping,
                      list_separator=";").thousands_separator == grouping
    assert DATE_ORDERS == ("dmy", "mdy", "ymd")


def test_number_text_swaps_both_separators_at_once():
    assert EN_US.number_text("1,234,567.89") == "1,234,567.89"
    assert DUTCH.number_text("1,234,567.89") == "1.234.567,89"
    assert dataclasses.replace(DUTCH, thousands_separator=" ").number_text("1,234.5") == "1 234,5"


def test_nothing_in_the_package_reads_the_machines_locale():
    """The same file renders the same on any server: no ``locale`` module, no
    ``strftime`` (whose names follow the process's ``LC_TIME``)."""
    root = pathlib.Path(ooxml_common.__file__).parent
    pattern = re.compile(r"^\s*(?:import\s+locale\b|from\s+locale\s+import)|\.strftime\(|getdefaultlocale|setlocale",
                         re.MULTILINE)
    offenders = [str(path.relative_to(root)) for path in root.rglob("*.py")
                 if pattern.search(path.read_text(encoding="utf-8"))]
    assert offenders == []
