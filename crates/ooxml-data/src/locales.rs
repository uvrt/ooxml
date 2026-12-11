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

/// `(tag, decimal, group, date order)`, in tag order.
const TABLE: [(&str, char, char, &str); 29] = [
    ("cs-CZ", ',', '\u{a0}', "dmy"),
    ("da-DK", ',', '.', "dmy"),
    ("de-DE", ',', '.', "dmy"),
    ("en-AU", '.', ',', "dmy"),
    ("en-CA", '.', ',', "ymd"),
    ("en-GB", '.', ',', "dmy"),
    ("en-IE", '.', ',', "dmy"),
    ("en-IN", '.', ',', "dmy"),
    ("en-NZ", '.', ',', "dmy"),
    ("en-US", '.', ',', "mdy"),
    ("es-ES", ',', '.', "dmy"),
    ("es-MX", '.', ',', "dmy"),
    ("fi-FI", ',', '\u{a0}', "dmy"),
    ("fr-BE", ',', '\u{202f}', "dmy"),
    ("fr-CA", ',', '\u{a0}', "ymd"),
    ("fr-FR", ',', '\u{202f}', "dmy"),
    ("it-IT", ',', '.', "dmy"),
    ("ja-JP", '.', ',', "ymd"),
    ("ko-KR", '.', ',', "ymd"),
    ("nb-NO", ',', '\u{a0}', "dmy"),
    ("nl-BE", ',', '.', "dmy"),
    ("nl-NL", ',', '.', "dmy"),
    ("pl-PL", ',', '\u{a0}', "dmy"),
    ("pt-BR", ',', '.', "dmy"),
    ("pt-PT", ',', '\u{a0}', "dmy"),
    ("sv-SE", ',', '\u{a0}', "ymd"),
    ("tr-TR", ',', '.', "dmy"),
    ("zh-CN", '.', ',', "ymd"),
    ("zh-TW", '.', ',', "ymd"),
];

/// A bare language's CLDR default region.
const DEFAULTS: [(&str, &str); 18] = [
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
    let mut tags: Vec<&str> = TABLE.iter().map(|(t, ..)| *t).collect();
    tags.sort_unstable();
    tags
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
    let looked = DEFAULTS
        .iter()
        .find(|(language, _)| *language == tag)
        .map_or(tag.as_str(), |(_, full)| *full);
    let Some(&(_, decimal, group, order)) = TABLE.iter().find(|(t, ..)| *t == looked) else {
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
        for (tag, decimal, group, order) in TABLE {
            assert!(Locale::new(decimal, group, order, tag, ';').is_ok(), "{tag}");
            assert!(DEFAULTS.iter().all(|(_, full)| TABLE.iter().any(|(t, ..)| t == full)));
        }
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
