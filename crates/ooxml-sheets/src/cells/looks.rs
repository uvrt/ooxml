//! Owns: what text looks like, as xlsx-agent 0.1 flags it -- a number written out with the
//! locale's separators ([`looks_like_number`]), a real calendar date ([`looks_like_date`]) --
//! what such text reads as when a caller opts in to reading it ([`text_number`],
//! [`text_date`]), whether that depends on a locale not known ([`reads_by_locale`]), and
//! whether a formula calls a volatile function ([`is_volatile`]).
//!
//! Digits are Python's `\d` in a `str` pattern: any script's decimal digits.
//!
//! Must not: read text as a number or date unasked (a reader flags it; a caller coerces).

use super::serial::is_real_day;
use ooxml_base::pystr::py_space;
use ooxml_base::pystr::{decimal_value, is_decimal};
use ooxml_base::LocalMoment;
use ooxml_numfmt::Locale;

/// How a reader reads text as numbers and dates (0.1's locale and reader settings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadSettings {
    /// The separators, the date order and the language of the built-in formats.
    pub locale: Locale,
    /// Whether a number's whole part may be grouped with the thousands separator.
    pub grouping: bool,
    /// Whether text dates other than ISO 8601 are recognised, in the locale's order.
    pub local_dates: bool,
    /// The moment `TODAY` and `NOW` give; `None`: they are not calculated.
    pub now: Option<LocalMoment>,
}

impl Default for ReadSettings {
    fn default() -> Self {
        ReadSettings {
            locale: ooxml_numfmt::EN_US,
            grouping: true,
            local_dates: false,
            now: None,
        }
    }
}

/// The count of leading decimal digits of `text`.
fn digits(text: &[char]) -> usize {
    text.iter().take_while(|c| is_decimal(**c)).count()
}

/// After the whole part: `(D\d*)?` then `([eE][+-]?\d+)?%?`, to the end.
fn rest_of_number(text: &[char], decimal: char) -> bool {
    let mut at = 0;
    if text.first() == Some(&decimal) {
        at = 1 + digits(text.get(1..).unwrap_or_default());
    }
    exponent_and_percent(text.get(at..).unwrap_or_default())
}

fn exponent_and_percent(text: &[char]) -> bool {
    let mut at = 0;
    if matches!(text.first(), Some('e' | 'E')) {
        let mut k = 1;
        if matches!(text.get(1), Some('+' | '-')) {
            k = 2;
        }
        let found = digits(text.get(k..).unwrap_or_default());
        if found > 0 {
            at = k + found;
        }
    }
    matches!(text.get(at..).unwrap_or_default(), [] | ['%'])
}

/// Whether `text` is a number written out with the locale's separators: a sign, a whole
/// part (grouped in threes with the thousands separator when `grouping`), a decimal part, an
/// exponent and a trailing `%` allowed, space around it ignored.
#[must_use]
pub fn looks_like_number(text: &str, settings: &ReadSettings) -> bool {
    let trimmed = text.trim_matches(py_space);
    // Every form starts, after its sign, with a digit or the decimal separator.
    let decimal = settings.locale.decimal_separator;
    let unsigned = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
    if !unsigned.chars().next().is_some_and(|c| c == decimal || is_decimal(c)) {
        return false;
    }
    let stripped: Vec<char> = trimmed.chars().collect();
    let body = match stripped.first() {
        Some('+' | '-') => stripped.get(1..).unwrap_or_default(),
        _ => &stripped,
    };
    // `D\d+` with no whole part.
    if body.first() == Some(&decimal) {
        let found = digits(body.get(1..).unwrap_or_default());
        if found > 0 && exponent_and_percent(body.get(1 + found..).unwrap_or_default()) {
            return true;
        }
    }
    // Grouped: \d{1,3}(?:T\d{3})+, each length the regex may take.
    if settings.grouping {
        let thousands = settings.locale.thousands_separator;
        let lead = digits(body).min(3);
        for first in 1..=lead {
            let mut at = first;
            while body.get(at) == Some(&thousands) && (1..=3).all(|k| body.get(at + k).is_some_and(|c| is_decimal(*c)))
            {
                at += 4;
                if rest_of_number(body.get(at..).unwrap_or_default(), decimal) {
                    return true;
                }
            }
        }
    }
    // Plain: \d+ (every length the regex may backtrack to).
    let whole = digits(body);
    (1..=whole)
        .rev()
        .any(|n| rest_of_number(body.get(n..).unwrap_or_default(), decimal))
}

/// The number `text` writes out, when [`looks_like_number`] says it is one (0.1's
/// `text_number`): the thousands separators dropped, the decimal separator read as a point,
/// a trailing `%` dividing by 100 (`25%` is 0.25, the stored fraction), and the decimal read
/// exactly and rounded once to the nearest double. `None` otherwise, and for a number past
/// the largest double (0.1 raises `OverflowError` there).
#[must_use]
pub fn text_number(text: &str, settings: &ReadSettings) -> Option<f64> {
    if !looks_like_number(text, settings) {
        return None;
    }
    let stripped = text.trim_matches(py_space);
    let (body, hundredths) = match stripped.strip_suffix('%') {
        Some(body) => (body, true),
        None => (stripped, false),
    };
    let locale = &settings.locale;
    let mut plain = String::with_capacity(body.len() + 8);
    for c in body.chars() {
        if settings.grouping && c == locale.thousands_separator {
            continue;
        }
        if c == locale.decimal_separator {
            plain.push('.');
        } else if let Some(d) = decimal_value(c).and_then(|d| char::from_digit(d, 10)) {
            plain.push(d);
        } else {
            plain.push(c);
        }
    }
    let x = if hundredths {
        hundredth(&plain)?
    } else {
        plain.parse::<f64>().ok()?
    };
    x.is_finite().then_some(x)
}

/// Whether `text` is another number, or a number at all, only with a decimal comma: what the
/// default settings (a decimal point) must not read where the locale is not known. `1,234`
/// and `1.234` are one thousand or one and a bit, `1,5` a number or not; `12`, `1.5` and
/// `1,234.5` are one number at most.
#[must_use]
pub fn reads_by_locale(text: &str) -> bool {
    let point = ReadSettings::default();
    let comma = ReadSettings {
        locale: Locale {
            decimal_separator: ',',
            thousands_separator: '.',
            ..ooxml_numfmt::EN_US
        },
        ..ReadSettings::default()
    };
    text_number(text, &comma).is_some_and(|x| text_number(text, &point) != Some(x))
}

/// A decimal's hundredth, read exactly and rounded once: its exponent made two less.
fn hundredth(decimal: &str) -> Option<f64> {
    let (mantissa, exponent) = match decimal.find(['e', 'E']) {
        Some(at) => (decimal.get(..at)?, decimal.get(at + 1..)?),
        None => (decimal, "0"),
    };
    let exponent: i64 = match exponent.parse::<i64>() {
        Ok(e) => e,
        // past i64: as far past either end of the doubles as matters
        Err(_) if exponent.starts_with('-') => i64::MIN / 2,
        Err(_) => i64::MAX / 2,
    };
    format!("{mantissa}e{}", exponent - 2).parse::<f64>().ok()
}

/// The value of a run of decimal digits.
fn value_of(digits: &[char]) -> i64 {
    digits.iter().fold(0i64, |v, c| {
        v.saturating_mul(10)
            .saturating_add(i64::from(decimal_value(*c).unwrap_or(0)))
    })
}

/// `count` decimal digits at `at`.
fn take(text: &[char], at: usize, count: usize) -> Option<&[char]> {
    let found = text.get(at..at + count)?;
    found.iter().all(|c| is_decimal(*c)).then_some(found)
}

/// `(\d{4})-(\d{2})-(\d{2})(?:[T ](\d{2}):(\d{2})(?::(\d{2})(?:\.\d+)?)?)?`, the whole text:
/// the year, month and day.
fn iso_date(text: &[char]) -> Option<(i64, i64, i64)> {
    let year = take(text, 0, 4)?;
    let month = (text.get(4) == Some(&'-')).then(|| take(text, 5, 2)).flatten()?;
    let day = (text.get(7) == Some(&'-')).then(|| take(text, 8, 2)).flatten()?;
    let rest = text.get(10..).unwrap_or_default();
    let time_ok = match rest {
        [] => true,
        ['T' | ' ', tail @ ..] => {
            take(tail, 0, 2).is_some() && tail.get(2) == Some(&':') && take(tail, 3, 2).is_some() && {
                let after = tail.get(5..).unwrap_or_default();
                match after {
                    [] => true,
                    [':', more @ ..] => {
                        take(more, 0, 2).is_some() && {
                            let frac = more.get(2..).unwrap_or_default();
                            match frac {
                                [] => true,
                                ['.', ds @ ..] => !ds.is_empty() && ds.iter().all(|c| is_decimal(*c)),
                                _ => false,
                            }
                        }
                    }
                    _ => false,
                }
            }
        }
        _ => false,
    };
    time_ok.then(|| (value_of(year), value_of(month), value_of(day)))
}

/// `(\d{1,4})([/.-])(\d{1,2})\2(\d{1,4})`, the whole text: the three parts.
fn local_date(text: &[char]) -> Option<(&[char], &[char], &[char])> {
    let first = digits(text);
    if !(1..=4).contains(&first) {
        return None;
    }
    let sep = *text.get(first).filter(|c| matches!(c, '/' | '.' | '-'))?;
    let rest = text.get(first + 1..)?;
    let second = digits(rest);
    if !(1..=2).contains(&second) || rest.get(second) != Some(&sep) {
        return None;
    }
    let last = rest.get(second + 1..)?;
    let third = digits(last);
    if !(1..=4).contains(&third) || third != last.len() {
        return None;
    }
    Some((text.get(..first)?, rest.get(..second)?, last))
}

/// Whether `text` is a real calendar date: ISO 8601 (with an optional time) in any locale,
/// or, with `local_dates`, with `/`, `-` or `.` in the locale's date order.
#[must_use]
pub fn looks_like_date(text: &str, settings: &ReadSettings) -> bool {
    let trimmed = text.trim_matches(py_space);
    // Both forms start with a digit.
    if !trimmed.chars().next().is_some_and(is_decimal) {
        return false;
    }
    let stripped: Vec<char> = trimmed.chars().collect();
    if let Some((year, month, day)) = iso_date(&stripped) {
        return is_real_day(year, month, day);
    }
    let order = settings.locale.date_order.as_ref();
    if !settings.local_dates || !matches!(order, "dmy" | "mdy" | "ymd") {
        return false;
    }
    let Some((a, b, c)) = local_date(&stripped) else {
        return false;
    };
    let mut parts = [(' ', a), (' ', b), (' ', c)];
    for (slot, key) in parts.iter_mut().zip(order.chars()) {
        slot.0 = key;
    }
    let part = |key: char| {
        parts
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, p)| *p)
            .unwrap_or_default()
    };
    let (y, m, d) = (part('y'), part('m'), part('d'));
    if !matches!(y.len(), 2 | 4) || d.len() > 2 || m.len() > 2 {
        return false;
    }
    let mut year = value_of(y);
    if y.len() == 2 {
        year += 2000;
    }
    is_real_day(year, value_of(m), value_of(d))
}

/// The date `text` writes out, as ISO 8601 text (`2026-01-05`, a time kept as
/// `2026-01-05T10:30`), when [`looks_like_date`] says it is one; `None` otherwise, and for a
/// two-digit year, whose century Excel decides by a rule not measured (0.1's `text_date`).
#[must_use]
pub fn text_date(text: &str, settings: &ReadSettings) -> Option<String> {
    if !looks_like_date(text, settings) {
        return None;
    }
    let stripped = text.trim_matches(py_space);
    let chars: Vec<char> = stripped.chars().collect();
    if iso_date(&chars).is_some() {
        return Some(stripped.replacen(' ', "T", 1));
    }
    let (a, b, c) = local_date(&chars)?;
    let order = settings.locale.date_order.as_ref();
    let mut parts: [(char, &[char]); 3] = [(' ', a), (' ', b), (' ', c)];
    for (slot, key) in parts.iter_mut().zip(order.chars()) {
        slot.0 = key;
    }
    let part = |key: char| {
        parts
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, p)| *p)
            .unwrap_or_default()
    };
    let (year, month, day) = (part('y'), part('m'), part('d'));
    if year.len() != 4 {
        return None;
    }
    let year: String = year.iter().collect();
    Some(format!("{year}-{:02}-{:02}", value_of(month), value_of(day)))
}

/// The functions whose value changes at every recalculation.
const VOLATILE: [&str; 5] = ["NOW", "TODAY", "RAND", "OFFSET", "INDIRECT"];

/// Whether a formula's text calls one of NOW, TODAY, RAND, OFFSET or INDIRECT (outside its
/// string literals and quoted sheet names; `_xlfn.` allowed before it; case aside).
#[must_use]
pub fn is_volatile(formula: &str) -> bool {
    // No volatile name at all, in any case: the common answer, without the scan below.
    let upper = formula.to_ascii_uppercase();
    if !VOLATILE.iter().any(|name| upper.contains(name)) && formula.is_ascii() {
        return false;
    }
    // `"[^"]*"|'[^']*'` removed, left to right.
    let mut text = String::with_capacity(formula.len());
    let mut chars = formula.chars().peekable();
    while let Some(c) = chars.next() {
        if (c == '"' || c == '\'') && chars.clone().any(|n| n == c) {
            for n in chars.by_ref() {
                if n == c {
                    break;
                }
            }
            continue;
        }
        text.push(c);
    }
    let chars: Vec<char> = text.chars().collect();
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
    for start in 0..chars.len() {
        if start > 0 && chars.get(start - 1).is_some_and(|c| word(*c)) {
            continue;
        }
        let rest = chars.get(start..).unwrap_or_default();
        let mut bodies = vec![rest];
        let prefix: Vec<char> = "_xlfn.".chars().collect();
        if rest.len() >= prefix.len() && rest.iter().zip(&prefix).all(|(a, b)| a.eq_ignore_ascii_case(b)) {
            bodies.push(rest.get(prefix.len()..).unwrap_or_default());
        }
        for body in bodies {
            for name in VOLATILE {
                let n = name.len();
                if body.len() >= n
                    && body
                        .iter()
                        .zip(name.chars())
                        .all(|(a, b)| a.to_uppercase().eq(b.to_uppercase()))
                {
                    let after = body.get(n..).unwrap_or_default();
                    let spaces = after.iter().take_while(|c| c.is_whitespace()).count();
                    if after.get(spaces) == Some(&'(') {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_dates_look_as_0_1_says() {
        let en = ReadSettings::default();
        for yes in ["1", " -1,234.5 ", "1,234", ".5", "1e5", "12%", "١٢"] {
            assert!(looks_like_number(yes, &en), "{yes}");
        }
        for no in ["", "1,23", "1.2.3", "e5", "1,234,56", "abc", "1e", "--1", "1234,567"] {
            assert!(!looks_like_number(no, &en), "{no}");
        }
        for (text, x) in [
            ("1,234.5", 1234.5),
            (" -7 ", -7.0),
            ("12%", 0.12),
            ("0.1%", 0.001),
            ("1e308%", 1e306),
            ("2.5e-324", 5e-324),
            ("1e-400", 0.0),
            ("١٢٣", 123.0),
            (".5", 0.5),
        ] {
            assert_eq!(text_number(text, &en), Some(x), "{text}");
        }
        assert_eq!(text_number("1e400", &en), None);
        assert_eq!(text_number("1_0", &en), None);
        let de = ReadSettings {
            locale: ooxml_numfmt::Locale {
                decimal_separator: ',',
                thousands_separator: '.',
                ..ooxml_numfmt::EN_US
            },
            ..ReadSettings::default()
        };
        assert_eq!(text_number("1.234,5", &de), Some(1234.5));
        for by_locale in ["1,5", "1,234", "1.234", "0.125", "1.234,5"] {
            assert!(reads_by_locale(by_locale), "{by_locale}");
        }
        for one in ["12", "007", "1.5", "1,234.5", "1e5", "12%", "2024-01", "abc"] {
            assert!(!reads_by_locale(one), "{one}");
        }
        assert!(looks_like_date("2026-01-05", &en) && looks_like_date("2026-01-05 10:30:00.5", &en));
        assert!(!looks_like_date("2026-02-30", &en) && !looks_like_date("05/01/2026", &en));
        assert!(
            is_volatile("=NOW()")
                && is_volatile("1+_xlfn.rand ()")
                && !is_volatile("\"NOW()\"")
                && !is_volatile("XNOW()")
        );
    }
}
