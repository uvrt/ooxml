//! Queries of an open store: the rows of a table that meet a filter, sorted and paged
//! ([`select`]), a column's distinct values with their counts ([`distinct`]), each column's
//! profile ([`profile`]), text found in every column of every table ([`search`]), rows
//! grouped with their counts, sums, least and greatest values and means ([`group`]), and the
//! rows of two tables joined, of one store or two ([`join`]).
//!
//! A query reads the column chunks it needs and no others, through the process's
//! [`crate::ChunkCache`]:
//! - a chunk whose statistics (min, max, blanks) rule out a condition is skipped unread;
//! - a dictionary-encoded text chunk is tested once per distinct value;
//! - a sort keeps the best `offset + limit` rows as it goes (top-k), never every row;
//! - only the rows of the page are read for their other columns.
//!
//! Every answer carries where it comes from ([`Source`]: the export's key, the table, its
//! rows and how each column was read) and the matches before any cut (`total`), so a page
//! never hides what it left out. A query is checked whole before it reads anything: a
//! table, a column, an operator or a value that does not fit is refused with what would
//! ([`QueryError`]). A long query stops at the next chunk once cancelled ([`Scan`]).
//!
//! Must not: write JSON (the tools do), hold a table's rows (a page's at most), or hold a
//! lock while it reads.

mod cell;
mod distinct;
mod filter;
mod group;
mod join;
mod look;
mod rank;
mod search;
mod select;
mod tally;

pub use cell::{Cell, ColumnType};
pub use distinct::{distinct, profile, ColumnProfile, Count, Distinct, Profile};
pub use filter::{Condition, Matcher, Op, MAX_PATTERN_CHARS};
pub use group::{group, Aggregate, Group, Grouping, Groups, Measure, MAX_GROUPS};
pub use join::{join, join_group, Join, JoinColumn, JoinKind, Joined, JoinedGroups, Side, MAX_JOIN_ROWS};
pub use look::{holds, some_values, Values};
pub use search::{search, Hit, Search};
pub use select::{select, Query, Selection, SortKey};

use crate::format::FIELD_ROLE;
use crate::{CancelToken, ChunkCache, ColumnReading, DataError, ImportReport, Location, Store, Table};
use filter::Test;

/// Why a query was refused: each says what would do instead.
#[derive(Debug, thiserror::Error)]
pub enum QueryError {
    /// No such table.
    #[error("no table {name:?}: the tables are {}", tables.join(", "))]
    NoTable {
        /// The name asked for.
        name: String,
        /// The store's tables.
        tables: Vec<String>,
    },
    /// No such column.
    #[error("no column {column:?} in table {table:?}: its columns are {}", columns.join(", "))]
    NoColumn {
        /// The table.
        table: String,
        /// The name asked for.
        column: String,
        /// The table's columns.
        columns: Vec<String>,
    },
    /// An operator a column's type does not take.
    #[error("{op} does not apply to column {column:?} ({kind}): its operators are {}", ops.join(", "))]
    WrongOp {
        /// The column.
        column: String,
        /// The operator.
        op: &'static str,
        /// The column's type.
        kind: &'static str,
        /// The operators it takes.
        ops: Vec<&'static str>,
    },
    /// A value that does not read as its column's type, or the wrong number of values.
    #[error("column {column:?} ({kind}), {op}: {why}")]
    BadValue {
        /// The column.
        column: String,
        /// The operator.
        op: &'static str,
        /// The column's type.
        kind: &'static str,
        /// What is wrong, and how to write it.
        why: String,
    },
    /// A regular expression that is refused.
    #[error("pattern {pattern:?}: {why}")]
    BadPattern {
        /// The pattern.
        pattern: String,
        /// Why, and what to write instead.
        why: String,
    },
    /// A query past a limit: its name, its value, what was found (where known) and what
    /// would answer instead.
    #[error("{limit} is {max}, and the query {}: {way_out}", found.map_or_else(|| "goes past it".to_owned(), |n| format!("has {n}")))]
    Limit {
        /// The limit's name.
        limit: &'static str,
        /// The limit.
        max: u64,
        /// What the query has, if it was counted.
        found: Option<u64>,
        /// What would answer instead.
        way_out: &'static str,
    },
    /// A column name both tables of a join have, not qualified.
    #[error("column {column:?} is in both tables: name one of {}", choices.join(", "))]
    Ambiguous {
        /// The name asked for.
        column: String,
        /// The names that would do.
        choices: Vec<String>,
    },
    /// Join keys of types that do not compare.
    #[error("{left:?} ({left_kind}) cannot be joined with {right:?} ({right_kind}): keys join numbers with numbers (an int with a float by value), and otherwise only a type with itself")]
    KeyTypes {
        /// The left key column.
        left: String,
        /// Its type.
        left_kind: &'static str,
        /// The right key column.
        right: String,
        /// Its type.
        right_kind: &'static str,
    },
    /// A join without `on` of tables that are not parent and child.
    #[error("{left:?} and {right:?} are not parent and child of one store: {why}")]
    NoRelation {
        /// The left table.
        left: String,
        /// The right table.
        right: String,
        /// Why, and what would do.
        why: String,
    },
    /// The store could not be read, or the query was cancelled.
    #[error(transparent)]
    Data(#[from] DataError),
}

/// One column of a table, as a query reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    /// Its name.
    pub name: String,
    /// Its type.
    pub kind: ColumnType,
    /// The role of a column the importer made: `parent` and `item` (a child table's key),
    /// `count` (an array's items); `None` for the export's own values.
    pub role: Option<String>,
}

/// Where an answer comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// The export's content key, in hex.
    pub key: Option<String>,
    /// The table.
    pub table: String,
    /// The table's rows.
    pub rows: u64,
    /// How the answer's columns were read, where a reading applied (a decimal mark, a date
    /// order, an ambiguity, a schema).
    pub readings: Vec<ColumnReading>,
}

/// What a query reads with: the chunk cache, and the host's cancel.
#[derive(Debug, Clone, Copy)]
pub struct Scan<'a> {
    /// The process's chunk cache.
    pub cache: &'a ChunkCache,
    /// Stops the query at its next chunk.
    pub cancel: Option<&'a CancelToken>,
}

impl<'a> Scan<'a> {
    /// A scan through `cache`, not cancellable.
    #[must_use]
    pub fn new(cache: &'a ChunkCache) -> Self {
        Self { cache, cancel: None }
    }

    fn check(&self, table: &Table) -> Result<(), QueryError> {
        if self.cancel.is_some_and(CancelToken::is_cancelled) {
            let at = Location {
                table: Some(table.name().to_owned()),
                ..Location::default()
            };
            return Err(DataError::Cancelled { at: Box::new(at) }.into());
        }
        Ok(())
    }
}

/// The table `name` of `store`.
fn table<'s>(store: &'s Store, name: &str) -> Result<&'s Table, QueryError> {
    store
        .tables()
        .find(|t| t.name() == name)
        .ok_or_else(|| QueryError::NoTable {
            name: name.to_owned(),
            tables: store.tables().map(|t| t.name().to_owned()).collect(),
        })
}

/// Every column of `table`.
fn columns(table: &Table) -> Result<Vec<Column>, QueryError> {
    table
        .schema()
        .fields()
        .iter()
        .map(|f| {
            let kind = ColumnType::of(f.data_type()).ok_or_else(|| {
                DataError::Invalid(format!(
                    "column {:?} of table {:?} is of type {}, which no query reads",
                    f.name(),
                    table.name(),
                    f.data_type()
                ))
            })?;
            Ok(Column {
                name: f.name().clone(),
                kind,
                role: f.metadata().get(FIELD_ROLE).cloned(),
            })
        })
        .collect()
}

/// The column `name` of `all` (of `table`), and its place.
fn place(table: &Table, all: &[Column], name: &str) -> Result<(usize, Column), QueryError> {
    all.iter()
        .enumerate()
        .find(|(_, c)| c.name == name)
        .map(|(at, c)| (at, c.clone()))
        .ok_or_else(|| QueryError::NoColumn {
            table: table.name().to_owned(),
            column: name.to_owned(),
            columns: all.iter().map(|c| c.name.clone()).collect(),
        })
}

/// The columns `names` of `all` (of `table`), each with its place; every column when
/// none are named.
fn chosen(table: &Table, all: &[Column], names: &[String]) -> Result<Vec<(usize, Column)>, QueryError> {
    if names.is_empty() {
        return Ok(all.iter().cloned().enumerate().collect());
    }
    names.iter().map(|c| place(table, all, c)).collect()
}

/// The tests of `filter`, each checked against its column.
fn tests(table: &Table, all: &[Column], filter: &[Condition]) -> Result<Vec<Test>, QueryError> {
    filter
        .iter()
        .map(|c| {
            let (at, column) = place(table, all, &c.column)?;
            Test::new(c, &column, at)
        })
        .collect()
}

/// Where an answer about `columns` of `table` comes from.
fn source(store: &Store, table: &Table, columns: &[&str]) -> Source {
    let readings = ImportReport::of(store)
        .readings
        .into_iter()
        .filter(|r| r.table == table.name() && columns.contains(&r.column.as_str()))
        .collect();
    Source {
        key: store.key_hex().map(str::to_owned),
        table: table.name().to_owned(),
        rows: table.rows(),
        readings,
    }
}

/// The mask of the rows of `chunk` (of `rows` rows) that pass `tests`; `None` where its
/// statistics rule every row out, the chunk unread.
fn passing(
    table: &Table,
    tests: &[Test],
    (chunk, rows): (usize, u32),
    scan: Scan<'_>,
) -> Result<Option<Vec<bool>>, QueryError> {
    scan.check(table)?;
    let ruled_out = tests
        .iter()
        .any(|t| table.stats(t.column, chunk).is_some_and(|s| t.rules_out(&s, rows)));
    if ruled_out {
        return Ok(None);
    }
    let mut mask = vec![true; rows as usize];
    for test in tests {
        let array = table.column_chunk(test.column, chunk, scan.cache)?;
        test.apply(&array, &mut mask);
        if !mask.contains(&true) {
            break;
        }
    }
    Ok(Some(mask))
}

/// Calls `each` with every chunk that has rows passing `tests` (its number, its first
/// row, and the mask of its rows that pass); the matches, and the chunks skipped unread.
fn matches(
    table: &Table,
    tests: &[Test],
    scan: Scan<'_>,
    mut each: impl FnMut(usize, u64, &[bool]) -> Result<(), QueryError>,
) -> Result<(u64, u64), QueryError> {
    let (mut total, mut skipped, mut start) = (0u64, 0u64, 0u64);
    for (chunk, &rows) in table.chunk_rows().iter().enumerate() {
        let first = start;
        start += u64::from(rows);
        let Some(mask) = passing(table, tests, (chunk, rows), scan)? else {
            skipped += 1;
            continue;
        };
        let passed = mask.iter().filter(|&&m| m).count() as u64;
        if passed > 0 {
            total += passed;
            each(chunk, first, &mask)?;
        }
    }
    Ok((total, skipped))
}
