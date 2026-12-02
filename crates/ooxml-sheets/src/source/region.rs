//! Owns: an Excel table as a source of rows ([`Region`]: where its header, data and totals
//! rows lie, its columns found by name case aside) and what a `t:` address names in a
//! workbook ([`find_region`], [`Region::resolve`] into a [`Selected`]), as xlsx-agent
//! 0.1's `read/regions.py` resolves one, with its refusals word for word: no such table,
//! one name for two things, a name local to a sheet, a column or key that is not there, a
//! row past the last.
//!
//! A defined name, a sheet-scoped name and a detected region are refused as not supported
//! (`workbook-regions-wait-for-e2-2026-12-02`): E2 reads them.
//!
//! Must not: read a cell (the keys come from the caller's [`KeyIndex`]).

use super::error::{SourceError, SourceErrorKind};
use super::keys::{as_row, KeyIndex};
use crate::address::{is_address_name, nearest, Column, Row, Selection, SheetRef, TableAddress, TableBase};
use crate::book::Table;
use crate::{Area, Cell, Workbook};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use std::sync::Arc;

/// An Excel table as rows: its name, sheet, all of its area (header and totals rows
/// included), how many of its rows are those, and its columns' names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// The table's name.
    pub name: String,
    /// The sheet it lies on, as the workbook spells it.
    pub sheet: String,
    /// All of it.
    pub area: Area,
    /// How many header rows.
    pub header_rows: u32,
    /// How many totals rows.
    pub totals_rows: u32,
    /// Each column's name, in order.
    pub columns: Vec<String>,
}

impl Region {
    fn of(table: &Table, area: Area) -> Region {
        Region {
            name: table.name.clone(),
            sheet: table.sheet.clone(),
            area,
            header_rows: u32::try_from(table.header_rows).unwrap_or(0),
            totals_rows: u32::try_from(table.totals_rows).unwrap_or(0),
            columns: table.columns.clone(),
        }
    }

    /// The table's address, `t:Products`.
    #[must_use]
    pub fn whole_text(&self) -> String {
        self.at(None, None)
    }

    /// The table's address with `row` and `column` selected, as text.
    #[must_use]
    pub fn at(&self, row: Option<Row>, column: Option<Column>) -> String {
        let base = TableBase::Named {
            name: self.name.clone(),
            scope: None,
        };
        Selection::new(row, column)
            .and_then(|s| TableAddress::new(base, s))
            .map_or_else(|_| format!("t:{}", self.name), |a| a.to_string())
    }

    /// The data rows, between the header and totals rows; `None` when there are none.
    #[must_use]
    pub fn data(&self) -> Option<Area> {
        let top = self.area.first.row + self.header_rows;
        let bottom = self.area.last.row.checked_sub(self.totals_rows)?;
        (top <= bottom).then_some(Area {
            first: Cell {
                row: top,
                column: self.area.first.column,
            },
            last: Cell {
                row: bottom,
                column: self.area.last.column,
            },
        })
    }

    /// How many data rows.
    #[must_use]
    pub fn rows(&self) -> usize {
        self.data()
            .map_or(0, |d| usize::try_from(d.last.row - d.first.row + 1).unwrap_or(0))
    }

    /// The position (from 0) of the column called `name`, case aside.
    ///
    /// # Errors
    /// `not_found` (a column) with the nearest names.
    pub fn column_index(&self, name: &str) -> Result<usize, SourceError> {
        let folded = casefold(name);
        if let Some(index) = self.columns.iter().position(|c| casefold(c) == folded) {
            return Ok(index);
        }
        let listed: Vec<String> = self.columns.iter().map(|c| repr_str(c)).collect();
        let columns: Vec<&str> = self.columns.iter().map(String::as_str).collect();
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

    /// The column `name` as the table spells it.
    fn column_named(&self, name: &str) -> Result<String, SourceError> {
        let index = self.column_index(name)?;
        Ok(self.columns.get(index).cloned().unwrap_or_default())
    }
}

/// A refusal's way out by position: how many data rows the table has, and the addresses
/// that name them.
pub(crate) fn shape(region: &Region, rows: usize) -> String {
    let whole = region.whole_text();
    match rows {
        0 => format!("; {whole} has no data rows"),
        1 => format!("; {whole} has 1 data row: {}", region.at(Some(Row::Position(1)), None)),
        _ => format!(
            "; {whole} has {rows} data rows: {} to {} ({})",
            region.at(Some(Row::Position(1)), None),
            region.at(Some(Row::Position(as_row(rows))), None),
            region.at(
                Some(Row::Range {
                    first: 1,
                    last: Some(as_row(rows))
                }),
                None
            )
        ),
    }
}

/// What a `t:` address names in a table, resolved: its canonical text, what kind
/// (`table`, `column`, `row`, `value`, `rows`, `values`), the column's name as the table
/// spells it, and the data rows by position (from 1), in the address's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selected {
    /// The canonical address.
    pub address: String,
    /// What it names.
    pub kind: &'static str,
    /// The column selected.
    pub column: Option<String>,
    /// The rows selected; every data row for a whole table or column.
    pub positions: Vec<usize>,
}

/// The tables, workbook-wide names over a range, then sheet-scoped ones, as `t:`
/// addresses, each once (0.1's `known`, with no declared regions).
fn known(tables: &[Table], workbook: &Workbook) -> Result<Vec<String>, SourceError> {
    let mut out: Vec<String> = tables
        .iter()
        .filter(|t| is_address_name(&t.name))
        .map(|t| named(&t.name, None))
        .collect();
    let names = workbook.defined_names()?;
    let listed = |scoped: bool| {
        names
            .iter()
            .filter(move |n| n.range.is_ok() && n.scope.is_some() == scoped)
            .filter(|n| is_address_name(&n.name) && n.bad_scope.is_none())
            .map(|n| named(&n.name, n.scope.as_deref()))
            .collect::<Vec<_>>()
    };
    out.extend(listed(false));
    out.extend(listed(true));
    let mut seen = std::collections::HashSet::new();
    out.retain(|t| seen.insert(t.clone()));
    Ok(out)
}

fn named(name: &str, scope: Option<&str>) -> String {
    let base = TableBase::Named {
        name: name.to_owned(),
        scope: scope.map(|s| SheetRef::Name(s.to_owned())),
    };
    TableAddress::new(base, Selection::default()).map_or_else(|_| format!("t:{name}"), |a| a.to_string())
}

fn not_supported(what: &'static str, address: &TableAddress) -> SourceError {
    SourceError {
        kind: SourceErrorKind::NotSupported { what },
        message: format!("{} names {what}; a source is an Excel table until E2", address.whole()),
        valid_options: Vec::new(),
    }
}

/// The table a `t:` address names.
///
/// # Errors
/// No such table (`not_found`, with the tables, names and regions there are, nearest
/// first), a name for two things (`ambiguous_name`), a name local to a sheet named without
/// it (`scoped_name`); a defined name, a sheet-scoped name or a detected region is not
/// supported until E2.
pub fn find_region(workbook: &Workbook, address: &TableAddress) -> Result<Region, SourceError> {
    let (name, scope) = match address.base() {
        TableBase::Region(_) => return Err(not_supported("a detected region", address)),
        TableBase::Named { name, scope } => (name, scope),
    };
    if scope.is_some() {
        return Err(not_supported("a sheet-scoped name", address));
    }
    let folded = casefold(name);
    let every = workbook.tables()?;
    let tables: Vec<Table> = every
        .iter()
        .filter(|t| t.area.is_some() && !t.flags.iter().any(|(code, _)| code == "bad_ref"))
        .cloned()
        .collect();
    let names = workbook.defined_names()?;
    let mut kinds: Vec<&'static str> = Vec::new();
    let found_table = tables
        .iter()
        .filter(|t| casefold(&t.name) == folded)
        .collect::<Vec<_>>();
    kinds.extend(found_table.iter().map(|_| "table"));
    let found_names = names
        .iter()
        .filter(|n| n.scope.is_none() && n.bad_scope.is_none() && casefold(&n.name) == folded)
        .count();
    kinds.extend(std::iter::repeat_n("name", found_names));
    if kinds.len() > 1 {
        let mut distinct = kinds.clone();
        distinct.sort_unstable();
        distinct.dedup();
        return Err(SourceError::region(
            "ambiguous_name",
            format!(
                "t:{name} names more than one thing in the workbook ({}); it cannot be resolved",
                distinct.join(", ")
            ),
            Vec::new(),
        ));
    }
    if found_names == 1 {
        return Err(not_supported("a defined name", address));
    }
    let Some(table) = found_table.first() else {
        let options: Vec<String> = names
            .iter()
            .filter(|n| n.scope.is_some() && casefold(&n.name) == folded)
            .filter(|n| is_address_name(&n.name) && n.bad_scope.is_none())
            .map(|n| named(&n.name, n.scope.as_deref()))
            .collect();
        if let Some(first) = options.first() {
            return Err(SourceError::region(
                "scoped_name",
                format!("t:{name} is local to a sheet; it is written with its sheet, as {first}"),
                options.clone(),
            ));
        }
        let known = known(&tables, workbook)?;
        let listed: Vec<String> = known.iter().take(50).map(|k| repr_str(k)).collect();
        let candidates: Vec<&str> = known.iter().map(String::as_str).collect();
        return Err(SourceError::not_found(
            "table",
            format!("no table, name or region t:{name}; there are [{}]", listed.join(", ")),
            nearest(&format!("t:{name}"), &candidates),
        ));
    };
    let area = table.area.unwrap_or(Area {
        first: Cell { row: 1, column: 1 },
        last: Cell { row: 1, column: 1 },
    });
    Ok(Region::of(table, area))
}

impl Region {
    /// What `address` (naming this table) selects. `keys` gives the key column's index
    /// when a key is looked up (read once, by the caller).
    ///
    /// # Errors
    /// A column that is not there, a key no row or two rows have, a position or row range
    /// past the last row, no key column to look a key up in.
    pub(crate) fn resolve(
        &self,
        address: &TableAddress,
        keys: &mut dyn FnMut(&Region) -> Result<Arc<KeyIndex>, SourceError>,
    ) -> Result<Selected, SourceError> {
        let selection = address.selection();
        let column = match selection.column() {
            Some(Column::Name(name)) => Some(self.column_named(name)?),
            _ => None,
        };
        let row = selection.row().filter(|r| **r != Row::Every);
        let named = column.is_some();
        let (kind, positions) = match row {
            None => (if named { "column" } else { "table" }, (1..=self.rows()).collect()),
            Some(Row::Keys(wanted)) => {
                let index = keys(self)?;
                let positions = wanted
                    .iter()
                    .enumerate()
                    .map(|(n, k)| index.find(self, k, Some(n + 1)))
                    .collect::<Result<Vec<_>, _>>()?;
                (if named { "values" } else { "rows" }, positions)
            }
            Some(Row::Range { first, last }) => {
                let (first, last) = self.row_range(*first, *last)?;
                (if named { "values" } else { "rows" }, (first..=last).collect())
            }
            Some(Row::Position(position)) => (if named { "value" } else { "row" }, vec![self.position(*position)?]),
            Some(Row::Key(wanted)) => (
                if named { "value" } else { "row" },
                vec![keys(self)?.find(self, wanted, None)?],
            ),
            Some(Row::Every) => (if named { "column" } else { "table" }, (1..=self.rows()).collect()),
        };
        let shown_row = row
            .cloned()
            .or_else(|| (selection.row() == Some(&Row::Every)).then_some(Row::Every));
        let shown_column = match &column {
            Some(name) => Some(Column::Name(name.clone())),
            None => (selection.column() == Some(&Column::Every)).then_some(Column::Every),
        };
        Ok(Selected {
            address: self.at(shown_row, shown_column),
            kind,
            column,
            positions,
        })
    }

    /// A row by position, refused past the last.
    fn position(&self, position: u32) -> Result<usize, SourceError> {
        let position = usize::try_from(position).unwrap_or(usize::MAX);
        let rows = self.rows();
        if position <= rows {
            return Ok(position);
        }
        let options = if rows > 0 {
            vec![self.at(Some(Row::Position(as_row(rows))), None)]
        } else {
            Vec::new()
        };
        Err(SourceError::region(
            "position_out_of_range",
            format!(
                "{} has {rows} data rows; there is no row #{position}",
                self.whole_text()
            ),
            options,
        ))
    }

    /// A row range's first and last data rows (`None`, the last row).
    fn row_range(&self, first: u32, last: Option<u32>) -> Result<(usize, usize), SourceError> {
        let rows = self.rows();
        let first = usize::try_from(first).unwrap_or(usize::MAX);
        let end = last.map_or(rows, |l| usize::try_from(l).unwrap_or(usize::MAX));
        if first.max(end) > rows || rows == 0 {
            let mut options = Vec::new();
            if rows > 0 {
                let start = first.min(rows);
                options.push(if start == rows {
                    self.at(Some(Row::Position(as_row(start))), None)
                } else {
                    self.at(
                        Some(Row::Range {
                            first: as_row(start),
                            last: Some(as_row(rows)),
                        }),
                        None,
                    )
                });
            }
            return Err(SourceError::region(
                "position_out_of_range",
                format!(
                    "{} has {rows} data rows; there is no row #{} (nothing is cut)",
                    self.whole_text(),
                    first.max(end)
                ),
                options,
            ));
        }
        Ok((first, end))
    }
}
