//! Owns: `xlsx_format`'s definition (xlsx-agent 0.1.43's, with round 61's merge, hidden and autofilter).
//!
//! Must not: hold a handler.

use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatBorder {
    All,
    Outline,
    Top,
    Bottom,
    Left,
    Right,
    None,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatHorizontal {
    General,
    Left,
    Center,
    Right,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatVertical {
    Top,
    Center,
    Bottom,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatAutofilter {
    On,
    None,
}

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterOp {
    Eq,
    Ne,
    Gt,
    Gte,
    Lt,
    Lte,
    Begins,
    NotBegins,
    Ends,
    NotEnds,
    Contains,
    NotContains,
}

/// One item of `xlsx_format`'s `filter`: one column's criteria.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct FormatFilter {
    /// Header text or letters (C).
    pub column: String,
    /// Values shown; "" blanks.
    pub values: Option<Vec<String>>,
    pub op: Option<FilterOp>,
    pub value: Option<String>,
    pub op2: Option<FilterOp>,
    pub value2: Option<String>,
    /// Either condition; default both.
    pub or: Option<bool>,
}

/// `xlsx_format`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "xlsx_format",
    description = include_str!("format.md"),
    group = "xlsx_format",
    mutates,
    strict = false
)]
pub struct XlsxFormat {
    /// Document id.
    pub doc: String,
    /// Stock!A1:H1, Stock!D:D, Stock!1:1, t:Orders, t:Orders/header or t:Orders[Qty].
    #[arg(min_items = 1)]
    pub target: Vec<String>,
    /// Bold.
    pub bold: Option<bool>,
    /// Italic.
    pub italic: Option<bool>,
    /// Font #RRGGBB.
    pub color: Option<String>,
    /// Font points.
    pub size: Option<f64>,
    /// Font name.
    pub font: Option<String>,
    /// #RRGGBB or none.
    pub fill: Option<String>,
    /// Thin border; none removes.
    pub border: Option<FormatBorder>,
    /// Alignment.
    pub horizontal: Option<FormatHorizontal>,
    /// Alignment.
    pub vertical: Option<FormatVertical>,
    /// Wrap text.
    pub wrap: Option<bool>,
    /// Code: 0.0, #,##0.00, 0%, yyyy-mm-dd.
    pub number_format: Option<String>,
    /// false: editable when protected.
    pub locked: Option<bool>,
    /// Copy this cell's format (Stock!D2); a whole column's (Stock!D:D) with its width.
    pub like: Option<String>,
    /// A named cell style.
    pub style: Option<String>,
    /// Column width, characters.
    pub width: Option<f64>,
    /// AutoFit the columns.
    pub fit: Option<bool>,
    /// Row height, points.
    pub height: Option<f64>,
    /// First unfrozen cell (B2), or none.
    pub freeze: Option<String>,
    /// Show gridlines.
    pub gridlines: Option<bool>,
    /// true merges each target (only its first cell's value stays); false splits merged areas in it.
    pub merge: Option<bool>,
    /// Whole rows or columns: true hides, false shows.
    pub hidden: Option<bool>,
    /// AutoFilter on the header row target (or a table's); none removes it.
    pub autofilter: Option<FormatAutofilter>,
    /// Rows the AutoFilter shows: criteria per column, all met.
    pub filter: Option<Vec<FormatFilter>>,
    /// false: save filter's criteria, hide no rows (Excel's Reapply hides them).
    pub hide_rows: Option<bool>,
}
