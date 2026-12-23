//! Owns: one sheet's cells as a calculation reads them ([`Grid`]): the cell at a place, or the
//! first stored after it, by binary search in the store's rows (a sheet out of order through
//! an index of its own, the later of two cells at one place kept, as every read keeps it); each
//! formula's number; where each shared formula's text is, read once for its whole group; and
//! the blocks array formulas and data tables fill.
//!
//! Must not: type a value, or keep a cell the store holds.

use crate::cells::area_of;
use crate::items::is_main;
use crate::store::{CellRef, Decoded, FormulaKind, FormulaRef, RowBlock, SheetStore};
use crate::{Area, Cell, SheetsError};
use ooxml_formula::Formula;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// A stored cell and its place.
#[derive(Clone, Copy)]
pub(super) struct Found<'g> {
    pub(super) at: Cell,
    /// Its block, and its place in it.
    pub(super) place: (usize, u32),
    pub(super) cell: CellRef<'g>,
}

/// The first cell of a shared formula's group.
pub(super) struct Master {
    place: (usize, u32),
    pub(super) at: Cell,
    /// The group's formula, once read.
    pub(super) formula: OnceLock<Arc<Formula>>,
}

/// Cells an array formula or a data table fills.
pub(super) struct Block {
    pub(super) area: Area,
    pub(super) kind: &'static str,
    /// Whether its first cell has a saved value, and so its others have theirs.
    pub(super) saved: bool,
}

pub(super) struct Grid {
    cells: Decoded,
    /// How many formulas the blocks before each hold.
    before: Vec<u32>,
    /// Every cell's row, column and place, for a sheet whose rows or cells are out of order.
    order: Option<Vec<(Cell, (usize, u32))>>,
    masters: HashMap<Box<str>, Vec<Master>>,
    /// The blocks of more than one cell.
    pub(super) blocks: Vec<Block>,
    /// Whether Excel calculates it by Lotus 1-2-3's rules.
    pub(super) transition: bool,
}

/// What an array formula or a data table is called as a reason; `None` for another formula.
pub(super) fn filling(formula: &FormulaRef<'_>) -> Option<&'static str> {
    match formula.kind() {
        FormulaKind::Array => Some("array_formula"),
        FormulaKind::DataTable => Some("data_table"),
        FormulaKind::Normal | FormulaKind::Shared => None,
    }
}

/// Every cell on the grid of `blocks`, in the order of the file.
fn every(blocks: &[Arc<RowBlock>]) -> impl Iterator<Item = Found<'_>> {
    blocks.iter().enumerate().flat_map(|(n, block)| {
        let rows = (0..block.rows()).filter_map(move |k| block.row(k));
        rows.flat_map(move |view| {
            let cells = view.cells().filter(|c| !c.off_grid());
            cells.map(move |cell| Found {
                at: Cell {
                    row: cell.row(view.entry),
                    column: cell.column(),
                },
                place: (n, cell.at()),
                cell,
            })
        })
    })
}

impl Grid {
    /// The cells of `store`, read to its end.
    ///
    /// # Errors
    /// The part's XML error.
    pub(super) fn new(store: &Arc<SheetStore>) -> Result<Grid, SheetsError> {
        let cells = store.decoded()?;
        let mut grid = Grid {
            before: Vec::with_capacity(cells.blocks().len()),
            order: None,
            masters: HashMap::new(),
            blocks: Vec::new(),
            transition: store.others().iter().any(|(_, element)| {
                is_main(element, "sheetPr") && crate::book::on(element.attribute(None, "transitionEvaluation"))
            }),
            cells,
        };
        let mut formulas = 0;
        for block in grid.cells.blocks() {
            grid.before.push(formulas);
            formulas += u32::try_from(block.formulas()).unwrap_or(u32::MAX);
        }
        let mut last = None;
        let mut ordered = grid.rows_ascend();
        for found in every(grid.cells.blocks()) {
            ordered &= last.is_none_or(|before| before < (found.at.row, found.at.column));
            last = Some((found.at.row, found.at.column));
            let Some(formula) = found.cell.formula() else { continue };
            if let Some(kind) = filling(&formula) {
                let area = formula.reference().and_then(area_of);
                if let Some(area) = area.filter(|a| a.first != a.last) {
                    grid.blocks.push(Block {
                        area,
                        kind,
                        saved: found.cell.v().is_some(),
                    });
                }
            } else if let (FormulaKind::Shared, Some(_), Some(group)) = (
                formula.kind(),
                formula.text().filter(|t| !t.is_empty()),
                formula.group(),
            ) {
                grid.masters.entry(group.into()).or_default().push(Master {
                    place: found.place,
                    at: found.at,
                    formula: OnceLock::new(),
                });
            }
        }
        if !ordered {
            let mut order: Vec<_> = every(grid.cells.blocks()).map(|f| (f.at, f.place)).collect();
            order.sort_by_key(|(at, place)| (at.row, at.column, std::cmp::Reverse(*place)));
            order.dedup_by_key(|(at, _)| *at);
            grid.order = Some(order);
        }
        Ok(grid)
    }

    /// Whether every row's number is past the one before, and its cells are in it.
    fn rows_ascend(&self) -> bool {
        let mut last = 0;
        self.cells.blocks().iter().all(|block| {
            (0..block.rows()).filter_map(|k| block.row(k)).all(|view| {
                let (before, number) = (last, view.entry.number());
                last = number;
                before < number && view.cells().all(|c| !c.off_grid() && c.row(view.entry) == number)
            })
        })
    }

    /// The bytes it takes beside the store's.
    pub(super) fn bytes(&self) -> usize {
        let order = self.order.as_ref().map_or(0, Vec::capacity);
        self.before.capacity() * 4
            + order * size_of::<(Cell, (usize, u32))>()
            + self.blocks.capacity() * size_of::<Block>()
            + self.masters.len() * 64
            + self
                .masters
                .values()
                .map(|m| m.capacity() * size_of::<Master>())
                .sum::<usize>()
    }

    /// The first stored cell at `from` or after it, row by row.
    pub(super) fn at_or_after(&self, from: Cell) -> Option<Found<'_>> {
        let blocks = self.cells.blocks();
        if let Some(order) = &self.order {
            let next = order.partition_point(|(at, _)| (at.row, at.column) < (from.row, from.column));
            let (at, place) = *order.get(next)?;
            let cell = blocks.get(place.0)?.cell(place.1);
            return Some(Found { at, place, cell });
        }
        let first = blocks.partition_point(|b| b.entries().last().is_some_and(|e| e.number() < from.row));
        for (n, block) in blocks.iter().enumerate().skip(first) {
            let row = block.entries().partition_point(|e| e.number() < from.row);
            for view in (row..block.rows()).filter_map(|k| block.row(k)) {
                let row = view.entry.number();
                let column = if row == from.row { from.column } else { 1 };
                if let Some(cell) = view.at_or_after(column) {
                    return Some(Found {
                        at: Cell {
                            row,
                            column: cell.column(),
                        },
                        place: (n, cell.at()),
                        cell,
                    });
                }
            }
        }
        None
    }

    /// The cell stored at `at`.
    pub(super) fn at(&self, at: Cell) -> Option<Found<'_>> {
        self.at_or_after(at).filter(|found| found.at == at)
    }

    /// The first stored cell of `area` after `after`, row by row.
    pub(super) fn next(&self, area: Area, after: Option<Cell>) -> Option<Found<'_>> {
        let (first, last) = (area.first, area.last);
        let mut from = after.map_or(first, |c| Cell {
            row: c.row,
            column: c.column + 1,
        });
        loop {
            let found = self.at_or_after(from).filter(|f| f.at.row <= last.row)?;
            from = if found.at.column < first.column {
                Cell {
                    row: found.at.row,
                    column: first.column,
                }
            } else if found.at.column > last.column {
                Cell {
                    row: found.at.row + 1,
                    column: first.column,
                }
            } else {
                return Some(found);
            };
        }
    }

    /// The number of the formula of `found` among the sheet's.
    pub(super) fn number(&self, found: &Found<'_>) -> Option<u32> {
        Some(self.before.get(found.place.0)? + found.cell.formula_at()?)
    }

    /// The first cell of the shared group whose text the formula at `place` holds: the last one
    /// before it in the file, as every read finds it.
    pub(super) fn master(&self, group: &str, place: (usize, u32)) -> Option<&Master> {
        let masters = self.masters.get(group)?;
        let next = masters.partition_point(|m| m.place <= place);
        masters.get(next.checked_sub(1)?)
    }

    /// The text of the first cell of a shared group.
    pub(super) fn text_of(&self, master: &Master) -> &str {
        let block = self.cells.blocks().get(master.place.0);
        let formula = block.and_then(|b| b.cell(master.place.1).formula());
        formula.and_then(|f| f.text()).unwrap_or_default()
    }
}
