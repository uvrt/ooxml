//! Owns: a date serial as ISO 8601 text, as xlsx-agent 0.1 writes it (ECMA-376 Part 1,
//! §18.17.4.1): the 1900 system counting a 29 February 1900 (serial 60, written
//! `1900-02-29`), the 1904 system from day 0, times rounded to the millisecond, elapsed time
//! as an ISO 8601 duration; and whether a day is a real calendar day.
//!
//! Must not: read a format code (the caller says which kind of value the serial is).

use crate::book::FormatKind;

const MS_PER_DAY: i64 = 86_400_000;

/// Days from 0001-01-01 (day 1) to `year-month-day`, proleptic Gregorian, as Python's
/// `date.toordinal`.
fn ordinal(year: i64, month: u32, day: u32) -> i64 {
    let y = year - 1;
    let before_year = y * 365 + y / 4 - y / 100 + y / 400;
    let leap = is_leap(year);
    let days_before_month: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let month_days = days_before_month
        .get((month as usize).saturating_sub(1))
        .copied()
        .unwrap_or(0);
    before_year + month_days + i64::from(leap && month > 2) + i64::from(day)
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn month_length(year: i64, month: u32) -> u32 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The date of `ordinal` (Python's `date.fromordinal`), as `(year, month, day)`.
fn from_ordinal(ordinal: i64) -> (i64, u32, u32) {
    let mut year = (ordinal - 1) * 400 / 146_097 + 1;
    while self::ordinal(year + 1, 1, 1) <= ordinal {
        year += 1;
    }
    while self::ordinal(year, 1, 1) > ordinal {
        year -= 1;
    }
    let mut day_of_year = ordinal - self::ordinal(year, 1, 1);
    let mut month = 1;
    while day_of_year >= i64::from(month_length(year, month)) {
        day_of_year -= i64::from(month_length(year, month));
        month += 1;
    }
    (year, month, u32::try_from(day_of_year + 1).unwrap_or(1))
}

/// Whether `year-month-day` is a day of Python's calendar (years 1 to 9999).
#[must_use]
pub fn is_real_day(year: i64, month: i64, day: i64) -> bool {
    (1..=9999).contains(&year)
        && (1..=12).contains(&month)
        && u32::try_from(month).is_ok_and(|m| (1..=i64::from(month_length(year, m))).contains(&day))
}

fn last_day(date1904: bool) -> i64 {
    let last = ordinal(9999, 12, 31);
    if date1904 {
        last - ordinal(1904, 1, 1)
    } else {
        last - ordinal(1899, 12, 31) + 1
    }
}

/// Day `day` of the date system as ISO 8601 text; `None` outside the system.
#[must_use]
pub fn serial_day(day: i64, date1904: bool) -> Option<String> {
    let (year, month, date) = if date1904 {
        if !(0..=last_day(true)).contains(&day) {
            return None;
        }
        from_ordinal(ordinal(1904, 1, 1) + day)
    } else {
        if !(1..=last_day(false)).contains(&day) {
            return None;
        }
        if day == 60 {
            return Some("1900-02-29".to_owned());
        }
        from_ordinal(ordinal(1899, 12, 31) + if day < 60 { day } else { day - 1 })
    };
    Some(format!("{year:04}-{month:02}-{date:02}"))
}

/// The serial of `year-month-day` in the date system, [`serial_day`]'s inverse (xlsx-agent
/// 0.1's `day_serial`: `1900-02-29` is the 1900 system's serial 60); `None` for a day no
/// calendar has, or one outside the system.
#[must_use]
pub fn day_serial(year: i64, month: i64, day: i64, date1904: bool) -> Option<i64> {
    if (year, month, day) == (1900, 2, 29) && !date1904 {
        return Some(60);
    }
    if !is_real_day(year, month, day) {
        return None;
    }
    let at = ordinal(year, u32::try_from(month).ok()?, u32::try_from(day).ok()?);
    if date1904 {
        let number = at - ordinal(1904, 1, 1);
        return (0..=last_day(true)).contains(&number).then_some(number);
    }
    let mut number = at - ordinal(1899, 12, 31);
    if number >= 60 {
        number += 1;
    }
    (1..=last_day(false)).contains(&number).then_some(number)
}

/// A time of day in milliseconds, `hh:mm:ss`, with `.mmm` when there are milliseconds.
fn clock(ms: i64) -> String {
    let (seconds, milli) = (ms.div_euclid(1000), ms.rem_euclid(1000));
    let (hours, rest) = (seconds / 3600, seconds % 3600);
    let (minutes, seconds) = (rest / 60, rest % 60);
    let text = format!("{hours:02}:{minutes:02}:{seconds:02}");
    if milli == 0 {
        text
    } else {
        format!("{text}.{milli:03}")
    }
}

/// A serial as ISO 8601 text for a date, time or date-time format; `None` when it is
/// outside the date system.
#[must_use]
pub fn serial_text(serial: f64, kind: FormatKind, date1904: bool, elapsed: bool) -> Option<String> {
    if !serial.is_finite() || serial < 0.0 {
        return None;
    }
    // Python's round(): half to even, of the product as a float.
    let total = (serial * MS_PER_DAY as f64).round_ties_even();
    if total >= i64::MAX as f64 {
        return None;
    }
    let total = total as i64;
    let (day, ms) = (total.div_euclid(MS_PER_DAY), total.rem_euclid(MS_PER_DAY));
    if kind == FormatKind::Time {
        if elapsed {
            let (seconds, milli) = (total / 1000, total % 1000);
            let (hours, rest) = (seconds / 3600, seconds % 3600);
            let (minutes, seconds) = (rest / 60, rest % 60);
            let tail = if milli == 0 {
                seconds.to_string()
            } else {
                let written = format!("{seconds}.{milli:03}");
                written.trim_end_matches('0').trim_end_matches('.').to_owned()
            };
            return Some(format!("PT{hours}H{minutes}M{tail}S"));
        }
        if day > last_day(date1904) {
            return None;
        }
        return Some(clock(ms));
    }
    let when = serial_day(day, date1904)?;
    Some(if kind == FormatKind::Date {
        when
    } else {
        format!("{when}T{}", clock(ms))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_serial_is_serial_day_s_inverse() {
        assert_eq!(day_serial(1900, 1, 1, false), Some(1));
        assert_eq!(day_serial(1900, 2, 29, false), Some(60));
        assert_eq!(day_serial(1900, 3, 1, false), Some(61));
        assert_eq!(day_serial(2026, 1, 5, false), Some(46027));
        assert_eq!(day_serial(1904, 1, 1, true), Some(0));
        assert_eq!(day_serial(1904, 2, 29, true), Some(59));
        assert_eq!(day_serial(1899, 12, 31, false), None);
        assert_eq!(day_serial(1900, 2, 29, true), None);
        assert_eq!(day_serial(2026, 2, 30, false), None);
        for day in [1, 59, 60, 61, 46_027, 2_958_465] {
            let text = serial_day(day, false).unwrap_or_default();
            let parts: Vec<i64> = text.split('-').filter_map(|p| p.parse().ok()).collect();
            assert_eq!(day_serial(parts[0], parts[1], parts[2], false), Some(day), "{text}");
        }
    }

    #[test]
    fn serials_are_0_1_s_text() {
        assert_eq!(serial_day(1, false).as_deref(), Some("1900-01-01"));
        assert_eq!(serial_day(60, false).as_deref(), Some("1900-02-29"));
        assert_eq!(serial_day(61, false).as_deref(), Some("1900-03-01"));
        assert_eq!(serial_day(46027, false).as_deref(), Some("2026-01-05"));
        assert_eq!(serial_day(0, true).as_deref(), Some("1904-01-01"));
        assert_eq!(serial_day(0, false), None);
        assert_eq!(
            serial_text(1.5, FormatKind::Time, false, true).as_deref(),
            Some("PT36H0M0S")
        );
        assert_eq!(serial_text(0.5, FormatKind::DateTime, false, false), None);
        assert_eq!(
            serial_text(1.0001, FormatKind::DateTime, false, false).as_deref(),
            Some("1900-01-01T00:00:08.640")
        );
        assert!(is_real_day(2024, 2, 29) && !is_real_day(2023, 2, 29) && !is_real_day(0, 1, 1));
    }
}
