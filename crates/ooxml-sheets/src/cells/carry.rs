//! Owns: a sheet's facts carried from one version to the next one written from it by plain
//! cell writes ([`SheetFacts::after`]), equal to what a whole pass over the new version finds.
//!
//! What a pass finds splits in two. The root's children other than `sheetData` (merges,
//! hyperlinks, validations, the dimension, the protection, the column widths) are noted again from the written
//! root: they are few, and a write may change the dimension. The rest comes from the cells:
//! the array blocks stay as they were (no write touched one: [`SheetWrites`] holds no write
//! of an array formula, and a write inside a block carries nothing), and the used range grows
//! by each cell filled. A cell emptied on the edge of the used range, and not filled again by a
//! later write of the same edit, could shrink it, which only a whole pass can tell: nothing is
//! carried then, nor where a cell named a shared string
//! the table lacked (a string added may give it a value).
//!
//! Must not: read a row.

use super::{note_fact, SheetFacts};
use crate::items::is_main;
use crate::write::SheetWrites;
use crate::{Area, Cell};
use ooxml_xml::Element;
use std::collections::HashSet;

impl SheetFacts {
    /// The facts of the sheet these were found of, after `writes`, its root now `root`;
    /// `None` where only a whole pass can tell.
    #[must_use]
    pub fn after(&self, writes: &SheetWrites, root: &Element) -> Option<SheetFacts> {
        let cells = writes.cells.as_ref()?;
        if self.strings_missing {
            return None;
        }
        let mut used = self.used;
        // cells emptied on the edge of the used range and not filled again since
        let mut pending: HashSet<Cell> = HashSet::new();
        for &(cell, filled) in cells {
            if self.arrays.iter().any(|a| a.contains(cell)) {
                return None;
            }
            if filled {
                pending.remove(&cell);
                used = Some(grown(used, cell));
            } else if used.is_some_and(|area| on_edge(area, cell)) {
                pending.insert(cell);
            }
        }
        if !pending.is_empty() {
            return None;
        }
        Some(SheetFacts {
            used,
            arrays: self.arrays.clone(),
            ..SheetFacts::outline(root)
        })
    }

    /// What a whole pass finds of the root `root`'s children other than `sheetData` (its
    /// merged areas, rules, protection...): no cell read, so no used range, array block or
    /// missing string.
    #[must_use]
    pub(crate) fn outline(root: &Element) -> SheetFacts {
        let mut facts = SheetFacts::default();
        for child in root.child_elements().filter(|e| !is_main(e, "sheetData")) {
            note_fact(child, &mut facts);
        }
        facts
    }
}

/// `used` grown to hold `cell`.
fn grown(used: Option<Area>, cell: Cell) -> Area {
    match used {
        None => Area {
            first: cell,
            last: cell,
        },
        Some(area) => Area {
            first: Cell {
                row: area.first.row.min(cell.row),
                column: area.first.column.min(cell.column),
            },
            last: Cell {
                row: area.last.row.max(cell.row),
                column: area.last.column.max(cell.column),
            },
        },
    }
}

/// Whether `cell` is in `area` on one of its edges (emptying it may shrink the area).
fn on_edge(area: Area, cell: Cell) -> bool {
    area.contains(cell)
        && (cell.row == area.first.row
            || cell.row == area.last.row
            || cell.column == area.first.column
            || cell.column == area.last.column)
}

#[cfg(test)]
pub(super) mod tests;
