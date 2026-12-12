//! A filter's conditions ([`Condition`]), each read once as its column's type ([`Test`]),
//! tested a chunk at a time: a chunk whose statistics rule it out is never read, and a
//! dictionary-encoded text chunk is tested once per distinct value, not once per row.

use super::cell::{time_of_day, ColumnType, IsoTime};
use super::{Column, QueryError};
use crate::ColumnStats;
use arrow_array::cast::AsArray;
use arrow_array::types::{
    Date32Type, Float64Type, Int32Type, Int64Type, Time64MicrosecondType, TimestampMicrosecondType,
    TimestampMillisecondType, TimestampNanosecondType, TimestampSecondType,
};
use arrow_array::{Array, ArrayRef, ArrowPrimitiveType, PrimitiveArray};
use arrow_schema::{DataType, TimeUnit};
use std::collections::HashSet;

/// The longest regular expression a filter or search takes, in characters.
pub const MAX_PATTERN_CHARS: usize = 1_000;
/// The most memory one compiled regular expression takes, in bytes.
pub const MAX_PATTERN_BYTES: usize = 1 << 20;

/// A condition's operator: the Excel tools' words (`xlsx_query`), plus `regex`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// Equal to its value: text exactly (or loosely), numbers and dates by value.
    Eq,
    /// Equal to one of its values.
    In,
    /// Not blank and not equal to its value (a blank is neither equal nor unequal, as in
    /// SQL).
    Ne,
    /// Not blank and equal to none of its values.
    NotIn,
    /// Greater than its value: numbers, dates, timestamps and times of day (a date given
    /// for a timestamp column: after that day).
    Gt,
    /// Less than its value (a date given for a timestamp column: before that day).
    Lt,
    /// At least its value: numbers, dates, timestamps and times of day.
    Gte,
    /// At most its value: numbers, dates, timestamps and times of day (a date given for a timestamp
    /// column: up to the end of that day).
    Lte,
    /// Text holding its value, case ignored.
    Contains,
    /// Text holding any of its values, case ignored.
    ContainsAny,
    /// Text, not blank, holding none of its values, case ignored.
    NotContains,
    /// Text a regular expression matches (linear time: no lookaround, no backreferences).
    Regex,
    /// Blank.
    Blank,
    /// Not blank.
    NotBlank,
    /// `true`.
    IsTrue,
    /// `false`.
    IsFalse,
}

impl Op {
    /// Its name, as a call writes it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Eq => "eq",
            Self::In => "in",
            Self::Ne => "ne",
            Self::NotIn => "not_in",
            Self::Gt => "gt",
            Self::Lt => "lt",
            Self::Gte => "gte",
            Self::Lte => "lte",
            Self::Contains => "contains",
            Self::ContainsAny => "contains_any",
            Self::NotContains => "not_contains",
            Self::Regex => "regex",
            Self::Blank => "blank",
            Self::NotBlank => "not_blank",
            Self::IsTrue => "is_true",
            Self::IsFalse => "is_false",
        }
    }

    /// The operators a column of `kind` takes.
    #[must_use]
    pub fn valid_for(kind: ColumnType) -> &'static [Op] {
        use Op::*;
        match kind {
            ColumnType::Text => &[
                Eq,
                In,
                Ne,
                NotIn,
                Contains,
                ContainsAny,
                NotContains,
                Regex,
                Blank,
                NotBlank,
            ],
            ColumnType::Bool => &[Eq, In, Ne, NotIn, IsTrue, IsFalse, Blank, NotBlank],
            _ => &[Eq, In, Ne, NotIn, Gt, Lt, Gte, Lte, Blank, NotBlank],
        }
    }
}

/// One condition of a filter: `column op value(s)`. A filter's conditions are all met.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    /// The column's name.
    pub column: String,
    /// The operator.
    pub op: Op,
    /// Its values, as JSON writes them (`12.5`, `true`, `2026-01-05`): one for `eq`, `ne`,
    /// `gt`, `lt`, `gte`, `lte`, `contains` and `regex`, one or more for `in`, `not_in`,
    /// `contains_any` and `not_contains`, none for the others.
    pub values: Vec<String>,
    /// Text compared ignoring case and all white space (`eq`, `in`, `contains`,
    /// `contains_any`); `regex` ignoring case.
    pub loose: bool,
}

impl Condition {
    /// `column op value`.
    #[must_use]
    pub fn new(column: &str, op: Op, values: &[&str]) -> Self {
        Self {
            column: column.to_owned(),
            op,
            values: values.iter().map(|v| (*v).to_owned()).collect(),
            loose: false,
        }
    }
}

/// Text found in other text: a case-ignoring substring (loosely: white space ignored too),
/// or a regular expression in linear time.
#[derive(Debug, Clone)]
pub struct Matcher(Matching);

#[derive(Debug, Clone)]
enum Matching {
    Contains {
        texts: Vec<String>,
        folded: Vec<String>,
        loose: bool,
    },
    Regex(regex::Regex),
}

impl Matcher {
    /// Text holding any of `texts`, case ignored (`loose`: white space ignored too).
    #[must_use]
    pub fn contains(texts: &[String], loose: bool) -> Self {
        Self(Matching::Contains {
            texts: texts.to_vec(),
            folded: texts.iter().map(|t| fold(t, loose)).collect(),
            loose,
        })
    }

    /// Text `pattern` matches (`loose`: case ignored).
    ///
    /// # Errors
    /// The pattern is too long or too large, or is not one the linear-time syntax reads:
    /// why, and what to write instead.
    pub fn regex(pattern: &str, loose: bool) -> Result<Self, QueryError> {
        let chars = pattern.chars().count();
        if chars > MAX_PATTERN_CHARS {
            return Err(QueryError::Limit {
                limit: "max_pattern_chars",
                max: MAX_PATTERN_CHARS as u64,
                found: Some(chars as u64),
                way_out: "a shorter pattern",
            });
        }
        regex::RegexBuilder::new(pattern)
            .case_insensitive(loose)
            .size_limit(MAX_PATTERN_BYTES)
            .dfa_size_limit(MAX_PATTERN_BYTES)
            .build()
            .map(|re| Self(Matching::Regex(re)))
            .map_err(|e| {
                let text = e.to_string();
                let why = if text.contains("look-around") {
                    "lookaround ((?=...), (?!...), (?<=...), (?<!...)) is not supported: patterns match in linear time (the Rust regex syntax); match the text itself, or filter twice".to_owned()
                } else if text.contains("backreference") {
                    "backreferences (\\1) are not supported: patterns match in linear time (the Rust regex syntax)".to_owned()
                } else if matches!(e, regex::Error::CompiledTooBig(_)) {
                    format!("it compiles to more than {MAX_PATTERN_BYTES} bytes: write a narrower pattern")
                } else {
                    text.lines().last().unwrap_or_default().trim().to_owned()
                };
                QueryError::BadPattern {
                    pattern: pattern.to_owned(),
                    why,
                }
            })
    }

    /// Whether `text` matches.
    #[must_use]
    pub fn is_match(&self, text: &str) -> bool {
        match &self.0 {
            Matching::Contains { folded, loose, .. } => {
                let text = fold(text, *loose);
                folded.iter().any(|f| text.contains(f.as_str()))
            }
            Matching::Regex(re) => re.is_match(text),
        }
    }

    /// The texts it looks for, as given (none for a regular expression).
    pub(crate) fn texts(&self) -> &[String] {
        match &self.0 {
            Matching::Contains { texts, .. } => texts,
            Matching::Regex(_) => &[],
        }
    }
}

/// `text` lower-cased (`loose`: and without white space).
fn fold(text: &str, loose: bool) -> String {
    if loose {
        text.chars()
            .filter(|c| !c.is_whitespace())
            .flat_map(char::to_lowercase)
            .collect()
    } else {
        text.to_lowercase()
    }
}

/// A condition read as its column's type.
#[derive(Debug)]
pub(crate) struct Test {
    /// The column's place in its table.
    pub column: usize,
    /// The column's type.
    ty: ColumnType,
    kind: Kind,
    /// The rows that are not blank and fail `kind` pass instead (`ne`, `not_in`,
    /// `not_contains`).
    negated: bool,
}

#[derive(Debug)]
enum Kind {
    /// Blank (`true`) or not blank.
    Blank(bool),
    Bool(bool),
    /// Integers, days or ticks in any of these ranges (both ends in).
    Ints(Vec<(i64, i64)>),
    Floats(Vec<(f64, f64)>),
    /// Text equal to one of these (folded if loose).
    Equal(HashSet<String>, bool),
    Text(Matcher),
}

impl Test {
    /// `condition` read for `column` (at `place` in its table).
    pub fn new(condition: &Condition, column: &Column, place: usize) -> Result<Self, QueryError> {
        let (op, kind) = (condition.op, column.kind);
        if !Op::valid_for(kind).contains(&op) {
            return Err(QueryError::WrongOp {
                column: column.name.clone(),
                op: op.name(),
                kind: kind.label(),
                ops: Op::valid_for(kind).iter().map(|o| o.name()).collect(),
            });
        }
        let bad = |why: String| QueryError::BadValue {
            column: column.name.clone(),
            op: op.name(),
            kind: kind.label(),
            why,
        };
        let values = &condition.values;
        let listed = matches!(op, Op::In | Op::NotIn | Op::ContainsAny | Op::NotContains);
        let wanted = match op {
            Op::Blank | Op::NotBlank | Op::IsTrue | Op::IsFalse => values.is_empty(),
            _ if listed => !values.is_empty(),
            _ => values.len() == 1,
        };
        if !wanted {
            let needs = match op {
                Op::Blank | Op::NotBlank | Op::IsTrue | Op::IsFalse => "no value",
                _ if listed => "one or more values",
                _ => "one value",
            };
            return Err(bad(format!("{} takes {needs}, given {}", op.name(), values.len())));
        }
        let kind = match (op, kind) {
            (Op::Blank, _) => Kind::Blank(true),
            (Op::NotBlank, _) => Kind::Blank(false),
            (Op::IsTrue, _) => Kind::Bool(true),
            (Op::IsFalse, _) => Kind::Bool(false),
            (Op::Contains | Op::ContainsAny | Op::NotContains, _) => {
                Kind::Text(Matcher::contains(values, condition.loose))
            }
            (Op::Regex, _) => Kind::Text(Matcher::regex(&values[..].concat(), condition.loose)?),
            (_, ColumnType::Text) => Kind::Equal(
                values
                    .iter()
                    .map(|v| fold_if(v, condition.loose).into_owned())
                    .collect(),
                condition.loose,
            ),
            (_, ColumnType::Bool) => match values.iter().map(|v| v.trim().to_ascii_lowercase()).collect::<Vec<_>>()[..]
            {
                [ref one] if one == "true" || one == "false" => Kind::Bool(one == "true"),
                ref both if both.iter().all(|v| v == "true" || v == "false") => Kind::Blank(false),
                _ => return Err(bad("a bool column's values are true and false".into())),
            },
            (_, ColumnType::Float) => Kind::Floats(
                values
                    .iter()
                    .map(|v| {
                        let x = number(v).ok_or_else(|| bad(format!("{v:?} is not a number (write 12.5)")))?;
                        Ok(match op {
                            Op::Gte => (x, f64::INFINITY),
                            Op::Lte => (f64::NEG_INFINITY, x),
                            Op::Gt => (x.next_up(), f64::INFINITY),
                            Op::Lt => (f64::NEG_INFINITY, x.next_down()),
                            _ => (x, x),
                        })
                    })
                    .collect::<Result<_, QueryError>>()?,
            ),
            (_, ty) => Kind::Ints(
                values
                    .iter()
                    .map(|v| int_range(op, ty, v).map_err(&bad))
                    .collect::<Result<_, _>>()?,
            ),
        };
        Ok(Self {
            column: place,
            ty: column.kind,
            kind,
            negated: matches!(op, Op::Ne | Op::NotIn | Op::NotContains),
        })
    }

    /// A search's test of a number, date, timestamp, time-of-day or bool `column` (at `place`): a value
    /// equal to any of `texts` that reads as the column's type (a date given for a
    /// timestamp column: any time that day), each text read once; `None` when none reads,
    /// or the column is text.
    pub fn any_of(texts: &[String], column: &Column, place: usize) -> Option<Self> {
        let kind = match column.kind {
            ColumnType::Text => return None,
            ColumnType::Bool => {
                let mut wanted = texts
                    .iter()
                    .filter_map(|t| match t.trim().to_ascii_lowercase().as_str() {
                        "true" => Some(true),
                        "false" => Some(false),
                        _ => None,
                    });
                let first = wanted.next()?;
                if wanted.any(|b| b != first) {
                    Kind::Blank(false)
                } else {
                    Kind::Bool(first)
                }
            }
            ColumnType::Float => Kind::Floats(texts.iter().filter_map(|t| number(t)).map(|x| (x, x)).collect()),
            ty => Kind::Ints(
                texts
                    .iter()
                    .filter_map(|t| int_range(Op::Eq, ty, t).ok())
                    .filter(|(lo, hi)| lo <= hi)
                    .collect(),
            ),
        };
        let empty = match &kind {
            Kind::Floats(ranges) => ranges.is_empty(),
            Kind::Ints(ranges) => ranges.is_empty(),
            _ => false,
        };
        (!empty).then_some(Self {
            column: place,
            ty: column.kind,
            kind,
            negated: false,
        })
    }

    /// Whether `stats` (of a chunk of `rows` rows) say no row of the chunk can pass.
    pub fn rules_out(&self, stats: &ColumnStats, rows: u32) -> bool {
        let kind = self.ty;
        let all_blank = stats.blanks == Some(rows);
        let bound = |a: &Option<ArrayRef>| a.as_ref().map(|a| super::Cell::at(a, kind, 0));
        if self.negated {
            return all_blank || self.holds_for_all(stats);
        }
        match &self.kind {
            Kind::Blank(true) => stats.blanks == Some(0),
            Kind::Blank(false) => all_blank,
            Kind::Bool(_) | Kind::Text(_) => all_blank,
            Kind::Ints(ranges) => {
                let as_int = |c: Option<super::Cell>| match c? {
                    super::Cell::Int(n) => Some(n),
                    super::Cell::Date(d) => Some(i64::from(d)),
                    super::Cell::Stamp { ticks, .. } | super::Cell::Time(ticks) => Some(ticks),
                    _ => None,
                };
                match (as_int(bound(&stats.min)), as_int(bound(&stats.max))) {
                    (Some(min), Some(max)) => ranges.iter().all(|&(lo, hi)| hi < min || lo > max || lo > hi),
                    _ => all_blank,
                }
            }
            Kind::Floats(ranges) => match (bound(&stats.min), bound(&stats.max)) {
                (Some(super::Cell::Float(min)), Some(super::Cell::Float(max))) => {
                    ranges.iter().all(|&(lo, hi)| hi < min || lo > max)
                }
                _ => all_blank,
            },
            Kind::Equal(values, false) => match (bound(&stats.min), bound(&stats.max)) {
                (Some(super::Cell::Text(min)), Some(super::Cell::Text(max))) => {
                    values.iter().all(|v| v.as_str() < &*min || v.as_str() > &*max)
                }
                _ => all_blank,
            },
            Kind::Equal(_, true) => all_blank,
        }
    }

    /// Whether `stats` say every value of a chunk passes the test as it stands before any
    /// negation: one value throughout, which it holds (a negated test then rules the chunk
    /// out).
    fn holds_for_all(&self, stats: &ColumnStats) -> bool {
        let bound = |a: &Option<ArrayRef>| a.as_ref().map(|a| super::Cell::at(a, self.ty, 0));
        let (Some(min), Some(max)) = (bound(&stats.min), bound(&stats.max)) else {
            return false;
        };
        if min.order(&max) != std::cmp::Ordering::Equal {
            return false;
        }
        match (&self.kind, min) {
            (Kind::Bool(want), super::Cell::Bool(b)) => *want == b,
            (Kind::Equal(values, false), super::Cell::Text(t)) => values.contains(&*t),
            (Kind::Floats(ranges), super::Cell::Float(x)) => ranges.iter().any(|&(lo, hi)| lo <= x && x <= hi),
            (Kind::Ints(ranges), cell) => {
                let n = match cell {
                    super::Cell::Int(n) | super::Cell::Time(n) | super::Cell::Stamp { ticks: n, .. } => n,
                    super::Cell::Date(d) => i64::from(d),
                    _ => return false,
                };
                ranges.iter().any(|&(lo, hi)| lo <= n && n <= hi)
            }
            _ => false,
        }
    }

    /// Clears `mask[i]` for each row `i` of `array` (this test's column, one chunk) that
    /// fails.
    pub fn apply(&self, array: &ArrayRef, mask: &mut [bool]) {
        if self.negated {
            let mut held = vec![true; mask.len()];
            self.test(array, &mut held);
            for (i, (m, held)) in mask.iter_mut().zip(held).enumerate() {
                *m &= array.is_valid(i) && !held;
            }
            return;
        }
        self.test(array, mask);
    }

    /// Clears `mask[i]` for each row `i` of `array` that fails the test before any
    /// negation (a blank fails).
    fn test(&self, array: &ArrayRef, mask: &mut [bool]) {
        match &self.kind {
            Kind::Blank(blank) => {
                for (i, m) in mask.iter_mut().enumerate() {
                    *m &= array.is_null(i) == *blank;
                }
            }
            Kind::Bool(want) => {
                let values = array.as_boolean();
                for (i, m) in mask.iter_mut().enumerate() {
                    *m &= values.is_valid(i) && values.value(i) == *want;
                }
            }
            Kind::Ints(ranges) => {
                let pass = |n: i64| ranges.iter().any(|&(lo, hi)| lo <= n && n <= hi);
                match array.data_type() {
                    DataType::Int64 => ints(array.as_primitive::<Int64Type>(), mask, pass),
                    DataType::Date32 => ints(array.as_primitive::<Date32Type>(), mask, pass),
                    DataType::Time64(_) => ints(array.as_primitive::<Time64MicrosecondType>(), mask, pass),
                    DataType::Timestamp(TimeUnit::Second, _) => {
                        ints(array.as_primitive::<TimestampSecondType>(), mask, pass)
                    }
                    DataType::Timestamp(TimeUnit::Millisecond, _) => {
                        ints(array.as_primitive::<TimestampMillisecondType>(), mask, pass);
                    }
                    DataType::Timestamp(TimeUnit::Nanosecond, _) => {
                        ints(array.as_primitive::<TimestampNanosecondType>(), mask, pass);
                    }
                    _ => ints(array.as_primitive::<TimestampMicrosecondType>(), mask, pass),
                }
            }
            Kind::Floats(ranges) => {
                let values = array.as_primitive::<Float64Type>();
                for (i, m) in mask.iter_mut().enumerate() {
                    *m &= values.is_valid(i) && {
                        let x = values.value(i);
                        ranges.iter().any(|&(lo, hi)| lo <= x && x <= hi)
                    };
                }
            }
            Kind::Equal(values, loose) => texts(array, mask, |t| values.contains(&*fold_if(t, *loose))),
            Kind::Text(matcher) => texts(array, mask, |t| matcher.is_match(t)),
        }
    }
}

/// The range of integers, days or ticks `op` keeps of the value `v` written for a column
/// of type `ty` (an integer, date or timestamp column), or why it does not read.
fn int_range(op: Op, ty: ColumnType, v: &str) -> Result<(i64, i64), String> {
    match ty {
        ColumnType::Int => {
            if let Ok(n) = v.trim().parse::<i64>() {
                return Ok(bounds(op, n, n));
            }
            let x = number(v).ok_or_else(|| format!("{v:?} is not a number (write 12)"))?;
            // An integer column: gte 12.5 is gte 13, lte 12.5 lte 12, eq 12.5 nothing.
            let (lo, hi) = match op {
                Op::Gte => (x.ceil(), f64::INFINITY),
                Op::Lte => (f64::NEG_INFINITY, x.floor()),
                // gt 12.0 is gte 13, gt 12.5 gte 13; lt likewise.
                Op::Gt => (x.floor() + 1.0, f64::INFINITY),
                Op::Lt => (f64::NEG_INFINITY, x.ceil() - 1.0),
                _ => (x.ceil(), x.floor()),
            };
            Ok((clamp(lo), clamp(hi)))
        }
        ColumnType::Date => {
            let t = IsoTime::read(v)
                .filter(|t| t.micros.is_none())
                .ok_or_else(|| format!("{v:?} is not a date: a date column holds days, written 2026-01-05"))?;
            Ok(bounds(op, t.days, t.days))
        }
        ColumnType::Time => {
            let t = time_of_day(v)
                .ok_or_else(|| format!("{v:?} is not a time of day: write 10:30, 10:30:15 or 10:30:15.25 (24-hour)"))?;
            Ok(bounds(op, t, t))
        }
        ColumnType::Timestamp { per_second, zoned } => {
            let t = IsoTime::read(v).ok_or_else(|| {
                format!(
                    "{v:?} is not a date or timestamp (write 2026-01-05 or 2026-01-05T10:30:00{})",
                    if zoned { "Z" } else { "" }
                )
            })?;
            if t.offset.is_some() && !zoned {
                return Err(format!(
                    "{v:?} has an offset, and the column's timestamps have none (wall-clock): write it without"
                ));
            }
            let micros = |m: i64| {
                i128::from(t.days) * 86_400_000_000 + i128::from(m) - i128::from(t.offset.unwrap_or(0)) * 60_000_000
            };
            let to_ticks = |m: i128, up: bool| {
                let scaled = m * i128::from(per_second);
                let t = scaled.div_euclid(1_000_000) + i128::from(up && scaled.rem_euclid(1_000_000) != 0);
                i64::try_from(t).unwrap_or(if t < 0 { i64::MIN } else { i64::MAX })
            };
            // A day alone is the whole day; a time, that instant.
            let (first, last) = match t.micros {
                Some(m) => (to_ticks(micros(m), true), to_ticks(micros(m), false)),
                None => (to_ticks(micros(0), true), to_ticks(micros(86_400_000_000), true) - 1),
            };
            Ok(bounds(op, first, last))
        }
        other => Err(format!("a {} column has no ranges", other.label())),
    }
}

/// `mask` cleared where `values`' row is blank or fails `pass`.
fn ints<T: ArrowPrimitiveType>(values: &PrimitiveArray<T>, mask: &mut [bool], pass: impl Fn(i64) -> bool)
where
    T::Native: Into<i64>,
{
    for (i, m) in mask.iter_mut().enumerate() {
        *m &= values.is_valid(i) && pass(values.value(i).into());
    }
}

/// `mask` cleared where a text column's row is blank or fails `pass`: a dictionary's
/// values tested once each.
pub(crate) fn texts(array: &ArrayRef, mask: &mut [bool], pass: impl Fn(&str) -> bool) {
    if let Some(dict) = array.as_dictionary_opt::<Int32Type>() {
        let strings = dict.values().as_string::<i32>();
        let passed: Vec<bool> = (0..strings.len())
            .map(|k| strings.is_valid(k) && pass(strings.value(k)))
            .collect();
        let keys = dict.keys();
        for (i, m) in mask.iter_mut().enumerate() {
            *m &= keys.is_valid(i)
                && usize::try_from(keys.value(i))
                    .ok()
                    .and_then(|k| passed.get(k))
                    .copied()
                    .unwrap_or(false);
        }
    } else {
        let strings = array.as_string::<i32>();
        for (i, m) in mask.iter_mut().enumerate() {
            *m &= strings.is_valid(i) && pass(strings.value(i));
        }
    }
}

fn fold_if(text: &str, loose: bool) -> std::borrow::Cow<'_, str> {
    if loose {
        fold(text, true).into()
    } else {
        text.into()
    }
}

/// A number as JSON writes it.
fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|x| x.is_finite())
}

fn clamp(x: f64) -> i64 {
    if x >= i64::MAX as f64 {
        i64::MAX
    } else if x <= i64::MIN as f64 {
        i64::MIN
    } else {
        x as i64
    }
}

/// The range `op` keeps of a value spanning `first..=last` (`gt`: after its last, `lt`:
/// before its first).
fn bounds(op: Op, first: i64, last: i64) -> (i64, i64) {
    match op {
        Op::Gte => (first, i64::MAX),
        Op::Lte => (i64::MIN, last),
        Op::Gt => (last.saturating_add(1), i64::MAX),
        Op::Lt => (i64::MIN, first.saturating_sub(1)),
        _ => (first, last),
    }
}
