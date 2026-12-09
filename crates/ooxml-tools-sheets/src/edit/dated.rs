//! Owns: dates, dates and times and times of day as a cell edit writes them (0.1.43's
//! `edit/cells.py`: `_moment`, `_clock`, `_rounded`, `_dated`, `_shows`, `_format_problem`;
//! ooxml-edit's `date_serial`): the text read -- ISO 8601 or the locale's date order with a
//! four-digit year, a time after it or alone -- the time kept to the millisecond, rounded
//! half up, as Excel keeps a typed one; the serial in the workbook's date system; and the
//! number format the cell is given, as Excel gives one to a typed value (measured, Excel for
//! Mac 16.106, en_US, 2026-12-06: excel/observations/set-cells-excel.json): General and the
//! formats Excel replaces take the short date (14), `m/d/yyyy h:mm` (22) or `h:mm`/`h:mm:ss`
//! (20/21); a format that shows the value is kept; any other is refused unless the call gives
//! one.
//!
//! Must not: write a cell (the caller does), or read a format code as Excel's language-bound
//! built-ins (the reader's `Styles` does).

use ooxml_sheets::book::{classify_format, FormatKind, Styles};
use ooxml_sheets::cells::{day_serial, is_real_day};
use ooxml_sheets::write::NumberFormatRef;

/// The built-in short date (ECMA-376 Part 1, 18.8.30, id 14): what Excel gives a typed date.
pub(crate) const SHORT_DATE: u32 = 14;
/// `m/d/yyyy h:mm` (22): what Excel gives a typed date and time.
pub(crate) const DATE_TIME: u32 = 22;
/// `h:mm` (20) and `h:mm:ss` (21): what Excel gives a typed time of day.
pub(crate) const TIME_MINUTES: u32 = 20;
pub(crate) const TIME_SECONDS: u32 = 21;
/// The built-in formats Excel replaces for a typed date or date and time (measured): General,
/// currency and accounting, percentages, scientific, fractions and the times.
const TAKES_SHORT_DATE: [i64; 19] = [0, 5, 6, 7, 8, 9, 10, 11, 12, 13, 18, 19, 20, 21, 44, 45, 46, 47, 48];
/// The built-in formats Excel replaces for a typed time (measured): those but the times, and
/// the built-in dates.
const TAKES_TIME: [i64; 17] = [0, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 22, 44, 48];
/// The built-in ids whose code depends on the application's language.
fn language_id(id: i64) -> bool {
    (27..=36).contains(&id) || (50..=81).contains(&id)
}

/// A day of the proleptic Gregorian calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Day {
    year: i64,
    month: i64,
    day: i64,
}

/// A time of day, to the microsecond.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Clock {
    hour: u32,
    minute: u32,
    second: u32,
    micro: u32,
}

/// A date, a date and time, or a time of day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moment {
    Date(Day),
    DateTime(Day, Clock),
    Time(Clock),
}

impl Day {
    fn next(self) -> Option<Day> {
        let Day { year, month, day } = self;
        [(year, month, day + 1), (year, month + 1, 1), (year + 1, 1, 1)]
            .into_iter()
            .find(|(y, m, d)| is_real_day(*y, *m, *d))
            .map(|(year, month, day)| Day { year, month, day })
    }

    fn iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl Clock {
    fn seconds(self) -> f64 {
        // Python's hour * 3600 + minute * 60 + second + microsecond / 1e6
        f64::from(self.hour * 3600 + self.minute * 60 + self.second) + f64::from(self.micro) / 1e6
    }

    fn iso(self) -> String {
        let base = format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second);
        if self.micro == 0 {
            base
        } else {
            format!("{base}.{:06}", self.micro)
        }
    }
}

impl Moment {
    /// `date`, `datetime` or `time`, as 0.1 names the kind.
    pub(crate) fn kind(self) -> &'static str {
        match self {
            Moment::Date(_) => "date",
            Moment::DateTime(..) => "datetime",
            Moment::Time(_) => "time",
        }
    }

    /// Python's `isoformat()`: what a list validation compares a date with.
    pub(crate) fn iso(self) -> String {
        match self {
            Moment::Date(day) => day.iso(),
            Moment::DateTime(day, clock) => format!("{}T{}", day.iso(), clock.iso()),
            Moment::Time(clock) => clock.iso(),
        }
    }

    /// The serial number in the workbook's date system (ooxml-edit's `date_serial`): whole
    /// days, the time of day as the fraction; `None` before the system's first day.
    pub(crate) fn serial(self, date1904: bool) -> Option<f64> {
        let fraction = |clock: Clock| {
            let seconds = clock.seconds();
            if seconds == 0.0 {
                0.0
            } else {
                seconds / 86_400.0
            }
        };
        let whole = |day: Day| {
            day_serial(day.year, day.month, day.day, date1904)
                .filter(|_| day >= first_day(date1904))
                .map(|n| n as f64)
        };
        match self {
            Moment::Time(clock) => Some(fraction(clock)),
            Moment::Date(day) => whole(day),
            Moment::DateTime(day, clock) => {
                let part = fraction(clock);
                whole(day).map(|w| if part == 0.0 { w } else { w + part })
            }
        }
    }

    fn day(self) -> Option<Day> {
        match self {
            Moment::Date(day) | Moment::DateTime(day, _) => Some(day),
            Moment::Time(_) => None,
        }
    }

    /// The built-in format Excel gives a typed value of this kind in a General cell.
    pub(crate) fn builtin(self) -> u32 {
        match self {
            Moment::Date(_) => SHORT_DATE,
            Moment::DateTime(..) => DATE_TIME,
            Moment::Time(c) if c.second != 0 || c.micro != 0 => TIME_SECONDS,
            Moment::Time(_) => TIME_MINUTES,
        }
    }
}

fn first_day(date1904: bool) -> Day {
    Day {
        year: if date1904 { 1904 } else { 1900 },
        month: 1,
        day: 1,
    }
}

/// A digit run of `min..=max` ASCII digits at the start of `text`, and the rest.
fn digits(text: &str, min: usize, max: usize) -> Option<(&str, &str)> {
    let n = text.bytes().take_while(u8::is_ascii_digit).count();
    (min..=max).contains(&n).then(|| text.split_at(n))
}

/// `_CLOCK` read whole from `text`: hours (1-2 digits), minutes and seconds (2), a fraction
/// of a second (1-9 digits after `.` or `,`).
fn clock_parts(text: &str) -> Option<(&str, &str, Option<&str>, Option<&str>)> {
    let (hour, rest) = digits(text, 1, 2)?;
    let (minute, rest) = digits(rest.strip_prefix(':')?, 2, 2)?;
    if rest.is_empty() {
        return Some((hour, minute, None, None));
    }
    let (second, rest) = digits(rest.strip_prefix(':')?, 2, 2)?;
    if rest.is_empty() {
        return Some((hour, minute, Some(second), None));
    }
    let rest = rest.strip_prefix(['.', ','])?;
    let (fraction, rest) = digits(rest, 1, 9)?;
    rest.is_empty().then_some((hour, minute, Some(second), Some(fraction)))
}

const NO_CLOCK: &str =
    "no clock has that time: hours 0 to 23, minutes and seconds 0 to 59 (a duration is not written yet)";
const NO_DAY: &str = "no calendar has that day";

/// 0.1's `_clock`: the parts as a time of day, or why not.
fn clock_of(parts: (&str, &str, Option<&str>, Option<&str>)) -> Result<Clock, String> {
    let (hour, minute, second, fraction) = parts;
    let mut micro: String = fraction.unwrap_or_default().chars().take(6).collect();
    while micro.len() < 6 {
        micro.push('0');
    }
    let number = |t: &str| t.parse::<u32>().unwrap_or(u32::MAX);
    let clock = Clock {
        hour: number(hour),
        minute: number(minute),
        second: second.map_or(0, number),
        micro: number(&micro),
    };
    if clock.hour > 23 || clock.minute > 59 || clock.second > 59 {
        return Err(NO_CLOCK.into());
    }
    Ok(clock)
}

/// 0.1's `_rounded`: to the millisecond, half up; a date and time at midnight after it is its
/// date; a time alone rounding to 24:00 refused.
fn rounded(day: Option<Day>, clock: Clock) -> Result<Moment, String> {
    let micro = (clock.micro + 500) / 1000 * 1000;
    let mut clock = Clock { micro, ..clock };
    let mut day = day;
    if micro == 1_000_000 {
        clock.micro = 0;
        let mut total = clock.hour * 3600 + clock.minute * 60 + clock.second + 1;
        if total == 86_400 {
            match day {
                None => {
                    return Err("the time rounds to 24:00 at Excel's precision (a millisecond): give \
                                23:59:59.999 or the next day"
                        .into())
                }
                Some(d) => day = Some(d.next().ok_or(NO_DAY)?),
            }
            total = 0;
        }
        clock.hour = total / 3600;
        clock.minute = total % 3600 / 60;
        clock.second = total % 60;
    }
    Ok(match day {
        None => Moment::Time(clock),
        Some(day) if clock.seconds() == 0.0 => Moment::Date(day),
        Some(day) => Moment::DateTime(day, clock),
    })
}

/// A date, a date and time or a time of day given as text (0.1's `_moment`), read in the
/// locale's date `order` (`dmy`, `mdy`, `ymd`; anything else reads ISO 8601 only); the
/// refusal's code (`bad_date`) detail otherwise.
pub(crate) fn moment(given: &str, order: &str) -> Result<Moment, String> {
    let text = given.trim_matches(ooxml_xml::view::py_space);
    if let Some(found) = iso(text) {
        return found;
    }
    if let Some(parts) = clock_parts(text) {
        return rounded(None, clock_of(parts)?);
    }
    let local = local(text);
    let (Some((first, second, third, clock)), true) = (local, matches!(order, "dmy" | "mdy" | "ymd")) else {
        return Err(
            "a date as YYYY-MM-DD, or in the locale's date order with a four-digit year; a time after \
                    it as hh:mm or hh:mm:ss"
                .into(),
        );
    };
    let pick = |letter: char| {
        let at = order.find(letter).unwrap_or(0);
        [first, second, third].get(at).copied().unwrap_or_default()
    };
    let (y, m, d) = (pick('y'), pick('m'), pick('d'));
    if y.len() != 4 || m.len() > 2 || d.len() > 2 {
        return Err(format!(
            "ambiguous: a four-digit year in the locale's date order ({order}), or YYYY-MM-DD"
        ));
    }
    let number = |t: &str| t.parse::<i64>().unwrap_or(0);
    dated(number(y), number(m), number(d), clock)
}

fn dated(
    year: i64,
    month: i64,
    day: i64,
    clock: Option<(&str, &str, Option<&str>, Option<&str>)>,
) -> Result<Moment, String> {
    if !is_real_day(year, month, day) {
        return Err(NO_DAY.into());
    }
    let day = Day { year, month, day };
    match clock {
        None => Ok(Moment::Date(day)),
        Some(parts) => rounded(Some(day), clock_of(parts)?),
    }
}

/// `_ISO_MOMENT` fullmatched: `YYYY-MM-DD`, then `T` or a space and a clock.
fn iso(text: &str) -> Option<Result<Moment, String>> {
    let (y, rest) = digits(text, 4, 4)?;
    let (m, rest) = digits(rest.strip_prefix('-')?, 2, 2)?;
    let (d, rest) = digits(rest.strip_prefix('-')?, 2, 2)?;
    let clock = if rest.is_empty() {
        None
    } else {
        Some(clock_parts(rest.strip_prefix(['T', ' '])?)?)
    };
    let number = |t: &str| t.parse::<i64>().unwrap_or(0);
    Some(dated(number(y), number(m), number(d), clock))
}

type LocalParts<'a> = (
    &'a str,
    &'a str,
    &'a str,
    Option<(&'a str, &'a str, Option<&'a str>, Option<&'a str>)>,
);

/// `_LOCAL_MOMENT` fullmatched: 1-4 digits, a separator (`/`, `.`, `-`), 1-2 digits, the same
/// separator, 1-4 digits, then a space and a clock.
fn local(text: &str) -> Option<LocalParts<'_>> {
    let (first, rest) = digits(text, 1, 4)?;
    let separator = rest.chars().next().filter(|c| matches!(c, '/' | '.' | '-'))?;
    let (second, rest) = digits(&rest[1..], 1, 2)?;
    let (third, rest) = digits(rest.strip_prefix(separator)?, 1, 4)?;
    let clock = if rest.is_empty() {
        None
    } else {
        Some(clock_parts(rest.strip_prefix(' ')?)?)
    };
    Some((first, second, third, clock))
}

/// What a date-like value is given: its cell's format kept (another style for a new cell, or
/// none), or a number format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Dated {
    Keep,
    Format(NumberFormatRef),
}

/// The example format 0.1's refusals give for a kind.
fn give(kind: &str) -> &'static str {
    match kind {
        "date" => r#"{"date": ..., "format": "yyyy-mm-dd"}"#,
        "datetime" => r#"{"date": ..., "format": "yyyy-mm-dd hh:mm"}"#,
        _ => r#"{"date": ..., "format": "hh:mm"}"#,
    }
}

/// Why `code` cannot be a format for a value of `kind` (0.1's `_format_problem`).
pub(crate) fn format_problem(code: &str, kind: &str) -> Option<String> {
    if code.trim_matches(ooxml_xml::view::py_space).is_empty() {
        let example = give(kind).rsplit(": ").next().unwrap_or_default();
        return Some(format!(
            "a format is a number format code, as {}",
            example.get(1..example.len().saturating_sub(2)).unwrap_or_default()
        ));
    }
    let shown = classify_format(code).0;
    let day = matches!(shown, FormatKind::Date | FormatKind::DateTime);
    match kind {
        "date" if !day => Some("the format given does not show a day".into()),
        "datetime" if !day && shown != FormatKind::Time => {
            Some("the format given shows neither a date nor a time".into())
        }
        "time" if !matches!(shown, FormatKind::Time | FormatKind::DateTime) => {
            Some("the format given does not show a time".into())
        }
        _ => None,
    }
}

/// What the cell format `style` makes of `moment` (0.1's `_shows`): kept where it shows it,
/// Excel's built-in for a typed value where Excel replaces it; the refusal's detail
/// (`date_format`) otherwise. `count`: the workbook's cell formats (`None`: it has none);
/// `styles`: its formats as read in the locale's language.
pub(crate) fn shows(moment: Moment, style: u32, count: Option<usize>, styles: &Styles) -> Result<Dated, String> {
    let kind = moment.kind();
    let give = give(kind);
    let Some(count) = count else {
        return Err(format!("the workbook has no cell formats; give one: {give}"));
    };
    let found = styles.format(i64::from(style));
    let takes: &[i64] = if kind == "time" { &TAKES_TIME } else { &TAKES_SHORT_DATE };
    if (style as usize) < count && (found.kind == FormatKind::General || takes.contains(&found.id)) {
        return Ok(Dated::Format(NumberFormatRef::Id(moment.builtin())));
    }
    let day = matches!(found.kind, FormatKind::Date | FormatKind::DateTime);
    if kind == "time" {
        if found.kind == FormatKind::Time {
            return Ok(Dated::Keep);
        }
        if day {
            return Err(format!(
                "it shows a day, which a time of day alone does not have (Excel would show day 0 of the date \
                 system); give a time format: {give}"
            ));
        }
    } else {
        if day {
            return Ok(Dated::Keep);
        }
        if found.kind == FormatKind::Time {
            return Err(format!(
                "it shows only a time; give a format that shows the day: {give}"
            ));
        }
    }
    // a built-in id (no code of the file's) whose code depends on the application's language
    if language_id(found.id) && (found.builtin || found.code.is_none()) {
        return Err(format!(
            "it is not known to show one in the workbook's language; give one: {give}"
        ));
    }
    let shown = found.code.as_deref().map(|c| format!(" ({c})")).unwrap_or_default();
    let noun = if kind == "time" { "time" } else { "date" };
    Err(format!(
        "its number format{shown} would show the {noun} as a serial number; give a format: {give}"
    ))
}

/// Why `moment` cannot be written in a workbook of the date system (0.1's first-day check).
pub(crate) fn before_first(moment: Moment, date1904: bool) -> Option<String> {
    let first = first_day(date1904);
    moment.day().filter(|d| *d < first).map(|_| {
        format!(
            "before {}, the first day of the workbook's date system: write it as text",
            first.iso()
        )
    })
}

#[cfg(test)]
mod tests;
