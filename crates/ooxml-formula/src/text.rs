//! Owns: text where Excel wants a number or a logical value, a value as text, and two texts
//! compared, as far as Excel for Mac was measured and Excel for Windows is not known to
//! differ; anything else is [`Fault::Unmeasured`].
//!
//! Must not: guess from a language or region: a date, a currency, a grouped or a decimal
//! number in text depends on them.

use crate::number;
use crate::value::{ExcelError, Fault, Value};
use ooxml_base::pystr::casefold;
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

/// Whether a text holds characters [`equal`] was not measured with.
pub(crate) fn strange(text: &str) -> bool {
    !text.is_ascii() && !text.chars().all(measured)
}

/// The text two that are [`equal`] share.
pub(crate) fn folded(text: &Arc<str>) -> Arc<str> {
    if text.is_ascii() || strange(text) {
        if text.bytes().any(|b| b.is_ascii_uppercase()) {
            text.to_ascii_lowercase().into()
        } else {
            Arc::clone(text)
        }
    } else {
        casefold(text).into()
    }
}

/// How two values of one kind are ordered, to the bit; `Err` where text was not measured.
pub(crate) fn ordered(a: &Value, b: &Value) -> Result<Ordering, Fault> {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => Ok(a.partial_cmp(b).unwrap_or(Ordering::Equal)),
        (Value::Bool(a), Value::Bool(b)) => Ok(a.cmp(b)),
        (Value::Text(a), Value::Text(b)) if equal(a, b)? => Ok(Ordering::Equal),
        (Value::Text(a), Value::Text(b)) => order(a, b),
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

/// Whether a text is like a pattern, case aside: `*` any characters, `?` one, `~` the next
/// one as it is. `steps` grows by the characters compared: up to one of the pattern's for
/// each of the text's, where the pattern begins again at each.
pub(crate) fn like(pattern: &str, text: &str, steps: &mut usize) -> Result<bool, Fault> {
    if !pattern.contains('~') && pattern.eq_ignore_ascii_case(text) {
        return Ok(true);
    }
    enum Piece {
        Any,
        One,
        Is(char),
    }
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let mut pieces = Vec::new();
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        pieces.extend(match c {
            '*' => Some(Piece::Any),
            '?' => Some(Piece::One),
            '~' => chars.next().map(|c| Piece::Is(lower(c))),
            c => Some(Piece::Is(lower(c))),
        });
    }
    if pieces.iter().all(|p| matches!(p, Piece::Any)) && !pieces.is_empty() {
        return Ok(true);
    }
    // one character is one that is measured, and folds to one
    if [pattern, text].iter().any(|t| strange(t) || t.contains('ß')) {
        return Err(Fault::Unmeasured("text_compare"));
    }
    let text: Vec<char> = text.chars().map(lower).collect();
    let (mut at, mut next, mut back) = (0, 0, None);
    while let Some(c) = text.get(at) {
        *steps += 1;
        match pieces.get(next) {
            Some(Piece::Any) => {
                back = Some((next, at));
                next += 1;
                continue;
            }
            Some(Piece::One) => {}
            Some(Piece::Is(p)) if p == c => {}
            _ => match &mut back {
                Some((any, from)) => {
                    // the last `*` takes one more
                    *from += 1;
                    (at, next) = (*from, *any + 1);
                    continue;
                }
                None => return Ok(false),
            },
        }
        (at, next) = (at + 1, next + 1);
    }
    let left = pieces.get(next..).unwrap_or_default();
    Ok(left.iter().all(|p| matches!(p, Piece::Any)))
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
