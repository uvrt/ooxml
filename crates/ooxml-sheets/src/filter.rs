//! Owns: an AutoFilter's criteria as Excel writes and applies them (measured: Excel for Mac
//! 16.106, en_US, excel/observations/filter-excel.json): a column's value list (shown texts,
//! the blank cells, whole days) or custom comparison (one or two conditions, both or either),
//! each column's `filterColumn` element ([`column_element`]), and whether a cell passes it
//! ([`Criterion::passes`]).
//!
//! What Excel compares (measured): a value list a cell's shown text, case aside (a number
//! shown `1.50` is not matched by `1.5`; a boolean shown `TRUE` or `FALSE`); a day its date
//! (a date given month first, `1/5/2026` is 5 January); a comparison of a number (or a date,
//! written as its serial) a number cell's value, never a text cell nor a blank one; a
//! comparison of text a text cell, case aside, `*` and `?` its wildcards (`~` escaping them);
//! `notEqual` passes the blank cells, and "not blank" is written `notEqual` a space. Excel
//! writes a lone equality without wildcards as a value list (the caller does,
//! [`Condition::is_value`]): `=TRUE` too. A comparison of a boolean is not measured: no
//! boolean passes one, and callers refuse it.
//!
//! Must not: read a cell (the caller gives what a cell shows, [`Shown`]), or write a part.

use ooxml_base::pystr::casefold;

/// A custom condition's comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// Equal (wildcards allowed).
    Eq,
    /// Not equal (wildcards allowed).
    Ne,
    /// Greater than.
    Gt,
    /// Greater than or equal.
    Gte,
    /// Less than.
    Lt,
    /// Less than or equal.
    Lte,
    /// Text that begins with.
    Begins,
    /// Text that does not begin with.
    NotBegins,
    /// Text that ends with.
    Ends,
    /// Text that does not end with.
    NotEnds,
    /// Text that contains.
    Contains,
    /// Text that does not contain.
    NotContains,
}

/// One condition: a comparison and the value it is given, as the caller gave it.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    /// The comparison.
    pub op: Op,
    /// The value: a number, a date (`2026-01-05`, as Excel's own `1/5/2026`), or text.
    pub value: String,
}

/// A day of a value list (`dateGroupItem dateTimeGrouping="day"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day {
    /// The year.
    pub year: i32,
    /// The month, 1 to 12.
    pub month: u32,
    /// The day of the month.
    pub day: u32,
}

/// One column's criteria.
#[derive(Debug, Clone, PartialEq)]
pub enum Criterion {
    /// The cells whose shown text is one of `texts` (case aside), the blank cells with
    /// `blanks`, the dates on one of `days`.
    Values {
        /// Shown texts.
        texts: Vec<String>,
        /// Whether the blank cells pass.
        blanks: bool,
        /// Whole days.
        days: Vec<Day>,
    },
    /// One or two conditions, both met (`or` false) or either.
    Custom {
        /// The first condition.
        first: Condition,
        /// The second, if any.
        second: Option<Condition>,
        /// Either condition passes.
        or: bool,
    },
}

/// What a cell shows the filter.
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    /// No value.
    Blank,
    /// Text.
    Text(String),
    /// A boolean, shown `TRUE` or `FALSE` (Excel in en_US).
    Bool(bool),
    /// A number (a date's serial among them): its value, its shown text, and its day where
    /// its format shows a date.
    Number {
        /// The value.
        value: f64,
        /// The text its format shows.
        text: String,
        /// The day, where it is a date.
        day: Option<Day>,
    },
}

/// The text a boolean shows (Excel in en_US, measured).
#[must_use]
pub fn bool_text(value: bool) -> &'static str {
    if value {
        "TRUE"
    } else {
        "FALSE"
    }
}

/// What a condition's value reads as.
#[derive(Debug, Clone, PartialEq)]
enum Operand {
    Number(f64),
    Text(String),
}

impl Condition {
    /// The value as Excel stores and compares it: a number (a date's serial) or text.
    fn operand(&self) -> Operand {
        let trimmed = self.value.trim();
        if matches!(self.op, Op::Eq | Op::Ne | Op::Gt | Op::Gte | Op::Lt | Op::Lte) {
            if let Ok(number) = trimmed.parse::<f64>() {
                if number.is_finite() {
                    return Operand::Number(number);
                }
            }
            if let Some(serial) = date_serial(trimmed) {
                return Operand::Number(serial);
            }
        }
        Operand::Text(self.value.clone())
    }

    /// The `customFilter` `operator` and `val` Excel writes for it.
    #[must_use]
    pub fn written(&self) -> (Option<&'static str>, String) {
        let escaped = || escape_wildcards(&self.value);
        let value = match self.operand() {
            Operand::Number(n) => ooxml_base::pyfmt::number_text(n),
            // Excel writes "not blank" (`<>`) as notEqual a space (measured)
            Operand::Text(t) if self.op == Op::Ne && t.trim().is_empty() => " ".to_owned(),
            Operand::Text(t) => t,
        };
        match self.op {
            Op::Eq => (None, value),
            Op::Ne => (Some("notEqual"), value),
            Op::Gt => (Some("greaterThan"), value),
            Op::Gte => (Some("greaterThanOrEqual"), value),
            Op::Lt => (Some("lessThan"), value),
            Op::Lte => (Some("lessThanOrEqual"), value),
            Op::Begins => (None, format!("{}*", escaped())),
            Op::NotBegins => (Some("notEqual"), format!("{}*", escaped())),
            Op::Ends => (None, format!("*{}", escaped())),
            Op::NotEnds => (Some("notEqual"), format!("*{}", escaped())),
            Op::Contains => (None, format!("*{}*", escaped())),
            Op::NotContains => (Some("notEqual"), format!("*{}*", escaped())),
        }
    }

    /// Whether Excel writes this condition, alone, as a one-value list: equality without a
    /// wildcard (`=12`, `=lamp`; `=` the blank cells), measured.
    #[must_use]
    pub fn is_value(&self) -> bool {
        self.op == Op::Eq && !self.value.contains(['*', '?'])
    }

    /// Whether `cell` meets the condition.
    #[must_use]
    pub fn passes(&self, cell: &Shown) -> bool {
        if self.value.trim().is_empty() && matches!(self.op, Op::Eq | Op::Ne) {
            return (*cell == Shown::Blank) == (self.op == Op::Eq);
        }
        let (operator, val) = self.written();
        let operand = self.operand();
        match operator {
            None | Some("notEqual") => {
                let equal = equals(&operand, &val, cell);
                if operator.is_none() {
                    equal
                } else {
                    !equal
                }
            }
            Some(op) => compare(op, &operand, cell),
        }
    }
}

/// Whether `cell` equals the condition's value: a number by value, or text as a pattern
/// (wildcards, case aside) against a text or a number's shown text; blank never.
fn equals(operand: &Operand, pattern: &str, cell: &Shown) -> bool {
    match (operand, cell) {
        (_, Shown::Blank | Shown::Bool(_)) => false,
        (Operand::Number(n), Shown::Number { value, .. }) => value == n,
        (Operand::Number(_), Shown::Text(text)) => wildcard(pattern, text),
        (Operand::Text(_), Shown::Text(text)) => wildcard(pattern, text),
        (Operand::Text(_), Shown::Number { text, .. }) => wildcard(pattern, text),
    }
}

/// An ordering comparison: numbers with numbers, text with text (case aside).
fn compare(op: &str, operand: &Operand, cell: &Shown) -> bool {
    let ordering = match (operand, cell) {
        (Operand::Number(n), Shown::Number { value, .. }) => value.partial_cmp(n),
        (Operand::Text(t), Shown::Text(text)) => Some(casefold(text).cmp(&casefold(t))),
        _ => None,
    };
    let Some(ordering) = ordering else { return false };
    match op {
        "greaterThan" => ordering.is_gt(),
        "greaterThanOrEqual" => ordering.is_ge(),
        "lessThan" => ordering.is_lt(),
        "lessThanOrEqual" => ordering.is_le(),
        _ => false,
    }
}

impl Criterion {
    /// Whether `cell` passes.
    #[must_use]
    pub fn passes(&self, cell: &Shown) -> bool {
        match self {
            Criterion::Values { texts, blanks, days } => match cell {
                Shown::Blank => *blanks,
                Shown::Text(text) => {
                    let folded = casefold(text);
                    texts.iter().any(|t| casefold(t) == folded)
                }
                Shown::Bool(value) => {
                    let folded = casefold(bool_text(*value));
                    texts.iter().any(|t| casefold(t) == folded)
                }
                Shown::Number { text, day, .. } => match day {
                    Some(day) => days.contains(day),
                    None => {
                        let folded = casefold(text);
                        texts.iter().any(|t| casefold(t) == folded)
                    }
                },
            },
            Criterion::Custom { first, second, or } => {
                let one = first.passes(cell);
                match second {
                    None => one,
                    Some(second) if *or => one || second.passes(cell),
                    Some(second) => one && second.passes(cell),
                }
            }
        }
    }
}

/// `text` with Excel's wildcards (`*`, `?`) and its escape (`~`) escaped by `~`.
#[must_use]
pub fn escape_wildcards(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '*' | '?' | '~') {
            out.push('~');
        }
        out.push(c);
    }
    out
}

/// Whether `text` matches the pattern `pattern` (`*` any run, `?` one character, `~` the
/// next literally), case aside, whole.
#[must_use]
pub fn wildcard(pattern: &str, text: &str) -> bool {
    #[derive(Clone, Copy, PartialEq)]
    enum Token {
        Any,
        One,
        Char(char),
    }
    let mut tokens = Vec::new();
    let mut chars = casefold(pattern).chars().collect::<Vec<_>>().into_iter();
    while let Some(c) = chars.next() {
        tokens.push(match c {
            '*' => Token::Any,
            '?' => Token::One,
            '~' => match chars.next() {
                Some(next) => Token::Char(next),
                None => Token::Char('~'),
            },
            c => Token::Char(c),
        });
    }
    let text: Vec<char> = casefold(text).chars().collect();
    // the classic two-pointer match with one star to fall back to
    let (mut t, mut p) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        match tokens.get(p) {
            Some(Token::Any) => {
                star = Some((p, t));
                p += 1;
            }
            Some(Token::One) => {
                t += 1;
                p += 1;
            }
            Some(Token::Char(c)) if Some(c) == text.get(t) => {
                t += 1;
                p += 1;
            }
            _ => match star {
                Some((sp, st)) => {
                    p = sp + 1;
                    t = st + 1;
                    star = Some((sp, st + 1));
                }
                None => return false,
            },
        }
    }
    tokens.iter().skip(p).all(|t| *t == Token::Any)
}

/// A date as a caller writes it (`2026-01-05`, or Excel's own `1/5/2026`) as Excel's serial
/// (the 1900 system); `None` for any other text.
#[must_use]
pub fn date_serial(text: &str) -> Option<f64> {
    let day = parse_day(text)?;
    Some(f64::from(day_serial(day)?))
}

/// `text` as a day: `YYYY-MM-DD` or `M/D/YYYY`.
#[must_use]
pub fn parse_day(text: &str) -> Option<Day> {
    let text = text.trim();
    let iso = text.contains('-');
    let parts: Vec<&str> = text.split(if iso { '-' } else { '/' }).collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let [a, b, c] = parts.as_slice() else { return None };
    let (year, month, day) = if iso {
        (a.parse().ok()?, b.parse().ok()?, c.parse().ok()?)
    } else {
        (c.parse().ok()?, a.parse().ok()?, b.parse().ok()?)
    };
    let found = Day { year, month, day };
    (day_serial(found).is_some()).then_some(found)
}

/// Excel's serial of `day` (1900 system, 1900-03-01 onwards); `None` for a day that is not
/// one, or before it.
#[must_use]
pub fn day_serial(day: Day) -> Option<u32> {
    let Day { year, month, day } = day;
    if !(1900..=9999).contains(&year) || !(1..=12).contains(&month) || day == 0 || day > days_in(year, month) {
        return None;
    }
    // days from 1899-12-30 (serial 0 as Excel counts after its 1900 leap day)
    let days = days_from_civil(year, month, day) - days_from_civil(1899, 12, 30);
    u32::try_from(days).ok().filter(|d| *d >= 61)
}

/// The day of serial `serial`'s date part (1900 system, from serial 61).
#[must_use]
pub fn serial_day(serial: f64) -> Option<Day> {
    if !serial.is_finite() || serial < 61.0 || serial >= 2_958_466.0 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)]
    let whole = serial.floor() as i64;
    Some(civil_from_days(whole + days_from_civil(1899, 12, 30)))
}

fn days_in(year: i32, month: u32) -> u32 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days since 1970-01-01 (Howard Hinnant's algorithm).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> Day {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Day {
        year: y as i32,
        month: m as u32,
        day: d as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serials_are_excels() {
        let day = Day {
            year: 2026,
            month: 1,
            day: 5,
        };
        assert_eq!(day_serial(day), Some(46027));
        assert_eq!(serial_day(46027.5), Some(day));
        assert_eq!(parse_day("1/5/2026"), Some(day));
        assert_eq!(parse_day("2026-01-05"), Some(day));
        assert_eq!(parse_day("2026-02-30"), None);
    }

    #[test]
    fn a_value_list_matches_booleans_by_their_shown_text() {
        // filter-excel.json values_boolean and custom_bool: TRUE keeps the TRUE cells
        let values = |texts: &[&str]| Criterion::Values {
            texts: texts.iter().map(|t| (*t).to_owned()).collect(),
            blanks: false,
            days: Vec::new(),
        };
        assert!(values(&["TRUE"]).passes(&Shown::Bool(true)));
        assert!(!values(&["TRUE"]).passes(&Shown::Bool(false)));
        assert!(values(&["false"]).passes(&Shown::Bool(false)));
        assert!(!values(&["TRUE"]).passes(&Shown::Text("yes".into())));
        let equal = Condition {
            op: Op::Eq,
            value: "TRUE".into(),
        };
        assert!(equal.is_value());
    }

    #[test]
    fn wildcards_match_whole_text_case_aside() {
        assert!(wildcard("*am*", "Lamp"));
        assert!(wildcard("l*", "Lampshade"));
        assert!(!wildcard("*p", "Lampshade"));
        assert!(wildcard("d?sk", "DESK"));
        assert!(wildcard("~*x", "*X"));
        assert!(!wildcard("~*x", "ax"));
    }
}
