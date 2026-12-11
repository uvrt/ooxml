//! One value of a column, as a query reads it ([`Cell`]), a column's type as the tools name
//! it ([`ColumnType`]), and a filter's value read as a column's type ([`Bound`]).

use arrow_array::cast::AsArray;
use arrow_array::types::{Date32Type, Float64Type, Int32Type, Int64Type, Time64MicrosecondType};
use arrow_array::{Array, ArrayRef};
use arrow_schema::{DataType, TimeUnit};
use std::cmp::Ordering;
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// A column's type, by the words a schema reads a column as ([`crate::ReadAs`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnType {
    /// `true`/`false`.
    Bool,
    /// 64-bit integers.
    Int,
    /// Doubles.
    Float,
    /// Days.
    Date,
    /// Dates and times; `zoned`: UTC (the export gave offsets), else wall-clock.
    Timestamp {
        /// Ticks per second (1,000,000 for the importer's microseconds).
        per_second: i64,
        /// UTC, or wall-clock.
        zoned: bool,
    },
    /// Times of day, in microseconds since midnight.
    Time,
    /// Text (dictionary-encoded, or plain).
    Text,
}

impl ColumnType {
    /// The type of a column of `data_type`, if a query reads it.
    #[must_use]
    pub fn of(data_type: &DataType) -> Option<Self> {
        Some(match data_type {
            DataType::Boolean => Self::Bool,
            DataType::Int64 => Self::Int,
            DataType::Float64 => Self::Float,
            DataType::Date32 => Self::Date,
            DataType::Timestamp(unit, zone) => Self::Timestamp {
                per_second: match unit {
                    TimeUnit::Second => 1,
                    TimeUnit::Millisecond => 1_000,
                    TimeUnit::Microsecond => 1_000_000,
                    TimeUnit::Nanosecond => 1_000_000_000,
                },
                zoned: zone.is_some(),
            },
            DataType::Time64(TimeUnit::Microsecond) => Self::Time,
            DataType::Utf8 => Self::Text,
            DataType::Dictionary(key, value) if **key == DataType::Int32 && **value == DataType::Utf8 => Self::Text,
            _ => return None,
        })
    }

    /// Its name: `bool`, `int`, `float`, `date`, `timestamp` or `text`.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::Int => "int",
            Self::Float => "float",
            Self::Date => "date",
            Self::Timestamp { .. } => "timestamp",
            Self::Time => "time",
            Self::Text => "text",
        }
    }
}

/// One value of a column. A timestamp is in its column's ticks ([`ColumnType::Timestamp`]).
#[derive(Debug, Clone)]
pub enum Cell {
    /// A blank (null).
    Blank,
    /// A boolean.
    Bool(bool),
    /// An integer.
    Int(i64),
    /// A double.
    Float(f64),
    /// Days since 1970-01-01.
    Date(i32),
    /// Ticks since 1970-01-01 00:00, `per_second` a second; `zoned`: UTC.
    Stamp {
        /// The ticks.
        ticks: i64,
        /// Ticks per second.
        per_second: i64,
        /// UTC, or wall-clock.
        zoned: bool,
    },
    /// A time of day, in microseconds since midnight.
    Time(i64),
    /// Text.
    Text(Arc<str>),
}

impl Cell {
    /// Row `row` of `array`, a column of type `kind`.
    #[must_use]
    pub fn at(array: &ArrayRef, kind: ColumnType, row: usize) -> Self {
        if array.is_null(row) {
            return Self::Blank;
        }
        match kind {
            ColumnType::Bool => Self::Bool(array.as_boolean().value(row)),
            ColumnType::Int => Self::Int(array.as_primitive::<Int64Type>().value(row)),
            ColumnType::Float => Self::Float(array.as_primitive::<Float64Type>().value(row)),
            ColumnType::Date => Self::Date(array.as_primitive::<Date32Type>().value(row)),
            ColumnType::Timestamp { per_second, zoned } => Self::Stamp {
                ticks: ticks(array, row),
                per_second,
                zoned,
            },
            ColumnType::Time => Self::Time(array.as_primitive::<Time64MicrosecondType>().value(row)),
            ColumnType::Text => Self::Text(text_at(array, row).into()),
        }
    }

    /// Whether it is blank.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        matches!(self, Self::Blank)
    }

    /// Its text, as a filter writes it: numbers as written, dates ISO (`2026-01-05`),
    /// timestamps ISO with a `T` (and `Z` when UTC), times of day `10:30:00` (`10:30:00.25`),
    /// blanks empty.
    #[must_use]
    pub fn text(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    /// Writes [`Cell::text`] to `out`.
    pub fn write(&self, out: &mut String) {
        let _ = match self {
            Self::Blank => Ok(()),
            Self::Bool(b) => write!(out, "{b}"),
            Self::Int(n) => {
                digits(out, *n, 1);
                Ok(())
            }
            Self::Float(x) => write!(out, "{x}"),
            Self::Date(days) => write_date(out, i64::from(*days)),
            Self::Stamp {
                ticks,
                per_second,
                zoned,
            } => {
                let (seconds, rest) = (ticks.div_euclid(*per_second), ticks.rem_euclid(*per_second));
                let (days, time) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
                let _ = write_date(out, days);
                out.push('T');
                write_time(out, time, rest, *per_second);
                if *zoned {
                    out.push('Z');
                }
                Ok(())
            }
            Self::Time(micros) => {
                write_time(
                    out,
                    micros.div_euclid(1_000_000),
                    micros.rem_euclid(1_000_000),
                    1_000_000,
                );
                Ok(())
            }
            Self::Text(t) => {
                out.push_str(t);
                Ok(())
            }
        };
    }

    fn rank(&self) -> u8 {
        match self {
            Self::Bool(_) => 0,
            Self::Int(_) | Self::Float(_) => 1,
            Self::Date(_) => 2,
            Self::Stamp { .. } => 3,
            Self::Time(_) => 4,
            Self::Text(_) => 5,
            Self::Blank => 6,
        }
    }

    /// The order a sort gives: values of one column by value, blanks last.
    #[must_use]
    pub fn order(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Bool(a), Self::Bool(b)) => a.cmp(b),
            (Self::Int(a), Self::Int(b)) => a.cmp(b),
            (Self::Float(a), Self::Float(b)) => a.total_cmp(b),
            (Self::Int(a), Self::Float(b)) => (*a as f64).total_cmp(b),
            (Self::Float(a), Self::Int(b)) => a.total_cmp(&(*b as f64)),
            (Self::Date(a), Self::Date(b)) => a.cmp(b),
            (Self::Stamp { ticks: a, .. }, Self::Stamp { ticks: b, .. }) => a.cmp(b),
            (Self::Time(a), Self::Time(b)) => a.cmp(b),
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

impl PartialEq for Cell {
    fn eq(&self, other: &Self) -> bool {
        self.rank() == other.rank() && self.order(other) == Ordering::Equal
    }
}

impl Eq for Cell {}

impl Hash for Cell {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.rank().hash(state);
        match self {
            Self::Blank => {}
            Self::Bool(b) => b.hash(state),
            Self::Int(n) => (*n as f64).to_bits().hash(state),
            Self::Float(x) => (if *x == 0.0 { 0.0f64 } else { *x }).to_bits().hash(state),
            Self::Date(d) => d.hash(state),
            Self::Stamp { ticks, .. } | Self::Time(ticks) => ticks.hash(state),
            Self::Text(t) => t.hash(state),
        }
    }
}

/// The text of row `row` of a text column (dictionary-encoded or plain), not blank.
pub(crate) fn text_at(array: &ArrayRef, row: usize) -> &str {
    match array.as_dictionary_opt::<Int32Type>() {
        Some(dict) => {
            let key = usize::try_from(dict.keys().value(row)).unwrap_or(0);
            dict.values().as_string::<i32>().value(key)
        }
        None => array.as_string::<i32>().value(row),
    }
}

/// The ticks of row `row` of a timestamp column.
pub(crate) fn ticks(array: &ArrayRef, row: usize) -> i64 {
    match array.data_type() {
        DataType::Timestamp(TimeUnit::Second, _) => array
            .as_primitive::<arrow_array::types::TimestampSecondType>()
            .value(row),
        DataType::Timestamp(TimeUnit::Millisecond, _) => array
            .as_primitive::<arrow_array::types::TimestampMillisecondType>()
            .value(row),
        DataType::Timestamp(TimeUnit::Nanosecond, _) => array
            .as_primitive::<arrow_array::types::TimestampNanosecondType>()
            .value(row),
        _ => array
            .as_primitive::<arrow_array::types::TimestampMicrosecondType>()
            .value(row),
    }
}

/// `seconds` into a day as `10:30:00`, then `rest` of `per_second` as a fraction where not
/// zero (`.25`).
fn write_time(out: &mut String, seconds: i64, rest: i64, per_second: i64) {
    for (at, part) in [seconds / 3600, seconds / 60 % 60, seconds % 60]
        .into_iter()
        .enumerate()
    {
        if at > 0 {
            out.push(':');
        }
        digits(out, part, 2);
    }
    if rest != 0 {
        let digits = per_second.ilog10() as usize;
        let _ = write!(out, ".{rest:0digits$}");
        while out.ends_with('0') {
            out.pop();
        }
    }
}

/// A time of day a filter wrote, `10:30`, `10:30:15` or `10:30:15.25` (24-hour; the hour
/// one or two digits): microseconds since midnight, or `None`.
pub(crate) fn time_of_day(text: &str) -> Option<i64> {
    let mut parts = text.trim().split(':');
    let (h, m, s) = (parts.next()?, parts.next()?, parts.next());
    let (s, f) = s.map_or(("00", ""), |s| s.split_once('.').unwrap_or((s, "")));
    let digits = |t: &str| t.bytes().all(|b| b.is_ascii_digit()) && !t.is_empty();
    let ok = parts.next().is_none()
        && (1..=2).contains(&h.len())
        && m.len() == 2
        && s.len() == 2
        && f.len() <= 6
        && [h, m, s].into_iter().all(digits)
        && (f.is_empty() || digits(f));
    if !ok {
        return None;
    }
    let (hour, minute, second): (i64, i64, i64) = (h.parse().ok()?, m.parse().ok()?, s.parse().ok()?);
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let fraction = if f.is_empty() {
        0
    } else {
        f.parse::<i64>().ok()? * 10i64.pow(6 - f.len() as u32)
    };
    Some(((hour * 60 + minute) * 60 + second) * 1_000_000 + fraction)
}

fn write_date(out: &mut String, days: i64) -> std::fmt::Result {
    let (y, m, d) = civil_from_days(days);
    digits(out, y, 4);
    out.push('-');
    digits(out, m, 2);
    out.push('-');
    digits(out, d, 2);
    Ok(())
}

/// `n` in decimal, at least `width` digits (zeros first): a search writes every number
/// of a column, so without the formatter's machinery.
fn digits(out: &mut String, n: i64, width: usize) {
    if n < 0 {
        out.push('-');
    }
    let mut buf = [b'0'; 20];
    let mut at = buf.len();
    let mut rest = n.unsigned_abs();
    while rest > 0 || buf.len() - at < width {
        at -= 1;
        if let Some(b) = buf.get_mut(at) {
            *b = b'0' + (rest % 10) as u8;
        }
        rest /= 10;
    }
    out.extend(buf.get(at..).unwrap_or_default().iter().map(|&b| char::from(b)));
}

/// The year, month and day of `days` since 1970-01-01 (H. Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

/// Days since 1970-01-01 of a day (H. Hinnant's `days_from_civil`).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// An ISO date or timestamp a filter wrote: `2026-01-05`, `2026-01-05T10:30[:15[.25]]`
/// (a space for the `T` too), with `Z` or an offset or neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct IsoTime {
    /// Days since 1970-01-01.
    pub days: i64,
    /// Microseconds into the day, if a time was written.
    pub micros: Option<i64>,
    /// The offset in minutes, if one was written.
    pub offset: Option<i64>,
}

impl IsoTime {
    /// `text` read, or `None`.
    pub fn read(text: &str) -> Option<Self> {
        let b = text.trim().as_bytes();
        let num = |from: usize, len: usize| -> Option<i64> {
            b.get(from..from + len)?
                .iter()
                .try_fold(0i64, |n, &d| d.is_ascii_digit().then(|| n * 10 + i64::from(d - b'0')))
        };
        if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
            return None;
        }
        let (year, month, day) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let last = match month {
            2 if leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            1..=12 => 31,
            _ => return None,
        };
        if !(1..=last).contains(&day) {
            return None;
        }
        let days = days_from_civil(year, month, day);
        if b.len() == 10 {
            return Some(Self {
                days,
                micros: None,
                offset: None,
            });
        }
        if !matches!(b.get(10), Some(b'T' | b' ')) || b.get(13) != Some(&b':') {
            return None;
        }
        let (hour, minute) = (num(11, 2)?, num(14, 2)?);
        let (mut at, mut second, mut fraction) = (16, 0, 0);
        if b.get(at) == Some(&b':') {
            second = num(at + 1, 2)?;
            at += 3;
            if b.get(at) == Some(&b'.') {
                let digits = b.get(at + 1..)?.iter().take_while(|d| d.is_ascii_digit()).count();
                if !(1..=6).contains(&digits) {
                    return None;
                }
                fraction = num(at + 1, digits)? * 10i64.pow(6 - digits as u32);
                at += 1 + digits;
            }
        }
        if hour > 23 || minute > 59 || second > 59 {
            return None;
        }
        let offset = match b.get(at..)? {
            [] => None,
            [b'Z'] => Some(0),
            [sign @ (b'+' | b'-'), h1, h2, b':', m1, m2] | [sign @ (b'+' | b'-'), h1, h2, m1, m2] => {
                let two = |a: u8, b: u8| {
                    (a.is_ascii_digit() && b.is_ascii_digit()).then(|| i64::from((a - b'0') * 10 + (b - b'0')))
                };
                let minutes = two(*h1, *h2)? * 60 + two(*m1, *m2)?;
                Some(if *sign == b'+' { minutes } else { -minutes })
            }
            _ => return None,
        };
        Some(Self {
            days,
            micros: Some(((hour * 60 + minute) * 60 + second) * 1_000_000 + fraction),
            offset,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_timestamps_write_iso() {
        assert_eq!(Cell::Date(20_458).text(), "2026-01-05");
        let stamp = |ticks, per_second, zoned| {
            Cell::Stamp {
                ticks,
                per_second,
                zoned,
            }
            .text()
        };
        assert_eq!(stamp(1_767_609_000_250_000, 1_000_000, true), "2026-01-05T10:30:00.25Z");
        assert_eq!(stamp(1_767_609_000_000, 1_000, false), "2026-01-05T10:30:00");
        assert_eq!(days_from_civil(2026, 1, 5), 20_458);
    }

    #[test]
    fn times_of_day_read_and_write() {
        assert_eq!(time_of_day("10:30"), Some(37_800_000_000));
        assert_eq!(time_of_day(" 9:05:07.5 "), Some(32_707_500_000));
        assert_eq!(time_of_day("24:00"), None);
        assert_eq!(time_of_day("10:3"), None);
        assert_eq!(time_of_day("10:30:15:00"), None);
        assert_eq!(Cell::Time(32_707_500_000).text(), "09:05:07.5");
        assert_eq!(Cell::Time(0).text(), "00:00:00");
    }

    #[test]
    fn iso_times_read() {
        let t = IsoTime::read("2026-01-05T10:30:15.5+02:00").unwrap();
        assert_eq!((t.days, t.micros, t.offset), (20_458, Some(37_815_500_000), Some(120)));
        assert_eq!(IsoTime::read("2026-02-29"), None);
        assert!(IsoTime::read("2026-01-05 10:30Z").is_some());
    }

    #[test]
    fn blanks_sort_last_and_numbers_compare_across_types() {
        assert_eq!(Cell::Blank.order(&Cell::Int(1)), Ordering::Greater);
        assert_eq!(Cell::Int(2).order(&Cell::Float(2.5)), Ordering::Less);
        assert_eq!(Cell::Int(2), Cell::Float(2.0));
    }
}
