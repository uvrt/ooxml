//! Owns: a source of rows ([`Region`]: an Excel table or a table the application declares,
//! where its header, data and totals rows lie, its columns found by name or header case
//! aside, and, for a declared table over several sheets or with columns hidden from the
//! model, the [`Span`] of cells it reads) and what a `t:` address selects in one
//! ([`Region::resolve`] into a [`Selected`]), as xlsx-agent 0.1's `read/regions.py` resolves
//! one, with its refusals word for word: a column or key that is not there, a row past the
//! last.
//!
//! Must not: read a cell (the keys come from the caller's [`KeyIndex`]).

use super::error::SourceError;
use super::keys::{as_row, KeyIndex, NearKey};
use super::span::{written, Span};
use crate::address::{
    format_range, nearest, Column, RangeAddress, Row, Selection, SheetRef, Span as Extent, TableAddress, TableBase,
};
use crate::book::Table;
use crate::{Area, Cell};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use std::sync::Arc;

/// What a region is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionKind {
    /// An Excel table.
    Table,
    /// A table the application declares.
    Declared,
    /// A defined name over a range, workbook-wide or local to a sheet: no header row, its
    /// columns named by letter (`Column B`).
    Name,
    /// A block under a single-row header, detected at its header's first cell
    /// (`t:Stock!A1`).
    Detected,
}

impl RegionKind {
    /// As 0.1 names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            RegionKind::Table => "table",
            RegionKind::Declared => "declared",
            RegionKind::Name => "name",
            RegionKind::Detected => "detected",
        }
    }
}

/// How a region's rows read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// Rows under a header.
    Rows,
    /// A field column and a value column, addressed `t:run/<field>/value`.
    KeyValue,
}

impl Shape {
    /// As 0.1 names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Shape::Rows => "rows",
            Shape::KeyValue => "key_value",
        }
    }
}

/// A source of rows: its name, sheet, all of its area (header and totals rows included),
/// how many of its rows are those, and its columns' names; for a declared table, also what
/// the application says of it and its columns, and the [`Span`] it reads through when it
/// lies on several sheets or hides columns (its `sheet` and `area` are then the span's own).
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    /// What it is.
    pub kind: RegionKind,
    /// Its name (empty for a detected region, which its header's first cell names).
    pub name: String,
    /// The sheet a defined name is local to.
    pub scope: Option<String>,
    /// A defined name hidden in Excel's interface.
    pub hidden: bool,
    /// The sheet it lies on, as the workbook spells it (a span's own: `t:<name>`).
    pub sheet: String,
    /// The sheet's `sheetId`.
    pub sheet_id: Option<i64>,
    /// All of it.
    pub area: Area,
    /// How many header rows.
    pub header_rows: u32,
    /// How many totals rows.
    pub totals_rows: u32,
    /// Each column's name, in order.
    pub columns: Vec<String>,
    /// The key column declared.
    pub key: Option<String>,
    /// What is odd about it, by code and address.
    pub flags: Vec<(String, String)>,
    /// Each column's header text, where its name is an id the application gave (a column is
    /// found by either); empty for an Excel table.
    pub headers: Vec<String>,
    /// Each column's description.
    pub notes: Vec<Option<String>>,
    /// The table's description.
    pub about: Option<String>,
    /// How its rows read.
    pub shape: Shape,
    /// The most data rows it holds, where declared.
    pub capacity: Option<u32>,
    /// Per column, the column a field derived from another reads; empty when none is.
    pub derived: Vec<Option<String>>,
    /// The cells it reads, for a table over several sheets or with hidden columns.
    pub span: Option<Span>,
    /// A detected region's title: the caption two rows above its header, or the banner over
    /// it.
    pub title: Option<String>,
    /// The merged areas of one column in a detected region's data rows, whose first cell's
    /// value its reading gives each of their rows.
    pub fills: Vec<Area>,
}

/// Where a declared table with a capacity grows ([`Region::capacity_rows`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capacity {
    /// Its sheet's name.
    pub sheet: String,
    /// Its first data row.
    pub first: u32,
    /// Its last data row now (`first - 1` without data rows).
    pub last: u32,
    /// The last row it may fill.
    pub end: u32,
    /// Its first sheet column (hidden ones too).
    pub left: u32,
    /// Its last sheet column.
    pub right: u32,
    /// The sheet column of each of its own columns, in order.
    pub columns: Vec<u32>,
}

impl Capacity {
    /// How many rows are left below the data rows.
    #[must_use]
    pub fn free(&self) -> u32 {
        self.end.saturating_sub(self.last)
    }
}

impl Region {
    /// The Excel table `table`, lying at `area` on the sheet whose id is `sheet_id`.
    pub(crate) fn of(table: &Table, area: Area, sheet_id: Option<i64>) -> Region {
        Region {
            header_rows: u32::try_from(table.header_rows).unwrap_or(0),
            totals_rows: u32::try_from(table.totals_rows).unwrap_or(0),
            flags: table.flags.clone(),
            ..Region::new(
                RegionKind::Table,
                table.name.clone(),
                (table.sheet.clone(), sheet_id),
                area,
                table.columns.clone(),
            )
        }
    }

    /// A region of `kind` called `name` over `area` of `sheet` (its name and `sheetId`),
    /// one header row, nothing else said of it.
    pub(crate) fn new(
        kind: RegionKind,
        name: String,
        (sheet, sheet_id): (String, Option<i64>),
        area: Area,
        columns: Vec<String>,
    ) -> Region {
        Region {
            kind,
            name,
            scope: None,
            hidden: false,
            sheet,
            sheet_id,
            area,
            header_rows: 1,
            totals_rows: 0,
            columns,
            key: None,
            flags: Vec::new(),
            headers: Vec::new(),
            notes: Vec::new(),
            about: None,
            shape: Shape::Rows,
            capacity: None,
            derived: Vec::new(),
            span: None,
            title: None,
            fills: Vec::new(),
        }
    }

    /// What is odd about it, by code, address and how many cells: its flags, then each
    /// merged area its reading fills (`merged_cells_filled`, the cells filled).
    #[must_use]
    pub fn problems(&self) -> Vec<(String, String, usize)> {
        let mut out: Vec<(String, String, usize)> = self.flags.iter().map(|(c, a)| (c.clone(), a.clone(), 1)).collect();
        for fill in &self.fills {
            let count = usize::try_from(fill.last.row - fill.first.row).unwrap_or(0);
            out.push(("merged_cells_filled".to_owned(), self.located(*fill), count));
        }
        out
    }

    /// Whether this is a lone cell, a title or a caption: one cell detected as a header,
    /// with no data rows.
    #[must_use]
    pub fn caption(&self) -> bool {
        self.kind == RegionKind::Detected
            && self.shape == Shape::Rows
            && self.rows() == 0
            && self.area.first == self.area.last
    }

    /// What a `t:` address names it by: its name (with its sheet, for a name local to one),
    /// or a detected region's header's first cell.
    #[must_use]
    pub fn base(&self) -> TableBase {
        if self.kind == RegionKind::Detected {
            let sheet = SheetRef::named(&self.sheet)
                .unwrap_or_else(|_| SheetRef::Id(self.sheet_id.and_then(|i| u32::try_from(i).ok()).unwrap_or(0)));
            let corner = Area {
                first: self.area.first,
                last: self.area.first,
            };
            if let Ok(cell) = RangeAddress::new(sheet, corner, Extent::Cells) {
                return TableBase::Region(cell);
            }
        }
        TableBase::Named {
            name: self.name.clone(),
            scope: self.scope.as_ref().map(|s| SheetRef::Name(s.clone())),
        }
    }

    /// Cells of the region (in its own rows and columns) as the sheets' ranges, as text:
    /// `Stock!C2:C40`; for a span, each sheet's, joined by `,`.
    #[must_use]
    pub fn located(&self, area: Area) -> String {
        match &self.span {
            None => format_range(&written(&self.sheet), Some(area), Extent::Cells),
            Some(span) => span.locate(area).join(","),
        }
    }

    /// All of it as the sheets' ranges, as text (each sheet's of a span, joined by `,`).
    #[must_use]
    pub fn whereabouts(&self) -> String {
        match &self.span {
            None => self.located(self.area),
            Some(span) => span
                .extent()
                .into_iter()
                .map(|(sheet, area)| format_range(&written(sheet), Some(area), Extent::Cells))
                .collect::<Vec<_>>()
                .join(","),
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
        Selection::new(row, column)
            .and_then(|s| TableAddress::new(self.base(), s))
            .map_or_else(|_| format!("t:{}", self.name), |a| a.to_string())
    }

    /// Where a declared table with a `capacity` grows (0.1's `capacity_rows`); `None` for any
    /// other region. Over several sheets, its first part's rows.
    #[must_use]
    pub fn capacity_rows(&self) -> Option<Capacity> {
        let capacity = self.capacity?;
        if let Some(span) = &self.span {
            let part = span.parts.first()?;
            return Some(Capacity {
                sheet: part.sheet.clone(),
                first: part.first,
                last: part.last,
                end: part.first + capacity - 1,
                left: span.left,
                right: span.right,
                columns: span.columns.clone(),
            });
        }
        let first = self.area.first.row + self.header_rows;
        Some(Capacity {
            sheet: self.sheet.clone(),
            first,
            last: self.data().map_or(first - 1, |d| d.last.row),
            end: first + capacity - 1,
            left: self.area.first.column,
            right: self.area.last.column,
            columns: (self.area.first.column..=self.area.last.column).collect(),
        })
    }

    /// This declared table with a capacity, its data rows ending at sheet row `last` (0.1's
    /// `with_last_row`).
    #[must_use]
    pub(crate) fn with_last_row(&self, last: u32) -> Region {
        let mut out = self.clone();
        match &mut out.span {
            Some(span) => {
                if let Some(part) = span.parts.first_mut() {
                    part.last = last;
                }
                out.area = span.area();
            }
            None => out.area.last.row = last.max(self.area.first.row),
        }
        out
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
        if let Some(index) = self.headers.iter().position(|c| casefold(c) == folded) {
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

/// What a keyed lookup's refusal names its rows by: a table's (or region's) or a dataset's
/// whole address, and one of its rows by position or a run of them.
pub trait NamesRows {
    /// The whole address (`t:Sales`, `d:by_region`).
    fn whole_text(&self) -> String;
    /// The address with `row` selected (`t:Sales/#2`, `d:by_region/#1:#9`).
    fn row_text(&self, row: Row) -> String;
}

impl NamesRows for Region {
    fn whole_text(&self) -> String {
        Region::whole_text(self)
    }

    fn row_text(&self, row: Row) -> String {
        self.at(Some(row), None)
    }
}

/// A refusal's way out by position: how many data rows `whole` has, and the addresses that
/// name them (`t:Std/#1` to `t:Std/#12`, `t:Std/#1:#12`; 0.1's `_shape`).
#[must_use]
pub fn shape(whole: &dyn NamesRows, rows: usize) -> String {
    let text = whole.whole_text();
    match rows {
        0 => format!("; {text} has no data rows"),
        1 => format!("; {text} has 1 data row: {}", whole.row_text(Row::Position(1))),
        _ => format!(
            "; {text} has {rows} data rows: {} to {} ({})",
            whole.row_text(Row::Position(1)),
            whole.row_text(Row::Position(as_row(rows))),
            whole.row_text(Row::Range {
                first: 1,
                last: Some(as_row(rows))
            })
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
    /// The keys no row has as the address gives them, each read as the one near it
    /// (`address` names the row's own).
    pub near: Vec<NearKey>,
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
        let mut shown_row = row.cloned();
        let mut near = Vec::new();
        let (kind, positions) = match row {
            None => (if named { "column" } else { "table" }, (1..=self.rows()).collect()),
            Some(Row::Keys(wanted)) => {
                let found = keys(self)?.rows(self, wanted, true)?;
                shown_row = Some(Row::Keys(found.keys));
                near = found.near;
                (if named { "values" } else { "rows" }, found.positions)
            }
            Some(Row::Range { first, last }) => {
                let (first, last) = self.row_range(*first, *last)?;
                (if named { "values" } else { "rows" }, (first..=last).collect())
            }
            Some(Row::Position(position)) => (if named { "value" } else { "row" }, vec![self.position(*position)?]),
            Some(Row::Key(wanted)) => {
                let found = keys(self)?.rows(self, std::slice::from_ref(wanted), false)?;
                shown_row = found.keys.into_iter().next().map(Row::Key);
                near = found.near;
                (if named { "value" } else { "row" }, found.positions)
            }
            Some(Row::Every) => (if named { "column" } else { "table" }, (1..=self.rows()).collect()),
        };
        let shown_row = shown_row.or_else(|| (selection.row() == Some(&Row::Every)).then_some(Row::Every));
        let shown_column = match &column {
            Some(name) => Some(Column::Name(name.clone())),
            None => (selection.column() == Some(&Column::Every)).then_some(Column::Every),
        };
        Ok(Selected {
            address: self.at(shown_row, shown_column),
            kind,
            column,
            positions,
            near,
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
