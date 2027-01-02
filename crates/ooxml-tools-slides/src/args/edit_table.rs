//! Owns: `ppt_edit_table`'s definition (pptx-agent 0.1.27's, with a cell's `symbol`: decision
//! symbol-write-2026-12-15; and `fit_rows` to an `end`, over `targets`: table-end-2026-12-29;
//! and `fit_columns` with `rest`: table-columns-2026-12-30).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditTableAction {
    SetCells,
    InsertRow,
    DeleteRow,
    InsertColumn,
    DeleteColumn,
    Merge,
    Split,
    SetWidths,
    SetHeights,
    FitColumns,
    FitRows,
    FormatCells,
    SetStyle,
    SetFlags,
}

/// Part of `ppt_edit_table`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct EditTableCells {
    /// Keeps the cell's formatting.
    #[arg(facts)]
    pub text: String,
    /// From 0.
    #[arg(minimum = 0, maximum = 10000)]
    pub row: Option<i64>,
    /// From 0.
    #[arg(minimum = 0, maximum = 10000)]
    pub col: Option<i64>,
    /// Or the row's label (first column).
    pub row_label: Option<String>,
    /// Or the column's label (header row).
    pub col_label: Option<String>,
    /// Symbol-font character before text, e.g. Wingdings 2 F098.
    pub symbol: Option<String>,
}

/// merge: the cells to join; split: a merged cell.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct EditTableSpan {
    #[arg(minimum = 0, maximum = 10000)]
    pub row: i64,
    #[arg(minimum = 0, maximum = 10000)]
    pub col: i64,
    /// merge. Default row.
    #[arg(minimum = 0, maximum = 10000)]
    pub to_row: Option<i64>,
    /// merge. Default col.
    #[arg(minimum = 0, maximum = 10000)]
    pub to_col: Option<i64>,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditTableSide {
    Top,
    Bottom,
    Left,
    Right,
    All,
}

/// Part of `ppt_edit_table`'s arguments.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct EditTableBorders {
    pub side: EditTableSide,
    /// 0 removes; with color inherit the table style's.
    #[arg(minimum = 0, maximum = 100)]
    pub width: f64,
    pub color: Option<String>,
}

/// set_flags: on or off; others stay.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct EditTableFlags {
    pub first_row: Option<bool>,
    pub last_row: Option<bool>,
    pub first_column: Option<bool>,
    pub last_column: Option<bool>,
    pub banded_rows: Option<bool>,
    pub banded_columns: Option<bool>,
}

/// `ppt_edit_table`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_edit_table",
    description = include_str!("edit_table.md"),
    group = "ppt_objects",
    mutates
)]
pub struct EditTable {
    /// Document id.
    pub doc: String,
    /// The table, e.g. 256.7 or $ref.
    #[arg(refs)]
    pub target: Option<String>,
    /// fit_rows: tables side by side that get the same rows and text size.
    #[arg(refs)]
    pub targets: Option<Vec<String>>,
    /// What to do.
    pub action: EditTableAction,
    /// set_cells: the cells.
    pub cells: Option<Vec<EditTableCells>>,
    /// set_cells: rows of d:<id> or t:<table>, from row index.
    #[arg(rename = "from", sources)]
    pub from_: Option<String>,
    /// from's columns, in order. Default all.
    pub from_columns: Option<Vec<String>>,
    /// from's header texts; [] none. Default column names.
    #[arg(facts)]
    pub header: Option<Vec<String>>,
    /// Dates of from as e.g. d mmmm yyyy or dd/mm/yyyy.
    pub date_format: Option<String>,
    /// insert_*: new row/column's position, default last; delete_*: which; set_cells from: first row.
    #[arg(minimum = 0, maximum = 10000)]
    pub index: Option<i64>,
    /// insert_*: copy this row/column's formatting.
    #[arg(minimum = 0, maximum = 10000)]
    pub like: Option<i64>,
    /// merge: the cells to join; split: a merged cell.
    pub span: Option<EditTableSpan>,
    /// set_widths/set_heights: one per column/row (or per columns/rows).
    #[arg(minimum = 0, maximum = 10000)]
    pub sizes: Option<Vec<f64>>,
    /// set_cells: also fit the written rows to their text; the table is then not returned.
    pub fit_rows: Option<bool>,
    /// fit_rows: y where the last row ends. Rows share the room; text gets smaller if it must, never larger.
    #[arg(minimum = 0, maximum = 10000, alias = "bottom")]
    pub end: Option<f64>,
    /// format_cells, set_heights, fit_rows: rows from 0. Default all.
    #[arg(minimum = 0, maximum = 10000)]
    pub rows: Option<Vec<i64>>,
    /// format_cells, set_widths, fit_columns: columns from 0. Default all.
    #[arg(minimum = 0, maximum = 10000, names_as = "from_columns")]
    pub columns: Option<Vec<i64>>,
    /// fit_columns: column that takes the width left; without it the table gets narrower, or wider if a word
    /// would be cut. fit_rows after it.
    #[arg(minimum = 0, maximum = 10000, alias = "fill_column")]
    pub rest: Option<i64>,
    /// format_cells: colour, none, or inherit (the table style's).
    pub fill: Option<String>,
    /// format_cells: borders.
    pub borders: Option<Vec<EditTableBorders>>,
    /// Table style name or id; describe lists the deck's own.
    pub style: Option<String>,
    /// set_flags: on or off; others stay.
    pub flags: Option<EditTableFlags>,
}
