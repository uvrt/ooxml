//! Owns: which cells without a formula of their own an array formula, a spill or a data table
//! fills, as a pass over a sheet meets them ([`Fills`]): Excel saves their values as any others,
//! and they are as old as the value of the block's first cell ([`Filled`]).
//!
//! A block is known from its first cell on: in a sheet whose rows are out of order, which Excel
//! does not write, a cell before it is taken for one of its own.
//!
//! Must not: say whether a value is old ([`crate::calculated::Serving`] does).

use crate::store::{FormulaKind, FormulaRef};
use crate::{Area, Cell};

/// What a cell without a formula of its own has of a block that fills it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filled {
    /// Its saved value, of the block whose first cell this is.
    By(Cell),
    /// None: an edit may have outdated the first cell's, and so this one's is taken out.
    Outdated,
}

/// The blocks a pass has met.
#[derive(Debug, Default)]
pub(super) struct Fills {
    /// Those that may go on below the last row asked for.
    open: Vec<Area>,
    past: Vec<Area>,
    row: u32,
}

/// The cells `formula` fills, where they are more than its own.
pub(crate) fn block_of(formula: &FormulaRef<'_>) -> Option<Area> {
    let fills = matches!(formula.kind(), FormulaKind::Array | FormulaKind::DataTable);
    let area = formula.reference().filter(|_| fills).and_then(super::area_of)?;
    (area.first != area.last).then_some(area)
}

impl Fills {
    pub(super) fn add(&mut self, block: Area) {
        self.open.push(block);
    }

    /// What fills `cell`: asked row by row, it looks at the blocks of its row alone.
    pub(super) fn of(&mut self, cell: Cell) -> Option<Filled> {
        if cell.row > self.row {
            self.row = cell.row;
            let past = &mut self.past;
            self.open.retain(|block| {
                let goes_on = block.last.row >= cell.row;
                past.extend((!goes_on).then_some(*block));
                goes_on
            });
        }
        let before: &[Area] = if cell.row < self.row { &self.past } else { &[] };
        let mut blocks = self.open.iter().chain(before);
        let block = blocks.find(|block| block.contains(cell))?;
        Some(Filled::By(block.first))
    }
}
