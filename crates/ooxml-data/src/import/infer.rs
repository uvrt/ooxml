//! What one field is, and the type of a column of them.
//!
//! The rules (version [`RULES_VERSION`], part of every import's recipe and so of its key):
//!
//! - blank: an empty field, JSON `null`, a JSON key that is missing, or a JSON `""`; a
//!   delimited value is read without the white space around it (` 12 ` is 12), and text is
//!   kept as written;
//! - boolean: `true` or `false`, in any case (Excel writes `TRUE`);
//! - integer and float: as [`super::readings`] reads numbers, under the column's reading
//!   of the decimal mark; an integer has no mark, exponent or percent and fits `i64`;
//! - date: `YYYY-MM-DD`, or as [`super::readings`] reads dates written day or month first
//!   under the column's reading, year first with `/`, or with the month's name;
//! - time: a time of day alone;
//! - timestamp: an ISO date, `T` or a space, `HH:MM`, optional `:SS` and up to six
//!   fraction digits, then optionally `Z`, `+HH:MM`, `+HHMM` or `+HH`; or a date of the
//!   readings with a time; microseconds;
//! - text: anything else.
//!
//! Version 2 (step 3): a JSON array is a child table, no longer one field of JSON text.
//! Version 3: a delimited export's column whose cells are all JSON objects or arrays is
//! expanded as JSON is ([`super::cells`]).
//! Version 4: numbers and dates written for a locale, each column read one way decided on
//! all its values ([`Seen::decide`]).
//! Version 5: as Excel reads a CSV (the oracle's `excel/observations/csv-open-excel.json`):
//! a number with spaces around it, and one with nothing before or after its mark (`.5`,
//! `3.`), are numbers.
//! Version 6: the import rules of [`super`]: white space around any value but text, amounts
//! of one currency, times of day, month names, POSIX's two-digit years, `YYYYMMDD` hinted, a
//! lower-case `t` and `z`; an ambiguous column settled by the schema, the import, its values,
//! the export's other columns or the user's locale, else text.
//! Version 7 (round 62): an export's encoding found ([`super::decode`]); lines before the
//! header passed over ([`super::delimit::preamble`]); extra fields kept as columns; values the
//! caller names read as blanks ([`super::blanks`]); a text column whose values mostly read as
//! one type says which did not ([`TextBecause`]).
//! Version 8 (round 64): the delimiter decided on the header and the records together, all
//! but a few with extra fields ([`super::delimit`]), `|` among the candidates; a text column's
//! decimal mark and date order reported only as its fitting values or the caller decide them;
//! skipped lines kept whole up to 200 characters.
//!
//! A JSON string is only ever a date, a timestamp or text: the export said string. A
//! column's type covers every value it has: integers with floats are floats when every
//! integer is exact as a double (|n| <= 2^53), dates with timestamps are timestamps (the
//! date at midnight) when none of them has an offset, timestamps all with offsets are UTC,
//! all without are wall-clock; any other mix is text. A column of blanks only is text.

use super::readings::{
    basic_date, currency, local_date, named_date, number_in, shape, starts_currency, time_alone, year_first, Reading,
    Shape, POSIX_FROM,
};
use super::schema::{Ambiguity, ColumnRead, ColumnReading, DateOrder, ReadAs, ReadBy, TextBecause, Unread};
use arrow_schema::{DataType, TimeUnit};
use serde_json::Number;
use std::borrow::Cow;

/// The version of these rules: a change to any of them changes every import's key.
pub(crate) const RULES_VERSION: u32 = 8;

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
    /// A time of day: microseconds since midnight.
    Time(i64),
    /// Microseconds since 1970-01-01 (UTC when it has an offset: the offset written, in
    /// minutes).
    Stamp {
        micros: i64,
        offset: Option<i16>,
    },
    Text,
}

/// What one field is under each reading of its column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Field {
    /// The same under every reading.
    Same(Value),
    /// A number: under the decimal point and the decimal comma.
    Num([Value; 2]),
    /// A date written day or month first: month first and day first.
    Date([Value; 2]),
}

impl Cell<'_> {
    /// What the field is under `reading`.
    pub(crate) fn value_in(&self, reading: Reading) -> Value {
        let value = match self {
            Cell::Blank => Value::Blank,
            Cell::Raw(text) => raw_in(text, reading),
            Cell::Str(text) => str_in(text, reading),
            Cell::Bool(b) => Value::Bool(*b),
            Cell::Num(n) => match (n.as_i64(), n.is_f64()) {
                (Some(i), _) => Value::Int(i),
                (None, true) => n.as_f64().map_or(Value::Text, Value::Float),
                // An integer past i64: kept exact, as text.
                (None, false) => Value::Text,
            },
            Cell::Int(n) => Value::Int(*n),
        };
        match (value, reading.epoch) {
            (Value::Int(n), Some(unit)) => n.checked_mul(unit).map_or(Value::Text, |micros| Value::Stamp {
                micros,
                offset: Some(0),
            }),
            (Value::Int(n), None) if reading.basic => basic_date(n).unwrap_or(Value::Text),
            _ => value,
        }
    }

    /// What the field is under each reading, two-digit years in the century from `from`.
    #[inline]
    pub(crate) fn field(&self, from: i32) -> Read {
        match self {
            Cell::Raw(text) => raw_field(text, from),
            Cell::Str(text) => {
                let (field, short) = match date_or_stamp(text).or_else(|| year_first(text)) {
                    Some(value) => (Field::Same(value), false),
                    None => match local_date(text) {
                        Some(date) => (
                            both(Field::Date, date.value(false, from), date.value(true, from)),
                            date.short,
                        ),
                        None => match named_date(text, from) {
                            Some((value, short)) => (Field::Same(value), short),
                            None => (Field::Same(time_alone(text).map_or(Value::Text, Value::Time)), false),
                        },
                    },
                };
                Read {
                    field,
                    short,
                    currency: None,
                }
            }
            _ => Read::of(Field::Same(self.value_in(Reading::default()))),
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

/// `make` of the two readings' values (`None`: text), or the one value both give.
fn both(make: fn([Value; 2]) -> Field, a: Option<Value>, b: Option<Value>) -> Field {
    let (a, b) = (a.unwrap_or(Value::Text), b.unwrap_or(Value::Text));
    if a == b {
        Field::Same(a)
    } else {
        make([a, b])
    }
}

/// What a field is under each reading, and what its column reports of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Read {
    pub(crate) field: Field,
    /// A date with a two-digit year.
    pub(crate) short: bool,
    /// An amount's currency symbol.
    pub(crate) currency: Option<char>,
}

impl Read {
    fn of(field: Field) -> Self {
        Self {
            field,
            short: false,
            currency: None,
        }
    }
}

/// A JSON string under `reading`'s date order.
fn str_in(text: &str, reading: Reading) -> Value {
    date_or_stamp(text)
        .or_else(|| year_first(text))
        .or_else(|| local_date(text).and_then(|date| date.value(reading.dmy, reading.from)))
        .or_else(|| named_date(text, reading.from).map(|(value, _)| value))
        .or_else(|| time_alone(text).map(Value::Time))
        .unwrap_or(Value::Text)
}

/// How a delimited field begins.
enum Start<'a> {
    Blank,
    /// Not as a number or a date does: a boolean, a date with its month's name, or text.
    Word(&'a str),
    /// As a number, an amount or a date does.
    Numeric(&'a str),
}

/// White space around a field that is not text (CSVW: space, tab, CR, LF).
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

/// A field is read without the white space around it, as CSVW parses every type but
/// strings; text keeps it.
#[inline(always)]
fn start(text: &str) -> Start<'_> {
    if text.is_empty() {
        return Start::Blank;
    }
    let b = text.as_bytes();
    let padded = |x: Option<&u8>| x.is_some_and(|&x| matches!(x, b' ' | b'\t' | b'\r' | b'\n'));
    let inner = if padded(b.first()) || padded(b.last()) {
        text.trim_matches(is_space)
    } else {
        text
    };
    match inner.as_bytes().first() {
        Some(b'0'..=b'9' | b'+' | b'-' | b'.' | b'(') => Start::Numeric(inner),
        Some(b'$' | 0x80..) if starts_currency(inner) => Start::Numeric(inner),
        _ => Start::Word(inner),
    }
}

/// Whether a delimited field is a percentage.
fn percent(text: &str) -> bool {
    text.trim_end_matches(is_space).ends_with('%')
}

/// A boolean, a date with its month's name, or text.
#[inline]
fn word(text: &str, from: i32) -> (Value, bool) {
    if text.eq_ignore_ascii_case("true") {
        (Value::Bool(true), false)
    } else if text.eq_ignore_ascii_case("false") {
        (Value::Bool(false), false)
    } else {
        named_date(text, from).unwrap_or((Value::Text, false))
    }
}

// A field is a number or a date, never both: one with a `/`, a `:` or an inner `-` is never a
// number ([`Shape::Datey`]), and is tried as a date only; any other, as a number first. An
// amount with a currency symbol is a number or text.

#[inline]
fn raw_in(text: &str, reading: Reading) -> Value {
    match start(text) {
        Start::Blank => Value::Blank,
        Start::Word(inner) => word(inner, reading.from).0,
        Start::Numeric(inner) => {
            let shape = shape(inner);
            if let Some((_, amount)) = (shape == Shape::Marked).then(|| currency(inner)).flatten() {
                return number_in(&amount, reading.comma).unwrap_or(Value::Text);
            }
            if shape != Shape::Datey {
                if let Some(value) = number_in(inner, reading.comma) {
                    return value;
                }
            }
            if let Some(value) = date_or_stamp(inner).or_else(|| year_first(inner)) {
                return value;
            }
            if let Some(date) = local_date(inner) {
                return date.value(reading.dmy, reading.from).unwrap_or(Value::Text);
            }
            named_date(inner, reading.from)
                .map(|(value, _)| value)
                .or_else(|| time_alone(inner).map(Value::Time))
                .unwrap_or(Value::Text)
        }
    }
}

/// The two number readings of `text`, by its shape.
#[inline]
fn numbers(text: &str, shape: Shape) -> (Option<Value>, Option<Value>) {
    match shape {
        Shape::Plain => {
            let value = number_in(text, false);
            (value, value)
        }
        Shape::PointOnly => (number_in(text, false), None),
        Shape::Other | Shape::Marked => (number_in(text, false), number_in(text, true)),
        Shape::Datey => (None, None),
    }
}

#[inline]
fn raw_field(text: &str, from: i32) -> Read {
    match start(text) {
        Start::Blank => Read::of(Field::Same(Value::Blank)),
        Start::Word(inner) => {
            let (value, short) = word(inner, from);
            Read {
                short,
                ..Read::of(Field::Same(value))
            }
        }
        Start::Numeric(inner) => {
            let shaped = shape(inner);
            if let Some((symbol, amount)) = (shaped == Shape::Marked).then(|| currency(inner)).flatten() {
                let (point, comma) = numbers(&amount, shape(&amount));
                return Read {
                    currency: (point.is_some() || comma.is_some()).then_some(symbol),
                    ..Read::of(both(Field::Num, point, comma))
                };
            }
            let (point, comma) = numbers(inner, shaped);
            if point.is_some() || comma.is_some() {
                return Read::of(both(Field::Num, point, comma));
            }
            if let Some(value) = date_or_stamp(inner).or_else(|| year_first(inner)) {
                return Read::of(Field::Same(value));
            }
            if let Some(date) = local_date(inner) {
                return Read {
                    short: date.short,
                    ..Read::of(both(Field::Date, date.value(false, from), date.value(true, from)))
                };
            }
            if let Some((value, short)) = named_date(inner, from) {
                return Read {
                    short,
                    ..Read::of(Field::Same(value))
                };
            }
            Read::of(Field::Same(time_alone(inner).map_or(Value::Text, Value::Time)))
        }
    }
}

/// A day of the calendar (and its time of day, in microseconds) as a date or a wall-clock
/// timestamp, or `None`.
pub(crate) fn civil_value(year: i64, month: i64, day: i64, time: Option<i64>) -> Option<Value> {
    if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    match time {
        None => Some(Value::Date(i32::try_from(days).ok()?)),
        Some(time) => Some(Value::Stamp {
            micros: days.checked_mul(86_400_000_000)?.checked_add(time)?,
            offset: None,
        }),
    }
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
    if !matches!(b.get(10), Some(b'T' | b't' | b' ')) || b.get(13) != Some(&b':') {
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
        [b'Z' | b'z'] => Some(0),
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
        offset: offset.and_then(|o| i16::try_from(o).ok()),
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

const BOOL: u16 = 1;
const INT: u16 = 2;
const FLOAT: u16 = 4;
const DATE: u16 = 8;
const NAIVE: u16 = 16;
const ZONED: u16 = 32;
const TEXT: u16 = 64;
/// An integer a double cannot hold exactly.
const WIDE: u16 = 128;
const TIME: u16 = 256;
const INT_WIDE: u16 = INT | WIDE;
const INT_FLOAT: u16 = INT | FLOAT;
const DATE_NAIVE: u16 = DATE | NAIVE;

/// The kind of one value, as a bit.
fn bit(value: Value) -> u16 {
    match value {
        Value::Blank => 0,
        Value::Bool(_) => BOOL,
        Value::Int(i) if i.unsigned_abs() > 1 << 53 => INT | WIDE,
        Value::Int(_) => INT,
        Value::Float(_) => FLOAT,
        Value::Date(_) => DATE,
        Value::Time(_) => TIME,
        Value::Stamp { offset: None, .. } => NAIVE,
        Value::Stamp { offset: Some(_), .. } => ZONED,
        Value::Text => TEXT,
    }
}

/// The type of a column whose values had the kinds `bits`.
fn kind_of(bits: u16) -> Kind {
    match bits {
        BOOL => Kind::Bool,
        INT | INT_WIDE => Kind::Int,
        FLOAT | INT_FLOAT => Kind::Float,
        DATE => Kind::Date,
        TIME => Kind::Time,
        NAIVE | DATE_NAIVE => Kind::Stamp { zoned: false },
        ZONED => Kind::Stamp { zoned: true },
        _ => Kind::Text,
    }
}

/// The type of a column's values, before text is dictionary-encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Bool,
    Int,
    Float,
    Date,
    Time,
    Stamp { zoned: bool },
    Text,
}

impl Kind {
    /// The column's Arrow type.
    pub(crate) fn data_type(self) -> DataType {
        match self {
            Kind::Bool => DataType::Boolean,
            Kind::Int => DataType::Int64,
            Kind::Float => DataType::Float64,
            Kind::Date => DataType::Date32,
            Kind::Time => DataType::Time64(TimeUnit::Microsecond),
            Kind::Stamp { zoned } => DataType::Timestamp(TimeUnit::Microsecond, zoned.then(|| "UTC".into())),
            Kind::Text => DataType::Dictionary(Box::new(DataType::Int32), Box::new(DataType::Utf8)),
        }
    }
}

/// Whether `value` is one of the type `want` (blanks are of every type).
pub(crate) fn fits(want: ReadAs, value: Value) -> bool {
    match (want, value) {
        (ReadAs::Date, Value::Int(n)) => basic_date(n).is_some(),
        _ => matches!(
            (want, value),
            (_, Value::Blank)
                | (ReadAs::Text, _)
                | (ReadAs::Bool, Value::Bool(_))
                | (ReadAs::Int | ReadAs::EpochSeconds | ReadAs::EpochMillis, Value::Int(_))
                | (ReadAs::Float, Value::Int(_) | Value::Float(_))
                | (ReadAs::Date, Value::Date(_))
                | (ReadAs::Time, Value::Time(_))
                | (ReadAs::Timestamp, Value::Date(_) | Value::Stamp { .. })
        ),
    }
}

/// A value of a column, kept for a report: the first that read both ways with different
/// values, or one that read as no type.
#[derive(Debug, Clone, Copy)]
struct Sample {
    record: u64,
    len: u8,
    text: [u8; 32],
}

impl Sample {
    fn new(text: &str, record: u64) -> Self {
        let mut len = text.len().min(32);
        while !text.is_char_boundary(len) {
            len -= 1;
        }
        let mut out = [0; 32];
        if let (Some(to), Some(from)) = (out.get_mut(..len), text.as_bytes().get(..len)) {
            to.copy_from_slice(from);
        }
        Self {
            record,
            len: len as u8,
            text: out,
        }
    }

    /// Its text, as kept.
    fn value(&self) -> String {
        String::from_utf8_lossy(self.text.get(..usize::from(self.len)).unwrap_or_default()).into_owned()
    }

    fn ambiguity(&self, axis: usize, file_conflict: bool) -> Ambiguity {
        let text = self.text.get(..usize::from(self.len)).unwrap_or_default();
        let (name, allows) = match axis {
            0 => ("decimal", [".", ","]),
            _ => ("date_order", ["dmy", "mdy"]),
        };
        Ambiguity {
            axis: name.to_owned(),
            record: self.record,
            value: String::from_utf8_lossy(text).into_owned(),
            allows: allows.map(str::to_owned).to_vec(),
            file_conflict,
        }
    }
}

/// The distinct offsets of a column's timestamps: the first [`OFFSETS`].
const OFFSETS: usize = 8;
/// The values of a column that read as no other type it keeps for [`TextBecause`].
const UNREAD: usize = 3;
/// A column is read no further once this many values, and more than those of a type, are
/// text: it is text, and not mostly of a type.
const TEXT_STOP: u64 = 64;

/// What a column's values have been, under each reading, through the first pass: their
/// kinds (as bits), the first value that read both ways, and what the reading reports.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Seen {
    /// The first year of the century of its two-digit years (its schema's, else POSIX's).
    pub(crate) from: i32,
    /// A schema reads it: everything is reported, even once it is text.
    pub(crate) ruled: bool,
    /// Kinds of the values that read the same under every reading.
    common: u16,
    /// Kinds of the numbers that read differently: under the decimal point and comma.
    num: [u16; 2],
    /// Kinds of the dates that read differently: month first and day first.
    date: [u16; 2],
    /// The first value that read both ways with different values: number, date.
    ambiguous: [Option<Sample>; 2],
    percent: bool,
    /// Some date had a two-digit year.
    short: bool,
    /// The first currency symbol; whether another, or an amount without one, was seen.
    currency: Option<char>,
    other_currency: bool,
    bare_number: bool,
    offsets: [i16; OFFSETS],
    n_offsets: u8,
    more_offsets: bool,
    /// The least and greatest integers that read the same under every reading.
    ints: Option<(i64, i64)>,
    /// Some such integer is not a day written `YYYYMMDD`.
    not_basic: bool,
    /// Values that are text under every reading, and values of a type (not blank).
    texts: u64,
    typed: u64,
    /// The first of the texts.
    unread: [Option<Sample>; UNREAD],
}

impl Default for Seen {
    fn default() -> Self {
        Self {
            from: POSIX_FROM,
            ruled: false,
            common: 0,
            num: [0; 2],
            date: [0; 2],
            ambiguous: [None; 2],
            percent: false,
            short: false,
            currency: None,
            other_currency: false,
            bare_number: false,
            offsets: [0; OFFSETS],
            n_offsets: 0,
            more_offsets: false,
            ints: None,
            not_basic: false,
            texts: 0,
            typed: 0,
            unread: [None; UNREAD],
        }
    }
}

/// What [`Seen::decide`] chose for a column.
#[derive(Debug, Clone)]
pub(crate) struct Decided {
    pub(crate) kind: Kind,
    pub(crate) reading: Reading,
    /// What is reported of its reading, where a reading applied to it.
    pub(crate) note: Option<ColumnReading>,
    /// An axis (0 decimal, 1 date order) nothing settled: the column is text. With a schema
    /// type, the import is refused.
    pub(crate) unsettled: Option<usize>,
}

/// What the other columns of an export say of one axis (decimal mark, date order).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum FileSays {
    /// No column read it one way.
    #[default]
    Nothing,
    /// Every column that read it one way read it this way (comma, or day first): the first
    /// such column's table and name.
    Settled(bool, String, String),
    /// Columns read it both ways.
    Conflict,
}

impl FileSays {
    /// `self` with a column that read the axis `way` only, named `name`.
    pub(crate) fn add(&mut self, way: bool, name: impl FnOnce() -> (String, String)) {
        *self = match std::mem::take(self) {
            FileSays::Nothing => {
                let (table, column) = name();
                FileSays::Settled(way, table, column)
            }
            FileSays::Settled(w, t, c) if w == way => FileSays::Settled(w, t, c),
            _ => FileSays::Conflict,
        };
    }
}

/// The ways of the user's locale a caller gave: a decimal comma, day first; and its tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UserWays {
    pub(crate) ways: [bool; 2],
    pub(crate) tag: String,
}

/// The integers that are an epoch hint's seconds: 2000-01-01 up to 2100-01-01.
const EPOCH_SECONDS: std::ops::RangeInclusive<i64> = 946_684_800..=4_102_444_800;

/// A reading's way on axis 0 (a decimal comma) or 1 (day first).
fn way(index: usize, axis: usize) -> bool {
    let r = Reading::of(index);
    if axis == 0 {
        r.comma
    } else {
        r.dmy
    }
}

impl Seen {
    /// The field `cell` of the record `record` (from 1).
    pub(crate) fn see(&mut self, cell: &Cell<'_>, record: u64) {
        // A value that is text under every reading makes the column text, whatever follows.
        // Once texts are many, and more than the values of a type, nothing more of it is
        // reported: the rest need not be read (unless a schema reads the column).
        if self.common & TEXT != 0 && !self.ruled && self.texts >= TEXT_STOP && self.texts > self.typed {
            return;
        }
        let read = cell.field(self.from);
        self.short |= read.short;
        match read.field {
            Field::Same(Value::Text) => {
                self.texts += 1;
                if let Some(slot) = self.unread.iter_mut().find(|s| s.is_none()) {
                    *slot = Some(Sample::new(&cell.text(), record));
                }
            }
            Field::Same(Value::Blank) => {}
            _ => self.typed += 1,
        }
        match read.field {
            Field::Same(value) => {
                self.common |= bit(value);
                match value {
                    Value::Stamp { offset: Some(o), .. } => self.offset(o),
                    Value::Int(i) => {
                        self.ints = Some(self.ints.map_or((i, i), |(lo, hi)| (lo.min(i), hi.max(i))));
                        self.not_basic |= basic_date(i).is_none();
                    }
                    Value::Float(_) if matches!(cell, Cell::Raw(text) if percent(text)) => self.percent = true,
                    _ => {}
                }
                if matches!(value, Value::Int(_) | Value::Float(_)) {
                    self.amount(read.currency);
                }
            }
            Field::Num(values) => {
                self.num[0] |= bit(values[0]);
                self.num[1] |= bit(values[1]);
                self.percent |= matches!(cell, Cell::Raw(text) if percent(text));
                self.ambiguous_at(0, values, cell, record);
                self.amount(read.currency);
            }
            Field::Date(values) => {
                self.date[0] |= bit(values[0]);
                self.date[1] |= bit(values[1]);
                self.ambiguous_at(1, values, cell, record);
            }
        }
    }

    /// A number written with the currency symbol `symbol`, or none.
    #[inline]
    fn amount(&mut self, symbol: Option<char>) {
        match (symbol, self.currency) {
            (None, _) => self.bare_number = true,
            (Some(s), None) => self.currency = Some(s),
            (Some(s), Some(first)) => self.other_currency |= s != first,
        }
    }

    /// Its amounts are not all of one currency symbol: it is text.
    fn mixed_currency(&self) -> bool {
        self.currency.is_some() && (self.other_currency || self.bare_number)
    }

    fn ambiguous_at(&mut self, axis: usize, values: [Value; 2], cell: &Cell<'_>, record: u64) {
        let read = |v: Value| !matches!(v, Value::Text | Value::Blank);
        if read(values[0]) && read(values[1]) {
            if let Some(slot @ None) = self.ambiguous.get_mut(axis) {
                *slot = Some(Sample::new(&cell.text(), record));
            }
        }
    }

    fn offset(&mut self, offset: i16) {
        let n = usize::from(self.n_offsets);
        if self.offsets.get(..n).is_some_and(|seen| seen.contains(&offset)) {
            return;
        }
        match self.offsets.get_mut(n) {
            Some(slot) => {
                *slot = offset;
                self.n_offsets += 1;
            }
            None => self.more_offsets = true,
        }
    }

    /// The kinds of the column's values under the reading `index` ([`Reading::of`]).
    fn bits(&self, index: usize) -> u16 {
        if self.mixed_currency() {
            return TEXT;
        }
        let r = Reading::of(index);
        let num = self.num.get(usize::from(r.comma)).copied().unwrap_or(0);
        let date = self.date.get(usize::from(r.dmy)).copied().unwrap_or(0);
        self.common | num | date
    }

    /// The kinds of the column's values under the reading `index`, leaving out the values
    /// that are text under every reading (a placeholder): what the others fit.
    fn bits_beside_texts(&self, index: usize) -> u16 {
        if self.mixed_currency() {
            return TEXT;
        }
        let r = Reading::of(index);
        let num = self.num.get(usize::from(r.comma)).copied().unwrap_or(0);
        let date = self.date.get(usize::from(r.dmy)).copied().unwrap_or(0);
        (self.common & !TEXT) | num | date
    }

    /// When no reading types every value (the column is text): the readings, of those the
    /// `fixed` ways allow, under which the values that are not text under every reading are
    /// of one type. An axis is reported only as these settle it.
    fn fitting(&self, fixed: &[Option<(bool, ReadBy)>; 2]) -> Vec<usize> {
        (0..4)
            .filter(|&i| allows(fixed, i) && kind_of(self.bits_beside_texts(i)) != Kind::Text)
            .collect()
    }

    /// Whether its values used each axis: numbers read differently, dates read differently.
    fn used(&self) -> [bool; 2] {
        [self.num[0] | self.num[1] != 0, self.date[0] | self.date[1] != 0]
    }

    /// Each axis's way as the schema's `rule` or else the import's `fixed` says, and who.
    fn fixed(rule: Option<&ColumnRead>, fixed: [Option<bool>; 2]) -> [Option<(bool, ReadBy)>; 2] {
        let [decimal, order] = fixed;
        [
            rule.and_then(|r| r.decimal)
                .map(|d| (d == ',', ReadBy::Schema))
                .or(decimal.map(|w| (w, ReadBy::Import))),
            rule.and_then(|r| r.date_order)
                .map(|o| (o == DateOrder::Dmy, ReadBy::Schema))
                .or(order.map(|w| (w, ReadBy::Import))),
        ]
    }

    /// The readings (by index) the `fixed` ways allow, under which every value is of one
    /// type (with the schema's type `want`, fits it: `fits`).
    fn candidates(&self, want: Option<ReadAs>, fixed: &[Option<(bool, ReadBy)>; 2], fits: [bool; 4]) -> Vec<usize> {
        (0..4)
            .filter(|&i| allows(fixed, i))
            .filter(|&i| match want {
                Some(_) => fits.get(i).copied().unwrap_or(false),
                None => kind_of(self.bits(i)) != Kind::Text,
            })
            .collect()
    }

    /// The ways its own values settle, axis by axis: where it used the axis, nothing fixed
    /// it, and every reading left takes one way. Evidence for the export's other columns.
    pub(crate) fn settles(
        &self,
        rule: Option<&ColumnRead>,
        fixed: [Option<bool>; 2],
        fits: [bool; 4],
    ) -> [Option<bool>; 2] {
        let fixed = Self::fixed(rule, fixed);
        let left = self.candidates(rule.and_then(|r| r.as_type), &fixed, fits);
        let mut out = [None, None];
        for (axis, ((out, fixed), used)) in out.iter_mut().zip(&fixed).zip(self.used()).enumerate() {
            if used && fixed.is_none() {
                *out = one_way(&left, axis);
            }
        }
        out
    }

    /// The column's type and reading, decided on all its values, each axis (decimal mark,
    /// date order) by, in order: the schema's `rule`, the import's `fixed` ways, its own
    /// values, the export's other columns (`file`), the user's locale (`user`). An axis its
    /// values use both ways that none of them settles leaves it text, reported
    /// ([`Decided::unsettled`]). `table` is the column's.
    pub(crate) fn decide(
        &self,
        table: &str,
        rule: Option<&ColumnRead>,
        fixed: [Option<bool>; 2],
        file: &[FileSays; 2],
        user: Option<&UserWays>,
        fits: [bool; 4],
    ) -> Decided {
        let want = rule.and_then(|r| r.as_type);
        let fixed = Self::fixed(rule, fixed);
        let mut left = self.candidates(want, &fixed, fits);
        let fitting = left.is_empty().then(|| self.fitting(&fixed));
        let mut axes: [Axis; 2] = Default::default();
        let user_ways = user.map(|u| u.ways);
        for (n, (((axis, fixed), says), used)) in axes.iter_mut().zip(&fixed).zip(file).zip(self.used()).enumerate() {
            axis.used = used;
            if let Some((_, by)) = fixed {
                axis.by = Some(*by);
                continue;
            }
            if let Some(fitting) = fitting.as_ref().filter(|_| used) {
                axis.fit(fitting, n);
                continue;
            }
            if left.is_empty() || !used {
                continue;
            }
            if one_way(&left, n).is_some() {
                axis.by = Some(ReadBy::Data);
                continue;
            }
            axis.conflict = *says == FileSays::Conflict;
            let user_way = user_ways.and_then(|w| w.get(n).copied());
            let (way_to, by, from) = match (says, user_way) {
                (FileSays::Settled(w, t, c), _) => {
                    let name = if t == table { c.clone() } else { format!("{t}/{c}") };
                    (*w, ReadBy::File, name)
                }
                (_, Some(w)) => (w, ReadBy::Locale, user.map(|u| u.tag.clone()).unwrap_or_default()),
                (_, None) => {
                    axis.open = true;
                    continue;
                }
            };
            left.retain(|&i| way(i, n) == way_to);
            (axis.by, axis.from) = (Some(by), Some(from));
        }
        let unsettled = axes.iter().position(|a| a.open);
        // An open axis the values do not use: the way fixed, the file's or the user's.
        let preferred = [0, 1].map(|n| {
            let fixed = fixed.get(n).copied().flatten().map(|(w, _)| w);
            let file = match file.get(n) {
                Some(FileSays::Settled(w, ..)) => Some(*w),
                _ => None,
            };
            fixed.or(file).or(user_ways.and_then(|w| w.get(n).copied()))
        });
        let distance = |i: &usize| {
            let off = |n: usize| preferred.get(n).copied().flatten().is_some_and(|w| way(*i, n) != w);
            (usize::from(off(0)) + usize::from(off(1)), *i)
        };
        left.sort_by_key(distance);
        let first_allowed = (0..4).find(|&i| allows(&fixed, i)).unwrap_or(0);
        let chosen = match unsettled {
            Some(_) => first_allowed,
            None => left.first().copied().unwrap_or(first_allowed),
        };
        let mut reading = Reading::of(chosen);
        reading.from = self.from;
        let kind = match (want, unsettled) {
            (_, Some(_)) => Kind::Text,
            (None, None) => kind_of(self.bits(chosen)),
            (Some(want), None) => {
                reading.epoch = match want {
                    ReadAs::EpochSeconds => Some(1_000_000),
                    ReadAs::EpochMillis => Some(1_000),
                    _ => None,
                };
                reading.basic = want == ReadAs::Date;
                forced(want, self.bits(chosen))
            }
        };
        Axis::read_ways(&mut axes, fitting.is_some(), unsettled.is_none(), chosen);
        Decided {
            kind,
            reading,
            note: self.note(rule, kind, &axes),
            unsettled,
        }
    }

    /// What is reported of a column read as `kind`, its `axes` as decided.
    fn note(&self, rule: Option<&ColumnRead>, kind: Kind, axes: &[Axis; 2]) -> Option<ColumnReading> {
        let [decimal_axis, order_axis] = axes;
        let want = rule.and_then(|r| r.as_type);
        let int_column = kind == Kind::Int && !decimal_axis.used && want.is_none_or(|w| w == ReadAs::Int);
        let epoch_hint = match (int_column, self.ints) {
            (true, Some((lo, hi))) if EPOCH_SECONDS.contains(&lo) && EPOCH_SECONDS.contains(&hi) => {
                Some(ReadAs::EpochSeconds)
            }
            (true, Some((lo, hi))) if EPOCH_SECONDS.contains(&(lo / 1000)) && EPOCH_SECONDS.contains(&(hi / 1000)) => {
                Some(ReadAs::EpochMillis)
            }
            _ => None,
        };
        let date_hint = (int_column && self.ints.is_some() && !self.not_basic).then_some(ReadAs::Date);
        let open = axes.iter().any(|a| a.open);
        let mut ambiguous = Vec::new();
        for (n, (axis, sample)) in axes.iter().zip(&self.ambiguous).enumerate() {
            let here = match open {
                true => axis.used && axis.way.is_none(),
                false => matches!(axis.by, Some(ReadBy::File | ReadBy::Locale)),
            };
            if let (true, Some(sample)) = (here, sample) {
                ambiguous.push(sample.ambiguity(n, axis.conflict));
            }
        }
        let text_because = self.text_because(kind, rule);
        let typed = kind != Kind::Text || rule.is_some();
        if !typed && ambiguous.is_empty() && !self.mixed_currency() && text_because.is_none() {
            return None;
        }
        let reported = decimal_axis.used
            || order_axis.used
            || self.n_offsets > 0
            || self.short
            || self.currency.is_some()
            || text_because.is_some();
        if !reported && epoch_hint.is_none() && date_hint.is_none() && rule.is_none() && !self.percent {
            return None;
        }
        let (decimal, order) = (decimal_axis.way, order_axis.way);
        Some(ColumnReading {
            decimal: decimal.map(|comma| if comma { ',' } else { '.' }),
            decimal_by: decimal.and(decimal_axis.by),
            decimal_from: decimal.and(decimal_axis.from.clone()),
            date_order: order.map(|dmy| if dmy { DateOrder::Dmy } else { DateOrder::Mdy }),
            date_order_by: order.and(order_axis.by),
            date_order_from: order.and(order_axis.from.clone()),
            two_digit_years_from: self.short.then_some(self.from),
            ambiguous,
            as_type: want,
            currency: self.currency.map(String::from),
            mixed_currency: self.currency.is_some() && self.mixed_currency(),
            percent: self.percent,
            offsets: self
                .offsets
                .get(..usize::from(self.n_offsets))
                .unwrap_or_default()
                .iter()
                .map(|&o| offset_text(o))
                .collect(),
            more_offsets: self.more_offsets,
            epoch_hint,
            date_hint,
            text_because,
            ..ColumnReading::default()
        })
    }

    /// Why a column read as `kind` is text, when most of its values read as one type and a
    /// schema does not read it: the type, and the values that are not of it.
    fn text_because(&self, kind: Kind, rule: Option<&ColumnRead>) -> Option<TextBecause> {
        if kind != Kind::Text || rule.is_some() || self.texts == 0 || self.typed <= self.texts {
            return None;
        }
        if self.mixed_currency() {
            return None;
        }
        let as_type = (0..4).find_map(|i| match kind_of(self.bits(i) & !TEXT) {
            Kind::Bool => Some(ReadAs::Bool),
            Kind::Int => Some(ReadAs::Int),
            Kind::Float => Some(ReadAs::Float),
            Kind::Date => Some(ReadAs::Date),
            Kind::Time => Some(ReadAs::Time),
            Kind::Stamp { .. } => Some(ReadAs::Timestamp),
            Kind::Text => None,
        })?;
        Some(TextBecause {
            as_type,
            values: self.texts,
            first: self
                .unread
                .iter()
                .flatten()
                .map(|s| Unread {
                    record: s.record,
                    value: s.value(),
                })
                .collect(),
        })
    }
}

/// How one axis (decimal mark, date order) of a column was decided.
#[derive(Debug, Clone, Default)]
struct Axis {
    /// Its values used it.
    used: bool,
    /// The way read (a comma, day first), where it was used and settled.
    way: Option<bool>,
    by: Option<ReadBy>,
    /// The column, or the locale's tag, that settled it.
    from: Option<String>,
    /// Nothing settled it.
    open: bool,
    /// The export's columns read it both ways.
    conflict: bool,
}

impl Axis {
    /// The way the readings `fitting` take on the axis `n`, if they agree: their values say it.
    fn fit(&mut self, fitting: &[usize], n: usize) {
        self.way = one_way(fitting, n);
        self.by = self.way.and(Some(ReadBy::Data));
    }

    /// Each used axis's way under the reading `chosen`, once the column is `settled`. A text
    /// column with no reading of every value (`text`) keeps the way its fitting values
    /// settled ([`ReadBy::Data`]), else gives the one the caller fixed, else none.
    fn read_ways(axes: &mut [Self; 2], text: bool, settled: bool, chosen: usize) {
        for (n, axis) in axes.iter_mut().enumerate() {
            match text {
                true if axis.by == Some(ReadBy::Data) => {}
                true => axis.way = (axis.used && axis.by.is_some()).then(|| way(chosen, n)),
                false => axis.way = (axis.used && settled).then(|| way(chosen, n)),
            }
        }
    }
}

/// Whether the reading `index` takes the `fixed` ways.
fn allows(fixed: &[Option<(bool, ReadBy)>; 2], index: usize) -> bool {
    fixed
        .iter()
        .enumerate()
        .all(|(n, f)| f.is_none_or(|(w, _)| w == way(index, n)))
}

/// The one way the readings `left` take on `axis`, if they agree.
fn one_way(left: &[usize], axis: usize) -> Option<bool> {
    let first = way(*left.first()?, axis);
    left.iter().all(|&i| way(i, axis) == first).then_some(first)
}

/// The type a schema's `want` makes of a column whose values had the kinds `bits`.
fn forced(want: ReadAs, bits: u16) -> Kind {
    match want {
        ReadAs::Text => Kind::Text,
        ReadAs::Bool => Kind::Bool,
        ReadAs::Int => Kind::Int,
        ReadAs::Float => Kind::Float,
        ReadAs::Date => Kind::Date,
        ReadAs::Time => Kind::Time,
        ReadAs::Timestamp => Kind::Stamp {
            zoned: bits & ZONED != 0,
        },
        ReadAs::EpochSeconds | ReadAs::EpochMillis => Kind::Stamp { zoned: true },
    }
}

/// An offset in minutes as ISO writes it: `+02:00`.
fn offset_text(minutes: i16) -> String {
    let sign = if minutes < 0 { '-' } else { '+' };
    let m = minutes.unsigned_abs();
    format!("{sign}{:02}:{:02}", m / 60, m % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(text: &str) -> Value {
        Cell::Raw(text).value_in(Reading::default())
    }

    fn seen(values: &[&str]) -> Seen {
        let mut seen = Seen::default();
        for (n, v) in values.iter().enumerate() {
            seen.see(&Cell::Raw(v), n as u64 + 1);
        }
        seen
    }

    const NOTHING: [FileSays; 2] = [FileSays::Nothing, FileSays::Nothing];

    fn decide(values: &[&str]) -> Decided {
        seen(values).decide("root", None, [None; 2], &NOTHING, None, [true; 4])
    }

    fn kind(values: &[&str]) -> Kind {
        decide(values).kind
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
        assert_eq!(raw("1,000"), Value::Int(1000));
        assert_eq!(raw("12/31/2026"), Value::Date(20_818));
        // White space around a value that is not text is not part of it (CSVW).
        assert_eq!(raw(" 12 "), Value::Int(12));
        assert_eq!(raw("\t12/31/2026 "), Value::Date(20_818));
        assert_eq!(raw(" true"), Value::Bool(true));
        assert_eq!(raw(".5"), Value::Float(0.5));
        assert_eq!(raw("5."), Value::Float(5.0));
        assert_eq!(raw("-.5"), Value::Float(-0.5));
        for text in ["1,5", "NaN", "inf", "  ", " x", ".", "-", "1e", "--1", "31/12/2026"] {
            assert_eq!(raw(text), Value::Text, "{text}");
        }
    }

    #[test]
    fn dates_and_stamps() {
        assert_eq!(raw("99999999999999999999"), Value::Text);
        assert_eq!(raw("1970-01-02"), Value::Date(1));
        assert_eq!(raw("2024-02-29"), Value::Date(19_782));
        assert_eq!(raw("2023-02-29"), Value::Text);
        assert_eq!(raw("1969-12-31"), Value::Date(-1));
        let stamp = |micros, offset| Value::Stamp { micros, offset };
        assert_eq!(raw("1970-01-01T00:00:01.5"), stamp(1_500_000, None));
        assert_eq!(raw("1970-01-01 01:00"), stamp(3_600_000_000, None));
        assert_eq!(raw("1970-01-01T01:00:00+01:00"), stamp(0, Some(60)));
        assert_eq!(raw("1970-01-01T00:00:00-0130"), stamp(5_400_000_000, Some(-90)));
        assert_eq!(raw("1970-01-01T00:00:00Z"), stamp(0, Some(0)));
        assert_eq!(raw("1970-01-01T00:00:00.1234567"), Value::Text);
        assert_eq!(raw("1970-01-01T24:00"), Value::Text);
        let dmy = Reading {
            dmy: true,
            ..Reading::default()
        };
        assert_eq!(Cell::Str("12").value_in(dmy), Value::Text);
        assert_eq!(Cell::Str("1970-01-02").value_in(dmy), Value::Date(1));
        assert_eq!(Cell::Str("02/01/1970").value_in(dmy), Value::Date(1));
        let epoch = Reading {
            epoch: Some(1000),
            ..Reading::default()
        };
        assert_eq!(Cell::Raw("1500").value_in(epoch), stamp(1_500_000, Some(0)));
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

    #[test]
    fn a_column_reads_one_way() {
        // "1,5" reads only with a decimal comma, so "1,234" is 1.234 there.
        let d = decide(&["1,234", "1,5"]);
        assert_eq!((d.kind, d.reading.comma), (Kind::Float, true));
        let note = d.note.unwrap();
        assert_eq!(
            (note.decimal, note.decimal_by, note.ambiguous.len()),
            (Some(','), Some(ReadBy::Data), 0)
        );
        // Day first is decided by 13/04; 03/04 is then 3 April.
        let d = decide(&["03/04/2026", "13/04/2026"]);
        assert_eq!((d.kind, d.reading.dmy), (Kind::Date, true));
        assert_eq!(d.note.unwrap().date_order_by, Some(ReadBy::Data));
        // Neither order fits every value: text.
        assert_eq!(kind(&["13/04/2026", "04/13/2026"]), Kind::Text);
        // "12,345,678" has two groups: thousands.
        assert_eq!(decide(&["12,345,678", "1,234"]).note.unwrap().decimal, Some('.'));
    }

    #[test]
    fn an_unsettled_column_is_text_and_reported() {
        let d = decide(&["1,234", "12"]);
        assert_eq!((d.kind, d.unsettled), (Kind::Text, Some(0)));
        let note = d.note.unwrap();
        assert_eq!((note.decimal, note.decimal_by), (None, None));
        let a = &note.ambiguous[0];
        assert_eq!((a.axis.as_str(), a.record, a.value.as_str()), ("decimal", 1, "1,234"));
        assert_eq!(a.allows, [".", ","]);
        let d = decide(&["03/04/2026", "04/04/2026"]);
        assert_eq!((d.kind, d.unsettled), (Kind::Text, Some(1)));
        assert_eq!(d.note.unwrap().ambiguous[0].allows, ["dmy", "mdy"]);
    }

    #[test]
    fn the_import_the_file_or_a_schema_settle_it() {
        let s = seen(&["03/04/2026", "04/04/2026"]);
        // The import's own order.
        let d = s.decide("root", None, [None, Some(true)], &NOTHING, None, [true; 4]);
        let note = d.note.unwrap();
        assert_eq!((d.kind, note.date_order_by), (Kind::Date, Some(ReadBy::Import)));
        assert!(note.ambiguous.is_empty());
        // Another column of the export, named, the ambiguity still reported.
        let file = [FileSays::Nothing, FileSays::Settled(true, "root".into(), "due".into())];
        let d = s.decide("root", None, [None; 2], &file, None, [true; 4]);
        let note = d.note.unwrap();
        assert_eq!((d.kind, d.reading.dmy), (Kind::Date, true));
        assert_eq!(
            (note.date_order_by, note.date_order_from.as_deref()),
            (Some(ReadBy::File), Some("due"))
        );
        assert_eq!(note.ambiguous.len(), 1);
        let file = [FileSays::Nothing, FileSays::Settled(false, "lines".into(), "at".into())];
        let note = s.decide("root", None, [None; 2], &file, None, [true; 4]).note.unwrap();
        assert_eq!(note.date_order_from.as_deref(), Some("lines/at"));
        // The user's locale, when nothing in the export settles it.
        let nl = UserWays {
            ways: [true, true],
            tag: "nl-NL".into(),
        };
        let d = s.decide("root", None, [None; 2], &NOTHING, Some(&nl), [true; 4]);
        let note = d.note.unwrap();
        assert_eq!((d.kind, d.reading.dmy), (Kind::Date, true));
        assert_eq!(
            (note.date_order_by, note.date_order_from.as_deref()),
            (Some(ReadBy::Locale), Some("nl-NL"))
        );
        // The export's own evidence beats it.
        let d = seen(&["04/13/2026", "03/04/2026"]).decide("root", None, [None; 2], &NOTHING, Some(&nl), [true; 4]);
        assert_eq!((d.kind, d.reading.dmy), (Kind::Date, false));
        // Columns that disagree settle nothing.
        let file = [FileSays::Nothing, FileSays::Conflict];
        let d = s.decide("root", None, [None; 2], &file, None, [true; 4]);
        assert_eq!(d.kind, Kind::Text);
        assert!(d.note.unwrap().ambiguous[0].file_conflict);
        let mut says = FileSays::Nothing;
        says.add(true, || ("root".into(), "a".into()));
        says.add(true, || ("root".into(), "b".into()));
        assert_eq!(says, FileSays::Settled(true, "root".into(), "a".into()));
        says.add(false, || ("root".into(), "c".into()));
        assert_eq!(says, FileSays::Conflict);
        // What a column settles for the others: only what its own values settle.
        assert_eq!(
            seen(&["13/04/2026"]).settles(None, [None; 2], [true; 4]),
            [None, Some(true)]
        );
        assert_eq!(s.settles(None, [None; 2], [true; 4]), [None, None]);
        assert_eq!(
            seen(&["13/04/2026"]).settles(None, [None, Some(true)], [true; 4]),
            [None, None]
        );
        // The schema's way.
        let rule = ColumnRead {
            decimal: Some(','),
            ..ColumnRead::new("x")
        };
        let d = seen(&["1,234"]).decide("root", Some(&rule), [None; 2], &NOTHING, None, [true; 4]);
        assert_eq!(
            (d.kind, d.note.unwrap().decimal_by),
            (Kind::Float, Some(ReadBy::Schema))
        );
    }

    #[test]
    fn percentages_offsets_and_hints_are_reported() {
        assert!(decide(&["12,5 %", "3 %"]).note.unwrap().percent);
        let note = decide(&["2026-01-01T00:00+01:00", "2026-01-01t00:00-05:30"])
            .note
            .unwrap();
        assert_eq!(note.offsets, ["+01:00", "-05:30"]);
        let note = decide(&["1775000000", "1775000300"]).note.unwrap();
        assert_eq!(note.epoch_hint, Some(ReadAs::EpochSeconds));
        assert!(decide(&["12", "x"]).note.is_none());
        // yyyymmdd: integers, with a hint; a schema's date reads them.
        let d = decide(&["20260403", "20261231"]);
        assert_eq!((d.kind, d.note.unwrap().date_hint), (Kind::Int, Some(ReadAs::Date)));
        assert!(decide(&["20260403", "20261332"]).note.is_none());
        let rule = ColumnRead {
            as_type: Some(ReadAs::Date),
            ..ColumnRead::new("x")
        };
        let d = seen(&["20260403"]).decide("root", Some(&rule), [None; 2], &NOTHING, None, [true; 4]);
        assert_eq!(d.kind, Kind::Date);
        assert_eq!(Cell::Raw("20260403").value_in(d.reading), Value::Date(20_546));
        assert!(fits(ReadAs::Date, Value::Int(20_260_403)) && !fits(ReadAs::Date, Value::Int(20_261_332)));
    }

    #[test]
    fn amounts_of_one_currency() {
        let d = decide(&["$1,234.50", "-$12", "($3)", "$-4"]);
        assert_eq!(d.kind, Kind::Float);
        assert_eq!(d.note.unwrap().currency.as_deref(), Some("$"));
        assert_eq!(raw("($3)"), Value::Int(-3));
        assert_eq!(raw("-$12.5"), Value::Float(-12.5));
        let d = decide(&["12,50 €", "€ 3,25", "1.234,50\u{a0}€"]);
        assert_eq!((d.kind, d.reading.comma), (Kind::Float, true));
        // Several symbols, or amounts with and without one: text, reported.
        let d = decide(&["$12", "€12"]);
        let note = d.note.unwrap();
        assert_eq!((d.kind, note.mixed_currency), (Kind::Text, true));
        assert_eq!(kind(&["$12", "12"]), Kind::Text);
        for text in ["$", "$12%", "$$12", "12 $ 3", "US$12", "12 EUR", "$007"] {
            assert_eq!(raw(text), Value::Text, "{text}");
        }
    }

    #[test]
    fn times_and_named_dates() {
        assert_eq!(kind(&["10:30", "23:59:59.5", "1:30 PM"]), Kind::Time);
        assert_eq!(raw("1:30 PM"), Value::Time(48_600_000_000));
        assert_eq!(kind(&["10:30", "24:00"]), Kind::Text);
        assert_eq!(kind(&["10:30", "2026-04-03"]), Kind::Text);
        let apr_3 = Value::Date(20_546);
        for text in [
            "3 Apr 2026",
            "03-apr-2026",
            "April 3, 2026",
            "Apr 3 2026",
            "3. April 2026",
            "3 avr. 2026",
            "3 mrt 2026",
        ] {
            let want = if text.contains("mrt") {
                Value::Date(20_515)
            } else {
                apr_3
            };
            assert_eq!(raw(text), want, "{text}");
        }
        assert_eq!(raw("3 Apr 26"), apr_3);
        assert_eq!(decide(&["3 Apr 26"]).note.unwrap().two_digit_years_from, Some(1969));
        assert!(matches!(raw("3 Apr 2026 10:30"), Value::Stamp { offset: None, .. }));
        for text in ["Apr 2026", "item 5", "3 Foo 2026", "31 Apr 2026", "April 3", "2026W14"] {
            assert_eq!(raw(text), Value::Text, "{text}");
        }
    }
}
