//! Owns: what a calculation asks of a block of rows as a whole ([`Traits`]): whether its cells
//! are in order, and which hold the text of a shared group or fill cells beside their own. Kept
//! with the block, so that it is found once for every version of the sheet that holds the block.
//!
//! Must not: know where the block is in its sheet.

use super::{FormulaKind, RowBlock};

/// What a block's cells are, together; see the module.
#[derive(Debug)]
pub(crate) struct Traits {
    /// Whether each row's number is past the one before, and each cell is on the grid, in its own
    /// row, its column past the one before.
    pub(crate) ordered: bool,
    /// The first cells of its shared groups, by their place: each names its group and holds its
    /// text.
    pub(crate) masters: Box<[u32]>,
    /// The cells of its array formulas and data tables, by their place.
    pub(crate) filling: Box<[u32]>,
}

impl Traits {
    pub(super) fn of(block: &RowBlock) -> Traits {
        let (mut ordered, mut masters, mut filling) = (true, Vec::new(), Vec::new());
        let mut last = 0;
        for view in (0..block.rows()).filter_map(|k| block.row(0, k)) {
            let number = view.entry.number();
            ordered &= last < number;
            last = number;
            let mut column = 0;
            for cell in view.cells() {
                ordered &= !cell.off_grid() && cell.row(view.entry) == number && column < cell.column();
                column = cell.column();
                let Some(formula) = cell.formula().filter(|_| !cell.off_grid()) else {
                    continue;
                };
                match formula.kind() {
                    FormulaKind::Array | FormulaKind::DataTable => filling.push(cell.at()),
                    FormulaKind::Shared if formula.text().is_some() && formula.group().is_some() => {
                        masters.push(cell.at());
                    }
                    FormulaKind::Shared | FormulaKind::Normal => {}
                }
            }
        }
        Traits {
            ordered,
            masters: masters.into(),
            filling: filling.into(),
        }
    }

    /// The bytes it takes.
    pub(super) fn bytes(&self) -> usize {
        (self.masters.len() + self.filling.len()) * 4
    }
}
