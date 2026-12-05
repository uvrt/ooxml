//! Owns: a derived value's cells as rows (xlsx-agent 0.1.43's `derive._Runs`, `_merge`,
//! `_Keyed` and `_Sourced`): rows kept as runs of consecutive rows ([`Runs`]), and written as
//! addresses ([`Sourcing`]) -- by key when the table has a key column whose every data row
//! has a key no other row shares (one key set per value, `t:Products/{SKU-0003,SKU-0007}/Price`,
//! in row order), else as compact ranges, a run one range (`Stock!F3:F14`), each sheet's
//! cells of a declared table read as one; derived from a dataset or a joined table, the cells
//! its values came from, merged (0.1's `DatasetTable.sources_of`).
//!
//! Must not: read a cell: the keys are handed in.

use super::rows::RowsTable;
use crate::dataset::DatasetTable;
use ooxml_sheets::address::{Column, Row};
use ooxml_sheets::source::Region;
use ooxml_sheets::{Area, Cell};

/// Rows as runs: (first, last) pairs, in the order added.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Runs(Vec<(u32, u32)>);

impl Runs {
    /// Adds `row` (rows come in order); 1 when it starts a run.
    pub(super) fn add(&mut self, row: u32) -> usize {
        if let Some(last) = self.0.last_mut() {
            if last.1.checked_add(1) == Some(row) {
                last.1 = row;
                return 0;
            }
        }
        self.0.push((row, row));
        1
    }

    /// The rows of both, as runs (0.1's `_merge`).
    pub(super) fn merged(&self, other: &Runs) -> Runs {
        let mut pairs: Vec<(u32, u32)> = self.0.iter().chain(other.0.iter()).copied().collect();
        pairs.sort_unstable();
        let mut out: Vec<(u32, u32)> = Vec::with_capacity(pairs.len());
        for (lo, hi) in pairs {
            match out.last_mut() {
                Some(last) if last.1.saturating_add(1) >= lo => last.1 = last.1.max(hi),
                _ => out.push((lo, hi)),
            }
        }
        Runs(out)
    }

    /// The one row, when `count` cells came from one run of one row.
    pub(super) fn single(&self, count: usize) -> Option<u32> {
        match self.0.as_slice() {
            [(first, last)] if count == 1 && first == last => Some(*first),
            _ => None,
        }
    }

    /// Every row, in order.
    pub(super) fn rows(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.iter().flat_map(|(a, b)| *a..=*b)
    }
}

/// A keyed table's rows by key (0.1's `_Keyed`): each data row's key by position, the first
/// data row's row, and per column the name its sources name (a field derived from another
/// is that column's cells).
#[derive(Debug, Clone)]
pub(super) struct Keyed {
    pub(super) keys: Vec<Option<String>>,
    pub(super) first_row: u32,
    pub(super) names: Vec<String>,
    /// The key column's name (`source_key`).
    pub(super) column: String,
}

/// How a derive's values name their cells: a table's (its rows the table's own), a dataset's
/// or a joined table's (its rows positions, from 1).
pub(super) enum Sourcing<'r> {
    Table { region: &'r Region, keyed: Option<Keyed> },
    Dataset(&'r DatasetTable<'r>),
    Rows(&'r RowsTable),
}

impl Sourcing<'_> {
    /// What was derived from, as an address (`t:Products`, `d:by_region`).
    pub(super) fn address(&self) -> String {
        match self {
            Sourcing::Table { region, .. } => region.whole_text(),
            Sourcing::Dataset(table) => format!("d:{}", table.id),
            Sourcing::Rows(table) => table.address.clone(),
        }
    }

    /// The columns derived from.
    pub(super) fn names(&self) -> &[String] {
        match self {
            Sourcing::Table { region, .. } => &region.columns,
            Sourcing::Dataset(table) => table.columns(),
            Sourcing::Rows(table) => &table.columns,
        }
    }

    /// The key column the sources are written by (`None`: as ranges, or a dataset's own).
    pub(super) fn source_key(&self) -> Option<String> {
        match self {
            Sourcing::Table { keyed, .. } => keyed.as_ref().map(|k| k.column.clone()),
            Sourcing::Dataset(_) | Sourcing::Rows(_) => None,
        }
    }

    /// The cells of column `offset` (from 0) in the rows `runs`, as addresses.
    pub(super) fn sources(&self, offset: usize, runs: &Runs) -> Vec<String> {
        let (region, keyed) = match self {
            Sourcing::Table { region, keyed } => (*region, keyed),
            Sourcing::Dataset(table) => {
                return table.sources_of(offset, runs.rows().map(|r| usize::try_from(r).unwrap_or(usize::MAX)));
            }
            Sourcing::Rows(table) => {
                return table.sources_of(offset, runs.rows().map(|r| usize::try_from(r).unwrap_or(usize::MAX)));
            }
        };
        if let Some(keyed) = keyed {
            let found: Vec<String> = runs
                .rows()
                .filter_map(|row| {
                    let at = usize::try_from(row.checked_sub(keyed.first_row)?).ok()?;
                    keyed.keys.get(at).cloned().flatten()
                })
                .collect();
            let name = keyed.names.get(offset).cloned().unwrap_or_default();
            let row = match found.len() {
                0 => return Vec::new(),
                1 => found.into_iter().next().map(Row::Key),
                _ => Some(Row::Keys(found)),
            };
            return vec![region.at(row, Some(Column::Name(name)))];
        }
        let column = region.area.first.column + u32::try_from(offset).unwrap_or(0);
        let area = |(first, last): (u32, u32)| Area {
            first: Cell { row: first, column },
            last: Cell { row: last, column },
        };
        match &region.span {
            None => runs.0.iter().map(|r| region.located(area(*r))).collect(),
            Some(span) => runs.0.iter().flat_map(|r| span.locate(area(*r))).collect(),
        }
    }
}

/// The names a keyed table's sources give its columns: a derived field's source column.
pub(super) fn source_names(region: &Region) -> Vec<String> {
    region
        .columns
        .iter()
        .enumerate()
        .map(|(i, name)| region.derived.get(i).cloned().flatten().unwrap_or_else(|| name.clone()))
        .collect()
}
