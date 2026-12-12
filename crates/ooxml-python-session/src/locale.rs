//! Owns: a locale given from Python read as the one locale type ([`ooxml_numfmt::Locale`]):
//! ooxml-common's `Locale` (or any object with its five fields), or a BCP 47 tag alone,
//! read as `Locale(language=tag)` reads it (en-US's separators and date order); and the
//! user's locale for the data tools ([`data_locale_of`]), where a tag alone gives its ways
//! from the CLDR (`ooxml_data::locales`); and that table, for the facade's `LOCALES`
//! ([`data_locales`], [`data_languages`]).
//!
//! Must not: keep the Python object, or read the machine's settings.

use ooxml_numfmt::{Locale, EN_US};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyString;

/// `value` as a locale: a tag, or an object with `decimal_separator`,
/// `thousands_separator`, `date_order`, `language` and `list_separator`.
///
/// # Errors
/// `ValueError` for a tag or field the locale refuses; `AttributeError`/`TypeError` for an
/// object without those fields.
pub(crate) fn locale_of(value: &Bound<'_, PyAny>) -> PyResult<Locale> {
    let refused = |e: ooxml_numfmt::LocaleError| PyValueError::new_err(e.to_string());
    if value.is_instance_of::<PyString>() {
        let language = ooxml_numfmt::canonical_language(&value.extract::<String>()?).map_err(refused)?;
        return Ok(Locale {
            language: language.into(),
            ..EN_US
        });
    }
    let field = |name: &str| value.getattr(name);
    Locale::new(
        field("decimal_separator")?.extract()?,
        field("thousands_separator")?.extract()?,
        &field("date_order")?.extract::<String>()?,
        &field("language")?.extract::<String>()?,
        field("list_separator")?.extract()?,
    )
    .map_err(refused)
}

/// `value` as the user's locale for the data tools: a BCP 47 tag alone gives the decimal
/// mark, grouping mark and date order the CLDR gives it (`ooxml_data::locales::for_import`);
/// a `Locale` (or an object with its five fields) is taken as [`locale_of`] takes it.
///
/// # Errors
/// `ValueError` for a tag the table does not hold (naming the ones it does, and the
/// `Locale(...)` way out), or as [`locale_of`].
pub(crate) fn data_locale_of(value: &Bound<'_, PyAny>) -> PyResult<Locale> {
    if value.is_instance_of::<PyString>() {
        return ooxml_tools_data::locales::for_import(&value.extract::<String>()?)
            .map_err(|e| PyValueError::new_err(e.to_string()));
    }
    locale_of(value)
}

/// The locales the data tools know by tag alone (`ooxml_data::locales::KNOWN`), in tag
/// order: `(tag, decimal mark, grouping mark, date order)` each. The facade's `LOCALES`.
#[pyfunction]
#[must_use]
pub fn data_locales() -> Vec<(&'static str, char, char, &'static str)> {
    ooxml_tools_data::locales::KNOWN
        .iter()
        .map(|k| (k.tag, k.decimal, k.group, k.date_order))
        .collect()
}

/// A bare language's tag among [`data_locales`]' (`ooxml_data::locales::LANGUAGES`):
/// `(language, tag)` each. The facade's `LANGUAGES`.
#[pyfunction]
#[must_use]
pub fn data_languages() -> Vec<(&'static str, &'static str)> {
    ooxml_tools_data::locales::LANGUAGES.to_vec()
}
