//! Owns: where each shared formula group's first cells are ([`SheetStore::index_masters`],
//! [`SheetStore::master_before`]) and which cells array formulas and data tables fill
//! ([`SheetStore::blocks_into`]), so a reader that starts at a later row finds the group
//! a cell of it names, or what fills it, without passing the rows before. Each row is indexed once per store:
//! the index grows as far as readers ask.
//!
//! Must not: type a cell, or read the part further than asked.

use super::{FormulaKind, Item, Placed, SheetStore};
use crate::cells::block_of;
use crate::source::meet;
use crate::{Area, SheetsError};
use std::collections::HashMap;
use std::sync::PoisonError;

/// The shared formula groups' first cells of the rows before `next`: by group, each cell's
/// row place and its place in its block, in the order of the file.
#[derive(Debug, Default)]
pub(super) struct Masters {
    next: usize,
    by_group: HashMap<Box<str>, Vec<(usize, u32)>>,
    /// The blocks of more than one cell.
    blocks: Vec<Area>,
}

impl SheetStore {
    /// Index the shared formula groups' first cells of the rows before `upto`, those not
    /// indexed yet. A first cell is a cell on the grid whose formula is shared, names its
    /// group and holds its text.
    ///
    /// # Errors
    /// The part's XML error, met before row `upto`.
    pub(crate) fn index_masters(&self, upto: usize) -> Result<(), SheetsError> {
        let mut masters = self.masters.lock().unwrap_or_else(PoisonError::into_inner);
        if masters.next >= upto {
            return Ok(());
        }
        let from = masters.next;
        self.items_from(from, false, &mut |item| {
            let Item::Row(view) = item else { return true };
            if view.index >= upto {
                return false;
            }
            for node in view.cells().filter(|c| !c.off_grid()) {
                let Some(f) = node.formula() else { continue };
                masters.blocks.extend(block_of(&f));
                if f.kind() != FormulaKind::Shared {
                    continue;
                }
                if let (Some(_), Some(group)) = (f.text().filter(|t| !t.is_empty()), f.group()) {
                    masters
                        .by_group
                        .entry(Box::from(group))
                        .or_default()
                        .push((view.index, node.at()));
                }
            }
            true
        })?;
        masters.next = upto;
        Ok(())
    }

    /// The blocks of the rows indexed ([`Self::index_masters`]) that meet `area`.
    pub(crate) fn blocks_into(&self, area: Area) -> Vec<Area> {
        let masters = self.masters.lock().unwrap_or_else(PoisonError::into_inner);
        let blocks = masters.blocks.iter().filter(|block| meet(**block, area));
        blocks.copied().collect()
    }

    /// The last first cell of `group` in the rows before `before` (indexed first with
    /// [`Self::index_masters`]): its row's block and its row's place in it, and its place in
    /// the block.
    pub(crate) fn master_before(&self, group: &str, before: usize) -> Option<(Placed, usize, u32)> {
        let (row, at) = {
            let masters = self.masters.lock().unwrap_or_else(PoisonError::into_inner);
            let cells = masters.by_group.get(group)?;
            let end = cells.partition_point(|(row, _)| *row < before);
            *cells.get(end.checked_sub(1)?)?
        };
        let block = self.state().block_of(row)?.clone();
        let k = row - block.first;
        Some((block, k, at))
    }
}
