//! Values a caller names as blanks (`N/A`, `-`, `Never`): read as blanks in every pass,
//! before a column's type is decided or checked, and counted per column.
//!
//! There is no default list (main's ruling, round 62): a value is data until the caller
//! says it is not, as CSVW's `null` and Table Schema's `missingValues` are given by the
//! data's publisher. A value matches as written, case and all, white space around it
//! ignored (as around any value that is not text). The import's list
//! ([`super::Import::blank_values`]) holds for every column of every table; a column's own
//! ([`ColumnRead::blank_values`]) adds to it.
//!
//! Whether a delimited column's cells are JSON ([`super::cells`]) is decided on its cells as
//! written: a named value there makes the column text, as any other text does.

use super::infer::Cell;
use super::schema::ColumnRead;
use super::tables::Tables;
use super::Sink;
use crate::{DataError, Location};
use std::collections::HashMap;

/// The values that are blanks, and how many of each column's were.
pub(crate) struct Blanks<'a> {
    /// Some value is a blank.
    any: bool,
    all: &'a [String],
    schema: &'a [ColumnRead],
    /// Per table, per column: the values that are blanks there, as an index into `lists`
    /// (`None`: none).
    at: Vec<Vec<Option<usize>>>,
    lists: Vec<Vec<&'a str>>,
    /// Blanks read so far, by table and column.
    counts: HashMap<(String, String), u64>,
}

impl<'a> Blanks<'a> {
    pub(crate) fn new(all: &'a [String], schema: &'a [ColumnRead]) -> Self {
        let any = !all.is_empty() || schema.iter().any(|r| !r.blank_values.is_empty());
        Self {
            any,
            all,
            schema,
            at: Vec::new(),
            lists: Vec::new(),
            counts: HashMap::new(),
        }
    }

    /// The row `cells` of table `t`, its blanks read as blanks: `None` when none is.
    fn apply<'c>(&mut self, t: usize, tables: &Tables, cells: &[Cell<'c>]) -> Option<Vec<Cell<'c>>> {
        if !self.any {
            return None;
        }
        let table = tables.list.get(t)?;
        if self.at.len() <= t {
            self.at.resize(t + 1, Vec::new());
        }
        let at_t = self.at.get_mut(t)?;
        while at_t.len() < table.columns.names.len() {
            let name = table.columns.names.get(at_t.len()).map_or("", String::as_str);
            let own = self
                .schema
                .iter()
                .find(|r| r.table_name() == table.name && r.column == name)
                .map_or(&[][..], |r| r.blank_values.as_slice());
            let list: Vec<&str> = self.all.iter().chain(own).map(|v| v.trim()).collect();
            at_t.push(
                (!list.is_empty() && table.columns.roles.get(at_t.len()).copied().flatten().is_none()).then(|| {
                    self.lists.push(list);
                    self.lists.len() - 1
                }),
            );
        }
        let mut out: Option<Vec<Cell<'c>>> = None;
        for (k, cell) in cells.iter().enumerate() {
            let (Cell::Raw(text) | Cell::Str(text)) = cell else {
                continue;
            };
            let Some(list) = at_t.get(k).copied().flatten().and_then(|l| self.lists.get(l)) else {
                continue;
            };
            if !list.contains(&text.trim()) {
                continue;
            }
            let name = table.columns.names.get(k).cloned().unwrap_or_default();
            *self.counts.entry((table.name.clone(), name)).or_default() += 1;
            if let Some(slot) = out.get_or_insert_with(|| cells.to_vec()).get_mut(k) {
                *slot = Cell::Blank;
            }
        }
        out
    }
}

impl<'a> Blanks<'a> {
    /// `inner`, its rows' blanks read as blanks first.
    pub(crate) fn sink<'s>(self, inner: &'s mut dyn Sink) -> Blanking<'s, 'a> {
        Blanking { inner, blanks: self }
    }
}

/// A sink whose rows have their blanks read as blanks first.
pub(crate) struct Blanking<'s, 'a> {
    inner: &'s mut dyn Sink,
    blanks: Blanks<'a>,
}

impl Blanking<'_, '_> {
    /// The blanks read, by table and column.
    pub(crate) fn counts(self) -> HashMap<(String, String), u64> {
        self.blanks.counts
    }
}

impl Sink for Blanking<'_, '_> {
    fn row(&mut self, t: usize, tables: &Tables, at: &Location, cells: &[Cell<'_>]) -> Result<(), DataError> {
        match self.blanks.apply(t, tables, cells) {
            Some(cells) => self.inner.row(t, tables, at, &cells),
            None => self.inner.row(t, tables, at, cells),
        }
    }
}
