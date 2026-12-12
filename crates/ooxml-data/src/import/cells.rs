//! JSON inside a delimited export's cells (as in Resource Graph exports), found in the first
//! pass without holding the column.
//!
//! For each column the scan keeps a guess: whether every cell so far that is not blank is
//! a JSON object or array (it starts with `{` or `[` after white space, and parses as one),
//! and, while it is, the schema those cells make alone: the tables and columns a JSON
//! export of them would have ([`super::tables`]), with each column's type. Only that is
//! kept, never the cells. The first cell that is anything else (text, a number, JSON that
//! does not parse, a JSON scalar) makes the column text, and its schema is freed; a column
//! with no cell but blanks stays text.
//!
//! A limit a column's JSON goes past while it is still a guess (or JSON the importer
//! refuses, such as a key that names a key column) is kept, with where, and its schema
//! freed: it is raised only if every later cell is JSON too, so the column ends expanded.
//!
//! At the scan's end each column still JSON is expanded ([`Tables::expand`]): the column
//! kept as text in its place, its dotted columns after it, its tables after the root's,
//! linked to the root's rows; its reading says so (`json_parsed`). A column a schema gives a
//! type (`as_type: text` among them) is never guessed: it is read as the schema says. The second
//! pass parses its cells again and writes their rows.
//!
//! Bounds: each cell is parsed at most once per pass, and not at all once its column is
//! text, so time is linear in the export's bytes. Memory is one cell's JSON value, plus,
//! per column still a guess, its schema: at most `max_columns` columns in `max_tables`
//! tables (a guess past either is freed), so at most the export's columns x `max_columns`
//! column states, each a name and a 2-byte type.

use super::schema::ColumnRead;
use super::tables::Tables;
use super::Scan;
use crate::{DataError, Limits, Location};
use serde_json::Value;

/// One column's guess.
enum Guess<'l> {
    /// No cell but blanks so far.
    Open,
    /// Every cell so far that is not blank is JSON: the tables they make, and their scan.
    Json(Box<(Tables, Scan<'l>)>),
    /// Every cell so far that is not blank is JSON, but they were refused: raised if the
    /// column ends as JSON.
    Refused(DataError),
    /// Text: a cell that is not blank is not a JSON object or array.
    Text,
}

/// Each column's guess, through the first pass.
pub(crate) struct Guesses<'l> {
    limits: &'l Limits,
    schema: &'l [ColumnRead],
    columns: Vec<Guess<'l>>,
}

impl<'l> Guesses<'l> {
    pub(crate) fn new(limits: &'l Limits, schema: &'l [ColumnRead]) -> Self {
        Self {
            limits,
            schema,
            columns: Vec::new(),
        }
    }

    /// The record `fields` at `at`, of the columns `names`.
    pub(crate) fn see(&mut self, names: &[String], at: &Location, fields: &[&str]) {
        if self.columns.len() < names.len() {
            self.columns.resize_with(names.len(), || Guess::Open);
        }
        for (k, (guess, field)) in self.columns.iter_mut().zip(fields).enumerate() {
            if matches!(guess, Guess::Open) && typed(self.schema, names.get(k)) {
                // A schema's type reads the column as it says: its JSON is not read.
                *guess = Guess::Text;
            }
            if matches!(guess, Guess::Text) || field.is_empty() {
                continue;
            }
            let Some(value) = json(field) else {
                *guess = Guess::Text;
                continue;
            };
            if matches!(guess, Guess::Open) {
                *guess = Guess::Json(Box::new((Tables::default(), Scan::new(self.limits, None, self.schema))));
            }
            let Guess::Json(spec) = guess else { continue };
            let (tables, scan) = &mut **spec;
            let name = names.get(k).map_or("", String::as_str);
            if let Err(err) = tables.json_cell(name, &value, at, self.limits, scan) {
                *guess = Guess::Refused(placed(err, k));
            }
        }
    }

    /// The columns that ended as JSON expanded in `tables`, and their types and rows added
    /// to `scan`; the first refusal one of them kept.
    pub(crate) fn finish(self, tables: &mut Tables, scan: &mut Scan<'l>) -> Result<(), DataError> {
        let (mut subs, mut scans) = (Vec::new(), Vec::new());
        for (k, guess) in self.columns.into_iter().enumerate() {
            match guess {
                Guess::Refused(err) => return Err(err),
                Guess::Json(spec) => {
                    let (sub, mut sub_scan) = *spec;
                    // A table with no row yet (an empty array's) is scanned as none.
                    sub_scan.seen.resize(sub.list.len(), Vec::new());
                    sub_scan.rows.resize(sub.list.len(), 0);
                    subs.push((k, sub));
                    scans.push(sub_scan);
                }
                Guess::Open | Guess::Text => {}
            }
        }
        if subs.is_empty() {
            return Ok(());
        }
        let sources = tables.expand(subs, self.limits)?;
        scan.absorb(&sources, scans);
        Ok(())
    }
}

/// Whether `schema` gives the root's column `name` a type.
fn typed(schema: &[ColumnRead], name: Option<&String>) -> bool {
    let root = crate::format::ROOT;
    name.is_some_and(|name| {
        schema
            .iter()
            .any(|r| r.table_name() == root && &r.column == name && r.as_type.is_some())
    })
}

/// The cell `field` as a JSON object or array, if it is one.
fn json(field: &str) -> Option<Value> {
    if !field.trim_start().starts_with(['{', '[']) {
        return None;
    }
    serde_json::from_str::<Value>(field)
        .ok()
        .filter(|value| value.is_object() || value.is_array())
}

/// A refusal of the column `k`'s JSON, placed in the export: a root column the JSON made
/// is the export's column `k`.
fn placed(mut err: DataError, k: usize) -> DataError {
    if let DataError::Limit { at: Some(at), .. } | DataError::Malformed { at, .. } = &mut err {
        if at.table.is_none() {
            at.column = Some(k + 1);
        }
    }
    err
}
