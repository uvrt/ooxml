//! Owns: one sheet's cells as a calculation reads them ([`Grid`]): the cell at a place, or the
//! first stored after it, by binary search in the store's rows (a sheet out of order through
//! an index of its own, the later of two cells at one place kept, as every read keeps it); each
//! formula's number; where each shared formula's text is, read once for its whole group; and
//! the blocks array formulas and data tables fill ([`Blocks`]).
//!
//! Must not: type a value, or keep a cell the store holds.

use super::CalculateError;
use crate::cells::area_of;
use crate::items::is_main;
use crate::source::meet;
use crate::store::{CellRef, Decoded, FormulaKind, FormulaRef, Item, Kind, RowBlock, RowEntry, SheetStore};
use crate::{Area, Cell};
use ooxml_base::Cancel;
use ooxml_formula::{Formula, Stopped};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

/// The most bytes of shared formulas a sheet keeps read; past it they are read again.
const MAX_SHARED: usize = 16 << 20;
/// How many rows are read between two looks at the cancellation.
const CANCEL_EVERY: usize = 256;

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
    formula: OnceLock<Arc<Formula>>,
}

/// Cells an array formula or a data table fills.
pub(super) struct Block {
    pub(super) area: Area,
    pub(super) kind: &'static str,
    /// Whether each of its cells has a saved value.
    pub(super) saved: bool,
}

/// A sheet's blocks of more than one cell, in the order of the file, in runs with the area
/// around each: a cell is looked for in few of thousands.
#[derive(Default)]
pub(super) struct Blocks {
    all: Vec<Block>,
    run: usize,
    around: Vec<Area>,
}

impl Blocks {
    fn new(all: Vec<Block>) -> Blocks {
        let run = all.len().isqrt().max(16);
        let around = all
            .chunks(run)
            .filter_map(|run| run.iter().map(|b| b.area).reduce(around));
        Blocks {
            around: around.collect(),
            run,
            all,
        }
    }

    /// Those that meet `area`, in the order of the file.
    pub(super) fn meeting(&self, area: Area) -> impl Iterator<Item = &Block> {
        let runs = self.all.chunks(self.run.max(1)).zip(&self.around);
        let near = runs.filter(move |(_, around)| meet(area, **around));
        near.flat_map(|(run, _)| run).filter(move |b| meet(area, b.area))
    }
}

fn around(a: Area, b: Area) -> Area {
    Area {
        first: Cell {
            row: a.first.row.min(b.first.row),
            column: a.first.column.min(b.first.column),
        },
        last: Cell {
            row: a.last.row.max(b.last.row),
            column: a.last.column.max(b.last.column),
        },
    }
}

pub(super) struct Grid {
    cells: Decoded,
    pub(super) index: Arc<Index>,
}

/// What a [`Grid`] finds its cells by: no cell itself, so what keeps it keeps no sheet.
#[derive(Default)]
pub(super) struct Index {
    /// How many formulas the blocks before each hold.
    before: Vec<u32>,
    /// Every cell's row, column and place, for a sheet whose rows or cells are out of order.
    order: Option<Vec<(Cell, (usize, u32))>>,
    masters: HashMap<Box<str>, Vec<Master>>,
    pub(super) blocks: Blocks,
    /// Whether Excel calculates it by Lotus 1-2-3's rules.
    pub(super) transition: bool,
    /// The bytes it takes beside the store's, the masters' formulas aside.
    own: usize,
    /// The bytes of the masters' formulas.
    shared: AtomicUsize,
}

/// What an array formula or a data table is called as a reason; `None` for another formula.
pub(super) fn filling(formula: &FormulaRef<'_>) -> Option<&'static str> {
    match formula.kind() {
        FormulaKind::Array => Some("array_formula"),
        FormulaKind::DataTable => Some("data_table"),
        FormulaKind::Normal | FormulaKind::Shared => None,
    }
}

impl<'g> Found<'g> {
    fn of(block: usize, row: &RowEntry, cell: CellRef<'g>) -> Found<'g> {
        Found {
            at: Cell {
                row: cell.row(row),
                column: cell.column(),
            },
            place: (block, cell.at()),
            cell,
        }
    }
}

/// Every cell on the grid of `blocks`, in the order of the file.
fn every(blocks: &[Arc<RowBlock>]) -> impl Iterator<Item = Found<'_>> {
    blocks.iter().enumerate().flat_map(|(n, block)| {
        let rows = (0..block.rows()).filter_map(move |k| block.row(k));
        rows.flat_map(move |view| {
            let cells = view.cells().filter(|c| !c.off_grid());
            cells.map(move |cell| Found::of(n, view.entry, cell))
        })
    })
}

impl Grid {
    /// The cells of `store`, read to its end.
    ///
    /// # Errors
    /// The part's XML error, or a stop.
    pub(super) fn new(store: &Arc<SheetStore>, cancel: &dyn Cancel) -> Result<Grid, CalculateError> {
        let look = |stop: bool| match stop && cancel.is_cancelled() {
            true => Err(CalculateError::Stopped(Stopped::Cancelled)),
            false => Ok(()),
        };
        look(true)?;
        store.items_from(0, false, &mut |item| match item {
            Item::Row(row) => look(row.index.is_multiple_of(CANCEL_EVERY)).is_ok(),
            Item::Other(_) => true,
        })?;
        look(true)?; // before what is left is read in one go
        let cells = store.decoded()?;
        let mut index = Index {
            transition: store.others().iter().any(|(_, element)| {
                is_main(element, "sheetPr") && crate::book::on(element.attribute(None, "transitionEvaluation"))
            }),
            ..Index::default()
        };
        let (mut ordered, mut last, mut formulas, mut blocks) = (true, (0, 0), 0, Vec::new());
        for (n, block) in cells.blocks().iter().enumerate() {
            look(true)?;
            index.before.push(formulas);
            formulas += u32::try_from(block.formulas()).unwrap_or(u32::MAX);
            for view in (0..block.rows()).filter_map(|k| block.row(k)) {
                let number = view.entry.number();
                ordered &= last.0 < number;
                last = (number, 0);
                for cell in view.cells() {
                    let found = Found::of(n, view.entry, cell);
                    ordered &= !cell.off_grid() && found.at.row == number && last.1 < found.at.column;
                    last.1 = found.at.column;
                    let Some(formula) = cell.formula().filter(|_| !cell.off_grid()) else {
                        continue;
                    };
                    if let Some(kind) = filling(&formula) {
                        let area = formula.reference().and_then(area_of);
                        blocks.extend(area.filter(|a| a.first != a.last).map(|area| Block {
                            area,
                            kind,
                            saved: false,
                        }));
                    } else if let (FormulaKind::Shared, Some(_), Some(group)) =
                        (formula.kind(), formula.text(), formula.group())
                    {
                        index.masters.entry(group.into()).or_default().push(Master {
                            place: found.place,
                            at: found.at,
                            formula: OnceLock::new(),
                        });
                    }
                }
            }
        }
        if !ordered {
            let mut order: Vec<_> = every(cells.blocks()).map(|f| (f.at, f.place)).collect();
            order.sort_by_key(|(at, place)| (at.row, at.column, std::cmp::Reverse(*place)));
            order.dedup_by_key(|(at, _)| *at);
            index.order = Some(order);
        }
        // blocks apart hold no more cells than the sheet: past that they overlap, and are not saved
        let mut left = blocks.len() + cells.blocks().iter().map(|b| b.cells()).sum::<usize>();
        let unfilled = Grid {
            cells,
            index: Arc::new(index),
        };
        for block in &mut blocks {
            look(true)?;
            block.saved = unfilled.filled(block.area, &mut left);
        }
        let Grid { cells, index } = unfilled;
        // it is this one's alone
        let mut index = Arc::into_inner(index).unwrap_or_default();
        index.blocks = Blocks::new(blocks);
        index.own = index.taken();
        Ok(Grid {
            cells,
            index: Arc::new(index),
        })
    }

    /// The cells of `store`, read to its end before, found by their `index`.
    pub(super) fn with(store: &Arc<SheetStore>, index: Arc<Index>) -> Result<Grid, CalculateError> {
        let cells = store.decoded()?;
        Ok(Grid { cells, index })
    }

    /// Whether every cell of `area` is stored with a value; it looks at `left` cells at most.
    fn filled(&self, area: Area, left: &mut usize) -> bool {
        let rows = area.first.row..=area.last.row;
        let mut cells =
            rows.flat_map(|row| (area.first.column..=area.last.column).map(move |column| Cell { row, column }));
        cells.all(|at| {
            let looked = *left > 0;
            *left = left.saturating_sub(1);
            let valued = |c: CellRef<'_>| c.v().is_some_and(|v| !v.is_empty() || c.kind() == Kind::Str);
            looked && self.at(at).is_some_and(|found| valued(found.cell))
        })
    }

    /// The first stored cell at `from` or after it, row by row.
    pub(super) fn at_or_after(&self, from: Cell) -> Option<Found<'_>> {
        let blocks = self.cells.blocks();
        if let Some(order) = &self.index.order {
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
                    return Some(Found::of(n, view.entry, cell));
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
        Some(self.index.before.get(found.place.0)? + found.cell.formula_at()?)
    }

    /// The first cell of the shared group whose text the formula at `place` holds: the last one
    /// before it in the file, as every read finds it.
    pub(super) fn master(&self, group: &str, place: (usize, u32)) -> Option<&Master> {
        let masters = self.index.masters.get(group)?;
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

impl Index {
    /// The bytes it takes.
    pub(super) fn bytes(&self) -> usize {
        self.own + self.shared.load(Ordering::Relaxed)
    }

    /// The formula of a shared group, read by `read` unless it is kept.
    pub(super) fn formula_of(&self, master: &Master, read: impl FnOnce() -> Arc<Formula>) -> Arc<Formula> {
        if let Some(known) = master.formula.get() {
            return Arc::clone(known);
        }
        let formula = read();
        if self.shared.load(Ordering::Relaxed) < MAX_SHARED && master.formula.set(Arc::clone(&formula)).is_ok() {
            self.shared.fetch_add(formula.bytes(), Ordering::Relaxed);
        }
        formula
    }

    fn taken(&self) -> usize {
        let order = self.order.as_ref().map_or(0, Vec::capacity);
        let masters = self.masters.values().map(|m| 64 + m.capacity() * size_of::<Master>());
        self.before.capacity() * 4
            + order * size_of::<(Cell, (usize, u32))>()
            + self.blocks.all.capacity() * size_of::<Block>()
            + masters.sum::<usize>()
    }
}
