//! Owns: the ways of a user's locale an import reads by its BCP 47 tag alone
//! ([`for_import`]): its decimal mark, grouping mark and date order, from the Unicode CLDR
//! (version [`CLDR_VERSION`]: each locale's `latn` decimal and group symbols, and the order of
//! day, month and year in its short date pattern) -- the state of the art an export's reader
//! follows (user ruling 2026-12-11), never Office's. A year-first order reads month first
//! ([`crate::Import::user_locale`]). A bare language is its CLDR default region's (`nl`:
//! `nl-NL`).
//!
//! Unicode data: Copyright (c) 1991-2025 Unicode, Inc., under the Unicode License v3
//! (DEPENDENCIES.md).
//!
//! Must not: grow into every locale (a caller with another builds its `Locale`), or decide a
//! document's separators: Office's own locale data is measured, not taken from here.

use ooxml_numfmt::{canonical_language, Locale};
use std::borrow::Cow;

/// The CLDR release the table is taken from.
pub const CLDR_VERSION: &str = "47";

/// A locale whose ways an import knows by its tag alone: CLDR's decimal and grouping marks
/// and the order of day, month and year in its short date pattern (`dmy`, `mdy` or `ymd`;
/// an import reads `ymd` as month first).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownLocale {
    /// Its BCP 47 tag, canonical (`nl-BE`).
    pub tag: &'static str,
    /// Its decimal mark.
    pub decimal: char,
    /// Its grouping mark.
    pub group: char,
    /// Its date order.
    pub date_order: &'static str,
}

const fn known(tag: &'static str, decimal: char, group: char, date_order: &'static str) -> KnownLocale {
    KnownLocale {
        tag,
        decimal,
        group,
        date_order,
    }
}

/// The locales [`for_import`] knows by tag, in tag order: the one table the tag's ways come
/// from (and the Python facade's `LOCALES`).
pub const KNOWN: [KnownLocale; 29] = [
    known("cs-CZ", ',', '\u{a0}', "dmy"),
    known("da-DK", ',', '.', "dmy"),
    known("de-DE", ',', '.', "dmy"),
    known("en-AU", '.', ',', "dmy"),
    known("en-CA", '.', ',', "ymd"),
    known("en-GB", '.', ',', "dmy"),
    known("en-IE", '.', ',', "dmy"),
    known("en-IN", '.', ',', "dmy"),
    known("en-NZ", '.', ',', "dmy"),
    known("en-US", '.', ',', "mdy"),
    known("es-ES", ',', '.', "dmy"),
    known("es-MX", '.', ',', "dmy"),
    known("fi-FI", ',', '\u{a0}', "dmy"),
    known("fr-BE", ',', '\u{202f}', "dmy"),
    known("fr-CA", ',', '\u{a0}', "ymd"),
    known("fr-FR", ',', '\u{202f}', "dmy"),
    known("it-IT", ',', '.', "dmy"),
    known("ja-JP", '.', ',', "ymd"),
    known("ko-KR", '.', ',', "ymd"),
    known("nb-NO", ',', '\u{a0}', "dmy"),
    known("nl-BE", ',', '.', "dmy"),
    known("nl-NL", ',', '.', "dmy"),
    known("pl-PL", ',', '\u{a0}', "dmy"),
    known("pt-BR", ',', '.', "dmy"),
    known("pt-PT", ',', '\u{a0}', "dmy"),
    known("sv-SE", ',', '\u{a0}', "ymd"),
    known("tr-TR", ',', '.', "dmy"),
    known("zh-CN", '.', ',', "ymd"),
    known("zh-TW", '.', ',', "ymd"),
];

/// A bare language's CLDR default region: `(language, tag)`, the tag one of [`KNOWN`].
pub const LANGUAGES: [(&str, &str); 18] = [
    ("cs", "cs-CZ"),
    ("da", "da-DK"),
    ("de", "de-DE"),
    ("en", "en-US"),
    ("es", "es-ES"),
    ("fi", "fi-FI"),
    ("fr", "fr-FR"),
    ("it", "it-IT"),
    ("ja", "ja-JP"),
    ("ko", "ko-KR"),
    ("nb", "nb-NO"),
    ("nl", "nl-NL"),
    ("pl", "pl-PL"),
    ("pt", "pt-BR"),
    ("sv", "sv-SE"),
    ("tr", "tr-TR"),
    ("zh", "zh-CN"),
    ("no", "nb-NO"),
];

/// Why a tag gives no import locale.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImportLocaleError {
    /// Not a BCP 47 tag.
    #[error("{0}")]
    Tag(String),
    /// A tag the table does not hold: the tags it does.
    #[error(
        "{tag} is not a locale whose ways the data tools know; give one of {known} or a Locale with its \
         decimal_separator and date_order"
    )]
    Unknown {
        /// The tag, canonical.
        tag: String,
        /// The tags known, comma separated.
        known: String,
    },
}

/// The tags [`for_import`] knows, in order.
#[must_use]
pub fn import_tags() -> Vec<&'static str> {
    KNOWN.iter().map(|k| k.tag).collect()
}

/// The locale an import reads as the user's when the caller gives `tag` alone: CLDR's
/// decimal mark, grouping mark and date order for it (see the module's notes), its
/// language the tag as given (canonical), its list separator `;` where the decimal mark is a
/// comma, else `,` (an import does not read it).
///
/// # Errors
/// Not a tag; a tag the table does not hold (the known tags named).
pub fn for_import(tag: &str) -> Result<Locale, ImportLocaleError> {
    let tag = canonical_language(tag).map_err(|e| ImportLocaleError::Tag(e.to_string()))?;
    let looked = LANGUAGES
        .iter()
        .find(|(language, _)| *language == tag)
        .map_or(tag.as_str(), |(_, full)| *full);
    let Some(&KnownLocale {
        decimal,
        group,
        date_order: order,
        ..
    }) = KNOWN.iter().find(|k| k.tag == looked)
    else {
        return Err(ImportLocaleError::Unknown {
            tag,
            known: import_tags().join(", "),
        });
    };
    Ok(Locale {
        decimal_separator: decimal,
        thousands_separator: group,
        date_order: Cow::Borrowed(order),
        language: Cow::Owned(tag),
        list_separator: if decimal == ',' { ';' } else { ',' },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_gives_its_cldr_ways_and_a_bare_language_its_default_region() {
        let nl = for_import("nl_be").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((nl.decimal_separator, nl.thousands_separator), (',', '.'));
        assert_eq!((&*nl.date_order, &*nl.language), ("dmy", "nl-BE"));
        let de = for_import("de").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            (de.decimal_separator, &*de.date_order, &*de.language),
            (',', "dmy", "de")
        );
        let us = for_import("en-US").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((us.decimal_separator, &*us.date_order), ('.', "mdy"));
        // every entry is a locale the checked constructor takes
        for k in KNOWN {
            assert!(
                Locale::new(k.decimal, k.group, k.date_order, k.tag, ';').is_ok(),
                "{}",
                k.tag
            );
            assert!(
                for_import(k.tag).is_ok_and(|l| l.decimal_separator == k.decimal),
                "{}",
                k.tag
            );
        }
        assert!(LANGUAGES.iter().all(|(_, full)| KNOWN.iter().any(|k| k.tag == *full)));
        // in tag order, each once: import_tags lists them as they stand
        assert!(KNOWN.windows(2).all(|w| w[0].tag < w[1].tag));
    }

    #[test]
    fn an_unknown_tag_names_the_known_ones_and_the_way_out() {
        let refused = for_import("xx-YY").unwrap_err().to_string();
        assert!(
            refused.contains("xx-YY") && refused.contains("nl-BE") && refused.contains("Locale"),
            "{refused}"
        );
        assert!(matches!(for_import("not a tag"), Err(ImportLocaleError::Tag(_))));
    }
}
