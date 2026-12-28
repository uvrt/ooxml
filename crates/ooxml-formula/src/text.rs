//! Owns: text where Excel wants a number or a logical value, a value as text, and two values
//! of one kind compared ([`crate::collate`] for texts), as far as Excel for Mac was measured and
//! Excel for Windows is not known to differ; anything else is [`Fault::Unmeasured`].
//!
//! Must not: guess from a language or region: a date, a currency, a grouped or a decimal
//! number in text depends on them.

use crate::collate::{self, Letters};
pub(crate) use crate::collate::{folded, strange};
use crate::lookup::too_long;
use crate::number;
use crate::value::{ExcelError, Fault, Value};
use std::cmp::Ordering;
use std::sync::Arc;

/// Words a number, a date or an amount may hold: of these a text's letters are, or begin
/// with (the months of English, Dutch, French, German, Spanish and Italian). With any other
/// word it is text: measured in en-US, taken to be so elsewhere.
const EXACT: [&str; 11] = ["e", "a", "p", "am", "pm", "eur", "usd", "gbp", "chf", "kr", "fr"];
const MONTHS: [&str; 29] = [
    "jan", "feb", "fev", "mar", "mrt", "apr", "avr", "abr", "may", "mei", "mai", "mag", "jun", "jui", "jul", "giu",
    "lug", "aug", "aou", "ago", "sep", "set", "oct", "okt", "ott", "nov", "dec", "dez", "dic",
];

/// What a text is where a number would do too.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Reading {
    Number(f64),
    /// A date, an amount or a number with decimals in some region.
    Unsure,
    Words,
}

/// `point`: the region writes decimals after a `.`.
pub(crate) fn reading(text: &str, point: bool) -> Reading {
    if !text.chars().any(char::is_numeric) {
        return Reading::Words;
    }
    if let Some(n) = plain(text, point) {
        return Reading::Number(n);
    }
    let words = text.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty());
    let other = |word: &str| {
        let lower = word.to_ascii_lowercase();
        word.is_ascii() && !EXACT.contains(&lower.as_str()) && !MONTHS.iter().any(|m| lower.starts_with(m))
    };
    if words.into_iter().any(other) {
        Reading::Words
    } else {
        Reading::Unsure
    }
}

/// The number `text` spells, where every region reads it alike: whole digits with a sign, an
/// exponent or a percent sign. Text without a digit is `#VALUE!`.
pub(crate) fn number(text: &str) -> Result<f64, Fault> {
    if !text.chars().any(char::is_numeric) {
        return Err(Fault::Error(ExcelError::Value));
    }
    plain(text, false).ok_or(Fault::Unmeasured("text_number"))
}

/// `point`: decimals after a `.` too, where the region writes them so.
fn plain(text: &str, point: bool) -> Option<f64> {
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
        None => match text.split_once('.').filter(|_| point) {
            Some((whole, decimals)) => digits(whole) && digits(decimals),
            None => digits(text),
        },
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

/// The most characters (UTF-16 units) of a cell's text.
pub(crate) const MAX_TEXT: usize = 32_767;

/// Whether a text is longer than a cell's may be.
pub(crate) fn past(text: &str) -> bool {
    text.len() > MAX_TEXT && text.encode_utf16().count() > MAX_TEXT
}

/// A value as `&` joins it, put after `text`; `en_us` as [`crate::Setup::en_us`].
pub(crate) fn push(text: &mut String, value: &Value, en_us: bool) -> Result<(), Fault> {
    match value {
        Value::Text(t) => text.push_str(t),
        Value::Number(n) => {
            let number = number::text(*n);
            if !en_us && number.contains('.') {
                return Err(Fault::Unmeasured("number_text"));
            }
            text.push_str(&number);
        }
        Value::Bool(b) => text.push_str(if *b { "TRUE" } else { "FALSE" }),
        Value::Error(e) => return Err(Fault::Error(*e)),
        Value::Blank | Value::NotCalculated(_) => {}
    }
    Ok(())
}

/// The text a value is.
pub(crate) fn of(value: &Value, en_us: bool) -> Result<Arc<str>, Fault> {
    if let Value::Text(t) = value {
        return Ok(Arc::clone(t));
    }
    let mut text = String::new();
    push(&mut text, value, en_us)?;
    Ok(text.into())
}

/// Whether two texts are equal ([`collate::equal`]).
pub(crate) fn equal(a: &str, b: &str) -> Result<bool, Fault> {
    collate::equal(a, b).map_err(|_| Fault::Unmeasured("text_compare"))
}

/// Whether a text is like a pattern ([`collate::like`]).
pub(crate) fn like(pattern: &str, text: &str, steps: &mut usize) -> Result<bool, Fault> {
    collate::like(pattern, text, steps).map_err(|_| Fault::Unmeasured("text_compare"))
}

/// How two texts are ordered ([`collate::order`]).
pub(crate) fn order(a: &str, b: &str, letters: Letters) -> Result<Ordering, Fault> {
    collate::order(a, b, letters).map_err(|_| Fault::Unmeasured("text_order"))
}

/// How two values of one kind are ordered, to the bit; `Err` where text was not measured.
pub(crate) fn ordered(a: &Value, b: &Value, letters: Letters) -> Result<Ordering, Fault> {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => Ok(a.partial_cmp(b).unwrap_or(Ordering::Equal)),
        (Value::Bool(a), Value::Bool(b)) => Ok(a.cmp(b)),
        (Value::Text(a), Value::Text(b)) if equal(a, b)? => Ok(Ordering::Equal),
        // `MATCH` passes over a text longer than a formula may look for (measured of one)
        (Value::Text(a), Value::Text(b)) if too_long(a) || too_long(b) => Err(Fault::Unmeasured("text_order")),
        (Value::Text(a), Value::Text(b)) => order(a, b, letters),
        _ => Err(Fault::Unmeasured("kinds")),
    }
}

/// Whether two values of one kind are the same, a number to the bit.
pub(crate) fn same(a: &Value, b: &Value) -> Result<bool, Fault> {
    match (a, b) {
        (Value::Text(a), Value::Text(b)) => equal(a, b),
        _ => Ok(a == b),
    }
}
