//! Owns: `xlsx_set_cells`'s definition (xlsx-agent 0.1.43's, with round 61's `comment`:
//! decision xlsx-cell-notes-2026-12-11).
//!
//! `cells` is a typed field ([`CellsIn`], phase 5, A3f).
//!
//! Must not: hold a handler.

use super::cells_in::CellsIn;
use ooxml_tools::typed::TypedField;
use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetCellsExpect {
    Empty,
    Blank,
    Text,
    Number,
    Bool,
    Error,
    Formula,
}

/// A cell's note (round 61, #9): its text ("" removes it) and author.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetCellsComment {
    pub text: String,
    /// Default: the note's own (new: none).
    pub author: Option<String>,
}

/// One item of `xlsx_set_cells`'s `SetCellsCells`: the definition's (the items are read as
/// [`CellsIn`]).
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetCellsCells {
    /// A cell with its sheet (Stock!D10), or a value by row key (t:stock/P-7/Quantity).
    pub address: String,
    pub text: Option<String>,
    pub number: Option<f64>,
    pub bool: Option<bool>,
    pub date: Option<String>,
    /// A date format to give the cell: yyyy-mm-dd.
    pub format: Option<String>,
    pub formula: Option<String>,
    /// true: remove the value, keep the format.
    pub blank: Option<bool>,
    /// **bold**, *italic*, ~~strike~~, lines, - and 1. lists.
    pub markdown: Option<String>,
    /// The cell's type now, else refused.
    pub expect: Option<SetCellsExpect>,
    /// Its value now as read (dates YYYY-MM-DD), else refused.
    pub expect_value: Option<String>,
    /// New key (t:...): the free capacity row it starts in.
    pub row: Option<i64>,
    /// The cell's note, with or without a value; text "" removes it.
    pub comment: Option<SetCellsComment>,
}

/// `xlsx_set_cells`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "xlsx_set_cells",
    description = include_str!("set_cells.md"),
    group = "xlsx_edit",
    mutates
)]
pub struct XlsxSetCells {
    /// Document id.
    pub doc: String,
    /// At most {max_cells_per_write}.
    #[arg(min_items = 1)]
    pub cells: TypedField<CellsIn>,
    /// Write over cells holding a formula. Default false.
    pub replace_formulas: Option<bool>,
    /// The doc's version you read; refused if it changed.
    pub revision: Option<i64>,
}
