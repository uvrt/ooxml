//! Owns: the time of a day, `HOUR`, `MINUTE`, `SECOND` and `TIME`, and the one form of a date
//! in text that every region reads alike, `DATEVALUE`'s `2026-01-31`.
//!
//! Must not: guess a date whose order of day and month is the region's.

use crate::dates::{days_in, first_of, first_serial, given, whole, LAST, NUMBER, SECONDS};
use crate::evaluate::{Halt, Operand, Reader};
use crate::functions::number;
use crate::lookup::argument;
use crate::number::counting;
use crate::text::{self, Reading};
use crate::value::{ExcelError, Fault, Value};

/// What a time's part may be, 16 bits.
const LEAST: i64 = -32_768;
const MOST: i64 = 32_767;

const VALUE: Halt = Halt::Fault(Fault::Error(ExcelError::Value));

/// `HOUR`, `MINUTE` and `SECOND`, the `part`th: half a second added, then each unit taken from
/// what the one before left, which is where Excel's bits come from.
pub(crate) fn part(reader: &mut dyn Reader, arguments: &[Operand], part: usize) -> Result<Operand, Halt> {
    let value = number(&reader.value(argument(arguments, 0))?)?;
    let moment = value + 0.5 / SECONDS;
    if value < 0.0 || whole(moment) + first_serial(reader.setup().from_1904) > LAST {
        return Err(NUMBER);
    }
    let (mut rest, mut unit) = (moment.fract(), 0.0);
    for units in [24.0, 60.0, 60.0].iter().take(part + 1) {
        let of_day = rest * units;
        unit = of_day.floor();
        rest = of_day - unit;
    }
    Ok(Operand::Value(Value::Number(unit)))
}

/// `TIME`: the whole days cut off.
pub(crate) fn time(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let mut read = |index| reader.value(argument(arguments, index));
    let values = [read(0)?, read(1)?, read(2)?];
    let mut parts = [0; 3];
    for (part, value) in parts.iter_mut().zip(&values) {
        *part = whole(counting(number(value)?)?.floor());
    }
    if parts.iter().any(|part| *part > MOST) {
        return Err(NUMBER);
    }
    if parts.iter().any(|part| *part < LEAST) {
        return Err(Fault::Unmeasured("time_part").into());
    }
    let [hours, minutes, seconds] = parts;
    let total = hours * 3600 + minutes * 60 + seconds;
    if total < 0 {
        return Err(NUMBER);
    }
    #[allow(clippy::cast_precision_loss)] // at most nine digits
    let days = total as f64 / SECONDS;
    Ok(Operand::Value(Value::Number(days.fract())))
}

/// `DATEVALUE`: of text alone.
pub(crate) fn date_value(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let text = match reader.value(argument(arguments, 0))? {
        Value::Text(text) => text,
        Value::Error(e) => return Err(Fault::Error(e).into()),
        _ => return Err(VALUE),
    };
    let Some((year, month, day)) = dated(text.trim_matches(' ')) else {
        let read = text::reading(&text, false);
        return Err(match read {
            Reading::Unsure => Fault::Unmeasured("text_number").into(),
            Reading::Number(_) | Reading::Words => VALUE,
        });
    };
    let from = first_serial(reader.setup().from_1904);
    let leap_day = (year, month, day) == (1900, 2, 29); // which Excel has
    if year < 1900 || !(1..=12).contains(&month) || day < 1 || (day > days_in(year, month) && !leap_day) {
        return Err(VALUE);
    }
    let serial = first_of(year, month) + day - 1 - from;
    if serial < 0 {
        return Err(VALUE);
    }
    Ok(given(serial))
}

/// The numbers of a date written year, month, day, with a time of the day after it or not; the
/// year of four digits.
fn dated(text: &str) -> Option<(i64, i64, i64)> {
    let count = |part: &str, digits: std::ops::RangeInclusive<usize>| {
        let plain = digits.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
        plain.then(|| part.parse::<i64>().ok()).flatten()
    };
    let (date, time) = text
        .split_once(' ')
        .map_or((text, None), |(date, time)| (date, Some(time)));
    if let Some(time) = time {
        let mut parts = time.split(':');
        let hours = parts.next().and_then(|part| count(part, 1..=2))?;
        let minutes = parts.next().and_then(|part| count(part, 2..=2))?;
        let seconds = parts.next().map_or(Some(0), |part| count(part, 2..=2))?;
        if parts.next().is_some() || hours > 23 || minutes > 59 || seconds > 59 {
            return None;
        }
    }
    let mut parts = date.split(['-', '/']);
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    let read = (count(year, 4..=4)?, count(month, 1..=2)?, count(day, 1..=2)?);
    parts.next().is_none().then_some(read)
}
