//! Owns: a dataset read as a table (xlsx-agent 0.1.43's `dataset.py`, `DatasetTable`): its
//! values typed as a cell's are ([`DatasetValue`]: a column's type label first, a Python
//! date, time or datetime as ISO text, ISO text in an unlabelled column flagged
//! `date_as_text`), each with its `d:` address by position (`d:by_region/#2/total`) and,
//! when asked for, the first of its sources; what a `d:` address names in it
//! ([`DatasetTable::select`], [`DatasetSelection`]: the whole, a column, a row by position or
//! key, a row range, a key set, one value); and the column a row by key is looked up in
//! ([`DatasetTable::key_index`]: the dataset's own key column, else the one `key` names,
//! else refused `no_key_column` with the columns that could be the key).
//!
//! What a derive keeps beside its dataset and the table reads ([`DerivedDetail`]): whether
//! its labels are a derive's (the type most values had), dates from 1904, how its text is
//! read as numbers, the lists a join
//! put in a cell, the values a fill gave and the values before rounding.
//!
//! Must not: keep datasets, read a workbook, or say whether a dataset is stale (the
//! session's store does).

#[cfg(test)]
mod tests;

use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use ooxml_sheets::address::{nearest, Column, DatasetAddress, Kind, Row, Selection};
use ooxml_sheets::cells::{looks_like_date, ReadSettings};
use ooxml_sheets::source::{cut_sources, merge_sources, shape, KeyIndex, NamesRows, NearKey, SourceError};
use ooxml_tools::datasets::Dataset;
use ooxml_tools::sources::{Cell, Clock, Day};
use serde_json::{Map, Value};
use std::collections::HashMap;

/// The type labels a dataset value takes from its column.
const TYPES: [&str; 10] = [
    "number", "percent", "date", "time", "datetime", "text", "bool", "error", "blank", "list",
];

const MS_PER_DAY: u64 = 86_400_000;

/// What a derive keeps beside its dataset (its `detail`) that a read of it uses.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct DerivedDetail {
    /// Whether the dataset's dates count from 1904.
    pub(crate) date1904: bool,
    /// How its text reads as numbers: the settings of the workbook it came from (`None`: not
    /// known, or it came from workbooks read differently).
    pub(crate) settings: Option<ReadSettings>,
    /// The lists a join put in a cell, by row (from 1) and column (from 0): read as a list,
    /// though the dataset holds their items one per line.
    pub(crate) lists: HashMap<(usize, usize), Vec<Cell>>,
    /// The values a fill gave, by row (from 1) and column (from 0): the column each came from.
    pub(crate) filled_from: HashMap<(usize, usize), String>,
    /// The values as computed, before rounding, by row (from 0) and column: what a derive
    /// from the dataset measures, so a value is rounded once, at the end (none: its rows).
    pub(crate) unrounded: Vec<Vec<Cell>>,
}

/// One value of a dataset, typed as a cell's would be, with its `d:` address.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DatasetValue {
    /// Its address, `d:by_region/#2/total`.
    pub(crate) a: String,
    /// Its value, as a read gives it.
    pub(crate) v: Value,
    /// Its type.
    pub(crate) t: &'static str,
    /// Text that reads as a date, in a column not labelled one.
    pub(crate) issue: Option<&'static str>,
    /// Its row, from 1.
    pub(crate) row: usize,
    /// The first of its sources, when asked for, and how many more units there are.
    pub(crate) sources: Option<(Vec<String>, usize)>,
    /// The column a fill gave it from.
    pub(crate) filled: Option<String>,
}

impl DatasetValue {
    /// As a result gives it (0.1's `DatasetValue.as_dict`): `a`, `v`, `t`, its sources and
    /// how many more, and the column a fill gave it from.
    pub(crate) fn json(&self) -> Map<String, Value> {
        let mut out = Map::new();
        out.insert("a".into(), Value::from(self.a.as_str()));
        out.insert("v".into(), self.v.clone());
        out.insert("t".into(), Value::from(self.t));
        if let Some((sources, more)) = &self.sources {
            out.insert(
                "sources".into(),
                sources.iter().map(|s| Value::from(s.as_str())).collect(),
            );
            if *more > 0 {
                out.insert("more".into(), Value::from(*more));
            }
        }
        if let Some(filled) = &self.filled {
            out.insert("filled".into(), Value::from(filled.as_str()));
        }
        out
    }
}

/// What a `d:` address names in a dataset: its text as given back, its kind, its rows
/// (positions from 1: `first` to `last`, or a key set's `positions` in its keys' order) and
/// its columns (`offsets`, from 0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatasetSelection {
    pub(crate) text: String,
    pub(crate) kind: Kind,
    pub(crate) first: usize,
    pub(crate) last: usize,
    pub(crate) offsets: Vec<usize>,
    pub(crate) positions: Option<Vec<usize>>,
    /// The keys no row has as the address gives them, each read as the one near it.
    pub(crate) near: Vec<NearKey>,
}

impl DatasetSelection {
    /// The rows named, in order.
    pub(crate) fn order(&self) -> Vec<usize> {
        match &self.positions {
            Some(positions) => positions.clone(),
            None => (self.first..=self.last).filter(|p| *p >= 1).collect(),
        }
    }

    /// How many rows are named.
    pub(crate) fn rows(&self) -> usize {
        match &self.positions {
            Some(positions) => positions.len(),
            None => (self.last + 1).saturating_sub(self.first),
        }
    }
}

/// A dataset as a table: what a read pages through and a query passes over.
pub(crate) struct DatasetTable<'d> {
    /// Its id, without `d:`.
    pub(crate) id: String,
    /// The dataset.
    pub(crate) dataset: &'d Dataset,
    labels: Vec<Option<&'static str>>,
    detail: Option<&'d DerivedDetail>,
}

impl NamesRows for DatasetTable<'_> {
    fn whole_text(&self) -> String {
        self.address(None, None)
    }

    fn row_text(&self, row: Row) -> String {
        self.address(Some(row), None)
    }
}

impl<'d> DatasetTable<'d> {
    /// `dataset` kept as `d:<id>` (`id` with or without `d:`).
    pub(crate) fn new(id: &str, dataset: &'d Dataset) -> DatasetTable<'d> {
        let id = id.strip_prefix("d:").unwrap_or(id).to_owned();
        let labels = (0..dataset.columns().len())
            .map(|o| {
                let label = dataset.types().and_then(|t| t.get(o)).and_then(Option::as_deref);
                label.and_then(|l| TYPES.iter().copied().find(|t| *t == l))
            })
            .collect();
        let detail = dataset.detail().and_then(|d| d.downcast_ref::<DerivedDetail>());
        DatasetTable {
            id,
            dataset,
            labels,
            detail,
        }
    }

    /// Its rows.
    pub(crate) fn rows(&self) -> usize {
        self.dataset.rows().len()
    }

    /// Its columns.
    pub(crate) fn columns(&self) -> &'d [String] {
        self.dataset.columns()
    }

    /// Whether its dates count from 1904.
    pub(crate) fn date1904(&self) -> bool {
        self.detail.is_some_and(|d| d.date1904)
    }

    /// How its text reads as numbers, where that is known ([`DerivedDetail::settings`]).
    pub(crate) fn settings(&self) -> Option<&'d ReadSettings> {
        self.detail.and_then(|d| d.settings.as_ref())
    }

    /// The dataset's address with `row` and `column` selected, as text.
    pub(crate) fn address(&self, row: Option<Row>, column: Option<Column>) -> String {
        Selection::new(row, column)
            .and_then(|s| DatasetAddress::new(&self.id, s))
            .map_or_else(|_| format!("d:{}", self.id), |a| a.to_string())
    }

    /// The position (from 0) of the column called `name`, matched case aside.
    ///
    /// # Errors
    /// `not_found` (a column) with the nearest names.
    pub(crate) fn column_index(&self, name: &str) -> Result<usize, SourceError> {
        let folded = casefold(name);
        if let Some(index) = self.columns().iter().position(|c| casefold(c) == folded) {
            return Ok(index);
        }
        let listed: Vec<String> = self.columns().iter().map(|c| repr_str(c)).collect();
        let columns: Vec<&str> = self.columns().iter().map(String::as_str).collect();
        Err(SourceError::not_found(
            "column",
            format!(
                "{} has no column {}; its columns are [{}]",
                self.whole_text(),
                repr_str(name),
                listed.join(", ")
            ),
            nearest(name, &columns),
        ))
    }

    /// The value at row `position` (from 1) and column `offset` (from 0), typed, with its
    /// first `sources` units when given.
    pub(crate) fn value(&self, position: usize, offset: usize, sources: Option<usize>) -> DatasetValue {
        self.value_as(position, offset, sources, self.dataset.rows())
    }

    /// The value at row `position` and column `offset` as a derive measures it (0.1's
    /// `value(measured=True)`): a derive's before rounding, so it is rounded once, at the end.
    pub(crate) fn measured(&self, position: usize, offset: usize) -> DatasetValue {
        let rows = match self.detail {
            Some(d) if d.unrounded.len() == self.rows() => d.unrounded.as_slice(),
            _ => self.dataset.rows(),
        };
        self.value_as(position, offset, None, rows)
    }

    /// Whether its type labels are a derive's (the type most of a column's values had), not
    /// a caller's.
    pub(crate) fn derived(&self) -> bool {
        self.detail.is_some()
    }

    /// The cells behind the values of column `offset` in the rows `positions` (0.1's
    /// `sources_of`): every source of each, merged as a derive writes them, each once.
    pub(crate) fn sources_of(&self, offset: usize, positions: impl Iterator<Item = usize>) -> Vec<String> {
        let Some(held) = self.dataset.sources() else {
            return Vec::new();
        };
        let all: Vec<String> = positions
            .filter_map(|p| held.get(p.wrapping_sub(1)).and_then(|r| r.get(offset)))
            .flatten()
            .cloned()
            .collect();
        merge_sources(all)
    }

    fn value_as(&self, position: usize, offset: usize, sources: Option<usize>, rows: &[Vec<Cell>]) -> DatasetValue {
        let label = self.labels.get(offset).copied().flatten();
        let derived = self.detail.is_some();
        let list = self.detail.and_then(|d| d.lists.get(&(position, offset)));
        let (v, t, issue) = match list {
            Some(items) => (items.iter().map(|c| typed(c, None, false).0).collect(), "list", None),
            None => {
                let held = rows
                    .get(position.wrapping_sub(1))
                    .and_then(|r| r.get(offset))
                    .unwrap_or(&Cell::Blank);
                typed(held, label, derived)
            }
        };
        let name = self.columns().get(offset).cloned().unwrap_or_default();
        let a = self.address(
            u32::try_from(position).ok().map(Row::Position),
            Some(Column::Name(name)),
        );
        DatasetValue {
            a,
            v,
            t,
            issue,
            row: position,
            sources: sources.map(|shown| cut_sources(&self.cell_sources(position, offset), shown)),
            filled: self
                .detail
                .and_then(|d| d.filled_from.get(&(position, offset)).cloned()),
        }
    }

    /// The sources the dataset holds for one value, as given (none: empty).
    pub(crate) fn cell_sources(&self, position: usize, offset: usize) -> Vec<String> {
        self.dataset
            .sources()
            .and_then(|s| s.get(position.wrapping_sub(1)))
            .and_then(|r| r.get(offset))
            .cloned()
            .unwrap_or_default()
    }

    /// What `address` names here (0.1's `DatasetTable.select`); `key`: the column holding
    /// the keys, where it is not the dataset's own key column.
    ///
    /// # Errors
    /// `not_found` for an unknown column or key; `position_out_of_range` for a row past the
    /// last; `no_key_column` or `duplicate_key` for a row by key.
    pub(crate) fn select(&self, address: &DatasetAddress, key: Option<&str>) -> Result<DatasetSelection, SourceError> {
        let selection = address.selection();
        let named = match selection.column() {
            Some(Column::Name(name)) => Some(self.column_index(name)?),
            _ => None,
        };
        let offsets: Vec<usize> = match named {
            Some(offset) => vec![offset],
            None => (0..self.columns().len()).collect(),
        };
        let column = named
            .and_then(|o| self.columns().get(o).cloned())
            .map(Column::Name)
            .or_else(|| selection.column().filter(|c| **c == Column::Every).cloned());
        let kind = address.kind();
        let made = |row: Option<Row>, first: usize, last: usize, positions: Option<Vec<usize>>| DatasetSelection {
            text: self.address(row, column.clone()),
            kind,
            first,
            last,
            offsets: offsets.clone(),
            positions,
            near: Vec::new(),
        };
        let rows = self.rows();
        match selection.row() {
            Some(Row::Keys(keys)) => {
                let found = self.key_index(key)?.rows(self, keys, true)?;
                let positions = found.positions;
                let (first, last) = (
                    positions.iter().copied().min().unwrap_or(0),
                    positions.iter().copied().max().unwrap_or(0),
                );
                Ok(DatasetSelection {
                    near: found.near,
                    ..made(Some(Row::Keys(found.keys)), first, last, Some(positions))
                })
            }
            Some(Row::Range { first, last }) => {
                let first = usize::try_from(*first).unwrap_or(usize::MAX);
                let end = last.map_or(rows, |l| usize::try_from(l).unwrap_or(usize::MAX));
                if first.max(end) > rows || rows == 0 {
                    return Err(self.past_the_end(first, end));
                }
                Ok(made(selection.row().cloned(), first, end, None))
            }
            None | Some(Row::Every) => Ok(made(selection.row().cloned(), 1, rows, None)),
            Some(Row::Position(position)) => {
                let position = usize::try_from(*position).unwrap_or(usize::MAX);
                if position > rows {
                    return Err(SourceError::region(
                        "position_out_of_range",
                        format!("{} has {rows} rows", self.whole_text()),
                        Vec::new(),
                    ));
                }
                Ok(made(Some(Row::Position(as_row(position))), position, position, None))
            }
            Some(Row::Key(wanted)) => {
                let found = self.key_index(key)?.rows(self, std::slice::from_ref(wanted), false)?;
                let position = found.positions.first().copied().unwrap_or(0);
                Ok(DatasetSelection {
                    near: found.near,
                    ..made(Some(Row::Position(as_row(position))), position, position, None)
                })
            }
        }
    }

    /// A row range past the last row: refused, the rows there are offered.
    fn past_the_end(&self, first: usize, end: usize) -> SourceError {
        let rows = self.rows();
        let start = first.min(rows);
        let options = if rows == 0 {
            Vec::new()
        } else if start == rows {
            vec![self.row_text(Row::Position(as_row(start)))]
        } else {
            vec![self.row_text(Row::Range {
                first: as_row(start),
                last: Some(as_row(rows)),
            })]
        };
        SourceError::region(
            "position_out_of_range",
            format!(
                "{} has {rows} rows; there is no row #{} (nothing is cut)",
                self.whole_text(),
                first.max(end)
            ),
            options,
        )
    }

    /// The columns whose values could name the rows, each alone: every value a key, no two
    /// the same.
    pub(crate) fn key_columns(&self) -> Vec<String> {
        let rows = self.rows();
        let mut found = Vec::new();
        for (offset, name) in self.columns().iter().enumerate() {
            let mut seen = std::collections::HashSet::new();
            let every = (1..=rows).all(|p| key_text(&self.value(p, offset, None)).is_some_and(|k| seen.insert(k)));
            if every && rows > 0 {
                found.push(name.clone());
            }
        }
        found
    }

    /// The keys a row by key or a key set is looked up in: those of column `key` when given,
    /// else of the dataset's key column (its first, when its rows are named by one column).
    ///
    /// # Errors
    /// `not_found` for a `key` naming no column; `no_key_column`, with the columns that
    /// could be the key, without either.
    pub(crate) fn key_index(&self, key: Option<&str>) -> Result<KeyIndex, SourceError> {
        let offset = match key {
            Some(key) => self.column_index(key)?,
            None if self.dataset.keys() == 1 => 0,
            None => return Err(self.no_key_column()),
        };
        let column = self.columns().get(offset).cloned().unwrap_or_default();
        let keys = (1..=self.rows())
            .map(|p| key_text(&self.value(p, offset, None)))
            .collect();
        Ok(KeyIndex::new(column, keys))
    }

    fn no_key_column(&self) -> SourceError {
        let candidates = self.key_columns();
        let keys = self.dataset.keys();
        let why = if keys == 0 {
            "no key column".to_owned()
        } else {
            format!("its rows named by {keys} columns together, not one")
        };
        let could = match candidates.first() {
            Some(first) => format!(
                "; name the column holding the keys with key where the tool takes it (key: \"{first}\"; valid_options: the columns that can be)"
            ),
            None => "; no column holds a key in every row, each once".to_owned(),
        };
        SourceError::region(
            "no_key_column",
            format!(
                "{} has {why}{could}; or name its rows by position{}",
                self.whole_text(),
                shape(self, self.rows())
            ),
            candidates,
        )
    }
}

/// A position as a row of an address.
fn as_row(position: usize) -> u32 {
    u32::try_from(position).unwrap_or(u32::MAX)
}

/// A value as a key: its text, exactly, or a whole number's digits; `None` for anything else.
pub(crate) fn key_text(value: &DatasetValue) -> Option<String> {
    key_text_of(value.t, &value.v)
}

/// A value of type `t` as a key (0.1's `key_text`): text, exactly (not empty), or a whole
/// number's digits (`42` for 42 and 42.0, `0` for -0.0); `None` for anything else.
pub(crate) fn key_text_of(t: &str, v: &Value) -> Option<String> {
    match (t, v) {
        ("text", Value::String(text)) if !text.is_empty() => Some(text.clone()),
        ("number", Value::Number(n)) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => Some(i.to_string()),
            (None, Some(u), _) => Some(u.to_string()),
            (None, None, Some(f)) if f.is_finite() && f.fract() == 0.0 => Some(format!("{:.0}", f + 0.0)),
            _ => None,
        },
        _ => None,
    }
}

/// A dataset value as a cell's would be read: its value, type and issue (0.1's `_typed`).
fn typed(cell: &Cell, label: Option<&'static str>, derived: bool) -> (Value, &'static str, Option<&'static str>) {
    match cell {
        Cell::Date(day) => (Value::from(day_text(*day)), "date", None),
        Cell::DateTime(day, clock) => {
            let ms = clock_ms(*clock);
            let (day, ms) = if ms >= MS_PER_DAY {
                (next_day(*day), ms - MS_PER_DAY)
            } else {
                (*day, ms)
            };
            (
                Value::from(format!("{}T{}", day_text(day), clock_text(ms))),
                "datetime",
                None,
            )
        }
        Cell::Time(clock) => (
            Value::from(clock_text(clock_ms(*clock).min(MS_PER_DAY - 1))),
            "time",
            None,
        ),
        Cell::Blank => (Value::Null, "blank", None),
        Cell::Bool(b) => (Value::Bool(*b), "bool", None),
        Cell::Int(digits) => (
            serde_json::from_str(digits).unwrap_or_else(|_| Value::from(digits.as_str())),
            number_type(label),
            None,
        ),
        Cell::Float(f) => (Value::from(*f), number_type(label), None),
        Cell::Text(text) => {
            let t = label
                .filter(|l| matches!(*l, "date" | "time" | "datetime" | "text" | "error"))
                .unwrap_or("text");
            let flagged = t == "text"
                && (label.is_none() || derived && label == Some("text"))
                && looks_like_date(text, &ReadSettings::default());
            (Value::from(text.as_str()), t, flagged.then_some("date_as_text"))
        }
        Cell::Other(kind) => (Value::from(kind.as_str()), "text", None),
    }
}

fn number_type(label: Option<&'static str>) -> &'static str {
    match label {
        Some(l @ ("number" | "percent")) => l,
        _ => "number",
    }
}

fn day_text(day: Day) -> String {
    format!("{:04}-{:02}-{:02}", day.year, day.month, day.day)
}

/// The day after `day`.
fn next_day(day: Day) -> Day {
    Day::new(day.year, day.month, day.day + 1)
        .or_else(|| Day::new(day.year, day.month + 1, 1))
        .or_else(|| Day::new(day.year + 1, 1, 1))
        .unwrap_or(day)
}

/// A time of day in milliseconds, its microseconds rounded as Python rounds them.
fn clock_ms(clock: Clock) -> u64 {
    let whole = (u64::from(clock.hour) * 60 + u64::from(clock.minute)) * 60 + u64::from(clock.second);
    let milli = (f64::from(clock.micro) / 1000.0).round_ties_even();
    // (a microsecond count rounds to at most 1000 milliseconds)
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let milli = milli as u64;
    whole * 1000 + milli
}

/// Milliseconds of a day as 0.1 writes a clock: `HH:MM:SS`, `.mmm` when there are any.
fn clock_text(ms: u64) -> String {
    let (seconds, milli) = (ms / 1000, ms % 1000);
    let (hours, rest) = (seconds / 3600, seconds % 3600);
    let text = format!("{hours:02}:{:02}:{:02}", rest / 60, rest % 60);
    if milli > 0 {
        format!("{text}.{milli:03}")
    } else {
        text
    }
}
