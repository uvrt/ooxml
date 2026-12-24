//! Owns: an application's paged bulk read of a document's rows (round 69, PR3): what one page
//! holds ([`RowsPage`]: its rows as typed values, [`RowValue`], or as the cells a read tool
//! gives, [`PageRows`]), what is asked for ([`RowsAsk`], [`RowsForm`]), and the reader that
//! hands the pages out one at a time, every page of one version ([`RowsReader`]).
//!
//! Must not: know a format, or read a document: a format's reader fills the pages.

use crate::ToolError;
use ooxml_base::{Cancel, LocalMoment};
use serde_json::{Map, Value};
use std::sync::Arc;

/// What a page's rows are given as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowsForm {
    /// Each cell's value, typed ([`RowValue`]).
    Values,
    /// Each cell as the format's read tool gives it (its JSON object), and the page's data
    /// around the rows as the tool gives it.
    Cells,
}

/// What an application asks a bulk read for.
#[derive(Clone)]
pub struct RowsAsk {
    /// The read tool's arguments, admitted (the target, and what else the tool reads).
    pub arguments: Map<String, Value>,
    /// The form of the rows.
    pub form: RowsForm,
    /// The most rows a page holds (at least 1).
    pub page_rows: usize,
    /// The host's limits on a reply (what a tool's page head is sized by).
    pub limits: crate::Limits,
    /// The name the call gives the document.
    pub doc: String,
    /// The document's own name, as it was opened.
    pub file: String,
    /// The session's cancellation, which ends the read of a page.
    pub cancel: Arc<dyn Cancel>,
    /// The moment the read began, for every page of it ([`ooxml_base::LocalMoment`]); `None`:
    /// the application gave no time zone.
    pub now: Option<LocalMoment>,
}

/// One cell's value, typed.
#[derive(Debug, Clone, PartialEq)]
pub enum RowValue {
    /// No value (a blank cell, or one withheld from the model).
    Blank,
    /// A boolean.
    Bool(bool),
    /// A whole number.
    Int(i64),
    /// Any other number.
    Float(f64),
    /// Text.
    Text(String),
    /// An error's code (`#DIV/0!`).
    Error(String),
    /// A date.
    Date(Day),
    /// A date and a time of day.
    DateTime(Day, Clock),
    /// A time of day.
    Time(Clock),
    /// An elapsed time, in milliseconds.
    Duration(i64),
    /// A list of texts (a declared column's rule split the value).
    List(Vec<String>),
}

/// A calendar day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    /// The year, 1 to 9999.
    pub year: i32,
    /// The month, 1 to 12.
    pub month: u8,
    /// The day of the month.
    pub day: u8,
}

/// A time of day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    /// The hour, 0 to 23.
    pub hour: u8,
    /// The minute.
    pub minute: u8,
    /// The second.
    pub second: u8,
    /// The millisecond.
    pub milli: u16,
}

/// A page's rows.
#[derive(Debug, Clone)]
pub enum PageRows {
    /// Typed values, a row each.
    Values(Vec<Vec<RowValue>>),
    /// The cells as the read tool gives them, a row each.
    Cells(Vec<Vec<Value>>),
}

impl PageRows {
    /// How many rows.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            PageRows::Values(rows) => rows.len(),
            PageRows::Cells(rows) => rows.len(),
        }
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// How many of a page's cells something was true of, and the first of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counted {
    /// How many.
    pub count: usize,
    /// The first addresses (at most [`Counted::FIRST`]).
    pub first: Vec<String>,
}

impl Counted {
    /// The most addresses kept.
    pub const FIRST: usize = 3;

    /// One more, at `address`.
    pub fn add(&mut self, address: &str) {
        self.count += 1;
        if self.first.len() < Self::FIRST {
            self.first.push(address.to_owned());
        }
    }

    /// `other`'s added after these.
    pub fn extend(&mut self, other: &Counted) {
        self.count += other.count;
        for address in &other.first {
            if self.first.len() < Self::FIRST {
                self.first.push(address.clone());
            }
        }
    }

    /// `{"count", "first"}`.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("count".into(), Value::from(self.count));
        out.insert(
            "first".into(),
            self.first.iter().map(|a| Value::from(a.as_str())).collect(),
        );
        Value::Object(out)
    }
}

/// One page of a bulk read.
#[derive(Debug, Clone)]
pub struct RowsPage {
    /// Its first row's position in the target, from 1.
    pub first_row: usize,
    /// The target's columns: a table's names, else a sheet's column letters.
    pub columns: Vec<String>,
    /// The rows.
    pub rows: PageRows,
    /// Each row's formulas' texts, each cell's (`None`: no formula, or its text withheld);
    /// `None` unless asked for.
    pub formulas: Option<Vec<Vec<Option<String>>>>,
    /// The version every page of the read reads.
    pub version: u64,
    /// What the read says of how it took its arguments, and of the cells it read.
    pub warnings: Vec<String>,
    /// The cells withheld from the model: given blank ([`RowsForm::Values`]).
    pub withheld: Counted,
    /// The formulas whose text reaches a cell withheld from the model: their text not given.
    pub formula_withheld: Counted,
    /// The cells whose value a declared column's rule changed.
    pub cleaned: Counted,
    /// Of those, the ones holding a declared extract's label but no value.
    pub unmatched: Counted,
    /// The formula cells given a calculated value, no saved one being one Excel would keep.
    pub calculated: Counted,
    /// Why others that have none either are not calculated, an entry for each reason and name as
    /// the read tool gives it (`{"reason", "name", "at", "count", "old_values"}`): such a cell is
    /// given its old saved value, or blank.
    pub not_calculated: Vec<Value>,
    /// The cells not calculated that no entry counts.
    pub more_not_calculated: usize,
    /// [`RowsForm::Cells`]: the page's data as the read tool gives it, without its rows
    /// (its target, sheet, range, columns...; the first page's in full).
    pub data: Option<Map<String, Value>>,
    /// The read tool's cursor for the next page's first row; `None` on the last page.
    pub next_cursor: Option<String>,
}

/// The pages of one bulk read, every one of the same version, handed out one at a time.
pub trait RowsReader: Send {
    /// The next page; `None` after the last.
    ///
    /// # Errors
    /// The read tool's refusal of the page.
    fn next_page(&mut self) -> Option<Result<RowsPage, ToolError>>;

    /// The version every page reads.
    fn version(&self) -> u64;

    /// `stop` ends the read of a page too, beside the session's own cancellation.
    fn stopped_by(&mut self, stop: Arc<dyn Cancel>);
}
