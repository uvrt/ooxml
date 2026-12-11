//! What one field is, and the type of a column of them.
//!
//! The rules (version [`RULES_VERSION`], part of every import's recipe and so of its key):
//!
//! - blank: an empty field, JSON `null`, a JSON key that is missing, or a JSON `""`; a
//!   delimited number is read without the spaces around it (` 12 ` is 12, as Excel reads
//!   it; a date is not), and text is kept as written;
//! - boolean: `true` or `false`, in any case (Excel writes `TRUE`);
//! - integer and float: as [`super::readings`] reads numbers, under the column's reading
//!   of the decimal mark; an integer has no mark, exponent or percent and fits `i64`;
//! - date: `YYYY-MM-DD`, or as [`super::readings`] reads dates written day or month first
//!   under the column's reading, or year first with `/`;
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
//!
//! A JSON string is only ever a date, a timestamp or text: the export said string. A
//! column's type covers every value it has: integers with floats are floats when every
//! integer is exact as a double (|n| <= 2^53), dates with timestamps are timestamps (the
//! date at midnight) when none of them has an offset, timestamps all with offsets are UTC,
//! all without are wall-clock; any other mix is text. A column of blanks only is text.

use super::readings::{local_date, number_in, shape, year_first, Reading, Shape};
use super::schema::{Ambiguity, ColumnRead, ColumnReading, DateOrder, ReadAs, ReadBy};
use arrow_schema::{DataType, TimeUnit};
use serde_json::Number;
use std::borrow::Cow;

/// The version of these rules: a change to any of them changes every import's key.
pub(crate) const RULES_VERSION: u32 = 5;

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
            Cell::Str(text) => str_in(text, reading.dmy),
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
            _ => value,
        }
    }

    /// What the field is under each reading.
    pub(crate) fn field(&self) -> Field {
        match self {
            Cell::Raw(text) => raw_field(text),
            Cell::Str(text) => match date_or_stamp(text).or_else(|| year_first(text)) {
                Some(value) => Field::Same(value),
                None => match local_date(text) {
                    Some(date) => both(Field::Date, date.value(false), date.value(true)),
                    None => Field::Same(Value::Text),
                },
            },
            _ => Field::Same(self.value_in(Reading::default())),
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

/// A JSON string under the date order `dmy`.
fn str_in(text: &str, dmy: bool) -> Value {
    date_or_stamp(text)
        .or_else(|| year_first(text))
        .or_else(|| local_date(text).and_then(|date| date.value(dmy)))
        .unwrap_or(Value::Text)
}

/// How a delimited field begins.
enum Start<'a> {
    Blank,
    /// Not as a number or a date does: a boolean or text.
    Word,
    /// As a number or a date does. A number is read without the spaces around it, a date
    /// as written: Excel reads ` 42 ` as 42, and ` 03/04/2026 ` as text.
    Numeric(&'a str),
}

fn start(text: &str) -> Start<'_> {
    if text.is_empty() {
        return Start::Blank;
    }
    let inner = text.trim_matches(' ');
    match inner.as_bytes().first() {
        Some(b'0'..=b'9' | b'+' | b'-' | b'.' | b'(') => Start::Numeric(inner),
        _ => Start::Word,
    }
}

/// Whether a delimited field is a percentage.
fn percent(text: &str) -> bool {
    text.trim_end_matches(' ').ends_with('%')
}

/// A boolean, or text.
fn word(text: &str) -> Value {
    if text.eq_ignore_ascii_case("true") {
        Value::Bool(true)
    } else if text.eq_ignore_ascii_case("false") {
        Value::Bool(false)
    } else {
        Value::Text
    }
}

// A field is a number or a date, never both: one with a `/`, a `:` or an inner `-` is never a
// number ([`Shape::Datey`]), and is tried as a date only; any other, as a number first.

fn raw_in(text: &str, reading: Reading) -> Value {
    match start(text) {
        Start::Blank => Value::Blank,
        Start::Word => word(text),
        Start::Numeric(number) => {
            if shape(number) != Shape::Datey {
                if let Some(value) = number_in(number, reading.comma) {
                    return value;
                }
            }
            if let Some(value) = date_or_stamp(text).or_else(|| year_first(text)) {
                return value;
            }
            local_date(text)
                .and_then(|date| date.value(reading.dmy))
                .unwrap_or(Value::Text)
        }
    }
}

fn raw_field(text: &str) -> Field {
    match start(text) {
        Start::Blank => Field::Same(Value::Blank),
        Start::Word => Field::Same(word(text)),
        Start::Numeric(number) => {
            let (point, comma) = match shape(number) {
                Shape::Plain => {
                    let value = number_in(number, false);
                    (value, value)
                }
                Shape::PointOnly => (number_in(number, false), None),
                Shape::Other => (number_in(number, false), number_in(number, true)),
                Shape::Datey => (None, None),
            };
            if point.is_some() || comma.is_some() {
                return both(Field::Num, point, comma);
            }
            if let Some(value) = date_or_stamp(text).or_else(|| year_first(text)) {
                return Field::Same(value);
            }
            match local_date(text) {
                Some(date) => both(Field::Date, date.value(false), date.value(true)),
                None => Field::Same(Value::Text),
            }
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
            Kind::Stamp { zoned } => DataType::Timestamp(TimeUnit::Microsecond, zoned.then(|| "UTC".into())),
            Kind::Text => DataType::Dictionary(Box::new(DataType::Int32), Box::new(DataType::Utf8)),
        }
    }
}

/// Whether `value` is one of the type `want` (blanks are of every type).
pub(crate) fn fits(want: ReadAs, value: Value) -> bool {
    matches!(
        (want, value),
        (_, Value::Blank)
            | (ReadAs::Text, _)
            | (ReadAs::Bool, Value::Bool(_))
            | (ReadAs::Int | ReadAs::EpochSeconds | ReadAs::EpochMillis, Value::Int(_))
            | (ReadAs::Float, Value::Int(_) | Value::Float(_))
            | (ReadAs::Date, Value::Date(_))
            | (ReadAs::Timestamp, Value::Date(_) | Value::Stamp { .. })
    )
}

/// The first value of a column that read both ways with different values.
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

    fn ambiguity(&self, axis: &str) -> Ambiguity {
        let text = self.text.get(..usize::from(self.len)).unwrap_or_default();
        Ambiguity {
            axis: axis.to_owned(),
            record: self.record,
            value: String::from_utf8_lossy(text).into_owned(),
        }
    }
}

/// The distinct offsets of a column's timestamps: the first [`OFFSETS`].
const OFFSETS: usize = 8;

/// What a column's values have been, under each reading, through the first pass: their
/// kinds (as bits), the first value that read both ways, and what the reading reports.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Seen {
    /// Kinds of the values that read the same under every reading.
    common: u16,
    /// Kinds of the numbers that read differently: under the decimal point and comma.
    num: [u16; 2],
    /// Kinds of the dates that read differently: month first and day first.
    date: [u16; 2],
    /// The first value that read both ways with different values: number, date.
    ambiguous: [Option<Sample>; 2],
    percent: bool,
    offsets: [i16; OFFSETS],
    n_offsets: u8,
    more_offsets: bool,
    /// The least and greatest integers that read the same under every reading.
    ints: Option<(i64, i64)>,
}

/// What [`Seen::decide`] chose for a column.
#[derive(Debug, Clone)]
pub(crate) struct Decided {
    pub(crate) kind: Kind,
    pub(crate) reading: Reading,
    /// What is reported of its reading, where a reading applied to it.
    pub(crate) note: Option<ColumnReading>,
}

/// The integers that are an epoch hint's seconds: 2000-01-01 up to 2100-01-01.
const EPOCH_SECONDS: std::ops::RangeInclusive<i64> = 946_684_800..=4_102_444_800;

impl Seen {
    /// The field `cell` of the record `record` (from 1).
    pub(crate) fn see(&mut self, cell: &Cell<'_>, record: u64) {
        match cell.field() {
            Field::Same(value) => {
                self.common |= bit(value);
                match value {
                    Value::Stamp { offset: Some(o), .. } => self.offset(o),
                    Value::Int(i) => self.ints = Some(self.ints.map_or((i, i), |(lo, hi)| (lo.min(i), hi.max(i)))),
                    Value::Float(_) if matches!(cell, Cell::Raw(text) if percent(text)) => self.percent = true,
                    _ => {}
                }
            }
            Field::Num(values) => {
                self.num[0] |= bit(values[0]);
                self.num[1] |= bit(values[1]);
                self.percent |= matches!(cell, Cell::Raw(text) if percent(text));
                self.ambiguous_at(0, values, cell, record);
            }
            Field::Date(values) => {
                self.date[0] |= bit(values[0]);
                self.date[1] |= bit(values[1]);
                self.ambiguous_at(1, values, cell, record);
            }
        }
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
        let r = Reading::of(index);
        let num = self.num.get(usize::from(r.comma)).copied().unwrap_or(0);
        let date = self.date.get(usize::from(r.dmy)).copied().unwrap_or(0);
        self.common | num | date
    }

    /// The column's type and reading, decided on all its values:
    /// - the readings the schema's `rule` allows, in the order of `prefer` (the locale's);
    /// - the first under which every value is of one type (with a schema type, every
    ///   value fits it: `fits`, by reading index); else the first, as text.
    pub(crate) fn decide(&self, prefer: Reading, rule: Option<&ColumnRead>, fits: [bool; 4]) -> Decided {
        let want = rule.and_then(|r| r.as_type);
        let allowed = |i: usize| {
            let r = Reading::of(i);
            rule.and_then(|r| r.decimal).is_none_or(|d| (d == ',') == r.comma)
                && rule
                    .and_then(|r| r.date_order)
                    .is_none_or(|o| (o == DateOrder::Dmy) == r.dmy)
        };
        let mut order: Vec<usize> = (0..4).filter(|&i| allowed(i)).collect();
        order.sort_by_key(|&i| {
            let r = Reading::of(i);
            (r.comma != prefer.comma, r.dmy != prefer.dmy)
        });
        let viable = |i: usize| match want {
            Some(_) => fits.get(i).copied().unwrap_or(false),
            None => kind_of(self.bits(i)) != Kind::Text,
        };
        let first = order.first().copied().unwrap_or(prefer.index());
        let chosen = order.iter().copied().find(|&i| viable(i)).unwrap_or(first);
        let bits = self.bits(chosen);
        let mut reading = Reading::of(chosen);
        let kind = match want {
            None => kind_of(bits),
            Some(want) => {
                reading.epoch = match want {
                    ReadAs::EpochSeconds => Some(1_000_000),
                    ReadAs::EpochMillis => Some(1_000),
                    _ => None,
                };
                forced(want, bits)
            }
        };
        let flip = |mask: usize| viable(chosen ^ mask);
        let note = self.note(rule, reading, kind, [flip(2), flip(1)]);
        Decided { kind, reading, note }
    }

    /// What is reported of a column read with `reading` as `kind`: `other` says whether the
    /// other decimal mark and the other date order were viable too.
    fn note(&self, rule: Option<&ColumnRead>, reading: Reading, kind: Kind, other: [bool; 2]) -> Option<ColumnReading> {
        let used = [self.num[0] | self.num[1] != 0, self.date[0] | self.date[1] != 0];
        let epoch_hint = match (kind, self.ints, used[0]) {
            (Kind::Int, Some((lo, hi)), false) if EPOCH_SECONDS.contains(&lo) && EPOCH_SECONDS.contains(&hi) => {
                Some(ReadAs::EpochSeconds)
            }
            (Kind::Int, Some((lo, hi)), false)
                if EPOCH_SECONDS.contains(&(lo / 1000)) && EPOCH_SECONDS.contains(&(hi / 1000)) =>
            {
                Some(ReadAs::EpochMillis)
            }
            _ => None,
        };
        let epoch_hint = epoch_hint.filter(|_| reading.epoch.is_none());
        if kind == Kind::Text && rule.is_none() {
            return None;
        }
        if !used[0] && !used[1] && self.n_offsets == 0 && epoch_hint.is_none() && rule.is_none() && !self.percent {
            return None;
        }
        let by = |schema: bool, other: bool| match (schema, other) {
            (true, _) => ReadBy::Schema,
            (false, true) => ReadBy::Locale,
            (false, false) => ReadBy::Data,
        };
        let decimal_by = by(rule.is_some_and(|r| r.decimal.is_some()), other[0]);
        let date_order_by = by(rule.is_some_and(|r| r.date_order.is_some()), other[1]);
        let mut ambiguous = Vec::new();
        for (axis, (name, by)) in [("decimal", decimal_by), ("date_order", date_order_by)]
            .into_iter()
            .enumerate()
        {
            if let (true, ReadBy::Locale, Some(Some(sample))) =
                (used.get(axis) == Some(&true), by, self.ambiguous.get(axis))
            {
                ambiguous.push(sample.ambiguity(name));
            }
        }
        let offsets = self.offsets.get(..usize::from(self.n_offsets)).unwrap_or_default();
        Some(ColumnReading {
            decimal: used[0].then_some(if reading.comma { ',' } else { '.' }),
            decimal_by: used[0].then_some(decimal_by),
            date_order: used[1].then_some(if reading.dmy { DateOrder::Dmy } else { DateOrder::Mdy }),
            date_order_by: used[1].then_some(date_order_by),
            ambiguous,
            as_type: rule.and_then(|r| r.as_type),
            percent: self.percent,
            offsets: offsets.iter().map(|&o| offset_text(o)).collect(),
            more_offsets: self.more_offsets,
            epoch_hint,
            ..ColumnReading::default()
        })
    }
}

/// The type a schema's `want` makes of a column whose values had the kinds `bits`.
fn forced(want: ReadAs, bits: u16) -> Kind {
    match want {
        ReadAs::Text => Kind::Text,
        ReadAs::Bool => Kind::Bool,
        ReadAs::Int => Kind::Int,
        ReadAs::Float => Kind::Float,
        ReadAs::Date => Kind::Date,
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

    fn kind(values: &[&str]) -> Kind {
        seen(values).decide(Reading::default(), None, [true; 4]).kind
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
        // As Excel reads them (csv-open-excel.json, en_US): spaces around, a mark at either end.
        assert_eq!(raw(" 12 "), Value::Int(12));
        assert_eq!(raw(".5"), Value::Float(0.5));
        assert_eq!(raw("5."), Value::Float(5.0));
        assert_eq!(raw("-.5"), Value::Float(-0.5));
        for text in [
            "1,5",
            " 12/31/2026",
            "12/31/2026 ",
            "NaN",
            "inf",
            "  ",
            " x",
            ".",
            "-",
            "1e",
            "--1",
            "31/12/2026",
        ] {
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
        let comma = Reading {
            comma: true,
            ..Reading::default()
        };
        let decide = |values: &[&str], prefer| seen(values).decide(prefer, None, [true; 4]);
        // "1,5" reads only with a decimal comma, so "1,234" is 1.234 there.
        let d = decide(&["1,234", "1,5"], Reading::default());
        assert_eq!((d.kind, d.reading.comma), (Kind::Float, true));
        let note = d.note.unwrap();
        assert_eq!(
            (note.decimal, note.decimal_by, note.ambiguous.len()),
            (Some(','), Some(ReadBy::Data), 0)
        );
        // Only "1,234": both ways, the locale's, and reported.
        let d = decide(&["1,234", "12"], Reading::default());
        assert_eq!((d.kind, d.reading.comma), (Kind::Int, false));
        let note = d.note.unwrap();
        assert_eq!(note.decimal_by, Some(ReadBy::Locale));
        assert_eq!(
            (note.ambiguous[0].record, note.ambiguous[0].value.as_str()),
            (1, "1,234")
        );
        assert_eq!(decide(&["1,234"], comma).kind, Kind::Float);
        // Day first is decided by 13/04; 03/04 is then 3 April.
        let d = decide(&["03/04/2026", "13/04/2026"], Reading::default());
        assert_eq!((d.kind, d.reading.dmy), (Kind::Date, true));
        assert_eq!(d.note.unwrap().date_order_by, Some(ReadBy::Data));
        let d = decide(
            &["03/04/2026", "04/04/2026"],
            Reading {
                dmy: true,
                ..Reading::default()
            },
        );
        let note = d.note.unwrap();
        assert_eq!(
            (note.date_order, note.date_order_by),
            (Some(DateOrder::Dmy), Some(ReadBy::Locale))
        );
        assert_eq!(note.ambiguous[0].axis, "date_order");
        // Neither order fits every value: text.
        assert_eq!(
            decide(&["13/04/2026", "04/13/2026"], Reading::default()).kind,
            Kind::Text
        );
        // Percentages, offsets and the epoch hint are reported.
        assert!(decide(&["12,5 %", "3 %"], comma).note.unwrap().percent);
        let note = decide(&["2026-01-01T00:00+01:00", "2026-01-01T00:00-05:30"], comma)
            .note
            .unwrap();
        assert_eq!(note.offsets, ["+01:00", "-05:30"]);
        let note = decide(&["1775000000", "1775000300"], comma).note.unwrap();
        assert_eq!(note.epoch_hint, Some(ReadAs::EpochSeconds));
        assert!(decide(&["12", "x"], comma).note.is_none());
    }

    #[test]
    fn a_schema_decides() {
        let rule = ColumnRead {
            decimal: Some(','),
            ..ColumnRead::new("x")
        };
        let d = seen(&["1,234"]).decide(Reading::default(), Some(&rule), [true; 4]);
        assert_eq!(
            (d.kind, d.note.unwrap().decimal_by),
            (Kind::Float, Some(ReadBy::Schema))
        );
        let rule = ColumnRead {
            as_type: Some(ReadAs::EpochMillis),
            ..ColumnRead::new("x")
        };
        let d = seen(&["1500"]).decide(Reading::default(), Some(&rule), [true; 4]);
        assert_eq!((d.kind, d.reading.epoch), (Kind::Stamp { zoned: true }, Some(1000)));
        assert!(fits(ReadAs::Float, Value::Int(1)) && !fits(ReadAs::Int, Value::Float(1.5)));
    }
}
