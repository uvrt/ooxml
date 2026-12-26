//! Owns: the time between two dates and the days of a week in it: `DATEDIF`, `YEARFRAC`,
//! `NETWORKDAYS`, `WORKDAY`, `WEEKNUM` and `ISOWEEKNUM`, with the faults Excel shows.
//!
//! Must not: give a correct result where Excel gives another.

use crate::arrays::View;
use crate::dates::{date_of, days_in, first_of, first_serial, given, strict, whole, Date, LAST, NUMBER};
use crate::evaluate::{Halt, Operand, Reader};
use crate::functions::number;
use crate::lookup::argument;
use crate::number::counting;
use crate::value::{ExcelError, Fault, Value};

/// The day of a value, its time cut off, `from` added.
fn day(value: &Value, from: i64) -> Result<i64, Fault> {
    let value = number(value)?;
    let serial = whole(value.floor()) + from;
    if value < 0.0 || serial > LAST {
        return Err(Fault::Error(ExcelError::Number));
    }
    Ok(serial)
}

/// [`day`] of an argument [`strict`] read.
fn strict_day(value: &Value, from: i64) -> Result<i64, Fault> {
    if from > 0 && matches!(value, Value::Text(_)) {
        return Err(Fault::Unmeasured("date_text")); // read as a date from 1900, as `EDATE` does
    }
    day(value, from)
}

/// `WEEKNUM`: the week of the year, the first being that of 1 January; for a kind 21 ISO's.
pub(crate) fn week(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let date = strict(reader, argument(arguments, 0))?;
    let kind = match argument(arguments, 1) {
        Operand::Missing => Value::Number(1.0),
        kind => strict(reader, kind)?,
    };
    let serial = strict_day(&date, first_serial(reader.setup().from_1904))?;
    let kind = number(&kind)?;
    // the first day of the week, from Sunday 1
    let first = match whole(counting(kind)?.floor()) {
        1 => 1,
        2 => 2,
        kind @ 11..=17 => (kind - 10) % 7 + 1,
        21 => return Ok(given(iso(serial))),
        -1 if kind.fract() == 0.0 => return Err(NUMBER),
        0 | 3..=10 | 18..=20 => return Err(NUMBER),
        _ => return Err(Fault::Unmeasured("week_kind").into()), // some are taken for others
    };
    let january = first_of(date_of(serial).year, 1);
    let days = serial - january + (january - first).rem_euclid(7);
    Ok(given(days.div_euclid(7) + 1))
}

/// `ISOWEEKNUM`: the week is that of the year its Thursday is in.
pub(crate) fn iso_week(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let date = reader.value(argument(arguments, 0))?;
    Ok(given(iso(day(&date, first_serial(reader.setup().from_1904))?)))
}

fn iso(serial: i64) -> i64 {
    let thursday = serial - (serial - 2).rem_euclid(7) + 3;
    if thursday < 1 {
        return 52;
    }
    (thursday - first_of(date_of(thursday).year, 1)) / 7 + 1
}

/// `DATEDIF`. `"md"` and `"yd"` are as Excel has them: days counted from a day of the month
/// before the end that may not exist, so `"md"` may be negative.
pub(crate) fn between(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let mut read = |index| reader.value(argument(arguments, index));
    let (start, end, unit) = (read(0)?, read(1)?, read(2)?);
    let (from_value, to_value) = (number(&start)?, number(&end)?);
    if let Value::Error(e) = unit {
        return Err(Fault::Error(e).into());
    }
    let from = first_serial(reader.setup().from_1904);
    let (start, end) = (
        day(&Value::Number(from_value), from)?,
        day(&Value::Number(to_value), from)?,
    );
    let Value::Text(unit) = unit else { return Err(NUMBER) };
    if start > end {
        return Err(NUMBER);
    }
    let (a, b) = (date_of(start), date_of(end));
    let months = (b.year - a.year) * 12 + b.month - a.month - i64::from(b.day < a.day);
    let days = || {
        let short = b.day < a.day;
        let before = first_of(b.year, b.month) - first_of(b.year, b.month - 1);
        b.day - a.day + if short { before } else { 0 }
    };
    Ok(given(match unit.to_ascii_lowercase().as_str() {
        "d" => end - start,
        "m" => months,
        "y" => months / 12,
        "ym" => months % 12,
        "md" => days(),
        "yd" => first_of(a.year, a.month + months % 12) + a.day - 1 - start + days(),
        _ => return Err(NUMBER),
    }))
}

fn leap(year: i64) -> bool {
    days_in(year, 2) == 29
}

/// Years of 30-day months between two dates, each month's last day taken as Excel does.
fn months_of_30(a: &Date, b: &Date, european: bool) -> i64 {
    let (mut from, mut to) = (a.day, b.day);
    if european {
        (from, to) = (from.min(30), to.min(30));
    } else {
        let ends = |date: &Date| date.month == 2 && date.day == days_in(date.year, 2);
        if to == 31 && from >= 30 {
            to = 30;
        }
        if ends(a) {
            to = if ends(b) { 30 } else { to };
            from = 30;
        }
        from = from.min(30);
    }
    (b.year - a.year) * 360 + (b.month - a.month) * 30 + to - from
}

/// `YEARFRAC`: in either order.
pub(crate) fn years(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let start = strict(reader, argument(arguments, 0))?;
    let end = strict(reader, argument(arguments, 1))?;
    let basis = match argument(arguments, 2) {
        Operand::Missing => Value::Blank,
        basis => strict(reader, basis)?,
    };
    // the basis comes first, and what is just short of a whole one is not always the next
    let basis = number(&basis)?;
    let short = basis.ceil() - basis;
    if short > 0.0 && short < 1e-4 {
        return Err(Fault::Unmeasured("near_whole").into());
    }
    let basis = whole(basis.floor());
    if !(0..=4).contains(&basis) {
        return Err(NUMBER);
    }
    let from = first_serial(reader.setup().from_1904);
    let (start, end) = (strict_day(&start, from)?, strict_day(&end, from)?);
    // counted from 1904 both are a day later
    let later = i64::from(from > 0);
    let (start, end) = (start.min(end) + later, start.max(end) + later);
    if end > LAST {
        return Err(Fault::Unmeasured("last_date").into());
    }
    let (a, b) = (date_of(start), date_of(end));
    let (days, year) = match basis {
        0 | 4 => (months_of_30(&a, &b, basis == 4), 360.0),
        1 => (end - start, year_between(&a, &b)),
        2 => (end - start, 360.0),
        _ => (end - start, 365.0),
    };
    #[allow(clippy::cast_precision_loss)] // at most seven digits
    let years = days as f64 / year;
    Ok(Operand::Value(Value::Number(years)))
}

/// The days of a year between two dates: of up to one year 366 with a leap day in it, else
/// the average of the years they are in.
fn year_between(a: &Date, b: &Date) -> f64 {
    let within = b.year == a.year || (b.year == a.year + 1 && (b.month, b.day) <= (a.month, a.day));
    if within {
        let leap_day = if a.year == b.year {
            leap(a.year)
        } else {
            (leap(a.year) && (a.month, a.day) <= (2, 29)) || (leap(b.year) && (b.month, b.day) >= (2, 29))
        };
        return if leap_day { 366.0 } else { 365.0 };
    }
    let days = first_of(b.year + 1, 1) - first_of(a.year, 1) - i64::from(a.year == 1900);
    #[allow(clippy::cast_precision_loss)] // at most seven digits
    let average = days as f64 / (b.year - a.year + 1) as f64;
    average
}

/// The working days up to a day: a day 0 or 1 of seven is a Saturday or a Sunday, day 0 of
/// 1900 too.
fn worked(day: i64) -> i64 {
    5 * day.div_euclid(7) + (day.rem_euclid(7) - 1).clamp(0, 5)
}

/// The day that is the `count`th working day.
fn worked_out(count: i64) -> i64 {
    7 * (count - 1).div_euclid(5) + (count - 1).rem_euclid(5) + 2
}

/// The days off of an argument that are working days otherwise, in order and each once: blanks
/// are passed over, and the first that is no date is the result.
fn days_off(reader: &mut dyn Reader, operand: &Operand, from: i64) -> Result<Result<Vec<i64>, Fault>, Halt> {
    let mut days = Vec::new();
    let mut fault = None;
    let mut put = |value: &Value| {
        let day = match value {
            Value::Blank => return,
            Value::Bool(_) => Err(Fault::Error(ExcelError::Value)),
            value => strict_day(value, from),
        };
        match day {
            Ok(day) if day.rem_euclid(7) > 1 => days.push(day),
            Ok(_) => {}
            Err(other) => {
                fault.get_or_insert(other);
            }
        }
    };
    match operand {
        Operand::Area(area) => {
            let mut after = None;
            while let Some((at, value)) = reader.next(area, after)? {
                put(&value);
                after = Some(at);
            }
        }
        Operand::Array(array) => {
            let view = View::Array(array);
            reader.elements(view.held() as usize * view.size().columns as usize)?;
            for row in 0..view.held() {
                for column in 0..view.size().columns {
                    match view.get(row, column) {
                        Value::Blank => return Err(Fault::Unmeasured("array_argument").into()),
                        value => put(&value),
                    }
                }
            }
        }
        operand => put(operand.value()),
    }
    days.sort_unstable();
    days.dedup();
    Ok(fault.map_or(Ok(days), Err))
}

/// `NETWORKDAYS`: both ends counted; negative where the end is before the start.
pub(crate) fn net_work_days(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let from = first_serial(reader.setup().from_1904);
    let start = strict(reader, argument(arguments, 0))?;
    let end = strict(reader, argument(arguments, 1))?;
    let off = days_off(reader, argument(arguments, 2), from)?;
    let (start, end) = (strict_day(&start, from)?, strict_day(&end, from)?);
    let off = off?;
    let (first, last) = (start.min(end), start.max(end));
    let off = off.partition_point(|day| *day <= last) - off.partition_point(|day| *day < first);
    let days = worked(last) - worked(first - 1) - i64::try_from(off).unwrap_or(0);
    Ok(given(if start > end { -days } else { days }))
}

/// `WORKDAY`: for 0 days the start, whatever day it is, and days off with an error do not
/// matter.
pub(crate) fn work_day(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let from = first_serial(reader.setup().from_1904);
    let start = strict(reader, argument(arguments, 0))?;
    let days = strict(reader, argument(arguments, 1))?;
    let off = days_off(reader, argument(arguments, 2), from)?;
    let mut day = strict_day(&start, from)?;
    let mut left = whole(number(&days)?.floor()); // not the next where it is just short of it
    if left == 0 {
        return Ok(given(day - from));
    }
    let off = off?;
    while left != 0 && (from..=LAST).contains(&day) {
        // on over working days, then as many more as there were days off among them
        let (next, passed) = if left > 0 {
            let next = worked_out(worked(day) + left);
            (next, day + 1..next + 1)
        } else {
            let next = worked_out(worked(day - 1) + left + 1);
            (next, next..day)
        };
        let passed = off.partition_point(|off| *off < passed.end) - off.partition_point(|off| *off < passed.start);
        (day, left) = (next, left.signum() * i64::try_from(passed).unwrap_or(0));
    }
    if !(from..=LAST).contains(&day) {
        return Err(NUMBER);
    }
    Ok(given(day - from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_days_are_those_counted_one_by_one() {
        let mut count = 0;
        for day in 0..5000 {
            let works = day % 7 > 1;
            count += i64::from(works);
            assert_eq!(worked(day), count, "{day}");
            if works {
                assert_eq!(worked_out(count), day);
            }
        }
    }
}
