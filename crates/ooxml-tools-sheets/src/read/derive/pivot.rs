//! Owns: a derive's `pivot` and `pivot_values` (xlsx-agent 0.1.43's pivot parts of
//! `derive._Plan`, `_Plan._pivot_values`, `_listed`, `_a`, `_label` and the pivot's column
//! naming in `_finish`): a column whose values become columns, one per measure; its values
//! listed (`pivot_values`) read as keys of the column's type, as filters are written (`""`
//! the blank cells); each column named by its value -- a number as Excel writes it, a date's
//! ISO 8601, `true`/`false`, `(blank)`, `(empty text)` -- names that would clash given the
//! type (`1 (text)`, `1 (text 2)`), the blank cells' never.
//!
//! Must not: read a cell (the passes hand each row's value in), or name a value in an error.

use super::super::query::filter::{operand, test_of, Given, Key};
use super::super::query::watch::Quoted;
use super::bins::{edge_text, Bins};
use super::pass::{number_bits, value_part, Part, Used};
use super::plan::{fold, Columns, DeriveError, Measure, Stop};
use ooxml_base::pyfmt::number_text;
use ooxml_tools::filters::unquoted;
use serde_json::Value;
use std::collections::HashSet;

/// The most values a pivot column holds (each a column per measure).
pub(super) const MAX_PIVOT_VALUES: usize = 100;
/// A pivot column's name for the blank cells.
const BLANK_NAME: &str = "(blank)";
/// A pivot column's name for a text cell holding no characters (a formula's `""`), which is
/// not blank.
const EMPTY_TEXT_NAME: &str = "(empty text)";

/// A pivot value's key: its type and value, as a group's key part is.
pub(super) type PivotKey = (&'static str, Part);

/// One value of the pivot column: its key, and the value a cell of it shows (its type the
/// key's).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PivotValue {
    pub(super) key: PivotKey,
    pub(super) v: Value,
}

impl PivotValue {
    /// The value's type.
    pub(super) fn t(&self) -> &'static str {
        self.key.0
    }

    /// Its column's name before any clash is resolved (0.1's `_label`).
    pub(super) fn label(&self) -> String {
        let v = &self.v;
        match self.t() {
            "blank" => BLANK_NAME.to_owned(),
            "text" if v.as_str() == Some("") => EMPTY_TEXT_NAME.to_owned(),
            "bool" => if v.as_bool().unwrap_or(false) { "true" } else { "false" }.to_owned(),
            "number" | "percent" => number_text(v.as_f64().unwrap_or(0.0)),
            _ => v.as_str().map_or_else(|| v.to_string(), str::to_owned),
        }
    }
}

/// A derive's pivot, checked.
#[derive(Debug, Clone)]
pub(super) struct Pivot {
    /// The pivot column, as the table spells it, and its offset.
    pub(super) column: String,
    pub(super) offset: usize,
    raw: Option<Vec<String>>,
    /// `pivot_values` read as keys of the column's type, in order, once its type is known.
    pub(super) listed: Option<Vec<PivotValue>>,
}

/// One output column of a pivoted measure: its name, the measure, the pivot value.
#[derive(Debug, Clone)]
pub(super) struct PivotColumn<'p> {
    pub(super) name: String,
    pub(super) measure: &'p Measure,
    pub(super) value: &'p PivotValue,
}

impl Pivot {
    /// `pivot` and `pivot_values` checked against `columns` (0.1's pivot part of
    /// `_Plan.__init__` and `_pivot_values`); `group` and `bins`: what is grouped already.
    ///
    /// # Errors
    /// `pivot_values` without `pivot`, or listing too few or too many values; a column there
    /// is not, or grouped already.
    pub(super) fn new(
        columns: &dyn Columns,
        (pivot, values): (Option<&str>, Option<&[String]>),
        group: &[(String, usize)],
        bins: Option<&Bins>,
    ) -> Result<Option<Pivot>, Stop> {
        let Some(pivot) = pivot else {
            if values.is_some() {
                return Err(DeriveError::new(
                    "bad_pivot",
                    "pivot_values lists the values of pivot's column: give pivot too",
                    "pivot_values",
                )
                .into());
            }
            return Ok(None);
        };
        let offset = columns.index(pivot)?;
        let column = columns.names().get(offset).cloned().unwrap_or_default();
        if group.iter().any(|(g, _)| *g == column) || bins.is_some_and(|b| b.column == column) {
            return Err(DeriveError::new(
                "bad_pivot",
                format!("{column} is grouped already; a pivot column is another"),
                "pivot",
            )
            .into());
        }
        if let Some(values) = values {
            if !(1..=MAX_PIVOT_VALUES).contains(&values.len()) {
                return Err(DeriveError::new(
                    "bad_pivot",
                    format!("pivot_values lists 1 to {MAX_PIVOT_VALUES} values"),
                    "pivot_values",
                )
                .into());
            }
        }
        Ok(Some(Pivot {
            column,
            offset,
            raw: values.map(<[String]>::to_vec),
            listed: None,
        }))
    }

    /// The values of `pivot_values` written in quotes, those left out whose text is listed
    /// without them too.
    pub(super) fn quoted(&self) -> Vec<Quoted> {
        let raw = self.raw.as_deref().unwrap_or_default();
        let given = Given {
            name: self.column.clone(),
            offset: self.offset,
            op: "eq",
            value: Some(&Value::Null),
            values: None,
            loose: false,
        };
        let Ok(test) = test_of(&given) else {
            return Vec::new();
        };
        let mut out: Vec<Quoted> = Vec::new();
        for (i, text) in raw.iter().enumerate() {
            if let Some(inner) = unquoted(text) {
                if !raw.iter().any(|r| r == inner) && !out.iter().any(|q| q.inner == inner) {
                    let at = (None, format!("/pivot_values/{i}"));
                    out.push(Quoted::new(at, &test, text.clone(), inner.to_owned()));
                }
            }
        }
        out
    }

    /// Reads each of `quoted` without its quotes.
    pub(super) fn read(&mut self, quoted: &[Quoted]) {
        for q in quoted {
            for text in self.raw.iter_mut().flatten().filter(|r| **r == q.text) {
                text.clone_from(&q.inner);
            }
        }
    }

    /// `pivot_values` read as keys of the column's type `t` (0.1's `_listed`), each with the
    /// value a cell of it shows: as a filter's value is read, so `"5"` is the number 5 in a
    /// number column and the text `"5"` in a text column; `""` the blank cells, in a column of
    /// any type.
    ///
    /// # Errors
    /// A value not of the column's type (`wrong_type`), or listed twice as the column reads
    /// them (`bad_pivot`); each named by its place, never by itself.
    pub(super) fn check(&mut self, t: &'static str, date1904: bool) -> Result<(), DeriveError> {
        let Some(raw) = &self.raw else { return Ok(()) };
        let mut listed: Vec<PivotValue> = Vec::with_capacity(raw.len());
        for (index, item) in raw.iter().enumerate() {
            let value = if item.is_empty() {
                PivotValue {
                    key: ("blank", Part::Blank),
                    v: Value::Null,
                }
            } else {
                let (part, v) = match operand(&Value::from(item.as_str()), t, date1904) {
                    Some(Key::Number(x)) => (Part::Number(number_bits(x)), whole(x)),
                    Some(Key::Moment(m)) => (
                        Part::Moment(Some(m)),
                        Value::from(edge_text(&Used::Moment(m), t, date1904)),
                    ),
                    Some(Key::Bool(b)) => (Part::Bool(b), Value::Bool(b)),
                    Some(Key::Text(s)) => (value_part(t, &Value::from(s.as_str())), Value::from(s)),
                    Some(Key::List(_)) | None => {
                        return Err(DeriveError::new(
                            "wrong_type",
                            format!(
                                "pivot_values[{index}] is not {}: {} is a {t} column, and each of pivot_values is a value of its type, as filters are written (\"\": the blank cells)",
                                a(t),
                                self.column
                            ),
                            "pivot_values",
                        )
                        .column(&self.column, Some(t)));
                    }
                };
                PivotValue { key: (t, part), v }
            };
            if let Some(place) = listed.iter().position(|p| p.key == value.key) {
                return Err(DeriveError::new(
                    "bad_pivot",
                    format!(
                        "pivot_values[{index}] repeats pivot_values[{place}] (as its {t} column reads them): list each value once"
                    ),
                    "pivot_values",
                )
                .column(&self.column, None));
            }
            listed.push(value);
        }
        self.listed = Some(listed);
        Ok(())
    }

    /// The output columns of `measures` over the pivot's values `values` (the listed ones, or
    /// those met), after the key columns `keys` (0.1's pivot part of `_finish`): per value,
    /// per measure, named by the value (`North`; `North sales` with more measures); a name
    /// taken gets the value's type (`1 (text)`), then a number (`1 (text 2)`); the blank
    /// cells' columns keep `(blank)`, a value named so by its text being the one that gets its
    /// type.
    pub(super) fn columns<'p>(
        values: &'p [PivotValue],
        measures: &'p [Measure],
        keys: &[String],
    ) -> Vec<PivotColumn<'p>> {
        let more = measures.len() > 1;
        let mut taken: HashSet<String> = keys.iter().map(|k| fold(k)).collect();
        let blank: HashSet<String> = if values.iter().any(|v| v.key == ("blank", Part::Blank)) {
            measures
                .iter()
                .map(|m| {
                    fold(&if more {
                        format!("{BLANK_NAME} {}", m.name)
                    } else {
                        BLANK_NAME.to_owned()
                    })
                })
                .collect()
        } else {
            HashSet::new()
        };
        let mut out = Vec::with_capacity(values.len() * measures.len());
        for value in values {
            let t = value.t();
            for measure in measures {
                let mut base = value.label();
                if more {
                    base = format!("{base} {}", measure.name);
                }
                let mut name = base.clone();
                if taken.contains(&fold(&name)) || (t != "blank" && blank.contains(&fold(&name))) {
                    name = format!("{base} ({t})");
                }
                let mut n = 2;
                while taken.contains(&fold(&name)) {
                    name = format!("{base} ({t} {n})");
                    n += 1;
                }
                taken.insert(fold(&name));
                out.push(PivotColumn { name, measure, value });
            }
        }
        out
    }
}

/// A listed number as a cell of it shows: whole below 2^53 as an integer (0.1's `int(key)`).
fn whole(x: f64) -> Value {
    const LIMIT: f64 = 9_007_199_254_740_992.0;
    if x.fract() == 0.0 && x.abs() < LIMIT {
        #[allow(clippy::cast_possible_truncation)] // whole and below 2^53
        let n = x as i64;
        Value::from(n)
    } else {
        Value::from(x)
    }
}

/// A type as a noun (0.1's `_a`): `text`, `a number`, `an error`.
fn a(t: &str) -> String {
    if t == "text" {
        t.to_owned()
    } else if t.starts_with(['a', 'e', 'i', 'o', 'u']) {
        format!("an {t}")
    } else {
        format!("a {t}")
    }
}
