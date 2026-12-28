//! Owns: an AutoFilter's criteria as Excel writes and applies them (measured: Excel for Mac
//! 16.106, en_US, excel/observations/filter-excel.json): a column's value list (shown texts,
//! the blank cells, whole days) or custom comparison (one or two conditions, both or either),
//! each column's `filterColumn` element ([`column_element`]), and whether a cell passes it
//! ([`Criterion::passes`]).
//!
//! What Excel compares (measured; text in excel/observations/text-order-excel.json): a value
//! list a cell's shown text, case aside (a number shown `1.50` is not matched by `1.5`; a
//! boolean shown `TRUE` or `FALSE`); a day its date (a date given month first, `1/5/2026` is 5
//! January); a comparison of a number (or a date, written as its serial) a number cell's value,
//! and an equality with one a text that spells it too; a comparison of text a text cell, an
//! empty one too, in the order formulas have ([`ooxml_formula::collate`]), `*` and `?` its
//! wildcards (`~` escaping them), which no number meets. The spaces around a cell's text do not
//! count, nor those after a criterion's. `notEqual` passes the blank cells, a text of spaces
//! only is blank to an equality, and "not blank" is written `notEqual` a space. Excel writes a
//! lone equality without wildcards as a value list (the caller does, [`Condition::is_value`]):
//! `=TRUE` too. A comparison of a boolean is not measured: no boolean passes one, and callers
//! refuse it. Where the texts are not known to compare alike in every Excel, the answer is a
//! [`Doubt`].
//!
//! Must not: read a cell (the caller gives what a cell shows, [`Shown`]), or write a part.

use crate::book::fold_name;
use ooxml_base::pystr::casefold;
use ooxml_formula::collate::{equal, fits, like, order};
pub use ooxml_formula::collate::{Doubt, Letters};
use std::cmp::Ordering;
use unicode_normalization::UnicodeNormalization;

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

impl Shown {
    /// Whether it is blank to an equality and a value list: no value, or spaces only.
    #[must_use]
    pub fn is_blank(&self) -> bool {
        match self {
            Shown::Blank => true,
            Shown::Text(text) => text.bytes().all(|b| b == b' '),
            _ => false,
        }
    }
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
    ///
    /// # Errors
    /// [`Doubt`] where Excel is not known to answer one way.
    pub fn passes(&self, cell: &Shown, letters: Letters) -> Result<bool, Doubt> {
        if self.value.trim().is_empty() && matches!(self.op, Op::Eq | Op::Ne) {
            return Ok(cell.is_blank() == (self.op == Op::Eq));
        }
        let operand = self.operand();
        let accept = match self.op {
            Op::Gt => Ordering::is_gt,
            Op::Gte => Ordering::is_ge,
            Op::Lt => Ordering::is_lt,
            Op::Lte => Ordering::is_le,
            _ => {
                let (operator, val) = self.written();
                let equal = equals(&operand, val.trim_end_matches(' '), cell, operator.is_some())?;
                return Ok(equal == operator.is_none());
            }
        };
        Ok(match (&operand, cell) {
            // more or less than nothing: no cell (measured)
            (Operand::Text(t), _) if t.bytes().all(|b| b == b' ') => false,
            (Operand::Number(n), Shown::Number { value, .. }) => value.partial_cmp(n).is_some_and(accept),
            (Operand::Text(t), Shown::Text(text)) => {
                accept(order(text.trim_matches(' '), t.trim_end_matches(' '), letters)?)
            }
            _ => false,
        })
    }
}

/// Whether `cell` equals the condition's value: a number by value, or text as a pattern
/// against a text; blank never. Under `not` no text is a number (measured: `<>5` keeps the
/// text 5, which `=5` finds).
fn equals(operand: &Operand, pattern: &str, cell: &Shown, not: bool) -> Result<bool, Doubt> {
    let wild = pattern.contains(['*', '?']);
    match (operand, cell) {
        (Operand::Number(n), Shown::Number { value, .. }) => Ok(value == n),
        (Operand::Number(_), Shown::Text(_)) if not => Ok(false),
        (_, Shown::Text(text)) if wild || pattern.contains('~') => matches(pattern, text.trim_matches(' ')),
        (_, Shown::Text(text)) => alike(pattern, text.trim_matches(' ')),
        (Operand::Text(_), Shown::Number { text, .. }) if !wild => alike(pattern, text),
        _ => Ok(false),
    }
}

/// What a text is where characters that stand for others are those (`²` 2, a halfwidth `ｶ` カ),
/// the two Japanese syllabaries one and the forms of an Arabic letter one: texts apart by this are apart to Excel (measured).
fn loosest(text: &str) -> String {
    let one = |c: char| match c {
        'ぁ'..='ゖ' => char::from_u32(u32::from(c) + 0x60).unwrap_or(c),
        // one to a filter where they are two to a formula (alef measured)
        'آ' | 'أ' | 'إ' | 'ٱ' => 'ا',
        'ى' => 'ي',
        'ة' => 'ه',
        c => c,
    };
    fold_name(text).chars().map(one).collect()
}

/// `text` with each letter and its marks one character, case folded.
fn composed(text: &str) -> String {
    casefold(&text.nfc().collect::<String>())
}

/// Whether two shown texts are one to a value list, case and the spaces around them aside.
///
/// # Errors
/// [`Doubt`] where Excel is not known to answer one way.
pub fn same(a: &str, b: &str) -> Result<bool, Doubt> {
    alike(a.trim_matches(' '), b.trim_matches(' '))
}

/// Whether two texts are equal, their spaces too.
fn alike(a: &str, b: &str) -> Result<bool, Doubt> {
    match equal(a, b) {
        Err(Doubt::Character(_)) if composed(a) == composed(b) => Ok(true),
        Err(Doubt::Character(_)) if loosest(a) != loosest(b) => Ok(false),
        answer => answer,
    }
}

/// Whether `text` matches the pattern `pattern` (`*` any run, `?` one character, `~` the
/// next literally), case aside, whole.
///
/// # Errors
/// [`Doubt`] where Excel is not known to answer one way.
pub fn matches(pattern: &str, text: &str) -> Result<bool, Doubt> {
    let steps = &mut 0;
    let doubt = match like(pattern, text, steps) {
        Err(doubt) => doubt,
        answer => return answer,
    };
    // a mark written apart from its letter is a character of its own here (measured)
    let plain = fits(pattern, text, steps);
    // what `?` takes of a character of two halves is not measured
    let halves = pattern.contains('?') && text.chars().any(|c| c.len_utf16() > 1);
    if halves || plain != fits(&loosest(pattern), &loosest(text), steps) {
        return Err(doubt);
    }
    Ok(plain)
}

impl Criterion {
    /// Whether `cell` passes.
    ///
    /// # Errors
    /// [`Doubt`] where Excel is not known to answer one way.
    pub fn passes(&self, cell: &Shown, letters: Letters) -> Result<bool, Doubt> {
        match self {
            Criterion::Values { texts, blanks, days } => match cell {
                _ if cell.is_blank() => Ok(*blanks),
                Shown::Blank => Ok(*blanks),
                Shown::Text(text) | Shown::Number { text, day: None, .. } => listed(texts, text),
                Shown::Bool(value) => listed(texts, bool_text(*value)),
                Shown::Number { day: Some(day), .. } => Ok(days.contains(day)),
            },
            Criterion::Custom { first, second, or } => {
                let one = first.passes(cell, letters);
                let Some(second) = second else { return one };
                // one answer may settle it without the other
                match (one, second.passes(cell, letters)) {
                    (Ok(met), _) | (_, Ok(met)) if met == *or => Ok(met),
                    (Err(doubt), _) | (_, Err(doubt)) => Err(doubt),
                    (Ok(met), Ok(_)) => Ok(met),
                }
            }
        }
    }
}

/// Whether a value list holds `text`.
fn listed(texts: &[String], text: &str) -> Result<bool, Doubt> {
    let mut found = Ok(false);
    for one in texts {
        match same(one, text) {
            Ok(false) => {}
            Ok(true) => return Ok(true),
            doubt => found = doubt,
        }
    }
    found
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
        assert_eq!(values(&["TRUE"]).passes(&Shown::Bool(true), Letters::Plain), Ok(true));
        assert_eq!(values(&["TRUE"]).passes(&Shown::Bool(false), Letters::Plain), Ok(false));
        assert_eq!(values(&["false"]).passes(&Shown::Bool(false), Letters::Plain), Ok(true));
        assert_eq!(
            values(&["TRUE"]).passes(&Shown::Text("yes".into()), Letters::Plain),
            Ok(false)
        );
        let equal = Condition {
            op: Op::Eq,
            value: "TRUE".into(),
        };
        assert!(equal.is_value());
    }

    #[test]
    fn wildcards_match_whole_text_case_aside() {
        assert_eq!(matches("*am*", "Lamp"), Ok(true));
        assert_eq!(matches("l*", "Lampshade"), Ok(true));
        assert_eq!(matches("*p", "Lampshade"), Ok(false));
        assert_eq!(matches("d?sk", "DESK"), Ok(true));
        assert_eq!(matches("~*x", "*X"), Ok(true));
        assert_eq!(matches("~*x", "ax"), Ok(false));
    }
}
