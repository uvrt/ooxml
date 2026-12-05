//! Owns: a compared table's changes per column (0.1's `TableDiff.by_column` and
//! `ColumnSummary`): each column's cells changed, and for numbers, percents, dates and times
//! changed in value how many went up and down and the largest move each way, by key, the
//! move written as 0.1 wrote it (`+0.01`, `+3d`, `+0.0417d`, `+1:30`) and measured exactly as
//! 0.1 measured it: on the decimals Python shows, days, seconds.
//!
//! Must not: read a workbook.

use super::diff::{CellChange, TableDiff};
use ooxml_sheets::exact::Ratio;
use serde_json::{Map, Value};

/// The types whose values move up or down.
const MOVING: [&str; 5] = ["number", "percent", "date", "datetime", "time"];

/// One column's changed cells, counted.
#[derive(Debug, PartialEq)]
pub(super) struct ColumnSummary {
    pub(super) column: String,
    changed: usize,
    up: usize,
    down: usize,
    max_up: Option<String>,
    max_down: Option<String>,
}

impl ColumnSummary {
    pub(super) fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("changed".into(), Value::from(self.changed));
        for (name, n) in [("up", self.up), ("down", self.down)] {
            if n > 0 {
                out.insert(name.into(), Value::from(n));
            }
        }
        for (name, text) in [("max_up", &self.max_up), ("max_down", &self.max_down)] {
            if let Some(text) = text {
                out.insert(name.into(), Value::from(text.as_str()));
            }
        }
        Value::Object(out)
    }
}

/// Each compared column with a cell changed, in `b`'s column order (then any other).
pub(super) fn by_column(table: &TableDiff) -> Vec<ColumnSummary> {
    let mut order: Vec<&str> = Vec::new();
    let mut changes: Vec<(&str, Vec<&CellChange>)> = Vec::new();
    for change in &table.changed {
        match changes.iter_mut().find(|(c, _)| *c == change.column) {
            Some(found) => found.1.push(change),
            None => changes.push((&change.column, vec![change])),
        }
    }
    for name in table
        .compared
        .iter()
        .map(String::as_str)
        .chain(changes.iter().map(|(c, _)| *c))
    {
        if !order.contains(&name) {
            order.push(name);
        }
    }
    order
        .into_iter()
        .filter_map(|name| changes.iter().find(|(c, _)| *c == name))
        .map(|(name, found)| summarise(name, found))
        .collect()
}

fn summarise(column: &str, changes: &[&CellChange]) -> ColumnSummary {
    let (mut up, mut down) = (0, 0);
    let (mut high, mut low) = (Ratio::zero(), Ratio::zero());
    let (mut top, mut bottom): (Option<&CellChange>, Option<&CellChange>) = (None, None);
    for &change in changes {
        let Some(delta) = delta(change).filter(|d| !d.is_zero()) else {
            continue;
        };
        if delta.is_negative() {
            down += 1;
            if delta < low {
                (low, bottom) = (delta, Some(change));
            }
        } else {
            up += 1;
            if delta > high {
                (high, top) = (delta, Some(change));
            }
        }
    }
    let moved = |found: Option<&CellChange>, by: &Ratio| {
        found.and_then(|c| signed(by, t_of(&c.b)).map(|text| format!("{} {text}", c.at)))
    };
    ColumnSummary {
        column: column.to_owned(),
        changed: changes.len(),
        up,
        down,
        max_up: moved(top, &high),
        max_down: moved(bottom, &low),
    }
}

fn t_of(cell: &Map<String, Value>) -> &str {
    cell.get("t").and_then(Value::as_str).unwrap_or_default()
}

/// How far a `changed` cell's value moved, when both are of one moving type: `b` less `a`,
/// in its own unit for a number or percent (on the decimals Python shows), days for a date
/// or date and time, seconds for a time.
fn delta(change: &CellChange) -> Option<Ratio> {
    let t = t_of(&change.a);
    if change.change != "changed" || t != t_of(&change.b) || !MOVING.contains(&t) {
        return None;
    }
    let (a, b) = (change.a.get("v")?, change.b.get("v")?);
    match t {
        "number" | "percent" => Some(decimal(b)?.sub(&decimal(a)?)),
        "date" => {
            let days = day(b.as_str()?)? - day(a.as_str()?)?;
            Some(Ratio::whole(days))
        }
        "datetime" => {
            let moved = instant(b.as_str()?)? - instant(a.as_str()?)?;
            Ratio::of(moved, 86_400_000_000)
        }
        _ => {
            let moved = clock(b.as_str()?)? - clock(a.as_str()?)?;
            Ratio::of(moved, 1_000_000)
        }
    }
}

/// A number as `Decimal(repr(v))`.
fn decimal(v: &Value) -> Option<Ratio> {
    let n = v.as_number()?;
    match n.as_i64() {
        Some(whole) => Some(Ratio::whole(whole)),
        None => Ratio::of_repr(n.as_f64()?),
    }
}

/// An ISO date (`2026-03-01`) as days since 0001-01-01.
fn day(text: &str) -> Option<i64> {
    let mut parts = text.splitn(3, '-');
    let year: i64 = number(parts.next()?, 4)?;
    let month: i64 = number(parts.next()?, 2)?;
    let day: i64 = number(parts.next()?, 2)?;
    let leap = |y: i64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let lengths = [
        31,
        if leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let month_days = *lengths.get(usize::try_from(month - 1).ok()?)?;
    if !(1..=9999).contains(&year) || !(1..=month_days).contains(&day) {
        return None;
    }
    let before = year - 1;
    let days_before_year = before * 365 + before / 4 - before / 100 + before / 400;
    let days_before_month: i64 = lengths.iter().take(usize::try_from(month - 1).ok()?).sum();
    Some(days_before_year + days_before_month + day - 1)
}

/// A time of day (`13:30:05`, `13:30:05.250000`) in microseconds since midnight.
fn clock(text: &str) -> Option<i64> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let mut parts = whole.split(':');
    let hour: i64 = number(parts.next()?, 2)?;
    let minute: i64 = number(parts.next()?, 2)?;
    let second: i64 = parts.next().map_or(Some(0), |s| number(s, 2))?;
    if parts.next().is_some() || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let micros = if fraction.is_empty() {
        0
    } else if matches!(fraction.len(), 3 | 6) && fraction.bytes().all(|b| b.is_ascii_digit()) {
        let n: i64 = fraction.parse().ok()?;
        if fraction.len() == 3 {
            n * 1000
        } else {
            n
        }
    } else {
        return None;
    };
    Some(((hour * 60 + minute) * 60 + second) * 1_000_000 + micros)
}

/// A date and time (`2026-03-01T13:30:00`) in microseconds since 0001-01-01.
fn instant(text: &str) -> Option<i64> {
    let (date, time) = text.split_once(['T', ' '])?;
    Some(day(date)? * 86_400_000_000 + clock(time)?)
}

/// `text` as exactly `width` ASCII digits.
fn number(text: &str, width: usize) -> Option<i64> {
    (text.len() == width && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// A move as 0.1 wrote it: signed, in full (`+1.5`, `-0.01`); a date's in days (`+3d`), a
/// date and time's in days to four places, a time's as `+1:30` or `-0:00:20`.
fn signed(delta: &Ratio, kind: &str) -> Option<String> {
    let plain = |r: &Ratio| -> Option<String> {
        let text = r.plain()?;
        Some(if r.is_negative() { text } else { format!("+{text}") })
    };
    match kind {
        "date" => Some(format!("{}d", plain(delta)?)),
        "datetime" => Some(format!("{}d", plain(&delta.round_even(4))?)),
        "time" => {
            let sign = if delta.is_negative() { "-" } else { "+" };
            let whole = delta.trunc()?.abs();
            let (hours, rest) = (whole / 3600, whole % 3600);
            let (minutes, seconds) = (rest / 60, rest % 60);
            let tail = if seconds > 0 {
                format!(":{seconds:02}")
            } else {
                String::new()
            };
            Some(format!("{sign}{hours}:{minutes:02}{tail}"))
        }
        _ => plain(delta),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_is_written_as_0_1_wrote_it() {
        let r = |n: i64, d: i64| Ratio::of(n, d).unwrap();
        assert_eq!(signed(&r(3, 2), "number").as_deref(), Some("+1.5"));
        assert_eq!(signed(&r(-1, 100), "percent").as_deref(), Some("-0.01"));
        assert_eq!(signed(&r(3, 1), "date").as_deref(), Some("+3d"));
        assert_eq!(signed(&r(1, 24), "datetime").as_deref(), Some("+0.0417d"));
        assert_eq!(signed(&r(5400, 1), "time").as_deref(), Some("+1:30"));
        assert_eq!(signed(&r(-20, 1), "time").as_deref(), Some("-0:00:20"));
        assert_eq!(day("2026-03-01").zip(day("2026-02-26")).map(|(a, b)| a - b), Some(3));
        assert_eq!(day("2024-02-30"), None);
        assert_eq!(clock("01:00:00.500000"), Some(3_600_500_000));
        assert_eq!(
            instant("2026-03-02T06:00:00")
                .zip(instant("2026-03-01T00:00:00"))
                .map(|(a, b)| a - b),
            Some(30 * 3_600_000_000)
        );
    }
}
