//! Owns: the lexical rules every address form shares -- whether text is a cell on the grid,
//! cells, whole columns or whole rows as an address spells them; whether a sheet name is
//! quoted ([`needs_quotes`], measured in Excel); and the rules for a table's, a defined
//! name's or a dataset's name ([`is_name`], [`is_address_name`], [`is_dataset_id`],
//! [`is_ref_name`]).
//!
//! Must not: build an address (that is `parse`'s) or write one (that is
//! `format`'s).
//!
//! Character classes are Python's, as xlsx-agent 0.1 reads them ([`ooxml_base::pystr`]):
//! `str.isalpha`, `str.isdecimal`, `str.isdigit`, `str.isspace`, a combining mark's
//! category, and NFKC.

use super::grid::{MAX_COLUMN, MAX_ROW};
use ooxml_base::pystr::py_space;
use ooxml_base::pystr::{is_alpha, is_decimal, is_digit, is_mark};
use unicode_normalization::UnicodeNormalization;

/// The most characters of a name this library makes: the length ECMA-376 encourages an
/// implementation to support (§18.17, "Names").
pub const MAX_NAME: usize = 255;

/// The most digits of a `C<n>` name Excel was seen to quote: `C1000000` is quoted,
/// `C99999999` bare; the bound between was not measured, so up to seven digits are quoted.
const R1C1_COLUMN_DIGITS: usize = 7;

/// What `TRUE` and `FALSE` are, upper case.
const BOOLEANS: [&str; 2] = ["TRUE", "FALSE"];

/// Characters a bare sheet name may not hold: they delimit, or Excel never allows them.
pub(super) const NOT_IN_BARE_SHEET: &[char] = &['\'', '!', '[', ']', ':', '*', '?', '/', '\\'];

/// Characters a table, name, region or dataset id may not hold in an address: the address
/// uses them.
pub(super) const NOT_IN_NAME: &[char] = &['[', ']', '/', '!', '\''];

/// A ref's name, as ooxml-edit's `REF` reads it.
pub(super) const REF_PATTERN: &str = "^[a-z][a-z0-9_]{0,31}$";

/// The value of ASCII `digits`, saturating (a run of digits may be longer than any number
/// it is compared with).
pub(crate) fn number(digits: &str) -> u64 {
    digits.bytes().fold(0u64, |value, b| {
        value.saturating_mul(10).saturating_add(u64::from(b.wrapping_sub(b'0')))
    })
}

/// One to three ASCII letters' column number, past [`MAX_COLUMN`] too (`XFE` is 16385).
pub(crate) fn column_number(letters: &str) -> u32 {
    letters.bytes().fold(0u32, |value, b| {
        value * 26 + u32::from(b.to_ascii_uppercase() - b'A' + 1)
    })
}

/// The count of leading characters of `text` that `accept` takes, at most `most`.
fn leading(text: &str, most: usize, accept: impl Fn(u8) -> bool) -> usize {
    text.bytes().take(most + 1).take_while(|&b| accept(b)).count()
}

/// `\$?([A-Za-z]{1,3})\$?([0-9]{1,7})` at the start of `text`: the letters, the digits and
/// what follows. The letters are taken greedily, as nothing after them can be a letter.
fn cell_at(text: &str) -> Option<(&str, &str, &str)> {
    let rest = text.strip_prefix('$').unwrap_or(text);
    let count = leading(rest, 3, |b| b.is_ascii_alphabetic());
    if !(1..=3).contains(&count) {
        return None;
    }
    let (letters, rest) = rest.split_at(count);
    let rest = rest.strip_prefix('$').unwrap_or(rest);
    let count = leading(rest, 7, |b| b.is_ascii_digit());
    if !(1..=7).contains(&count) {
        return None;
    }
    let (digits, rest) = rest.split_at(count);
    Some((letters, digits, rest))
}

/// A cell's letters and digits, `$` allowed: the whole of `text`.
pub(crate) fn cell_parts(text: &str) -> Option<(&str, &str)> {
    match cell_at(text)? {
        (letters, digits, "") => Some((letters, digits)),
        _ => None,
    }
}

/// A cell's letters and digits as written.
pub(super) type CellText<'a> = (&'a str, &'a str);

/// A cell, or two cells and `:` between: the whole of `text` (0.1's `_CELLS`).
pub(super) fn cells(text: &str) -> Option<(CellText<'_>, Option<CellText<'_>>)> {
    let (letters, digits, rest) = cell_at(text)?;
    if rest.is_empty() {
        return Some(((letters, digits), None));
    }
    let last = cell_parts(rest.strip_prefix(':')?)?;
    Some(((letters, digits), Some(last)))
}

/// One to `most` characters `accept` takes, after an optional `$`: the whole of `text`.
fn whole_part(text: &str, most: usize, accept: fn(u8) -> bool) -> Option<&str> {
    let text = text.strip_prefix('$').unwrap_or(text);
    let count = leading(text, most, accept);
    ((1..=most).contains(&count) && count == text.len()).then_some(text)
}

/// Whole columns, `A:C`, `$` allowed: the whole of `text` (0.1's `_COLUMNS`).
pub(super) fn columns(text: &str) -> Option<(&str, &str)> {
    let (first, last) = text.split_once(':')?;
    let letters = |b: u8| b.is_ascii_alphabetic();
    Some((whole_part(first, 3, letters)?, whole_part(last, 3, letters)?))
}

/// Whole rows, `2:5`, `$` allowed: the whole of `text` (0.1's `_ROWS`).
pub(super) fn rows(text: &str) -> Option<(&str, &str)> {
    let (first, last) = text.split_once(':')?;
    let digits = |b: u8| b.is_ascii_digit();
    Some((whole_part(first, 7, digits)?, whole_part(last, 7, digits)?))
}

/// `text` is an A1 reference to a cell on Excel's grid (`$` allowed).
fn on_grid(text: &str) -> bool {
    cell_parts(text).is_some_and(|(letters, digits)| {
        column_number(letters) <= MAX_COLUMN && (1..=u64::from(MAX_ROW)).contains(&number(digits))
    })
}

/// `text` is ASCII digits only (possibly none).
fn all_digits(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_digit())
}

/// `upper` (upper case) is an R1C1 reference as Excel quotes one in a sheet name: `R`, `C`,
/// `RC`, `R2`, `C3`, `R1C1` (`R0` and `R1048577` are not).
fn is_r1c1(upper: &str) -> bool {
    if let Some(rest) = upper.strip_prefix('R') {
        let digits_end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let (digits, after) = rest.split_at(digits_end);
        if let Some(column) = after.strip_prefix('C') {
            if all_digits(column) {
                return true;
            }
        }
        if after.is_empty() {
            return digits.is_empty() || (1..=u64::from(MAX_ROW)).contains(&number(digits));
        }
        return false;
    }
    if let Some(digits) = upper.strip_prefix('C') {
        if all_digits(digits) {
            return digits.is_empty() || (digits.len() <= R1C1_COLUMN_DIGITS && number(digits) >= 1);
        }
    }
    false
}

/// `[Rr][0-9]*(?:[Cc][0-9]*)?|[Cc][0-9]*`, the whole of `text`: an R1C1 reference, any case.
fn r1c1_like(text: &str) -> bool {
    let digits = |text: &str| text.trim_start_matches(|c: char| c.is_ascii_digit()).to_owned();
    match text.strip_prefix(['R', 'r']) {
        Some(rest) => {
            let rest = digits(rest);
            match rest.strip_prefix(['C', 'c']) {
                Some(column) => digits(column).is_empty(),
                None => rest.is_empty(),
            }
        }
        None => text
            .strip_prefix(['C', 'c'])
            .is_some_and(|column| digits(column).is_empty()),
    }
}

/// The number at the start of `upper` after `prefix` (one or more digits), and whether
/// anything follows it.
fn leading_reference(upper: &str, prefix: &str) -> Option<(u64, bool)> {
    let rest = upper.strip_prefix(prefix)?;
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    let (digits, after) = rest.split_at(end);
    (end > 0).then(|| (number(digits), !after.is_empty()))
}

/// `text`, a sheet name, is something else in a formula unless it is quoted.
fn reads_as_other(text: &str) -> bool {
    let upper = text.to_uppercase();
    if BOOLEANS.contains(&upper.as_str()) || on_grid(text) || is_r1c1(&upper) {
        return true;
    }
    // R<n> or (R)C<n> with more after it: R1x, C1x, RC1x.
    if let Some((row, more)) = leading_reference(&upper, "R") {
        if more && (1..=u64::from(MAX_ROW)).contains(&row) {
            return true;
        }
    }
    let column = leading_reference(&upper, "RC").or_else(|| leading_reference(&upper, "C"));
    if let Some((column, more)) = column {
        if more && (1..=u64::from(MAX_COLUMN)).contains(&column) {
            return true;
        }
    }
    if let Some((head, _)) = text.split_once('.') {
        let head_upper = head.to_uppercase();
        return !text.is_ascii()
            || text.starts_with('_')
            || text.matches('.').count() > 1
            || head.chars().any(is_digit)
            || BOOLEANS.contains(&head_upper.as_str())
            || is_r1c1(&head_upper);
    }
    false
}

/// Whether a sheet name is quoted in an address: as Excel quotes it in the formulas it
/// writes, measured (Excel for Mac 16.106, 2026-10-27, 253 names), and quoted too where
/// Excel was not measured or is irregular, as Excel reads every name quoted.
///
/// Bare when every rule holds: the first character an ASCII letter, `_` or a letter of any
/// script; the rest ASCII letters and digits, `_`, `.`, letters, decimal digits and
/// combining marks; not a cell on the grid (`A1`, `XFD9`; `XFE1`, `AB0` and `A1048577` are
/// off it), not TRUE or FALSE, case aside; not an R1C1 reference (`R`, `C`, `RC`, `R2`,
/// `C3`, `R1C1`) and not beginning with one that has a row or column (`R1x`, `C1x`,
/// `RC1x`); a `.` only once, not in a name starting with `_`, nor after a part holding a
/// digit (`Q3.sales`) or naming a boolean or an R1C1 reference, nor in a name that is not
/// ASCII. The tests on the grid, booleans and R1C1 are made of the name's compatibility
/// form too (NFKC: `Ａ１` is read as `A1`).
#[must_use]
pub fn needs_quotes(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return true;
    };
    let bare_ascii = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
    let first_bare = if first.is_ascii() {
        bare_ascii(first) && !first.is_ascii_digit() && first != '.'
    } else {
        is_alpha(first)
    };
    if !first_bare {
        return true;
    }
    for c in chars {
        if bare_ascii(c) {
            continue;
        }
        if c.is_ascii() || !(is_alpha(c) || is_decimal(c) || is_mark(c)) {
            return true;
        }
    }
    let folded: String = name.nfkc().collect();
    reads_as_other(name) || (folded != name && reads_as_other(&folded))
}

/// Whether `name` is a name as ECMA-376 Part 1, §18.17 ("Names") defines one: a letter,
/// `_` or `\` first; then letters, the digits 0-9, `_` and `.`; not `TRUE` or `FALSE`; not a
/// cell reference on the grid nor an R1C1 one; at most [`MAX_NAME`] characters. What a name
/// this library makes must be; a file's own names may be more.
#[must_use]
pub fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if name.chars().count() > MAX_NAME || !(is_alpha(first) || first == '_' || first == '\\') {
        return false;
    }
    if !chars.all(|c| is_alpha(c) || c.is_ascii_digit() || c == '_' || c == '.') {
        return false;
    }
    let upper = name.to_uppercase();
    !(BOOLEANS.contains(&upper.as_str()) || r1c1_like(name) || on_grid(name))
}

/// Whether `name` can stand in a `t:` address: non-empty, no white space or control
/// character, none of `[ ] / ! '`, not starting with `#`.
#[must_use]
pub fn is_address_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('#') && !name.chars().any(not_in_name)
}

/// A character a name in an address may not hold.
pub(super) fn not_in_name(c: char) -> bool {
    py_space(c) || u32::from(c) < 32 || NOT_IN_NAME.contains(&c)
}

/// Whether `id` is a dataset id (ooxml-edit's `DATASET_ID`): a letter or `_`, then letters,
/// digits, `_`, `.` and `-`; at most 64 characters; case counts.
#[must_use]
pub fn is_dataset_id(id: &str) -> bool {
    let mut bytes = id.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && id.len() <= 64
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// Whether `name` is a ref's name as ooxml-edit's `REF` matches it ([`REF_PATTERN`]): a
/// lower-case letter, then lower-case letters, digits and `_`, at most 32 characters. As
/// Python's `$`, the pattern's end also matches before one final line feed.
#[must_use]
pub fn is_ref_name(name: &str) -> bool {
    let name = name.strip_suffix('\n').unwrap_or(name);
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && name.len() <= 32
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// The candidates nearest `name`, matched case aside (at most five); every candidate (up to
/// 50) when none is near (0.1's `address.nearest`).
#[must_use]
pub fn nearest(name: &str, candidates: &[&str]) -> Vec<String> {
    let mut folded: Vec<(String, &str)> = Vec::new();
    for candidate in candidates {
        let key = ooxml_base::pystr::casefold(candidate);
        if !folded.iter().any(|(k, _)| *k == key) {
            folded.push((key, candidate));
        }
    }
    let keys: Vec<&str> = folded.iter().map(|(k, _)| k.as_str()).collect();
    let close = ooxml_base::difflib::close::close_matches(&ooxml_base::pystr::casefold(name), &keys, 5, 0.5);
    if close.is_empty() {
        return candidates.iter().take(50).map(|c| (*c).to_owned()).collect();
    }
    close
        .iter()
        .filter_map(|m| folded.iter().find(|(k, _)| k == m).map(|(_, c)| (*c).to_owned()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r1c1_references_are_read_as_excel_quotes_them() {
        for upper in ["R", "C", "RC", "R2", "C3", "R1C1", "RC1", "R1C", "C1000000", "R1048576"] {
            assert!(is_r1c1(upper), "{upper}");
        }
        for upper in ["R0", "C0", "R1048577", "C99999999", "RX", "R1X"] {
            assert!(!is_r1c1(upper), "{upper}");
        }
    }

    #[test]
    fn the_lexical_forms_take_the_whole_text() {
        assert_eq!(cells("$a$1:B2"), Some((("a", "1"), Some(("B", "2")))));
        assert_eq!(cells("ABCD1"), None);
        assert_eq!(cells("A1:"), None);
        assert_eq!(columns("$C:a"), Some(("C", "a")));
        assert_eq!(rows("$5:2"), Some(("5", "2")));
        assert_eq!(rows("5:"), None);
        assert!(r1c1_like("r1c") && r1c1_like("C") && !r1c1_like("RX") && !r1c1_like(""));
    }
}
