//! What one field is, and the type of a column of them.
//!
//! The rules (version [`RULES_VERSION`], part of every import's recipe and so of its key):
//!
//! - blank: an empty field, JSON `null`, a JSON key that is missing, or a JSON `""`; text is
//!   never trimmed, so `" 12"` is text;
//! - boolean: `true` or `false`, in any case (Excel writes `TRUE`);
//! - integer: `[+-]?digits` within `i64`, without a leading zero (`"0"` itself is one), so
//!   codes such as `"007"` stay text;
//! - float: digits with a `.` and an optional exponent, or digits with an exponent; no
//!   thousands separators, no decimal comma, no NaN or infinity;
//! - date: `YYYY-MM-DD`, a day of the calendar;
//! - timestamp: a date, `T` or a space, `HH:MM`, optional `:SS` and up to six fraction
//!   digits, then optionally `Z`, `+HH:MM`, `+HHMM` or `+HH`; microseconds;
//! - text: anything else. Dates written for a locale (`12/31/2026`) are text.
//!
//! Version 2 (step 3): a JSON array is a child table, no longer one field of JSON text.
//! Version 3: a delimited export's column whose cells are all JSON objects or arrays is
//! expanded as JSON is ([`super::cells`]).
//!
//! A JSON string is only ever a date, a timestamp or text: the export said string. A
//! column's type covers every value it has: integers with floats are floats when every
//! integer is exact as a double (|n| <= 2^53), dates with timestamps are timestamps (the
//! date at midnight) when none of them has an offset, timestamps all with offsets are UTC,
//! all without are wall-clock; any other mix is text. A column of blanks only is text.

use arrow_schema::{DataType, TimeUnit};
use serde_json::Number;
use std::borrow::Cow;

/// The version of these rules: a change to any of them changes every import's key.
pub(crate) const RULES_VERSION: u32 = 3;

/// One field as a reader found it.
#[derive(Debug, Clone)]
pub(crate) enum Cell<'a> {
    /// Nothing.
    Blank,
    /// A delimited file's field: any type.
    Raw(&'a str),
    /// A JSON string: a date, a timestamp or text.
    Str(&'a str),
    /// A JSON boolean.
    Bool(bool),
    /// A JSON number.
    Num(&'a Number),
    /// An integer the importer makes: a child's key, an array's count.
    Int(i64),
}

/// What one field is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Value {
    Blank,
    Bool(bool),
    Int(i64),
    Float(f64),
    /// Days since 1970-01-01.
    Date(i32),
    /// Microseconds since 1970-01-01 (UTC when `zoned`).
    Stamp {
        micros: i64,
        zoned: bool,
    },
    Text,
}

impl Cell<'_> {
    /// What the field is.
    pub(crate) fn value(&self) -> Value {
        match self {
            Cell::Blank => Value::Blank,
            Cell::Raw(text) => raw(text),
            Cell::Str(text) => date_or_stamp(text).unwrap_or(Value::Text),
            Cell::Bool(b) => Value::Bool(*b),
            Cell::Num(n) => match (n.as_i64(), n.is_f64()) {
                (Some(i), _) => Value::Int(i),
                (None, true) => n.as_f64().map_or(Value::Text, Value::Float),
                // An integer past i64: kept exact, as text.
                (None, false) => Value::Text,
            },
            Cell::Int(n) => Value::Int(*n),
        }
    }

    /// The field as text, for a text column: as written.
    pub(crate) fn text(&self) -> Cow<'_, str> {
        match self {
            Cell::Blank => Cow::Borrowed(""),
            Cell::Raw(text) | Cell::Str(text) => Cow::Borrowed(text),
            Cell::Bool(b) => Cow::Borrowed(if *b { "true" } else { "false" }),
            Cell::Num(n) => Cow::Owned(n.to_string()),
            Cell::Int(n) => Cow::Owned(n.to_string()),
        }
    }
}

fn raw(text: &str) -> Value {
    match text.as_bytes().first() {
        None => Value::Blank,
        Some(b't' | b'T') if text.eq_ignore_ascii_case("true") => Value::Bool(true),
        Some(b'f' | b'F') if text.eq_ignore_ascii_case("false") => Value::Bool(false),
        Some(b'0'..=b'9' | b'+' | b'-' | b'.') => number(text).or_else(|| date_or_stamp(text)).unwrap_or(Value::Text),
        Some(_) => Value::Text,
    }
}

/// An integer or a float by the rules, or `None`.
fn number(text: &str) -> Option<Value> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(at) => (unsigned.get(..at)?, Some(unsigned.get(at + 1..)?)),
        None => (unsigned, None),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (mantissa, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let whole_ok = digits(whole) && (whole.len() == 1 || !whole.starts_with('0'));
    // ".5" and "5." are not numbers here: neither form is how an export writes one.
    if !whole_ok || fraction.is_some_and(|f| !digits(f)) {
        return None;
    }
    if let Some(exponent) = exponent {
        if !digits(exponent.strip_prefix(['+', '-']).unwrap_or(exponent)) {
            return None;
        }
    }
    if fraction.is_none() && exponent.is_none() {
        return text.parse().ok().map(Value::Int);
    }
    text.parse::<f64>().ok().filter(|f| f.is_finite()).map(Value::Float)
}

/// A date or a timestamp by the rules, or `None`.
fn date_or_stamp(text: &str) -> Option<Value> {
    let b = text.as_bytes();
    let num = |from: usize, len: usize| -> Option<i64> {
        let part = b.get(from..from + len)?;
        part.iter()
            .try_fold(0i64, |n, &d| d.is_ascii_digit().then(|| n * 10 + i64::from(d - b'0')))
    };
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return None;
    }
    let (year, month, day) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if b.len() == 10 {
        return Some(Value::Date(i32::try_from(days).ok()?));
    }
    if !matches!(b.get(10), Some(b'T' | b' ')) || b.get(13) != Some(&b':') {
        return None;
    }
    let (hour, minute) = (num(11, 2)?, num(14, 2)?);
    let mut at = 16;
    let mut second = 0;
    let mut micros = 0;
    if b.get(at) == Some(&b':') {
        second = num(at + 1, 2)?;
        at += 3;
        if b.get(at) == Some(&b'.') {
            let digits = b.get(at + 1..)?.iter().take_while(|d| d.is_ascii_digit()).count();
            if !(1..=6).contains(&digits) {
                return None;
            }
            micros = num(at + 1, digits)? * 10i64.pow(6 - digits as u32);
            at += 1 + digits;
        }
    }
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let offset = match b.get(at..)? {
        [] => None,
        [b'Z'] => Some(0),
        [sign @ (b'+' | b'-'), ..] => {
            let rest = b.get(at + 1..)?;
            let (h, m) = match rest.len() {
                2 => (num(at + 1, 2)?, 0),
                4 => (num(at + 1, 2)?, num(at + 3, 2)?),
                5 if rest.get(2) == Some(&b':') => (num(at + 1, 2)?, num(at + 4, 2)?),
                _ => return None,
            };
            if h > 23 || m > 59 {
                return None;
            }
            Some(if *sign == b'+' { h * 60 + m } else { -(h * 60 + m) })
        }
        _ => return None,
    };
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second - offset.unwrap_or(0) * 60;
    Some(Value::Stamp {
        micros: seconds.checked_mul(1_000_000)?.checked_add(micros)?,
        zoned: offset.is_some(),
    })
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 of a day of the proleptic Gregorian calendar (H. Hinnant's
/// `days_from_civil`).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The kinds of value a column has had.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Seen(u16);

const BOOL: u16 = 1;
const INT: u16 = 2;
const FLOAT: u16 = 4;
const DATE: u16 = 8;
const NAIVE: u16 = 16;
const ZONED: u16 = 32;
const TEXT: u16 = 64;
/// An integer a double cannot hold exactly.
const WIDE: u16 = 128;
const INT_WIDE: u16 = INT | WIDE;
const INT_FLOAT: u16 = INT | FLOAT;
const DATE_NAIVE: u16 = DATE | NAIVE;

/// The type of a column's values, before text is dictionary-encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Bool,
    Int,
    Float,
    Date,
    Stamp { zoned: bool },
    Text,
}

impl Seen {
    pub(crate) fn add(&mut self, value: Value) {
        self.0 |= match value {
            Value::Blank => 0,
            Value::Bool(_) => BOOL,
            Value::Int(i) if i.unsigned_abs() > 1 << 53 => INT | WIDE,
            Value::Int(_) => INT,
            Value::Float(_) => FLOAT,
            Value::Date(_) => DATE,
            Value::Stamp { zoned: false, .. } => NAIVE,
            Value::Stamp { zoned: true, .. } => ZONED,
            Value::Text => TEXT,
        };
    }

    /// The column's type.
    pub(crate) fn kind(self) -> Kind {
        match self.0 {
            BOOL => Kind::Bool,
            INT | INT_WIDE => Kind::Int,
            FLOAT | INT_FLOAT => Kind::Float,
            DATE => Kind::Date,
            NAIVE | DATE_NAIVE => Kind::Stamp { zoned: false },
            ZONED => Kind::Stamp { zoned: true },
            _ => Kind::Text,
        }
    }
}

impl Kind {
    /// The column's Arrow type.
    pub(crate) fn data_type(self) -> DataType {
        match self {
            Kind::Bool => DataType::Boolean,
            Kind::Int => DataType::Int64,
            Kind::Float => DataType::Float64,
            Kind::Date => DataType::Date32,
            Kind::Stamp { zoned } => DataType::Timestamp(TimeUnit::Microsecond, zoned.then(|| "UTC".into())),
            Kind::Text => DataType::Dictionary(Box::new(DataType::Int32), Box::new(DataType::Utf8)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(values: &[&str]) -> Kind {
        let mut seen = Seen::default();
        values.iter().for_each(|v| seen.add(Cell::Raw(v).value()));
        seen.kind()
    }

    #[test]
    fn fields() {
        assert_eq!(raw("TRUE"), Value::Bool(true));
        assert_eq!(raw("-12"), Value::Int(-12));
        assert_eq!(raw("0"), Value::Int(0));
        assert_eq!(raw("007"), Value::Text);
        assert_eq!(raw("1.50"), Value::Float(1.5));
        assert_eq!(raw("1e3"), Value::Float(1000.0));
        assert_eq!(raw("0.5"), Value::Float(0.5));
        for text in [
            "1,5",
            "1,000",
            "NaN",
            "inf",
            " 12",
            ".5",
            "5.",
            "1e",
            "--1",
            "12/31/2026",
        ] {
            assert_eq!(raw(text), Value::Text, "{text}");
        }
        assert_eq!(raw("99999999999999999999"), Value::Text);
        assert_eq!(raw("1970-01-02"), Value::Date(1));
        assert_eq!(raw("2024-02-29"), Value::Date(19_782));
        assert_eq!(raw("2023-02-29"), Value::Text);
        assert_eq!(raw("1969-12-31"), Value::Date(-1));
        let stamp = |micros, zoned| Value::Stamp { micros, zoned };
        assert_eq!(raw("1970-01-01T00:00:01.5"), stamp(1_500_000, false));
        assert_eq!(raw("1970-01-01 01:00"), stamp(3_600_000_000, false));
        assert_eq!(raw("1970-01-01T01:00:00+01:00"), stamp(0, true));
        assert_eq!(raw("1970-01-01T00:00:00-0130"), stamp(5_400_000_000, true));
        assert_eq!(raw("1970-01-01T00:00:00Z"), stamp(0, true));
        assert_eq!(raw("1970-01-01T00:00:00.1234567"), Value::Text);
        assert_eq!(raw("1970-01-01T24:00"), Value::Text);
        assert_eq!(Cell::Str("12").value(), Value::Text);
        assert_eq!(Cell::Str("1970-01-02").value(), Value::Date(1));
    }

    #[test]
    fn columns() {
        assert_eq!(kind(&["1", "", "2"]), Kind::Int);
        assert_eq!(kind(&["1", "2.5"]), Kind::Float);
        assert_eq!(kind(&["9007199254740993", "2.5"]), Kind::Text);
        assert_eq!(kind(&["9007199254740993"]), Kind::Int);
        assert_eq!(kind(&["true", "1"]), Kind::Text);
        assert_eq!(kind(&["2024-01-01", "2024-01-01 10:00"]), Kind::Stamp { zoned: false });
        assert_eq!(kind(&["2024-01-01", "2024-01-01T10:00Z"]), Kind::Text);
        assert_eq!(kind(&["2024-01-01T10:00Z"]), Kind::Stamp { zoned: true });
        assert_eq!(kind(&["", ""]), Kind::Text);
        assert_eq!(kind(&["1", "x"]), Kind::Text);
    }
}
