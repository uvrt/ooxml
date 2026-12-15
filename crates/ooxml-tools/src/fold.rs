//! Owns: the loose comparison a label lookup falls back on -- `edit_chart`'s `series` and
//! `category` (ooxml-edit's `_loose`, `charts/actions.py`) and a deck table's row and column
//! labels (pptx-agent 0.1's `labels._loose`), one rule: NFKC, then Python's `str.casefold`, as
//! Python 3.12's `unicodedata` (Unicode 15.0) folds ([`ooxml_base::pystr::casefold`]) -- or no
//! answer where this port's newer Unicode data could fold a character Unicode 15.0 had not
//! assigned otherwise.
//!
//! Must not: collapse whitespace (the caller has, `py_flat`) or match names.

use ooxml_base::pystr::casefold;
use unicode_normalization::UnicodeNormalization;

/// Characters Unicode 15.0 had not assigned that this port's data changes (NFKC, lower
/// case, a combining class, a composition): Python keeps them as they are, so a text that
/// holds one has no answer here.
const NEWER: &[(char, char)] = &[
    ('\u{558}', '\u{558}'),
    ('\u{58B}', '\u{58C}'),
    ('\u{5C8}', '\u{5C9}'),
    ('\u{897}', '\u{897}'),
    ('\u{1ACF}', '\u{1AF0}'),
    ('\u{1C89}', '\u{1C89}'),
    ('\u{209D}', '\u{209F}'),
    ('\u{A7CB}', '\u{A7CC}'),
    ('\u{A7CE}', '\u{A7CE}'),
    ('\u{A7D2}', '\u{A7D2}'),
    ('\u{A7D4}', '\u{A7D4}'),
    ('\u{A7DA}', '\u{A7DA}'),
    ('\u{A7DC}', '\u{A7DD}'),
    ('\u{A7E2}', '\u{A7E2}'),
    ('\u{A7F1}', '\u{A7F1}'),
    ('\u{AB6C}', '\u{AB6D}'),
    ('\u{105D2}', '\u{105D2}'),
    ('\u{105DA}', '\u{105DA}'),
    ('\u{107BB}', '\u{107BF}'),
    ('\u{10D50}', '\u{10D65}'),
    ('\u{10D69}', '\u{10D6D}'),
    ('\u{10ECB}', '\u{10ECF}'),
    ('\u{10EF0}', '\u{10EFB}'),
    ('\u{11382}', '\u{11382}'),
    ('\u{11384}', '\u{11384}'),
    ('\u{1138B}', '\u{1138B}'),
    ('\u{11390}', '\u{11390}'),
    ('\u{113C2}', '\u{113C2}'),
    ('\u{113CE}', '\u{113D0}'),
    ('\u{1611E}', '\u{1611E}'),
    ('\u{16129}', '\u{16129}'),
    ('\u{1612F}', '\u{1612F}'),
    ('\u{16D63}', '\u{16D63}'),
    ('\u{16D67}', '\u{16D67}'),
    ('\u{16EA0}', '\u{16EB8}'),
    ('\u{1B123}', '\u{1B126}'),
    ('\u{1CCD6}', '\u{1CCF9}'),
    ('\u{1D127}', '\u{1D128}'),
    ('\u{1D250}', '\u{1D252}'),
    ('\u{1D25B}', '\u{1D25C}'),
    ('\u{1D25F}', '\u{1D25F}'),
    ('\u{1D280}', '\u{1D281}'),
    ('\u{1D6A6}', '\u{1D6A6}'),
    ('\u{1DF40}', '\u{1DF40}'),
    ('\u{1DF48}', '\u{1DF48}'),
    ('\u{1DF4A}', '\u{1DF4A}'),
    ('\u{1DF4D}', '\u{1DF4D}'),
    ('\u{1DF51}', '\u{1DF51}'),
    ('\u{1DF68}', '\u{1DF68}'),
    ('\u{1DF6A}', '\u{1DF6A}'),
    ('\u{1DF6C}', '\u{1DF6C}'),
    ('\u{1DF6E}', '\u{1DF6E}'),
    ('\u{1DF72}', '\u{1DF72}'),
    ('\u{1DF74}', '\u{1DF74}'),
    ('\u{1DF76}', '\u{1DF76}'),
    ('\u{1DF78}', '\u{1DF78}'),
    ('\u{1DF7A}', '\u{1DF7A}'),
    ('\u{1DF7C}', '\u{1DF7C}'),
    ('\u{1DF7E}', '\u{1DF7E}'),
    ('\u{1DF95}', '\u{1DF95}'),
    ('\u{1DFCD}', '\u{1DFFF}'),
    ('\u{1E5EE}', '\u{1E5EF}'),
    ('\u{1E6E3}', '\u{1E6E3}'),
    ('\u{1E6E6}', '\u{1E6E6}'),
    ('\u{1E6EE}', '\u{1E6EF}'),
    ('\u{1E6F5}', '\u{1E6F5}'),
];

/// `text` folded as `_loose` folds it (after whitespace is collapsed); `None` where a
/// character newer than Unicode 15.0 could make the fold differ from Python's.
pub fn loose(text: &str) -> Option<String> {
    let newer = |c: char| NEWER.iter().any(|&(low, high)| (low..=high).contains(&c));
    if text.chars().any(newer) {
        return None;
    }
    Some(casefold(&text.nfkc().collect::<String>()))
}

#[cfg(test)]
mod tests;
