//! Owns: dates as Excel counts them, days from 1900 with a 29 February 1900 (serial 60) that
//! was not, or from 1904: `DATE`, `YEAR`, `MONTH`, `DAY`, `WEEKDAY`, `EDATE` and `EOMONTH`.
//!
//! Must not: read a date in text, or know today's.

use crate::columns::Want;
use crate::evaluate::{Halt, Operand, Reader};
use crate::functions::number;
use crate::lookup::argument;
use crate::number::counting;
use crate::value::{ExcelError, Fault, Value};

/// 31 December 9999.
pub(crate) const LAST: i64 = 2_958_465;
/// 1 January 1904, serial 0 of a workbook that counts from there.
const FROM_1904: i64 = 1462;
/// 1 March 1900: from here on serials count the days there were.
const MARCH_1900: i64 = 61;
/// The months from January 1900 to the end of 9999.
const MONTHS: i64 = 8100 * 12;
pub(crate) const SECONDS: f64 = 86_400.0;

pub(crate) const NUMBER: Halt = Halt::Fault(Fault::Error(ExcelError::Number));

/// A date in Excel's calendar; day 0 is serial 0.
pub(crate) struct Date {
    pub(crate) year: i64,
    pub(crate) month: i64,
    pub(crate) day: i64,
}

pub(crate) fn first_serial(from_1904: bool) -> i64 {
    if from_1904 {
        FROM_1904
    } else {
        0
    }
}

/// The serial of a month's first day, `month` counted from January of `year`, any number.
pub(crate) fn first_of(year: i64, month: i64) -> i64 {
    let months = year * 12 + month - 1;
    // years from March, so that the leap day is their last
    let (year, month) = ((months - 2).div_euclid(12), (months - 2).rem_euclid(12));
    let days = 365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + (153 * month + 2) / 5;
    let serial = days - 693_899;
    serial - i64::from(serial < MARCH_1900)
}

/// The days of a month there were: 28 in February 1900.
pub(crate) fn days_in(year: i64, month: i64) -> i64 {
    let days = first_of(year, month + 1) - first_of(year, month);
    days - i64::from((year, month) == (1900, 2))
}

pub(crate) fn date_of(serial: i64) -> Date {
    // by the days of 400 years, a month or two short; then on to the one that holds it
    let mut months = (serial * 4800 / 146_097 - 1).max(0);
    while first_of(1900, months + 2) <= serial {
        months += 1;
    }
    Date {
        year: 1900 + months / 12,
        month: months % 12 + 1,
        day: serial - first_of(1900, months + 1) + 1,
    }
}

#[allow(clippy::cast_possible_truncation)] // clamped
pub(crate) fn whole(value: f64) -> i64 {
    value.clamp(-1e12, 1e12) as i64
}

#[allow(clippy::cast_precision_loss)] // at most seven digits
pub(crate) fn given(serial: i64) -> Operand {
    Operand::Value(Value::Number(serial as f64))
}

/// The serial from 1900 of the date and time to the nearest second.
fn day_of(value: f64, from_1904: bool) -> Result<i64, Halt> {
    let next = ((value - value.floor()) * SECONDS).round() >= SECONDS;
    let serial = whole(value.floor()) + i64::from(next) + first_serial(from_1904);
    if value < 0.0 || serial > LAST {
        return Err(NUMBER);
    }
    Ok(serial)
}

/// `YEAR`, `MONTH` and `DAY`.
pub(crate) fn part(reader: &mut dyn Reader, arguments: &[Operand], of: fn(&Date) -> i64) -> Result<Operand, Halt> {
    let value = number(&reader.value(argument(arguments, 0))?)?;
    let serial = day_of(value, reader.setup().from_1904)?;
    Ok(given(of(&date_of(serial))))
}

/// `WEEKDAY`: serial 1 is a Sunday, whatever 1 January 1900 was.
pub(crate) fn weekday(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let date = reader.value(argument(arguments, 0))?;
    let kind = match arguments.get(1) {
        Some(kind) => reader.value(kind)?,
        None => Value::Number(1.0),
    };
    let (date, kind) = (number(&date)?, whole(counting(number(&kind)?)?.floor()));
    let serial = day_of(date, reader.setup().from_1904)?;
    // the first day of the week, from Sunday 1, and its number
    let (first, from) = match kind {
        1 => (1, 1),
        2 => (2, 1),
        3 => (2, 0),
        11..=17 => ((kind - 10) % 7 + 1, 1),
        _ => return Err(NUMBER),
    };
    Ok(given((serial - first).rem_euclid(7) + from))
}

/// `DATE`: a year before 1900 counts from it; a day that does not fit 16 bits is 32,767.
pub(crate) fn date(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let mut read = |index| reader.value(argument(arguments, index));
    let values = [read(0)?, read(1)?, read(2)?];
    let mut parts = [0; 3];
    for (part, value) in parts.iter_mut().zip(&values) {
        *part = whole(counting(number(value)?)?.floor());
    }
    let [year, month, day] = parts;
    let year = if (0..1900).contains(&year) { year + 1900 } else { year };
    let year = year.min(10_000); // as the year of a month before it, too
    if year < 0 || month >= 32_767 {
        return Err(NUMBER);
    }
    let day = if (-32_768..=32_767).contains(&day) { day } else { 32_767 };
    let serial = first_of(year, month) + day - 1;
    let from = first_serial(reader.setup().from_1904);
    if !(from..=LAST).contains(&serial) {
        return Err(NUMBER);
    }
    if month < -32_768 {
        return Err(Fault::Unmeasured("month").into());
    }
    Ok(given(serial - from))
}

/// An argument of `EDATE`, `EOMONTH` and the other functions Excel added later, which take no logical value and no range, and for
/// one left out are `#N/A`.
pub(crate) fn strict(reader: &mut dyn Reader, operand: &Operand) -> Result<Value, Halt> {
    let error = match operand {
        Operand::Missing => ExcelError::NotAvailable,
        Operand::Area(area) if area.first != area.last => {
            reader.column(area, Want::Cells)?; // calculated all the same
            ExcelError::Value
        }
        _ => match reader.value(operand)? {
            Value::Bool(_) => ExcelError::Value,
            value => return Ok(value),
        },
    };
    Ok(Value::Error(error))
}

/// `EDATE`, and `EOMONTH` for the month's `end`.
pub(crate) fn months_on(reader: &mut dyn Reader, arguments: &[Operand], end: bool) -> Result<Operand, Halt> {
    let date = strict(reader, argument(arguments, 0))?;
    let months = strict(reader, argument(arguments, 1))?;
    let from = first_serial(reader.setup().from_1904);
    if from > 0 && matches!(date, Value::Text(_)) {
        // read as a date from 1900, then moved: measured in part
        return Err(Fault::Unmeasured("date_text").into());
    }
    let value = number(&date)?;
    let serial = whole(value.floor()) + from;
    if value < 0.0 || serial > LAST {
        return Err(NUMBER);
    }
    let months = whole(number(&months)?.trunc());
    let start = date_of(serial);
    let month = (start.year - 1900) * 12 + start.month - 1 + months;
    if month >= MONTHS || (month < 0 && from == 0) {
        return Err(NUMBER);
    }
    if month < 2 && from > 0 {
        // negative serials, measured back to 1903
        return Err(Fault::Unmeasured("date_before_1904").into());
    }
    let (year, month) = (1900 + month / 12, month % 12 + 1);
    let last = days_in(year, month);
    let day = if end { last } else { start.day.min(last) };
    let serial = first_of(year, month) + day - 1;
    if serial > LAST {
        return Err(NUMBER);
    }
    Ok(given(serial - from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_serial_is_the_day_after_the_one_before_it() {
        assert_eq!(date_of(0).day, 0); // of January 1900
        let mut before = date_of(1);
        assert_eq!((before.year, before.month, before.day), (1900, 1, 1));
        for serial in 2..=LAST {
            let date = date_of(serial);
            assert_eq!(first_of(date.year, date.month) + date.day - 1, serial);
            let next = if date.day > 1 {
                (before.year, before.month, before.day + 1)
            } else {
                let there_was = before.day - i64::from(serial == MARCH_1900);
                assert_eq!(there_was, days_in(before.year, before.month), "{serial}");
                (before.year + before.month / 12, before.month % 12 + 1, 1)
            };
            assert_eq!((date.year, date.month, date.day), next, "{serial}");
            before = date;
        }
        assert_eq!((before.year, before.month, before.day), (9999, 12, 31));
    }
}
