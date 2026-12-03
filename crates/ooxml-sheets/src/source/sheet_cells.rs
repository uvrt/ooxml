//! Owns: one sheet's cells, read once in one pass of the reader ([`crate::cells::read_cells`])
//! and held by row ([`SheetCells`]), with what the pass found of the sheet (its used range and
//! merged areas): what finding a detected region and clipping a defined name read, as 0.1's
//! `workbook.read` of a sheet's rows gave them.
//!
//! Must not: read the sheet again, or type a cell (the reader types it).

use crate::book::SheetEntry;
use crate::cells::{read_cells, ReadSettings, SheetFacts, TypedCell, ValueType};
use crate::{Area, SheetsError, Workbook};
use std::collections::BTreeMap;

/// A sheet's stored cells by row, each row's by column (one per cell: a cell stored twice is
/// the later), and its used range and merged areas.
#[derive(Debug, Default)]
pub(crate) struct SheetCells {
    rows: BTreeMap<u32, Vec<TypedCell>>,
    facts: SheetFacts,
}

impl SheetCells {
    /// Every cell `sheet` stores, read with `settings`.
    ///
    /// # Errors
    /// The sheet's, the shared strings' or the styles' XML error.
    pub(crate) fn read(
        workbook: &Workbook,
        sheet: &SheetEntry,
        settings: &ReadSettings,
    ) -> Result<SheetCells, SheetsError> {
        let mut rows: BTreeMap<u32, Vec<TypedCell>> = BTreeMap::new();
        let facts = read_cells(workbook, sheet, settings, &mut |cell| {
            rows.entry(cell.cell.row).or_default().push(cell);
            true
        })?;
        for row in rows.values_mut() {
            row.sort_by_key(|c| c.cell.column);
            row.reverse();
            row.dedup_by_key(|c| c.cell.column);
            row.reverse();
        }
        Ok(SheetCells { rows, facts })
    }

    /// The smallest area holding every cell with a value or a formula.
    pub(crate) fn used(&self) -> Option<Area> {
        self.facts.used
    }

    /// The merged areas, in the file's order.
    pub(crate) fn merges(&self) -> &[Area] {
        &self.facts.merges
    }

    /// The cell at `row` and `column`, when the sheet stores it.
    pub(crate) fn cell(&self, row: u32, column: u32) -> Option<&TypedCell> {
        let cells = self.rows.get(&row)?;
        cells
            .binary_search_by_key(&column, |c| c.cell.column)
            .ok()
            .and_then(|i| cells.get(i))
    }

    /// Whether the cell at `row` and `column` holds nothing (not stored, or blank).
    pub(crate) fn blank(&self, row: u32, column: u32) -> bool {
        self.cell(row, column).is_none_or(|c| c.t == ValueType::Blank)
    }

    /// Whether every cell of `row` from `left` to `right` holds nothing.
    pub(crate) fn blank_across(&self, row: u32, left: u32, right: u32) -> bool {
        self.rows.get(&row).is_none_or(|cells| {
            cells
                .iter()
                .filter(|c| (left..=right).contains(&c.cell.column))
                .all(|c| c.t == ValueType::Blank)
        })
    }

    /// The rows the sheet stores from `top` to `bottom`, in order, each with its cells.
    pub(crate) fn rows(&self, top: u32, bottom: u32) -> impl Iterator<Item = (u32, &[TypedCell])> {
        self.rows
            .range(top..=bottom.max(top))
            .filter(move |(row, _)| **row <= bottom)
            .map(|(row, cells)| (*row, cells.as_slice()))
    }
}
