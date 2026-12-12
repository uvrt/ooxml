//! Owns: `xlsx_rows_columns`'s definition (round 61: no 0.1 tool had one; 0.1's
//! `Workbook.insert_rows` and its kin were Python only).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowsColumnsAction {
    Insert,
    Delete,
    Move,
}

/// `xlsx_rows_columns`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "xlsx_rows_columns",
    description = include_str!("rows_columns.md"),
    group = "xlsx_edit",
    mutates,
    strict = false
)]
pub struct XlsxRowsColumns {
    /// Document id.
    pub doc: String,
    /// What to do.
    pub action: RowsColumnsAction,
    /// The sheet: its name or #id.
    pub sheet: String,
    /// C, C:E, 5 or 5:7. insert: that many before the first. delete: several allowed.
    #[arg(single_as_list, min_items = 1)]
    pub lines: Vec<String>,
    /// move: the column or row the lines go before.
    pub before: Option<String>,
    /// move: lines' span in a new order, instead of before (C, A, B for A:C).
    #[arg(single_as_list)]
    pub order: Option<Vec<String>>,
}
