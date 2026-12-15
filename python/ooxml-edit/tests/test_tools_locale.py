"""The application's locale: a toolbox default, a session's own, on every document and into
the worker processes -- en-US when not given, never the machine's, and never in a tool's
definition.  The default is ooxml-common's EN_US; any other locale is kept as given."""

from __future__ import annotations

import dataclasses

from ooxml_common import locales

from ooxml_edit.tools import (DEFAULT_LOCALE, LOCALE_FIELDS, DefaultLocale)


def test_the_default_is_ooxml_commons_en_us():
    assert DEFAULT_LOCALE is locales.EN_US
    assert LOCALE_FIELDS == tuple(field.name for field in dataclasses.fields(locales.Locale))
    # The old name of the default's class, kept for one release.
    assert DefaultLocale is locales.Locale and DefaultLocale() == DEFAULT_LOCALE


