//! Owns: a drawable table: its rows and columns, each cell's text, fill, spans and borders.
//!
//! Must not: lay a row out (`layout::table`), or know which cell's line an edge shows (who makes
//! the table does).

use super::{Effects, Fill, Meta, Outline, TextBody, Transform};

/// A side of a table cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellSide {
    /// Top.
    Top,
    /// Bottom.
    Bottom,
    /// Left.
    Left,
    /// Right.
    Right,
}

/// A line along a part of a merged cell's side.
#[derive(Debug, Clone, PartialEq)]
pub struct PartBorder {
    /// The side.
    pub side: CellSide,
    /// The grid column it lies along (of a left or right side the row).
    pub at: usize,
    /// The line.
    pub line: Outline,
}

/// A table cell's borders.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CellBorders {
    /// Top.
    pub top: Option<Outline>,
    /// Bottom.
    pub bottom: Option<Outline>,
    /// Left.
    pub left: Option<Outline>,
    /// Right.
    pub right: Option<Outline>,
    /// The sides that have a line for each part of their length instead.
    pub parts: Vec<PartBorder>,
}

/// A table cell.
#[derive(Debug, Clone, PartialEq)]
pub struct TableCell {
    /// Its text.
    pub text: Option<TextBody>,
    /// Its fill.
    pub fill: Option<Fill>,
    /// Its borders.
    pub borders: Option<CellBorders>,
    /// Columns spanned.
    pub grid_span: i64,
    /// Rows spanned.
    pub row_span: i64,
    /// Covered by a cell to its left.
    pub h_merge: bool,
    /// Covered by a cell above.
    pub v_merge: bool,
}

impl Default for TableCell {
    fn default() -> Self {
        TableCell {
            text: None,
            fill: None,
            borders: None,
            grid_span: 1,
            row_span: 1,
            h_merge: false,
            v_merge: false,
        }
    }
}

/// A table row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableRow {
    /// Its height, EMU (a minimum).
    pub height: f64,
    /// Its cells.
    pub cells: Vec<TableCell>,
}

/// A table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    /// Where it stands.
    pub transform: Transform,
    /// Its rows.
    pub rows: Vec<TableRow>,
    /// Its columns' widths, EMU.
    pub columns: Vec<f64>,
    /// The style's background under the cells.
    pub background: Option<Fill>,
    /// The table's effects.
    pub effects: Option<Effects>,
    /// What addresses it.
    pub meta: Meta,
}

impl Table {
    /// The width, EMU, of a cell at `column` (from 0) spanning `span` columns: theirs added up,
    /// however unequal (`powerpoint/observations/table-row-heights.json`: `merged-*`).
    #[must_use]
    pub fn cell_width(&self, column: usize, span: i64) -> f64 {
        let span = usize::try_from(span).unwrap_or(1).max(1);
        self.columns.iter().skip(column).take(span).sum()
    }
}
