//! Owns: text where Excel wants a number or a logical value, and two texts compared, as far
//! as Excel for Mac was measured and Excel for Windows is not known to differ; anything else
//! is [`Fault::Unmeasured`].
//!
//! Must not: guess from a language or region: a date, a currency, a grouped or a decimal
//! number in text depends on them.

use crate::number;
use crate::value::{ExcelError, Fault};
use ooxml_base::pystr::casefold;
use std::cmp::Ordering;

/// The number `text` spells, where every region reads it alike: whole digits with a sign, an
/// exponent or a percent sign. Text without a digit is `#VALUE!`.
pub(crate) fn number(text: &str) -> Result<f64, Fault> {
    if !text.chars().any(char::is_numeric) {
        return Err(Fault::Error(ExcelError::Value));
    }
    plain(text).ok_or(Fault::Unmeasured("text_number"))
}

fn plain(text: &str) -> Option<f64> {
    let text = text.trim_matches(' ');
    let (text, percent) = match text.strip_suffix('%') {
        Some(rest) => (rest.trim_end_matches(' '), true),
        None => (text, false),
    };
    let (negative, text) = match text.strip_prefix(['-', '+']) {
        Some(rest) => (text.starts_with('-'), rest.trim_start_matches(' ')),
        None => (false, text),
    };
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let whole = match text.split_once(['e', 'E']) {
        Some((whole, power)) => digits(whole) && digits(power.strip_prefix(['-', '+']).unwrap_or(power)),
        None => digits(text),
    };
    let value = if whole { number::read(text)? } else { return None };
    let value = if percent { value / 100.0 } else { value };
    Some(number::flushed(if negative { -value } else { value }))
}

/// `TRUE` or `FALSE`, case aside; `None` for any other text.
pub(crate) fn logical(text: &str) -> Option<bool> {
    let is = |word: &str| text.eq_ignore_ascii_case(word);
    is("true").then_some(true).or_else(|| is("false").then_some(false))
}

/// Whether two texts are equal, case aside: ASCII, the letters of Latin-1 and Latin
/// Extended-A, dashes, typographic quotes and the euro sign, each measured. Beyond them Excel
/// also takes some characters for others (`²` for 2, a no-break space for a space).
pub(crate) fn equal(a: &str, b: &str) -> Result<bool, Fault> {
    if a.eq_ignore_ascii_case(b) {
        Ok(true)
    } else if a.is_ascii() && b.is_ascii() {
        Ok(false)
    } else if a.chars().chain(b.chars()).all(measured) {
        Ok(casefold(a) == casefold(b))
    } else {
        Err(Fault::Unmeasured("text_compare"))
    }
}

fn measured(c: char) -> bool {
    // these letters stand for other letters, not all measured
    let apart = matches!(c, '×' | '÷' | 'İ' | 'ı' | 'Ĳ' | 'ĳ' | 'Ŀ' | 'ŀ' | 'ŉ' | 'ſ');
    c.is_ascii() || (('À'..='ž').contains(&c) && !apart) || "–—‘’“”€".contains(c)
}

/// How two texts that are not equal are ordered, case aside: where they first differ, both
/// are ASCII letters or digits, or one ends. Windows sorts `-` and `'` apart from the Mac,
/// and other marks were measured on the Mac only.
pub(crate) fn order(a: &str, b: &str) -> Result<Ordering, Fault> {
    let unmeasured = Err(Fault::Unmeasured("text_order"));
    if [a, b].iter().any(|t| !t.is_ascii() || t.contains(['-', '\''])) {
        return unmeasured;
    }
    let lower = |b: u8| b.to_ascii_lowercase();
    match a.bytes().map(lower).zip(b.bytes().map(lower)).find(|(x, y)| x != y) {
        Some((x, y)) if x.is_ascii_alphanumeric() && y.is_ascii_alphanumeric() => Ok(x.cmp(&y)),
        Some(_) => unmeasured,
        None => Ok(a.len().cmp(&b.len())),
    }
}
