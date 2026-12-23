//! Owns: a source value as a cell's text (ooxml-edit's `sources.label`, as a chart's
//! category label writes it): text as it is; a number as the General format writes it with
//! the locale's decimal separator; a logical value `TRUE` or `FALSE`; a date, a datetime or
//! a time -- and the ISO 8601 text of a `date`, `datetime` or `time` column -- in the
//! locale's day order (`moment_text`); a date in a pattern where one is given; and a value's
//! kind for a message (`what`).
//!
//! Must not: write a value's own text into a message (it may be private).

use super::{Cell, Clock, DatePattern, Day};
use ooxml_numfmt::Locale;

/// The column type labels whose ISO 8601 text is written as a date or a time.
const MOMENT_TYPES: [&str; 3] = ["date", "datetime", "time"];

/// A date, a datetime or a time of day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Moment {
    Date(Day),
    DateTime(Day, Clock),
    Time(Clock),
}

/// The value as a category label or a cell's text (`label`); `None` for a blank, or a
/// value no cell takes.
#[must_use]
pub fn label(value: &Cell, locale: &Locale, kind: Option<&str>, pattern: Option<&DatePattern>) -> Option<String> {
    if let Some(pattern) = pattern {
        if let Some(day) = date_value(value, kind) {
            return Some(pattern.format(day));
        }
    }
    match value {
        Cell::Text(text) => {
            if kind.is_some_and(|k| MOMENT_TYPES.contains(&k)) {
                if let Some(found) = moment_of(text) {
                    return Some(moment_text(found, locale));
                }
            }
            (!text.is_empty()).then(|| text.clone())
        }
        Cell::Bool(b) => Some(if *b { "TRUE" } else { "FALSE" }.to_owned()),
        Cell::Date(day) => Some(moment_text(Moment::Date(*day), locale)),
        Cell::DateTime(day, clock) => Some(moment_text(Moment::DateTime(*day, *clock), locale)),
        Cell::Time(clock) => Some(moment_text(Moment::Time(*clock), locale)),
        Cell::Int(digits) => Some(digits.clone()),
        Cell::Float(value) => Some(number_text(*value, locale)),
        Cell::Blank | Cell::Other(_) => None,
    }
}

/// A finite number as `label` writes it: a whole one as an integer, else to 15 significant
/// digits, the locale's decimal separator for `.`.
fn number_text(value: f64, locale: &Locale) -> String {
    #[allow(clippy::cast_possible_truncation)]
    let text = if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        ooxml_base::pyfmt::general(value, 15)
    };
    if locale.decimal_separator == '.' {
        text
    } else {
        text.replace('.', &locale.decimal_separator.to_string())
    }
}

/// Whether two numbers are the same to the 15 significant digits Excel shows and [`label`]
/// writes: a value calculated here may differ from Excel's saved one in its last bits.
#[must_use]
pub fn same_number(a: f64, b: f64) -> bool {
    a == b || ooxml_base::pyfmt::general(a, 15) == ooxml_base::pyfmt::general(b, 15)
}

/// The value when it is a date, for a date pattern (`date_value`): a date or a datetime's
/// day, or the ISO 8601 text of a `date` or `datetime` column's value.
#[must_use]
pub fn date_value(value: &Cell, kind: Option<&str>) -> Option<Day> {
    match value {
        Cell::Date(day) | Cell::DateTime(day, _) => Some(*day),
        Cell::Text(text) if matches!(kind, Some("date" | "datetime")) => match moment_of(text)? {
            Moment::Date(day) | Moment::DateTime(day, _) => Some(day),
            Moment::Time(_) => None,
        },
        _ => None,
    }
}

/// A value's kind for a message (`what`), never the value itself.
#[must_use]
pub fn what(value: &Cell) -> String {
    match value {
        Cell::Blank => "blank".to_owned(),
        Cell::Bool(_) => "a logical value".to_owned(),
        Cell::Text(t) if t.trim().is_empty() => "empty text".to_owned(),
        Cell::Text(_) => "text".to_owned(),
        Cell::Int(_) => "a int".to_owned(),
        Cell::Float(_) => "a float".to_owned(),
        Cell::Date(_) => "a date".to_owned(),
        Cell::DateTime(..) => "a datetime".to_owned(),
        Cell::Time(_) => "a time".to_owned(),
        Cell::Other(kind) => kind.clone(),
    }
}

/// What a chart's category or a date column's value is matched by as a moment (ooxml-edit's
/// `tools/shared.py` `_key` with moments): the date, datetime or time it is or names --
/// ISO 8601 text, or text as the locale writes one (`moment_of(..., written=True)`: `1/3/2026`
/// in `dmy`, a time after a space) -- else, for a number, the 1900-system serial's
/// (`dates.from_serial`), written in the locale's day order; `None` for anything else.
#[must_use]
pub fn moment_key(value: &Cell, locale: &Locale) -> Option<String> {
    let found = match value {
        Cell::Date(day) => Some(Moment::Date(*day)),
        Cell::DateTime(day, clock) => Some(Moment::DateTime(*day, *clock)),
        Cell::Time(clock) => Some(Moment::Time(*clock)),
        Cell::Text(text) => moment_of(text).or_else(|| written_moment(text, locale)),
        Cell::Int(digits) => digits.parse::<f64>().ok().and_then(serial_moment),
        Cell::Float(number) => serial_moment(*number),
        Cell::Blank | Cell::Bool(_) | Cell::Other(_) => None,
    };
    found.map(|moment| moment_text(moment, locale))
}

/// The moment text as the locale writes one names (`moment_of`'s `written`): day, month and
/// four-digit year joined by `/` in the locale's order (`dmy`, `mdy`), a time of day after a
/// space optional.
fn written_moment(text: &str, locale: &Locale) -> Option<Moment> {
    let order = locale.date_order.as_ref();
    if !matches!(order, "dmy" | "mdy") {
        return None;
    }
    let text = ooxml_base::pystr::py_strip(text);
    let (date, time) = match text.split_once(' ') {
        Some((date, time)) => (date, Some(time)),
        None => (text, None),
    };
    let parts: Vec<&str> = date.split('/').collect();
    let [first, second, year] = parts.as_slice() else {
        return None;
    };
    let digits = |t: &str, most: usize| (1..=most).contains(&t.len()) && t.bytes().all(|c| c.is_ascii_digit());
    if !(digits(first, 2) && digits(second, 2) && year.len() == 4 && digits(year, 4)) {
        return None;
    }
    let (first, second, year) = (first.parse().ok()?, second.parse().ok()?, year.parse().ok()?);
    let (day, month) = if order == "dmy" {
        (first, second)
    } else {
        (second, first)
    };
    let day = Day::new(year, month, day)?;
    match time {
        None => Some(Moment::Date(day)),
        Some(time) => clock(time).map(|c| Moment::DateTime(day, c)),
    }
}

/// The moment a 1900-system serial names (`dates.from_serial`): a date for a whole one, a
/// datetime for one with a fraction; `None` before 61 (1 March 1900) or past year 9999.
fn serial_moment(number: f64) -> Option<Moment> {
    if !number.is_finite() || number < 61.0 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)] // checked finite; days past 9999 are refused
    let micros = (number * 86_400_000_000.0).round() as i64;
    let (days, rest) = (micros.div_euclid(86_400_000_000), micros.rem_euclid(86_400_000_000));
    let day = Day::of_serial(days).filter(|d| d.year <= 9999)?;
    if rest == 0 {
        return Some(Moment::Date(day));
    }
    let seconds = rest / 1_000_000;
    let clock = Clock::new(
        u32::try_from(seconds / 3600).ok()?,
        u32::try_from(seconds / 60 % 60).ok()?,
        u32::try_from(seconds % 60).ok()?,
        u32::try_from(rest % 1_000_000).ok()?,
    )?;
    Some(Moment::DateTime(day, clock))
}

/// A moment as text in the locale's day order (`moment_text`): a date's day, month and
/// four-digit year as digits joined by `/` (`mdy`, `dmy`), else ISO 8601; a time of day on
/// the 24-hour clock, its seconds where it has any; a datetime the two, a space between.
fn moment_text(moment: Moment, locale: &Locale) -> String {
    match moment {
        Moment::DateTime(day, clock) => format!(
            "{} {}",
            moment_text(Moment::Date(day), locale),
            moment_text(Moment::Time(clock), locale)
        ),
        Moment::Time(clock) => {
            let shown = format!("{:02}:{:02}", clock.hour, clock.minute);
            if clock.second == 0 {
                shown
            } else {
                format!("{shown}:{:02}", clock.second)
            }
        }
        Moment::Date(day) => match locale.date_order.as_ref() {
            "dmy" => format!("{}/{}/{}", day.day, day.month, day.year),
            "mdy" => format!("{}/{}/{}", day.month, day.day, day.year),
            _ => format!("{:04}-{:02}-{:02}", day.year, day.month, day.day),
        },
    }
}

/// The moment ISO 8601 text names (`moment_of`, not as written in a locale): `2026-03-01`,
/// `2026-03-01T14:05:00` or with a space, `14:05`, seconds and their fraction optional;
/// `None` for anything else, or a day or time that does not exist.
fn moment_of(text: &str) -> Option<Moment> {
    let text = ooxml_base::pystr::py_strip(text);
    let b = text.as_bytes();
    let digits = |range: std::ops::Range<usize>| -> Option<u32> {
        let part = text.get(range)?;
        (!part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()))
            .then(|| part.parse().ok())
            .flatten()
    };
    if b.len() >= 10 && b.get(4) == Some(&b'-') && b.get(7) == Some(&b'-') {
        let day = Day::new(i32::try_from(digits(0..4)?).ok()?, digits(5..7)?, digits(8..10)?)?;
        if b.len() == 10 {
            return Some(Moment::Date(day));
        }
        if !matches!(b.get(10), Some(b'T' | b' ')) {
            return None;
        }
        let rest = text.get(11..)?;
        // the clock after a date takes two-digit hours
        if rest.as_bytes().get(2) != Some(&b':') {
            return None;
        }
        return clock(rest).map(|c| Moment::DateTime(day, c));
    }
    clock(text).map(Moment::Time)
}

/// `H:MM`, `HH:MM`, seconds `:SS` and a fraction `.f` (1 to 6 digits) optional.
fn clock(text: &str) -> Option<Clock> {
    let (main, fraction) = match text.split_once('.') {
        Some((main, fraction)) => (main, Some(fraction)),
        None => (text, None),
    };
    let parts: Vec<&str> = main.split(':').collect();
    let two = |part: &str| part.len() == 2 && part.bytes().all(|c| c.is_ascii_digit());
    let (hour, minute, second) = match parts.as_slice() {
        [h, m] if fraction.is_none() => (*h, *m, None),
        [h, m, s] => (*h, *m, Some(*s)),
        _ => return None,
    };
    if !(1..=2).contains(&hour.len()) || !hour.bytes().all(|c| c.is_ascii_digit()) || !two(minute) {
        return None;
    }
    if second.is_some_and(|s| !two(s)) {
        return None;
    }
    let micro = match fraction {
        Some(f) if (1..=6).contains(&f.len()) && f.bytes().all(|c| c.is_ascii_digit()) => {
            format!("{f:0<6}").parse().ok()?
        }
        Some(_) => return None,
        None => 0,
    };
    Clock::new(
        hour.parse().ok()?,
        minute.parse().ok()?,
        second.map_or(Some(0), |s| s.parse().ok())?,
        micro,
    )
}
