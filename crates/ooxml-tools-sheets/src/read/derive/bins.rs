//! Owns: a derive's `bins` (xlsx-agent 0.1.43's `derive._Bins`, `_Plan._bins`, the bins part
//! of `check_types`, `_edge_text` and `_serial`): ranges of a number, percent, date, time or
//! datetime column, each holding its lower edge and not its upper one (`[0, 10)`), the last
//! both (`[10, 50]`); edges written as filter values are, strictly increasing; each bin shown
//! as its interval, numbers written as Excel writes them (`3`, not `3.0`; else the shortest
//! decimal), moments as ISO 8601.
//!
//! Must not: read a cell: the passes hand each cell's used value in.

use super::super::query::filter::{is_space, operand, Key};
use super::pass::Used;
use super::plan::{Columns, DeriveError, Stop};
use ooxml_sheets::book::FormatKind;
use ooxml_sheets::cells::serial_text;
use ooxml_sheets::exact::Ratio;
use serde_json::Value;
use std::cmp::Ordering;

/// The most edges `bins` takes.
const MAX_EDGES: usize = 1_001;
/// The types bins take.
const ORDERED: [&str; 5] = ["number", "percent", "date", "time", "datetime"];
const MS_PER_DAY: i64 = 86_400_000;

/// `bins` as the tool's call gives it: its column, edges and name.
pub(super) type BinsArgs<'a> = (&'a str, &'a [String], Option<&'a str>);

/// A derive's bins, checked.
#[derive(Debug, Clone)]
pub(super) struct Bins {
    /// The column binned, as the table spells it, and its offset.
    pub(super) column: String,
    pub(super) offset: usize,
    /// The bins' output column.
    pub(super) name: String,
    raw: Vec<String>,
    /// The edges as the column's values compare, once its type is known.
    edges: Vec<Used>,
    /// Each bin's interval, once its type is known.
    pub(super) labels: Vec<String>,
}

/// A number as Excel writes it (0.1's `number_text`): `3`, not `3.0`; else the shortest
/// decimal that reads back as it.
pub(super) fn number_text(x: f64) -> String {
    if x.fract() == 0.0 && x.abs() < 1e15 {
        format!("{:.0}", x + 0.0)
    } else {
        ooxml_base::pyfmt::repr_float(x)
    }
}

/// Two used values in order: moments by their keys, else as doubles.
fn order(a: &Used, b: &Used) -> Ordering {
    match (a, b) {
        (Used::Moment(x), Used::Moment(y)) => x.cmp(y),
        _ => a.float().partial_cmp(&b.float()).unwrap_or(Ordering::Equal),
    }
}

impl Bins {
    /// `given` checked against `columns` (0.1's `_Plan._bins`); `group`: the group columns.
    ///
    /// # Errors
    /// Too few or too many edges; a column there is not, or grouped already; an empty name.
    pub(super) fn new(columns: &dyn Columns, given: BinsArgs<'_>, group: &[(String, usize)]) -> Result<Bins, Stop> {
        let (column, edges, name) = given;
        if !(2..=MAX_EDGES).contains(&edges.len()) {
            return Err(DeriveError::new("bad_bins", format!("bins takes 2 to {MAX_EDGES} edges"), "bins").into());
        }
        let offset = columns.index(column)?;
        let column = columns.names().get(offset).cloned().unwrap_or_default();
        let name = name.map_or_else(|| column.clone(), str::to_owned);
        if name.trim_matches(is_space).is_empty() {
            return Err(DeriveError::new("bad_bins", "bins' as is a name for its column", "bins").into());
        }
        if group.iter().any(|(g, _)| *g == column) {
            return Err(DeriveError::new(
                "bad_bins",
                format!("{column} is grouped already; bins group by ranges of another column"),
                "bins",
            )
            .into());
        }
        Ok(Bins {
            column,
            offset,
            name,
            raw: edges.to_vec(),
            edges: Vec::new(),
            labels: Vec::new(),
        })
    }

    /// The edges read as values of the column's type `t`, and the bins' intervals (0.1's
    /// bins part of `check_types`).
    ///
    /// # Errors
    /// A column of a type bins do not take; an edge not of its type; edges not strictly
    /// increasing.
    pub(super) fn check(&mut self, t: &'static str, date1904: bool) -> Result<(), DeriveError> {
        if !ORDERED.contains(&t) {
            return Err(DeriveError::new(
                "wrong_type",
                format!(
                    "{} is a {t} column; bins take a number, percent, date, time or datetime column",
                    self.column
                ),
                "bins",
            )
            .column(&self.column, Some(t))
            .options(ORDERED));
        }
        let mut edges = Vec::with_capacity(self.raw.len());
        for raw in &self.raw {
            let edge = match operand(&Value::from(raw.as_str()), t, date1904) {
                Some(Key::Number(x)) => Used::Number(x),
                Some(Key::Moment(m)) => Used::Moment(m),
                _ => {
                    return Err(DeriveError::new(
                        "wrong_type",
                        format!(
                            "{} is a {t} column: each edge is a value of its type, as filters are written",
                            self.column
                        ),
                        "bins",
                    )
                    .column(&self.column, Some(t)));
                }
            };
            edges.push(edge);
        }
        if edges
            .windows(2)
            .any(|w| matches!(w, [a, b] if order(a, b) != Ordering::Less))
        {
            return Err(
                DeriveError::new("bad_bins", "bins' edges are to increase strictly", "bins").column(&self.column, None),
            );
        }
        let texts: Vec<String> = edges.iter().map(|e| edge_text(e, t, date1904)).collect();
        let mut labels: Vec<String> = texts
            .windows(2)
            .map(|w| match w {
                [low, high] => format!("[{low}, {high})"),
                _ => String::new(),
            })
            .collect();
        if let Some(last) = labels.last_mut() {
            last.pop();
            last.push(']');
        }
        self.edges = edges;
        self.labels = labels;
        Ok(())
    }

    /// The bin a used value lies in (from 0); `None` outside every bin.
    pub(super) fn index(&self, used: &Used) -> Option<usize> {
        let (first, last) = (self.edges.first()?, self.edges.last()?);
        if order(used, first) == Ordering::Less || order(used, last) == Ordering::Greater {
            return None;
        }
        let right = self.edges.partition_point(|e| order(e, used) != Ordering::Greater);
        Some(right.saturating_sub(1).min(self.edges.len().saturating_sub(2)))
    }
}

/// An edge as its bin's interval writes it (0.1's `_edge_text`).
pub(super) fn edge_text(edge: &Used, t: &str, date1904: bool) -> String {
    let serial = match edge {
        Used::Number(x) => return number_text(*x),
        #[allow(clippy::cast_precision_loss)] // a day's serial is well under 2^53
        Used::Moment(m) if t == "date" => *m as f64,
        Used::Moment(m) => Ratio::of(*m, MS_PER_DAY).map_or(f64::NAN, |r| r.to_f64()),
        Used::Value(v) => return v.to_string(),
    };
    let kind = match t {
        "date" => FormatKind::Date,
        "time" => FormatKind::Time,
        _ => FormatKind::DateTime,
    };
    serial_text(serial, kind, date1904, false).unwrap_or_else(|| match edge {
        Used::Moment(m) => m.to_string(),
        _ => String::new(),
    })
}
