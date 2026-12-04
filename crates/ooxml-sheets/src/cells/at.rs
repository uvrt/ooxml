//! Owns: a sheet's cells read by their place ([`CellsAt`]): each typed when asked, as 0.1's
//! reading types it (a cell stored twice is the later), over the sheet's store with every
//! block decoded; with what a whole pass found of the sheet (its used range and merged
//! areas). What finding a detected region and clipping a defined name read, as 0.1's
//! `workbook.read` of a sheet's rows gave them.
//!
//! Must not: keep a typed cell (the store keeps the untyped ones), or follow a shared
//! formula's group (a cell read by its place says only that it holds a formula).

use super::{CellData, Pass, SheetFacts, ValueType};
use crate::store::{CellRef, Decoded, RowView};
use crate::{Area, Cell};
use std::cell::RefCell;

/// A cell's value and type, read by its place.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CellValue {
    /// The value.
    pub(crate) v: CellData,
    /// Its type.
    pub(crate) t: ValueType,
    /// Whether it holds a formula.
    pub(crate) formula: bool,
}

/// A sheet's cells, typed when read by their place.
pub(crate) struct CellsAt<'w> {
    /// The sheet's cells and the pass that types them; `None` for a sheet with no part.
    read: Option<(Decoded, RefCell<Pass<'w>>)>,
    facts: SheetFacts,
    /// The cells hidden from the model, read blank.
    hidden: Vec<Area>,
}

impl<'w> CellsAt<'w> {
    pub(super) fn new(cells: Decoded, pass: Pass<'w>, facts: SheetFacts) -> Self {
        CellsAt {
            read: Some((cells, RefCell::new(pass))),
            facts,
            hidden: Vec::new(),
        }
    }

    /// The cells of a sheet that has none (its part is missing).
    pub(crate) fn empty() -> Self {
        CellsAt {
            read: None,
            facts: SheetFacts::default(),
            hidden: Vec::new(),
        }
    }

    /// These cells with those in `hidden` (hidden from the model) read blank, as 0.1's
    /// `Workbook.read` reads them: what detection sees.
    pub(crate) fn hiding(mut self, hidden: Vec<Area>) -> Self {
        self.hidden = hidden;
        self
    }

    /// Hand `visit` each cell 0.1's reading places at `row`, with its row.
    fn cells_at<'s>(&'s self, row: u32, visit: &mut dyn FnMut(RowView<'s>, CellRef<'s>)) {
        if let Some((cells, _)) = &self.read {
            cells.cells_at(row, visit);
        }
    }

    /// The smallest area holding every cell with a value or a formula.
    pub(crate) fn used(&self) -> Option<Area> {
        self.facts.used
    }

    /// The merged areas, in the file's order.
    pub(crate) fn merges(&self) -> &[Area] {
        &self.facts.merges
    }

    /// The cell at `row` and `column`, typed, when the sheet stores it (the later of two) and
    /// it is not hidden from the model.
    pub(crate) fn cell(&self, row: u32, column: u32) -> Option<CellValue> {
        if self.hidden.iter().any(|a| a.contains(Cell { row, column })) {
            return None;
        }
        let (cells, pass) = self.read.as_ref()?;
        let mut found: Option<(RowView<'_>, CellRef<'_>)> = None;
        cells.cells_at(row, &mut |view, cell| {
            if cell.column() == column {
                found = Some((view, cell));
            }
        });
        let (view, cell) = found?;
        let hidden = view.entry.hidden();
        let typed = pass.borrow_mut().value(row, column, hidden, cell);
        Some(CellValue {
            v: typed.v,
            t: typed.t,
            formula: typed.formula.is_some(),
        })
    }

    /// Whether the cell at `row` and `column` holds nothing (not stored, or blank).
    pub(crate) fn blank(&self, row: u32, column: u32) -> bool {
        self.cell(row, column).is_none_or(|c| c.t == ValueType::Blank)
    }

    /// Whether every cell of `row` from `left` to `right` holds nothing.
    pub(crate) fn blank_across(&self, row: u32, left: u32, right: u32) -> bool {
        let mut columns = Vec::new();
        self.cells_at(row, &mut |_, cell| {
            if (left..=right).contains(&cell.column()) {
                columns.push(cell.column());
            }
        });
        columns.dedup();
        columns.iter().all(|column| self.blank(row, *column))
    }

    /// The numbers of the rows from `top` to `bottom` that hold a cell, in order.
    pub(crate) fn rows(&self, top: u32, bottom: u32) -> Vec<u32> {
        self.read
            .as_ref()
            .map_or_else(Vec::new, |(cells, _)| cells.rows_between(top, bottom))
    }
}
