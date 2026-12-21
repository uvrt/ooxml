//! Owns: the blocks a sheet's array formulas fill, noted cell by cell by a pass over its rows
//! that does not read its facts ([`ArrayNotes`]): what a whole pass's facts give as
//! [`crate::cells::SheetFacts::arrays`], found as that pass finds them ([`super::facts`]'s
//! reading of a cell and `cells::whole`'s noting): a `c`'s last `f` directly in it, of kind
//! `array`, its block its `ref` (or the cell where it has none), the cell placed by 0.1's rule
//! ([`super::block::placed_in`]), off the grid left out.
//!
//! Must not: note anything else of a cell, or keep a cell.

use super::block::{placed_in, FormulaKind};
use crate::cells::area_of;
use crate::Area;

/// The array blocks noted so far, and the cell being read.
#[derive(Debug, Default)]
pub(crate) struct ArrayNotes {
    blocks: Vec<Area>,
    /// The row being read, as 0.1 numbers it.
    row: u32,
    /// The column 0.1 gave the row's cell read last.
    before: u32,
    reference: String,
    has_reference: bool,
    array: bool,
    formula_ref: String,
    has_formula_ref: bool,
}

impl ArrayNotes {
    /// A row numbered `number` (0.1's) starts.
    pub(crate) fn row(&mut self, number: u32) {
        self.row = number;
        self.before = 0;
    }

    /// A cell starts, its `r` `reference`.
    pub(crate) fn cell(&mut self, reference: Option<&str>) {
        put(&mut self.reference, &mut self.has_reference, reference);
        self.array = false;
        self.has_formula_ref = false;
    }

    /// An `f` directly in the cell starts, its `t` `kind` and its `ref` `reference`.
    pub(crate) fn formula(&mut self, kind: Option<&str>, reference: Option<&str>) {
        self.array = FormulaKind::of(kind) == FormulaKind::Array;
        put(&mut self.formula_ref, &mut self.has_formula_ref, reference);
    }

    /// The cell ends.
    pub(crate) fn cell_end(&mut self) {
        let reference = self
            .has_reference
            .then_some(self.reference.as_str())
            .filter(|r| !r.is_empty());
        let (row, column, off_grid) = placed_in(reference, self.row, self.before);
        let column = u32::try_from(column).unwrap_or(u32::MAX);
        self.before = column;
        if !self.array || off_grid {
            return;
        }
        let row = u32::try_from(row).unwrap_or(u32::MAX);
        let written = match self.has_formula_ref.then_some(self.formula_ref.as_str()) {
            Some(given) if !given.is_empty() => given.to_owned(),
            _ => crate::address::column_letters(column).unwrap_or_default() + &row.to_string(),
        };
        if let Some(block) = area_of(&written) {
            self.blocks.push(block);
        }
    }

    /// The blocks noted, in reading order.
    pub(crate) fn blocks(self) -> Vec<Area> {
        self.blocks
    }
}

/// `text` into `buffer`, and whether there is one.
fn put(buffer: &mut String, set: &mut bool, text: Option<&str>) {
    buffer.clear();
    *set = text.is_some();
    if let Some(text) = text {
        buffer.push_str(text);
    }
}
