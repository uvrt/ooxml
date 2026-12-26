//! Owns: one sheet's cells as a calculation reads them ([`Grid`]): the cell at a place, or the
//! next of an area, by binary search in the store's rows and by the columns they hold (a sheet out of order through
//! an index of its own, the later of two cells at one place kept, as every read keeps it); each
//! formula's number; where each shared formula's text is, read once for its whole group; and
//! the blocks array formulas and data tables fill ([`Blocks`]).
//!
//! Must not: type a value, or keep a cell the store holds.

pub(super) mod changed;

use super::names::asks_the_clock;
use super::CalculateError;
use crate::cells::area_of;
use crate::items::is_main;
use crate::source::meet;
use crate::store::{
    narrow, CellRef, Columns, Decoded, FormulaKind, FormulaRef, Item, Kind, Placed, RowEntry, SheetStore, CELLS,
};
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
    /// Whether Excel calculates it on open and its own text calls `TODAY` or `NOW`.
    pub(super) clocked: bool,
}

/// A sheet's blocks of more than one cell, in the order of the file, in runs with the area
/// around each: a cell is looked for in few of thousands.
#[derive(Default)]
pub(super) struct Blocks {
    all: Vec<Block>,
    run: usize,
    around: Vec<Area>,
    /// Whether each of a block's cells has a saved value ([`Grid::saved`]).
    saved: OnceLock<Box<[bool]>>,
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
            saved: OnceLock::new(),
        }
    }

    /// Those that meet `area`, each with its place, in the order of the file.
    pub(super) fn meeting(&self, area: Area) -> impl Iterator<Item = (usize, &Block)> {
        let size = self.run.max(1);
        let runs = self.all.chunks(size).zip(&self.around).enumerate();
        let near = runs.filter(move |(_, (_, around))| meet(area, **around));
        let each = near.flat_map(move |(n, (run, _))| (n * size..).zip(run));
        each.filter(move |(_, b)| meet(area, b.area))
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
    /// Two rows found last, each its number, its block and its place there: a formula reads the
    /// row after the last one's, and one that stays.
    near: std::cell::Cell<[(u32, usize, usize); 2]>,
}

/// What a [`Grid`] finds its cells by: no cell itself, so what keeps it keeps no sheet.
#[derive(Default)]
pub(super) struct Index {
    /// How many formulas the blocks before each hold.
    before: Vec<u32>,
    /// Every cell's row, column and place, for a sheet whose rows or cells are out of order.
    order: Option<Vec<(Cell, (usize, u32))>>,
    /// Which columns each block's cells are in ([`Grid::columns`]), once a search went past one.
    columns: OnceLock<Columns>,
    masters: HashMap<Box<str>, Vec<Master>>,
    pub(super) blocks: Blocks,
    /// Whether Excel calculates it by Lotus 1-2-3's rules.
    pub(super) transition: bool,
    /// Whether the sheet says that a filter hides rows of it, or its own filter has criteria.
    pub(super) filtered: bool,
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

/// Every cell on the grid of those of `blocks` that `of` says yes to, in the order of the file.
fn every(blocks: &[Placed], of: impl Fn(&Placed) -> bool) -> impl Iterator<Item = Found<'_>> {
    let blocks = blocks.iter().enumerate().filter(move |(_, block)| of(block));
    blocks.flat_map(|(n, block)| {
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
        if !store.ended() {
            store.items_from(0, false, &mut |item| match item {
                Item::Row(row) => look(row.index.is_multiple_of(CANCEL_EVERY)).is_ok(),
                Item::Other(_) => true,
            })?;
        }
        look(true)?; // before what is left is read in one go
        let cells = store.decoded()?;
        let mut index = Index {
            transition: store.others().iter().any(|(_, element)| {
                is_main(element, "sheetPr") && crate::book::on(element.attribute(None, "transitionEvaluation"))
            }),
            filtered: store.others().iter().any(|(_, element)| {
                (is_main(element, "sheetPr") && crate::book::on(element.attribute(None, "filterMode")))
                    || (is_main(element, "autoFilter") && crate::cells::has_criteria(element))
            }),
            ..Index::default()
        };
        let (mut ordered, mut last, mut formulas, mut blocks) = (true, 0, 0, Vec::new());
        for (n, block) in cells.blocks().iter().enumerate() {
            look(true)?;
            index.before.push(formulas);
            formulas += u32::try_from(block.formulas()).unwrap_or(u32::MAX);
            let traits = block.traits();
            let number = |entry: Option<&RowEntry>| entry.map_or(last, RowEntry::number);
            ordered &= traits.ordered && last < number(block.entries().first());
            last = number(block.entries().last());
            for at in &traits.filling {
                let formula = block.cell(*at).formula();
                let block = formula.and_then(|f| {
                    Some(Block {
                        area: f.reference().and_then(area_of)?,
                        kind: filling(&f)?,
                        clocked: f.marked() && f.text().is_some_and(asks_the_clock),
                    })
                });
                blocks.extend(block.filter(|b| b.area.first != b.area.last));
            }
            for at in &traits.masters {
                let (cell, row) = (block.cell(*at), block.row_of(*at));
                if let (Some(row), Some(group)) = (row, cell.formula().and_then(|f| f.group())) {
                    let Found { at, place, .. } = Found::of(n, row, cell);
                    index.masters.entry(group.into()).or_default().push(Master {
                        place,
                        at,
                        formula: OnceLock::new(),
                    });
                }
            }
        }
        if !ordered {
            let mut order: Vec<_> = every(cells.blocks(), |_| true).map(|f| (f.at, f.place)).collect();
            order.sort_by_key(|(at, place)| (at.row, at.column, std::cmp::Reverse(*place)));
            order.dedup_by_key(|(at, _)| *at);
            index.order = Some(order);
        }
        index.blocks = Blocks::new(blocks);
        index.own = index.taken();
        Ok(Grid {
            cells,
            index: Arc::new(index),
            near: std::cell::Cell::default(),
        })
    }

    /// The first block that meets `area`, in the order of the file, but those `kept` says yes to
    /// whose cells each have a saved value. Whether they have is a fact of the sheet's cells,
    /// found once for all its blocks, by the first read that takes saved values.
    ///
    /// # Errors
    /// A stop, while it is found.
    pub(super) fn barred(
        &self,
        area: Area,
        kept: impl Fn(&Block) -> bool,
        cancel: &dyn Cancel,
    ) -> Result<Option<&Block>, Stopped> {
        if self.index.blocks.all.is_empty() {
            return Ok(None);
        }
        for (n, block) in self.index.blocks.meeting(area) {
            if !kept(block) || !self.saved(cancel)?.get(n).is_some_and(|saved| *saved) {
                return Ok(Some(block));
            }
        }
        Ok(None)
    }

    /// Whether each cell of each block has a saved value, by the block's place.
    fn saved(&self, cancel: &dyn Cancel) -> Result<&[bool], Stopped> {
        let blocks = &self.index.blocks;
        if let Some(known) = blocks.saved.get() {
            return Ok(known);
        }
        // blocks apart hold no more cells than the sheet: past that they overlap, and are not saved
        let mut left = blocks.all.len() + self.cells.blocks().iter().map(|b| b.cells()).sum::<usize>();
        let mut saved = Vec::with_capacity(blocks.all.len());
        for block in &blocks.all {
            if cancel.is_cancelled() {
                return Err(Stopped::Cancelled);
            }
            saved.push(self.filled(block.area, &mut left));
        }
        Ok(blocks.saved.get_or_init(|| saved.into()))
    }

    /// The cells of `store`, read to its end before, found by their `index`.
    pub(super) fn with(store: &Arc<SheetStore>, index: Arc<Index>) -> Result<Grid, CalculateError> {
        let cells = store.decoded()?;
        Ok(Grid {
            cells,
            index,
            near: std::cell::Cell::default(),
        })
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

    /// Every cell whose value a formula gives, in the order of the file: one that holds a formula,
    /// and one with a value that a block fills, with the block's first cell. Of two at one place
    /// the one every read gives.
    pub(super) fn results(&self) -> impl Iterator<Item = (Found<'_>, Option<Cell>)> {
        let filled = !self.index.blocks.all.is_empty();
        let found = every(self.cells.blocks(), move |block| filled || block.formulas() > 0);
        found.filter_map(move |found| {
            let shown =
                || self.index.order.is_none() || self.at(found.at).is_some_and(|shown| shown.place == found.place);
            if found.cell.formula().is_some() {
                return shown().then_some((found, None));
            }
            let at = Area {
                first: found.at,
                last: found.at,
            };
            let valued = filled && (found.cell.v().is_some() || found.cell.is().is_some());
            let (_, block) = valued.then(|| self.index.blocks.meeting(at).next()).flatten()?;
            shown().then_some((found, Some(block.area.first)))
        })
    }

    /// The cell stored at `at`.
    pub(super) fn at(&self, at: Cell) -> Option<Found<'_>> {
        let blocks = self.cells.blocks();
        if let Some(order) = &self.index.order {
            let found = order.binary_search_by_key(&(at.row, at.column), |(at, _)| (at.row, at.column));
            let (at, place) = *order.get(found.ok()?)?;
            let cell = blocks.get(place.0)?.cell(place.1);
            return Some(Found { at, place, cell });
        }
        let (n, k) = self.row(at.row)?;
        let row = blocks.get(n)?.row(k)?;
        let found = Found::of(n, row.entry, row.at_or_after(at.column)?);
        (found.at == at).then_some(found)
    }

    /// Whether the row of the cell `found` is hidden.
    pub(super) fn hidden(&self, found: &Found<'_>) -> bool {
        let (block, at) = found.place;
        let block = self.cells.blocks().get(block);
        block.and_then(|block| block.row_of(at)).is_some_and(RowEntry::hidden)
    }

    /// The block and the place in it of the row numbered `row`, in a sheet in order.
    fn row(&self, row: u32) -> Option<(usize, usize)> {
        let blocks = self.cells.blocks();
        let number = |n: usize, k: usize| blocks.get(n)?.entries().get(k).map(RowEntry::number);
        let [one, other] = self.near.get();
        // the row itself, or the one after it in its block; the one used last is first
        for (near, rest) in [(one, other), (other, one)] {
            let (known, n, k) = near;
            if known == row && row > 0 {
                return Some((n, k));
            }
            if known > 0 && number(n, k + 1) == Some(row) {
                self.near.set([(row, n, k + 1), rest]);
                return Some((n, k + 1));
            }
        }
        let n = self.block_from(row);
        let entries = blocks.get(n)?.entries();
        let k = entries.binary_search_by_key(&row, RowEntry::number).ok()?;
        self.near.set([(row, n, k), one]);
        Some((n, k))
    }

    /// The first block whose last row is `row` or after it, in a sheet in order.
    fn block_from(&self, row: u32) -> usize {
        let before = |b: &Placed| b.entries().last().is_some_and(|e| e.number() < row);
        self.cells.blocks().partition_point(before)
    }

    /// The first stored cell of `area` after `after`, row by row. However many cells beside
    /// `area` lie between, few are looked at: they are not counted, as that would tell a hidden
    /// one stored from one blank.
    ///
    /// # Errors
    /// A stop, while the sheet's columns are read, once.
    pub(super) fn next(
        &self,
        area: Area,
        after: Option<Cell>,
        cancel: &dyn Cancel,
    ) -> Result<Option<Found<'_>>, Stopped> {
        let (first, last) = (area.first, area.last);
        if after == Some(last) {
            return Ok(None);
        }
        let from = after.map_or((first.row, first.column), |c| (c.row, c.column + 1));
        let columns = (first.column, last.column);
        let blocks = self.cells.blocks();
        let place = if let Some(order) = &self.index.order {
            let next = order.partition_point(|(at, _)| (at.row, at.column) < from);
            let is_in = |(at, _): &&(Cell, _)| (first.column..=last.column).contains(&at.column);
            let set = next / CELLS + 1;
            let near = order.get(next..order.len().min(set * CELLS)).unwrap_or_default();
            match near.iter().find(is_in) {
                Some((_, place)) => Some(*place),
                None => {
                    let set = self.columns(cancel)?.next(set, narrow(columns));
                    let cells = set.and_then(|set| order.get(set * CELLS..));
                    cells
                        .and_then(|cells| cells.iter().find(is_in))
                        .map(|(_, place)| *place)
                }
            }
        } else {
            let n = self.block_from(from.0);
            let Some(block) = blocks.get(n) else { return Ok(None) };
            match block.next_in(block.first_from(from.0, from.1), columns) {
                Some(at) => Some((n, at)),
                None if block.entries().last().is_some_and(|e| e.number() >= last.row) => None,
                None => {
                    let n = self.columns(cancel)?.next(n + 1, narrow(columns));
                    n.and_then(|n| Some((n, blocks.get(n)?.next_in(0, columns)?)))
                }
            }
        };
        let found = place.and_then(|(n, at)| {
            let block = blocks.get(n)?;
            Some(Found::of(n, block.row_of(at)?, block.cell(at)))
        });
        Ok(found.filter(|f| f.at.row <= last.row))
    }

    /// Which columns each block's cells are in; for a sheet out of order each [`CELLS`] cells'.
    fn columns(&self, cancel: &dyn Cancel) -> Result<&Columns, Stopped> {
        if let Some(known) = self.index.columns.get() {
            return Ok(known);
        }
        let made = match &self.index.order {
            Some(order) => Columns::of_cells(&mut order.iter().map(|(at, _)| at.column)),
            None => {
                for block in self.cells.blocks() {
                    if cancel.is_cancelled() {
                        return Err(Stopped::Cancelled);
                    }
                    block.columns();
                }
                Columns::of(self.cells.blocks().iter().map(|b| b.columns().all().iter().copied()))
            }
        };
        Ok(self.index.columns.get_or_init(|| made))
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
        self.own + self.shared.load(Ordering::Relaxed) + self.columns.get().map_or(0, Columns::bytes)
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
            + self.blocks.all.capacity() * (size_of::<Block>() + 1)
            + masters.sum::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ooxml_xml::Limits;
    use std::collections::BTreeSet;
    use std::fmt::Write as _;

    struct Told(bool);
    impl Cancel for Told {
        fn is_cancelled(&self) -> bool {
            self.0
        }
    }

    fn area((top, left): (u32, u32), (bottom, right): (u32, u32)) -> Area {
        let cell = |row, column| Cell { row, column };
        Area {
            first: cell(top, left),
            last: cell(bottom, right),
        }
    }

    /// A sheet of `rows`, each its number and its cells' columns.
    fn grid(rows: &[(u32, Vec<u32>)]) -> Grid {
        let mut xml =
            String::from(r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#);
        for (row, columns) in rows {
            write!(xml, r#"<row r="{row}">"#).unwrap();
            for column in columns {
                let name = crate::address::column_letters(*column).unwrap();
                write!(xml, r#"<c r="{name}{row}"><v>1</v></c>"#).unwrap();
            }
            xml.push_str("</row>");
        }
        xml.push_str("</sheetData></worksheet>");
        let source = std::io::Cursor::new(xml.into_bytes());
        let store = Arc::new(SheetStore::build("sheet.xml", source, &Limits::default()));
        Grid::new(&store, &Told(false)).unwrap()
    }

    #[test]
    fn the_next_cell_of_an_area_is_the_one_a_look_at_every_cell_finds() {
        let mut state = 11_u64;
        let mut below = |n: u32| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            u32::try_from(state >> 33).unwrap() % n
        };
        for case in 0..12 {
            // a table, cells far apart, and rows of no cell, over several blocks
            let mut rows: Vec<(u32, Vec<u32>)> = (0..2_600)
                .map(|n| {
                    let columns: BTreeSet<u32> = match (case % 3, below(400)) {
                        (_, 0) => (0..3).map(|_| 1 + below(60)).collect(),
                        (0, _) => (1..=6).collect(),
                        (1, 1..=9) => [20 + below(3)].into(),
                        _ => BTreeSet::new(),
                    };
                    (n * 2 + 1, columns.into_iter().collect())
                })
                .collect();
            let tangled = case >= 6;
            if tangled {
                rows.swap(700, 1_900);
            }
            let grid = grid(&rows);
            assert_eq!(grid.index.order.is_some(), tangled);
            let cells = rows
                .iter()
                .flat_map(|(row, columns)| columns.iter().map(|c| (*row, *c)));
            let all: BTreeSet<(u32, u32)> = cells.collect();
            for _ in 0..60 {
                let (top, left) = (1 + below(5_300), 1 + below(60));
                let area = area((top, left), (top + below(5_300), left + below(4)));
                let mut looked = all.range((top, 0)..=(area.last.row, u32::MAX));
                let expected: Vec<_> = looked
                    .by_ref()
                    .filter(|(_, c)| (left..=area.last.column).contains(c))
                    .map(|(row, column)| (*row, *column))
                    .collect();
                let (mut found, mut after) = (Vec::new(), None);
                while let Some(next) = grid.next(area, after, &Told(false)).unwrap() {
                    found.push((next.at.row, next.at.column));
                    after = Some(next.at);
                }
                assert_eq!(found, expected, "case {case}: {area:?}");
                let at = Cell { row: top, column: left };
                assert_eq!(grid.at(at).is_some(), all.contains(&(top, left)));
            }
        }
    }

    #[test]
    fn a_search_looks_at_few_sets_however_far_the_next_cell_is() {
        use crate::store::LOOKS;
        let filled = |row| (row, vec![1, 2]);
        for tangled in [false, true] {
            let mut rows: Vec<_> = (1..=60_000).map(filled).collect();
            rows[1] = (2, vec![26]); // two in column Z, all the sheet between them
            rows[59_998] = (59_999, vec![26]);
            if tangled {
                rows.swap(5, 9);
            }
            let grid = grid(&rows);
            for (from, to) in [(1, 60_000), (3, 60_000), (3, 59_998), (60_000, 60_000)] {
                LOOKS.set(0);
                let found = grid.next(area((from, 26), (to, 27)), None, &Told(false)).unwrap();
                let expected = [2, 59_999].into_iter().find(|row| (from..=to).contains(row));
                assert_eq!(found.map(|f| f.at.row), expected);
                assert!(LOOKS.get() <= 200, "{} sets looked at", LOOKS.get());
            }
        }
    }

    #[test]
    fn a_search_past_a_block_is_stopped_by_a_cancel_and_goes_on_after_it() {
        let grid = grid(&(1..=3_000).map(|row| (row, vec![1])).collect::<Vec<_>>());
        let beside = area((1, 26), (3_000, 26));
        let stopped = grid.next(beside, None, &Told(true)).err();
        assert_eq!(stopped, Some(Stopped::Cancelled));
        assert!(grid.next(beside, None, &Told(false)).unwrap().is_none());
        assert!(grid.next(beside, None, &Told(true)).unwrap().is_none(), "known by now");
    }
}
