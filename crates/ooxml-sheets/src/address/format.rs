//! Owns: the one formatter -- every address the library returns is written here, in the
//! canonical form ([`format_sheet`], [`format_cell`], [`format_range`], and `Display` for
//! each form, which [`format_address`] is):
//!
//! * a sheet bare where Excel writes it bare, else quoted, `'` doubled inside
//!   ([`quote_sheet`]); a sheet by id is `#` and its id;
//! * a cell's column letters upper case, no `$`, the row without leading zeros: `B4`;
//! * a range first corner (top left) `:` last: `A1:B4`; one cell is the cell; whole columns
//!   `A:C` and rows `2:5`; a whole sheet its sheet and `!`;
//! * a table's, name's or dataset's name as given; a region's header cell as a cell above; a
//!   key or column quoted only when it must be; a column in `[ ]` with Excel's escapes;
//! * a ref `$` and its name.
//!
//! Must not: read an address (that is `parse`'s), or write one any other way.

use super::forms::{
    Address, Column, DatasetAddress, InvalidForm, RangeAddress, RefAddress, Row, Selection, SheetRef, Span,
    TableAddress, TableBase,
};
use super::grid::{Area, Cell};
use super::names::needs_quotes;
use std::fmt::{self, Write as _};

/// The prefix of a table's, name's or region's address.
pub const TABLE_PREFIX: &str = "t:";
/// The prefix of a dataset's address.
pub const DATASET_PREFIX: &str = "d:";
/// The wildcard: every row, in a row's place; every column, in a column's.
pub const ANY: &str = "*";

/// A sheet name as an address writes it: `Stock`, `'Q3 sales'`, `'Bob''s'`.
///
/// # Errors
/// [`InvalidForm`] for an empty name.
pub fn quote_sheet(name: &str) -> Result<String, InvalidForm> {
    if name.is_empty() {
        return Err(InvalidForm("a sheet name is never empty".to_owned()));
    }
    Ok(quoted_sheet(name))
}

/// A non-empty sheet name as an address writes it.
fn quoted_sheet(name: &str) -> String {
    if needs_quotes(name) {
        quoted(name)
    } else {
        name.to_owned()
    }
}

/// `'` before and after, each `'` inside doubled.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// A sheet as an address writes it: its `name` quoted when it must be, or `#` and its `id`
/// when it has no name: `Stock`, `'Q3 sales'`, `#3`.
///
/// # Errors
/// [`InvalidForm`] without a name or an id.
pub fn format_sheet(name: Option<&str>, id: Option<u32>) -> Result<String, InvalidForm> {
    match (name, id) {
        (Some(name), _) if !name.is_empty() => Ok(quoted_sheet(name)),
        (_, Some(id)) => Ok(format!("#{id}")),
        _ => Err(InvalidForm("a sheet is written by its name or its id".to_owned())),
    }
}

/// A column's letters, 1 is `A`; any number from 1.
fn letters(column: u32) -> String {
    let mut out = Vec::new();
    let mut rest = column;
    while rest > 0 {
        let remainder = (rest - 1) % 26;
        rest = (rest - 1) / 26;
        out.push(char::from(b'A' + remainder as u8));
    }
    out.into_iter().rev().collect()
}

/// A cell's reference, `B4`.
fn cell_text(cell: Cell) -> String {
    format!("{}{}", letters(cell.column), cell.row)
}

/// A cell's address: `Stock!B4`. `sheet` is a sheet as an address writes it
/// ([`format_sheet`], [`SheetRef`]'s `Display`); `row` and `column` count from 1.
#[must_use]
pub fn format_cell(sheet: &str, row: u32, column: u32) -> String {
    format!("{sheet}!{}", cell_text(Cell { row, column }))
}

/// A cell, range or whole sheet's address: `Stock!A1:B4`, `Stock!B4` (a range of one cell),
/// `Stock!A:C` and `Stock!2:5` (the area's columns or rows), `Stock!` (no `area`, or
/// [`Span::Sheet`]). `sheet` as for [`format_cell`].
#[must_use]
pub fn format_range(sheet: &str, area: Option<Area>, span: Span) -> String {
    let place = match (area, span) {
        (None, _) | (_, Span::Sheet) => String::new(),
        (Some(area), Span::Columns) => format!("{}:{}", letters(area.first.column), letters(area.last.column)),
        (Some(area), Span::Rows) => format!("{}:{}", area.first.row, area.last.row),
        (Some(area), Span::Cells) if area.first == area.last => cell_text(area.first),
        (Some(area), Span::Cells) => format!("{}:{}", cell_text(area.first), cell_text(area.last)),
    };
    format!("{sheet}!{place}")
}

/// An address's canonical text.
#[must_use]
pub fn format_address(address: &Address) -> String {
    address.to_string()
}

/// A key (`row`) or a column after a `/`, quoted when it must be.
fn segment(value: &str, row: bool) -> String {
    if value.contains(['/', '\''])
        || value != value.trim_matches(ooxml_base::pystr::py_space)
        || value == ANY
        || (row && value.starts_with(['#', '{']))
    {
        return quoted(value);
    }
    value.to_owned()
}

/// A key in a key set, quoted when it must be.
fn set_item(value: &str) -> String {
    if value.contains(['/', '\'', ',', '{', '}'])
        || value != value.trim_matches(ooxml_base::pystr::py_space)
        || value == ANY
        || value.starts_with('#')
    {
        return quoted(value);
    }
    value.to_owned()
}

/// A column name inside `[ ]`: `'` before each `[ ] # '`, as Excel's structured references
/// escape them.
fn escape_column(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '[' | ']' | '#' | '\'') {
            out.push('\'');
        }
        out.push(c);
    }
    out
}

impl fmt::Display for Selection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(row) = &self.row else {
            return match &self.column {
                Some(Column::Name(name)) => write!(f, "[{}]", escape_column(name)),
                _ => Ok(()),
            };
        };
        f.write_char('/')?;
        match row {
            Row::Every => f.write_str(ANY)?,
            Row::Position(position) => write!(f, "#{position}")?,
            Row::Range { first, last } => {
                write!(f, "#{first}:")?;
                if let Some(last) = last {
                    write!(f, "#{last}")?;
                }
            }
            Row::Keys(keys) => {
                let items: Vec<String> = keys.iter().map(|key| set_item(key)).collect();
                write!(f, "{{{}}}", items.join(","))?;
            }
            Row::Key(key) => f.write_str(&segment(key, true))?,
        }
        match &self.column {
            Some(Column::Every) => write!(f, "/{ANY}"),
            Some(Column::Name(name)) => write!(f, "/{}", segment(name, false)),
            None => Ok(()),
        }
    }
}

impl fmt::Display for SheetRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SheetRef::Name(name) => f.write_str(&quoted_sheet(name)),
            SheetRef::Id(id) => write!(f, "#{id}"),
        }
    }
}

impl fmt::Display for RangeAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&format_range(&self.sheet.to_string(), Some(self.area), self.span))
    }
}

impl fmt::Display for TableAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(TABLE_PREFIX)?;
        match &self.base {
            TableBase::Region(region) => write!(f, "{region}")?,
            TableBase::Named {
                name,
                scope: Some(scope),
            } => write!(f, "{scope}!{name}")?,
            TableBase::Named { name, scope: None } => f.write_str(name)?,
        }
        write!(f, "{}", self.selection)
    }
}

impl fmt::Display for DatasetAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{DATASET_PREFIX}{}{}", self.id, self.selection)
    }
}

impl fmt::Display for RefAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "${}", self.name)?;
        if !self.rest.is_empty() {
            write!(f, "/{}", self.rest)?;
        }
        Ok(())
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Address::Range(range) => range.fmt(f),
            Address::Table(table) => table.fmt(f),
            Address::Dataset(dataset) => dataset.fmt(f),
            Address::Ref(reference) => reference.fmt(f),
        }
    }
}
