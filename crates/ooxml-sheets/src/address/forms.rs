//! Owns: the address forms an agent names cells, ranges, tables and datasets with, as
//! values -- [`Address`] and its four kinds ([`RangeAddress`], [`TableAddress`],
//! [`DatasetAddress`], [`RefAddress`]), the sheet they are on ([`SheetRef`]) and what part of
//! a table or dataset they select ([`Selection`]) -- each checked when built, as xlsx-agent
//! 0.1's dataclasses check theirs, so that every value can be written as an address.
//!
//! Must not: read or write text: `parse` reads an address and `format`
//! writes one, the only writer.

use super::grid::{Area, Cell, MAX_COLUMN, MAX_ROW};
use super::names::{cells, is_dataset_id, is_ref_name, not_in_name, REF_PATTERN};
use std::fmt;
use thiserror::Error;

/// A value no address can say, refused where it is built (0.1's `ValueError`).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct InvalidForm(pub String);

fn refuse<T>(message: &str) -> Result<T, InvalidForm> {
    Err(InvalidForm(message.to_owned()))
}

/// What the address names, as 0.1's `kind` says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// One cell: `Stock!F2`.
    Cell,
    /// A rectangle, whole columns or whole rows: `Stock!A1:H40`, `Stock!A:C`.
    Range,
    /// A whole sheet: `Stock!`.
    Sheet,
    /// A table or a defined name, whole: `t:Products`.
    Table,
    /// A detected region, whole: `t:Stock!A1`.
    Region,
    /// A column of a table or dataset: `t:Products[Price]`.
    Column,
    /// A row: `t:Products/SKU-0042`.
    Row,
    /// Rows by a key set or a row range: `t:Products/#9:#16`.
    Rows,
    /// One value: `t:Products/SKU-0042/Price`.
    Value,
    /// A column's values in a key set or row range: `t:Products/#9:#16/Price`.
    Values,
    /// A derived dataset, whole: `d:by_category`.
    Dataset,
    /// A ref: `$step1`.
    Ref,
}

impl Kind {
    /// The kind's name, as 0.1 spells it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Cell => "cell",
            Kind::Range => "range",
            Kind::Sheet => "sheet",
            Kind::Table => "table",
            Kind::Region => "region",
            Kind::Column => "column",
            Kind::Row => "row",
            Kind::Rows => "rows",
            Kind::Value => "value",
            Kind::Values => "values",
            Kind::Dataset => "dataset",
            Kind::Ref => "ref",
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which sheet: by name (as the workbook spells it) or by id (its `sheetId`, an
/// `xsd:unsignedInt`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SheetRef {
    /// By name, never empty.
    Name(String),
    /// By `sheetId`.
    Id(u32),
}

impl SheetRef {
    /// A sheet by name.
    ///
    /// # Errors
    /// [`InvalidForm`] for an empty name.
    pub fn named(name: &str) -> Result<SheetRef, InvalidForm> {
        if name.is_empty() {
            return refuse("a sheet name is a non-empty string");
        }
        Ok(SheetRef::Name(name.to_owned()))
    }

    /// The name, when the sheet is named by one.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match self {
            SheetRef::Name(name) => Some(name),
            SheetRef::Id(_) => None,
        }
    }
}

/// How a [`RangeAddress`] spans the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Span {
    /// A rectangle of cells.
    Cells,
    /// Whole columns, `A:C`: rows 1 to [`MAX_ROW`].
    Columns,
    /// Whole rows, `2:5`: columns 1 to [`MAX_COLUMN`].
    Rows,
    /// The whole sheet, `Stock!`: the whole grid.
    Sheet,
}

impl Span {
    /// The span's name, as 0.1 spells it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Span::Cells => "cells",
            Span::Columns => "columns",
            Span::Rows => "rows",
            Span::Sheet => "sheet",
        }
    }
}

/// The whole grid, `A1:XFD1048576`: what a whole sheet's area is.
pub const WHOLE_GRID: Area = Area {
    first: Cell { row: 1, column: 1 },
    last: Cell {
        row: MAX_ROW,
        column: MAX_COLUMN,
    },
};

/// A cell, a range or a whole sheet: `Stock!F2`, `Stock!A1:H40`, `#3!A:A`, `Stock!`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RangeAddress {
    pub(super) sheet: SheetRef,
    pub(super) area: Area,
    pub(super) span: Span,
}

impl RangeAddress {
    /// The cells of `area` on `sheet`, as `span` spans them.
    ///
    /// # Errors
    /// [`InvalidForm`] for an area off the grid or the wrong way round, or one that is not
    /// what its span says (whole columns run from row 1 to the last row, and so on).
    pub fn new(sheet: SheetRef, area: Area, span: Span) -> Result<RangeAddress, InvalidForm> {
        let (first, last) = (area.first, area.last);
        if !(1 <= first.row && first.row <= last.row && last.row <= MAX_ROW)
            || !(1 <= first.column && first.column <= last.column && last.column <= MAX_COLUMN)
        {
            return refuse("the area is not a rectangle on the sheet");
        }
        match span {
            Span::Columns if (first.row, last.row) != (1, MAX_ROW) => {
                refuse("whole columns run from row 1 to the last row")
            }
            Span::Rows if (first.column, last.column) != (1, MAX_COLUMN) => {
                refuse("whole rows run from column A to the last column")
            }
            Span::Sheet if area != WHOLE_GRID => refuse("a whole sheet is the whole grid, A1 to XFD1048576"),
            _ => Ok(RangeAddress { sheet, area, span }),
        }
    }

    /// The sheet.
    #[must_use]
    pub fn sheet(&self) -> &SheetRef {
        &self.sheet
    }

    /// The cells: the whole grid for a whole sheet, all rows of whole columns, and so on.
    #[must_use]
    pub fn area(&self) -> Area {
        self.area
    }

    /// How it spans the grid.
    #[must_use]
    pub fn span(&self) -> Span {
        self.span
    }

    /// [`Kind::Cell`], [`Kind::Range`] or [`Kind::Sheet`].
    #[must_use]
    pub fn kind(&self) -> Kind {
        match self.span {
            Span::Sheet => Kind::Sheet,
            Span::Cells if self.area.first == self.area.last => Kind::Cell,
            _ => Kind::Range,
        }
    }

    /// The cell of a one-cell address.
    #[must_use]
    pub fn cell(&self) -> Option<Cell> {
        (self.kind() == Kind::Cell).then_some(self.area.first)
    }

    /// The same cells, with the sheet named as `sheet` names it (by id or by name).
    #[must_use]
    pub fn on(&self, sheet: SheetRef) -> RangeAddress {
        RangeAddress { sheet, ..self.clone() }
    }

    /// The cells meant, given the sheet's used range: whole columns, rows and sheets clipped
    /// to it (`None` when they miss it, or the sheet is empty); a rectangle of cells as it
    /// is, used range or not.
    #[must_use]
    pub fn clipped(&self, used: Option<Area>) -> Option<Area> {
        if self.span == Span::Cells {
            return Some(self.area);
        }
        let used = used?;
        let first = Cell {
            row: self.area.first.row.max(used.first.row),
            column: self.area.first.column.max(used.first.column),
        };
        let last = Cell {
            row: self.area.last.row.min(used.last.row),
            column: self.area.last.column.min(used.last.column),
        };
        (first.row <= last.row && first.column <= last.column).then_some(Area { first, last })
    }
}

/// A row of a table or dataset, as an address selects it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Row {
    /// By key: `/SKU-0042`.
    Key(String),
    /// By position, from 1: `/#5`.
    Position(u32),
    /// The rows whose keys are listed, in that order, each once, two or more: `/{a,b}`.
    Keys(Vec<String>),
    /// Data rows `first` to `last` by position, the last included (`None` for to the last
    /// row): `/#9:#16`, `/#9:`.
    Range {
        /// The first row, from 1.
        first: u32,
        /// The last row, after the first; `None` for the table's last.
        last: Option<u32>,
    },
    /// Every row: `/*`.
    Every,
}

/// A column of a table or dataset, as an address selects it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Column {
    /// By name: `[Price]` or `/Price`.
    Name(String),
    /// Every column, after a row: `/SKU-0042/*`.
    Every,
}

/// What a table or dataset address selects: nothing (the whole), a column, a row, or both.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Selection {
    pub(super) row: Option<Row>,
    pub(super) column: Option<Column>,
}

impl Selection {
    /// `row` and `column`, checked as 0.1 checks them.
    ///
    /// # Errors
    /// [`InvalidForm`]: a row range off the rows or not running forward, `*` for every
    /// column without a row, a key set of fewer than two keys or with an empty or repeated
    /// one, an empty key or column, a position off the rows.
    pub fn new(row: Option<Row>, column: Option<Column>) -> Result<Selection, InvalidForm> {
        if let Some(Row::Range { first, last }) = &row {
            let on_rows = |n: u32| (1..=MAX_ROW).contains(&n);
            if !on_rows(*first) || !last.is_none_or(on_rows) {
                return Err(InvalidForm(format!(
                    "a row range is (first, last), whole numbers from 1 to {MAX_ROW}, last None for to the last row"
                )));
            }
            if last.is_some_and(|last| last <= *first) {
                return refuse(
                    "a row range runs from its first row to a later last (one row is written as a position)",
                );
            }
        }
        if column == Some(Column::Every) && row.is_none() {
            return refuse("* for every column follows a row (t:Products/SKU-0042/*), in place of a column");
        }
        if let Some(Row::Keys(keys)) = &row {
            if keys.len() < 2 || keys.iter().any(String::is_empty) {
                return refuse("a key set holds two or more non-empty keys (one key is written as a key)");
            }
            let mut seen = std::collections::HashSet::new();
            if !keys.iter().all(|key| seen.insert(key)) {
                return refuse("a key set lists each key once");
            }
        }
        if column == Some(Column::Name(String::new())) {
            return refuse("a column name is a non-empty string");
        }
        if row == Some(Row::Key(String::new())) {
            return refuse("a key is a non-empty string");
        }
        if let Some(Row::Position(position)) = row {
            if !(1..=MAX_ROW).contains(&position) {
                return Err(InvalidForm(format!(
                    "a row position is a whole number from 1 to {MAX_ROW}"
                )));
            }
        }
        Ok(Selection { row, column })
    }

    /// The row selected, if any.
    #[must_use]
    pub fn row(&self) -> Option<&Row> {
        self.row.as_ref()
    }

    /// The column selected, if any.
    #[must_use]
    pub fn column(&self) -> Option<&Column> {
        self.column.as_ref()
    }

    /// What is selected, `None` for the whole: a selector is what it covers.
    fn selected(&self) -> Option<Kind> {
        let named_column = matches!(self.column, Some(Column::Name(_)));
        match self.row {
            Some(Row::Keys(_) | Row::Range { .. }) => Some(if named_column { Kind::Values } else { Kind::Rows }),
            Some(Row::Key(_) | Row::Position(_)) => Some(if named_column { Kind::Value } else { Kind::Row }),
            _ => named_column.then_some(Kind::Column),
        }
    }

    /// Names all of the table or dataset: no column or row, or `*` for both.
    #[must_use]
    pub fn is_whole(&self) -> bool {
        self.selected().is_none()
    }

    /// Holds a `*`.
    #[must_use]
    pub fn is_selector(&self) -> bool {
        self.row == Some(Row::Every) || self.column == Some(Column::Every)
    }
}

/// What a table address names before its selection.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TableBase {
    /// A table, a defined name or a declared region (`t:Products`), or a defined name local
    /// to a sheet (`t:Stock!Prices`: `scope` is the sheet).
    Named {
        /// The name, as given.
        name: String,
        /// The sheet a sheet-scoped name is local to.
        scope: Option<SheetRef>,
    },
    /// A detected region, by its header's first cell: `t:Stock!A1`.
    Region(RangeAddress),
}

/// A table, a defined name, a declared or detected region, with what it selects:
/// `t:Products`, `t:Stock!Prices`, `t:Stock!A1`, `t:Products/SKU-0042/Price`.
///
/// Building one does not say whether the name is a table, a name or a region, nor whether
/// the key and column exist: the workbook resolves it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TableAddress {
    pub(super) base: TableBase,
    pub(super) selection: Selection,
}

impl TableAddress {
    /// `selection` of `base`.
    ///
    /// # Errors
    /// [`InvalidForm`] for a name an address cannot hold, a sheet-scoped name that is a cell
    /// reference, or a region named by more than one cell.
    pub fn new(base: TableBase, selection: Selection) -> Result<TableAddress, InvalidForm> {
        match &base {
            TableBase::Named { name, scope } => {
                check_name(name, "a table name")?;
                if scope.is_some() && cells(name).is_some() {
                    return refuse("a sheet-scoped name is never a cell reference");
                }
            }
            TableBase::Region(region) => {
                if region.kind() != Kind::Cell {
                    return refuse("a detected region is named by one cell, its header's first");
                }
            }
        }
        Ok(TableAddress { base, selection })
    }

    /// What it names.
    #[must_use]
    pub fn base(&self) -> &TableBase {
        &self.base
    }

    /// What it selects.
    #[must_use]
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// The table, name or region's name; `None` for a detected region.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match &self.base {
            TableBase::Named { name, .. } => Some(name),
            TableBase::Region(_) => None,
        }
    }

    /// Named by a header cell (`t:Stock!A1`), not by a name.
    #[must_use]
    pub fn is_region(&self) -> bool {
        matches!(self.base, TableBase::Region(_))
    }

    /// What it names: [`Kind::Table`] or [`Kind::Region`] for the whole, else what the
    /// selection selects.
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.selection
            .selected()
            .unwrap_or(if self.is_region() { Kind::Region } else { Kind::Table })
    }

    /// The table, name or region itself, without a column, row or selector.
    #[must_use]
    pub fn whole(&self) -> TableAddress {
        TableAddress {
            base: self.base.clone(),
            selection: Selection::default(),
        }
    }
}

/// A derived dataset in the session, with what it selects: `d:by_category`,
/// `d:by_category[average]`, `d:by_category/Hardware/average`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DatasetAddress {
    pub(super) id: String,
    pub(super) selection: Selection,
}

/// What a dataset id is, in a refusal.
pub(super) const DATASET_ID_RULE: &str =
    "a dataset id is a letter or _, then letters, digits, _ . or -; at most 64 characters";

impl DatasetAddress {
    /// `selection` of the dataset `id`.
    ///
    /// # Errors
    /// [`InvalidForm`] for an id that is not a dataset id.
    pub fn new(id: &str, selection: Selection) -> Result<DatasetAddress, InvalidForm> {
        if !is_dataset_id(id) {
            return refuse(DATASET_ID_RULE);
        }
        Ok(DatasetAddress {
            id: id.to_owned(),
            selection,
        })
    }

    /// The dataset's id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// What it selects.
    #[must_use]
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// [`Kind::Dataset`] for the whole, else what the selection selects.
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.selection.selected().unwrap_or(Kind::Dataset)
    }
}

/// A ref, `$step1`: a name an earlier call gave to an address it made. `rest` is what
/// follows a `/` after the name, as written (`$step1/SKU-0042/Price`); the tool layer puts
/// the ref's address in its place.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RefAddress {
    pub(super) name: String,
    pub(super) rest: String,
}

impl RefAddress {
    /// The ref `name`, with `rest` after it.
    ///
    /// # Errors
    /// [`InvalidForm`] for a name that is not a ref's.
    pub fn new(name: &str, rest: &str) -> Result<RefAddress, InvalidForm> {
        if !is_ref_name(name) {
            return Err(InvalidForm(format!("a ref's name matches {REF_PATTERN}")));
        }
        Ok(RefAddress {
            name: name.to_owned(),
            rest: rest.to_owned(),
        })
    }

    /// The ref's name, without `$`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What follows the name's `/`, as written; empty when nothing does.
    #[must_use]
    pub fn rest(&self) -> &str {
        &self.rest
    }
}

/// Any address.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Address {
    /// A cell, range or whole sheet.
    Range(RangeAddress),
    /// A table, name or region, or part of one.
    Table(TableAddress),
    /// A dataset, or part of one.
    Dataset(DatasetAddress),
    /// A ref.
    Ref(RefAddress),
}

impl Address {
    /// What it names.
    #[must_use]
    pub fn kind(&self) -> Kind {
        match self {
            Address::Range(range) => range.kind(),
            Address::Table(table) => table.kind(),
            Address::Dataset(dataset) => dataset.kind(),
            Address::Ref(_) => Kind::Ref,
        }
    }
}

/// `name` as a table name in an address (`what` says which name, in the refusal).
fn check_name(name: &str, what: &str) -> Result<(), InvalidForm> {
    if name.is_empty() || name.starts_with('#') || name.chars().any(not_in_name) {
        return Err(InvalidForm(format!(
            "{what} is non-empty, does not start with #, and has no spaces and none of [ ] / ! '"
        )));
    }
    Ok(())
}
