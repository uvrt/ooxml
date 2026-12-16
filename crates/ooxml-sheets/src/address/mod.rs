//! Addresses (docs/architecture/README.md, section 3 `ooxml-sheets`: one A1 tokenizer): the
//! forms an agent names cells, ranges, tables and datasets with, read and written exactly as
//! xlsx-agent 0.1's `address.py` reads and writes them, and the grid positions beneath them.
//!
//! ```text
//! Stock!F2                     a cell
//! Stock!A1:H40                 a range;  Stock!A:A and Stock!2:5 are whole columns and rows
//! Stock!                       a whole sheet ('Q3 sales'!, #3!), clipped to its used range
//! 'Q3 sales'!B2:B9             a quoted sheet: ' around the name, '' for a quote inside
//! #3!F2                        the sheet whose sheetId is 3 (survives a rename)
//! t:Products                   a table, a defined name over a range, or a declared region
//! t:Stock!Prices               a defined name local to a sheet (Excel's own spelling)
//! t:Stock!A1                   a detected region, named by its header's first cell
//! t:Products[Price]            one column of a table, header row excluded
//! t:Products/SKU-0042/Price    the row whose key is SKU-0042, column Price
//! t:Products/'A/7'/Price       a key holding / or ' is quoted, as a sheet name is
//! t:Products/#5                the fifth data row (a position, not an id)
//! t:Products/#9:#16            data rows 9 to 16, the last included; t:Products/#9: to the last
//! t:Products/*/Price           every row's Price: a selector
//! t:Products/{SKU-0042,SKU-0043}/Price   the rows whose keys are listed: a key set
//! d:by_category                a derived dataset, its parts written as for tables
//! $step1                       a ref: a name a call gave to what it made
//! ```
//!
//! Owns, by module: the grid (`grid`: cells, areas, column letters, a chart's formula);
//! the lexical rules and sheet quoting (`names`: measured in Excel, 2026-10-27, 253 sheet
//! names); the forms as values (`forms`); the reader (`parse`); and the one formatter
//! (`format`): every address the library returns is written by it, and
//! [`canonical_address`] turns any spelling the reader accepts into that form.
//!
//! Must not: look into a workbook. Whether a sheet, table, key or column exists is the
//! workbook's to say when it resolves an address.

mod format;
mod forms;
mod grid;
pub(crate) mod names;
mod parse;

pub use format::{
    format_address, format_cell, format_range, format_sheet, quote_sheet, ANY, DATASET_PREFIX, TABLE_PREFIX,
};
pub use forms::{
    Address, Column, DatasetAddress, InvalidForm, Kind, RangeAddress, RefAddress, Row, Selection, SheetRef, Span,
    TableAddress, TableBase, WHOLE_GRID,
};
pub(crate) use grid::push_column_letters;
pub use grid::{
    column_index, column_letters, parse_formula, AddressError, Area, Cell, SheetRange, MAX_COLUMN, MAX_ROW,
};
pub use names::{is_address_name, is_dataset_id, is_name, is_ref_name, nearest, needs_quotes, MAX_NAME};
pub use parse::{canonical_address, parse_address, InvalidAddress, FORMS, MAX_SHEET_ID};
