//! Owns: a sheet part's cells, held compactly and read as far as a reader needs
//! ([`SheetStore`]): the part is read in one scan, in the order of the file, taken up where the
//! last read stopped ([`index::extend`]). Its rows are decoded as they are read, a block at a
//! time, into untyped cells ([`RawCell`], about 20 bytes each, and the texts their values are
//! read from), each row with its entry (its number and flags), and the root's other children
//! (`dimension`, `cols`, `mergeCells`...) kept as elements. A read of the first rows reads a
//! few rows past them; a read again finds them decoded. The part is scanned as it is
//! inflated, a window of its text at a time (`ooxml_xml::scan_stream`): its text is never
//! held whole, and the scan is let go once the part is read to its end. A malformed part is refused by the reads that get to its fault, and only
//! by them, as a streaming read refuses it. Parallel readers share it: one of them reads on
//! at a time, under a lock, and the others take the blocks read.
//!
//! One store serves every reader of the sheet: xlsx-agent 0.1's (`cells::read_cells`, which
//! types the cells with its settings, its locale and the redaction, outside the store) and
//! ooxml-edit's (the chart tools' [`crate::Worksheet`]), each with its own rules -- which
//! rows and cells it sees (0.1 reads SpreadsheetML's strict namespace, ooxml-edit only the
//! transitional), how it numbers them, and which `v` and `is` it reads. A [`crate::Workbook`]
//! builds a sheet's store once ([`crate::Workbook::store`]), and it is rebuilt with each saved
//! version.
//!
//! The rows' bytes as a writer edits them ([`rows::SheetRows`], efficiency step E3) are the
//! row index this store's typed cells are to be built on (audit H2), not a second index.
//!
//! Must not: type a value, hold the part's tree, or read a row twice.

mod after;
pub(crate) mod alone;
#[cfg(test)]
mod before_tests;
mod block;
mod columns;
pub(crate) mod facts;
mod filled;
mod index;
mod masters;
pub(crate) mod notes;
mod order;
pub(crate) mod quick;
#[cfg(test)]
mod quick_tests;
pub(crate) mod rows;
mod traits;
pub(crate) mod valued;

pub(crate) use block::{
    narrow, CellRef, EditRef, FormulaKind, FormulaRef, InlineRun, Kind, RowBlock, RUN_BOLD, RUN_ITALIC, RUN_STRIKE,
};
#[cfg(test)]
pub(crate) use columns::LOOKS;
pub(crate) use columns::{Columns, CELLS};
pub(crate) use index::{Placed, RowEntry};

use crate::{Cell, SheetsError};
use index::{Cursor, EditNumber, Read, Step};
use ooxml_xml::{Element, Limits, XmlError};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

/// The fewest rows a block holds: the first block's.
pub(crate) const MIN_BLOCK_ROWS: usize = 64;
/// The most rows a block holds.
pub(crate) const MAX_BLOCK_ROWS: usize = 1024;

/// A sheet part's cells, read as far as asked and kept.
pub(crate) struct SheetStore {
    part: String,
    limits: Limits,
    /// The part's text and where the scan of it stopped. Held by the one reader reading on.
    cursor: Mutex<Cursor>,
    /// What has been read: taken by readers for a moment, to clone a block out.
    read: RwLock<Read>,
    /// How many of its rows were taken from the version before, not read ([`Self::after`]).
    kept: usize,
    /// ooxml-edit's rows by number: the first of each number.
    edit_rows: OnceLock<Result<HashMap<i64, u32>, SheetsError>>,
    /// Where each cell is on the grid, as 0.1 places it, for a sheet whose rows and cells
    /// are not in order.
    positions: OnceLock<Option<Positions>>,
    /// How far the rows are known to be in order, for readers of an area.
    order: Mutex<order::Order>,
    /// The shared formula groups' first cells, as far as indexed.
    masters: Mutex<masters::Masters>,
}

impl std::fmt::Debug for SheetStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SheetStore")
            .field("part", &self.part)
            .field("rows", &self.state().rows)
            .finish_non_exhaustive()
    }
}

/// The part's XML error, as a package error naming the part.
pub(crate) fn xml_error(part: &str, error: XmlError) -> SheetsError {
    SheetsError::Package(ooxml_opc::OpcError::Xml {
        part: part.to_owned(),
        error,
    })
}

/// A row of the sheet as a reader meets it: its entry and its cells.
#[derive(Clone, Copy)]
pub(crate) struct RowView<'s> {
    /// Its place among the part's rows, in the order of the file.
    pub(crate) index: usize,
    /// Its number and flags.
    pub(crate) entry: &'s RowEntry,
    block: &'s RowBlock,
    cells: (u32, u32),
}

impl<'s> RowView<'s> {
    /// Its cells (SpreadsheetML's `c`, transitional or strict), in the order of the file.
    pub(crate) fn cells(&self) -> impl Iterator<Item = CellRef<'s>> + 's {
        let block = self.block;
        (self.cells.0..self.cells.1).map(move |at| block.cell(at))
    }

    /// Its first cell of `column` or a later one, by its place in its block; its cells' columns
    /// ascend.
    pub(crate) fn at_or_after(&self, column: u32) -> Option<CellRef<'s>> {
        let (mut from, mut to) = self.cells;
        while from < to {
            let middle = from + (to - from) / 2;
            if self.block.cell(middle).column() < column {
                from = middle + 1;
            } else {
                to = middle;
            }
        }
        (from < self.cells.1).then(|| self.block.cell(from))
    }
}

/// What a read of the part meets, in the order of the file.
pub(crate) enum Item<'s> {
    /// A child of the root other than `sheetData`.
    Other(&'s Element),
    /// A row of `sheetData`.
    Row(RowView<'s>),
}

impl SheetStore {
    /// The store of the sheet `part`, its bytes read from `source` as far as readers need
    /// (inflated as they are read: the part is never held whole), nothing of it read yet.
    /// Bytes that are not text in the part's encoding, or a stored entry's corruption, are
    /// met, as the part's XML errors are, by the reads that get to them (or to the window of
    /// text read ahead with them, about 1 MiB; an entry's CRC-32 at its end).
    pub(crate) fn build(part: &str, source: impl std::io::Read + Send + 'static, limits: &Limits) -> SheetStore {
        SheetStore {
            part: part.to_owned(),
            limits: *limits,
            cursor: Mutex::new(Cursor::new(Box::new(source))),
            read: RwLock::new(Read::default()),
            kept: 0,
            edit_rows: OnceLock::new(),
            positions: OnceLock::new(),
            order: Mutex::new(order::Order::default()),
            masters: Mutex::new(masters::Masters::default()),
        }
    }

    fn state(&self) -> std::sync::RwLockReadGuard<'_, Read> {
        self.read.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// What it holds now.
    pub(crate) fn held(&self) -> crate::book::HeldCells {
        let text = self.cursor.lock().unwrap_or_else(PoisonError::into_inner).text_len();
        let read = self.state();
        let (bytes, cells) = read.blocks.iter().fold((0, 0), |(bytes, cells), block| {
            (bytes + block.bytes(), cells + block.cells())
        });
        crate::book::HeldCells {
            text,
            index: read.blocks.capacity() * std::mem::size_of::<Placed>()
                + read.bad_numbers.iter().map(|(_, t)| 24 + t.len()).sum::<usize>(),
            decoded: bytes,
            cells,
            kept: self.kept,
            older: 0,
        }
    }

    /// Read on until more than `index` rows are read, or the part ends, unless read so far
    /// already. One reader reads on at a time; one that waited finds the rows read.
    fn extend(&self, index: usize) {
        let mut cursor = self.cursor.lock().unwrap_or_else(PoisonError::into_inner);
        {
            let read = self.state();
            if read.end.is_some() || read.rows > index {
                return;
            }
        }
        index::extend(&self.part, &self.limits, &mut cursor, index, &mut |step| {
            let mut read = self.read.write().unwrap_or_else(PoisonError::into_inner);
            match step {
                Step::Block(block) => {
                    let (first, block) = (read.rows, Arc::new(block));
                    read.rows += block.rows();
                    read.blocks.push(Placed { first, block });
                }
                Step::Other(before, element) => read.others.push((before, element)),
                Step::Data(scope) => {
                    let others = read.others.len();
                    if read.data.is_none() {
                        (read.data, read.scope) = (Some(others), scope);
                    }
                }
                Step::BadNumber(at, text) => read.bad_numbers.push((at, text)),
                Step::End(end) => read.end = Some(end.map(|nodes| read.nodes = nodes)),
            }
        });
    }

    /// The block holding the row at `index`, read now unless read before; `None` past the
    /// last row.
    ///
    /// # Errors
    /// The part's XML error, met before the row.
    fn block_at(&self, index: usize) -> Result<Option<Placed>, SheetsError> {
        loop {
            {
                let read = self.state();
                if let Some(block) = read.block_of(index) {
                    return Ok(Some(block.clone()));
                }
                if let Some(end) = &read.end {
                    return end.clone().map(|()| None);
                }
            }
            self.extend(index);
        }
    }

    /// Hand each row from the row at `from` on to `visit`, in the order of the file, until it
    /// returns `false`; whether every row was handed out (the part read to its end).
    ///
    /// # Errors
    /// The part's XML error, met before a row handed out or, with every row, after them.
    #[cfg(test)]
    pub(crate) fn rows_from(
        &self,
        from: usize,
        visit: &mut dyn FnMut(RowView<'_>) -> bool,
    ) -> Result<bool, SheetsError> {
        self.items_from(from, false, &mut |item| match item {
            Item::Row(row) => visit(row),
            Item::Other(_) => true,
        })
    }

    /// Hand what the part holds, in the order of the file (the rows from the row at `from`
    /// on and, with `others`, the root's other children among and after them) to `visit`
    /// until it returns `false`; whether everything was handed out (the part read to its
    /// end).
    ///
    /// # Errors
    /// The part's XML error, met before an item handed out or, with everything, after them.
    pub(crate) fn items_from(
        &self,
        from: usize,
        others: bool,
        visit: &mut dyn FnMut(Item<'_>) -> bool,
    ) -> Result<bool, SheetsError> {
        // The others before the row at `from` are not handed: start past them.
        let mut handed = self.state().others.partition_point(|(at, _)| *at < from);
        let mut other = |before: Option<usize>, visit: &mut dyn FnMut(Item<'_>) -> bool| {
            if !others {
                return true;
            }
            loop {
                // One at a time, under the lock for a moment: the others only grow, in order.
                let next = match self.state().others.get(handed) {
                    Some((at, element)) if before.is_none_or(|row| *at <= row) => Arc::clone(element),
                    _ => return true,
                };
                handed += 1;
                if !visit(Item::Other(&next)) {
                    return false;
                }
            }
        };
        let mut index = from;
        while let Some(block) = self.block_at(index)? {
            for k in index - block.first..block.rows() {
                let Some(row) = block.row(k) else { break };
                if !other(Some(row.index), visit) || !visit(Item::Row(row)) {
                    return Ok(false);
                }
            }
            index = block.first + block.rows();
        }
        Ok(other(None, visit))
    }

    /// The root's children other than `sheetData` read so far, with how many rows come
    /// before each.
    pub(crate) fn others(&self) -> Vec<(usize, Arc<Element>)> {
        self.state().others.clone()
    }

    /// Whether it was read to its end and without a fault: what the next version's is made from.
    pub(crate) fn whole(&self) -> bool {
        matches!(self.state().end, Some(Ok(())))
    }

    /// Whether it holds what `other` does, both read to their end, whatever the blocks.
    fn is_as(&self, other: &SheetStore) -> bool {
        let (one, two) = (self.state(), other.state());
        let rows = |read: &Read| {
            let mut all = RowBlock::default();
            for block in &read.blocks {
                (0..block.rows()).for_each(|k| all.copy_row(block, k));
            }
            all
        };
        let around = |read: &Read| (read.data, read.nodes, read.rows, read.end.is_some());
        around(&one) == around(&two)
            && (&one.others, &one.scope, &one.bad_numbers) == (&two.others, &two.scope, &two.bad_numbers)
            && rows(&one).is_as(&rows(&two))
    }

    /// What it holds, where the part was read to its end and without a fault.
    fn held_whole(self: &Arc<Self>) -> Option<Decoded> {
        self.whole().then(|| self.decoded().ok()).flatten()
    }

    /// Whether the part was read to its end.
    pub(crate) fn ended(&self) -> bool {
        self.state().end.is_some()
    }

    /// The part read to its end, for readers that read the cells by their place.
    ///
    /// # Errors
    /// The part's XML error.
    pub(crate) fn decoded(self: &Arc<Self>) -> Result<Decoded, SheetsError> {
        self.extend(usize::MAX);
        let read = self.state();
        if let Some(Err(error)) = &read.end {
            return Err(error.clone());
        }
        Ok(Decoded {
            store: Arc::clone(self),
            blocks: read.blocks.clone(),
            rows: read.rows,
            has_data: read.data.is_some(),
        })
    }

    /// ooxml-edit's rows by number: its rows are the transitional `row`s, each numbered by its
    /// `r` or after the one before; the first of a number kept.
    fn number_edit_rows(&self, decoded: &Decoded) -> Result<HashMap<i64, u32>, SheetsError> {
        let mut by_number = HashMap::new();
        let mut number = 0i64;
        for row in decoded.rows() {
            let entry = row.entry;
            if entry.strict() {
                continue;
            }
            number = match entry.edit_number() {
                EditNumber::Next => number + 1,
                EditNumber::Given(given) => given,
                EditNumber::Bad => {
                    return Err(SheetsError::RowNumber {
                        part: self.part.clone(),
                        text: self.state().bad_number(row.index).to_owned(),
                    })
                }
            };
            by_number
                .entry(number)
                .or_insert(u32::try_from(row.index).unwrap_or(u32::MAX));
        }
        Ok(by_number)
    }
}

/// A store read to its end: its cells read by where 0.1's reading places them, or as
/// ooxml-edit finds them.
pub(crate) struct Decoded {
    store: Arc<SheetStore>,
    blocks: Vec<Placed>,
    rows: usize,
    has_data: bool,
}

impl Decoded {
    /// Whether the part has a `sheetData`.
    pub(crate) fn has_data(&self) -> bool {
        self.has_data
    }

    /// The sheet's part.
    pub(crate) fn part(&self) -> &str {
        &self.store.part
    }

    /// Its blocks of rows, in the order of the file.
    pub(crate) fn blocks(&self) -> &[Placed] {
        &self.blocks
    }

    /// The row at `index`, in the order of the file.
    fn row(&self, index: usize) -> Option<RowView<'_>> {
        let at = self.blocks.partition_point(|b| b.first <= index).checked_sub(1)?;
        let block = self.blocks.get(at)?;
        block.row(index - block.first)
    }

    /// Each block that holds some of the rows at `rows`, with which of its own they are; `None`
    /// where the part has not that many.
    fn each(&self, rows: std::ops::Range<usize>, put: &mut dyn FnMut(&Placed, std::ops::Range<usize>)) -> Option<()> {
        let mut next = rows.start;
        let from = self.blocks.partition_point(|b| b.first + b.rows() <= next);
        for block in self.blocks.get(from..)?.iter().take_while(|b| b.first < rows.end) {
            let end = rows.end.min(block.first + block.rows());
            put(block, next - block.first..end - block.first);
            next = end;
        }
        (next >= rows.end).then_some(())
    }

    /// Every row, in the order of the file.
    fn rows(&self) -> impl Iterator<Item = RowView<'_>> {
        self.blocks
            .iter()
            .flat_map(|b| (0..b.rows()).filter_map(move |k| b.row(k)))
    }

    /// The place of the first row whose number is not below `number`, in a sheet whose rows'
    /// numbers ascend.
    fn first_from(&self, number: u32) -> usize {
        let at = self
            .blocks
            .partition_point(|b| b.entries().last().is_some_and(|e| e.number() < number));
        self.blocks.get(at).map_or(self.rows, |b| {
            b.first + b.entries().partition_point(|e| e.number() < number)
        })
    }

    /// The cell ooxml-edit reads at `cell` (`Worksheet.value`): its row is the first row of
    /// that number (rows and cells with no `r` numbered after the one before), and its cells
    /// are walked up to it, so a malformed reference after it is never read.
    ///
    /// # Errors
    /// A row number that is not one (anywhere in the sheet), or a cell reference on the way
    /// that is not one.
    pub(crate) fn edit_cell<T>(
        &self,
        cell: Cell,
        read: impl FnOnce(CellRef<'_>) -> Result<T, SheetsError>,
    ) -> Result<Option<T>, SheetsError> {
        let rows = self
            .store
            .edit_rows
            .get_or_init(|| self.store.number_edit_rows(self))
            .as_ref()
            .map_err(Clone::clone)?;
        let Some(row) = rows
            .get(&i64::from(cell.row))
            .and_then(|&index| self.row(index as usize))
        else {
            return Ok(None);
        };
        let mut column = 0u32;
        for node in row.cells().filter(|c| !c.edit_hidden()) {
            column = match node.edit_ref() {
                EditRef::Next => column.saturating_add(1),
                EditRef::Column(at) => at,
                EditRef::Text(text) => Cell::parse(text)?.column,
            };
            if column == cell.column {
                return read(node).map(Some);
            }
        }
        Ok(None)
    }

    fn positions(&self) -> Option<&Positions> {
        self.store.positions.get_or_init(|| Positions::of(self)).as_ref()
    }

    /// Hand `visit` each cell that 0.1's reading places at `row` (by its rows, in the order
    /// of the file, and within each its cells, in the order of the file), with the row it is
    /// read in; a cell off the grid is left out.
    pub(crate) fn cells_at<'s>(&'s self, row: u32, visit: &mut dyn FnMut(RowView<'s>, CellRef<'s>)) {
        match self.positions() {
            None => {
                // Rows in order of their numbers, and every cell in its own row: the row of
                // that number holds them all.
                if let Some(view) = self.row(self.first_from(row)).filter(|view| view.entry.number() == row) {
                    for cell in view.cells().filter(|c| !c.off_grid()) {
                        visit(view, cell);
                    }
                }
            }
            Some(positions) => {
                for (index, at) in positions.at.get(&row).into_iter().flatten() {
                    if let Some(view) = self.row(*index as usize) {
                        visit(view, view.block.cell(*at));
                    }
                }
            }
        }
    }

    /// The numbers of the rows from `top` to `bottom` that 0.1's reading places a cell in,
    /// in order.
    pub(crate) fn rows_between(&self, top: u32, bottom: u32) -> Vec<u32> {
        match self.positions() {
            None => (self.first_from(top)..self.rows)
                .filter_map(|index| self.row(index))
                .take_while(|view| view.entry.number() <= bottom)
                .filter(|view| view.cells().any(|c| !c.off_grid()))
                .map(|view| view.entry.number())
                .collect(),
            Some(positions) => positions.at.range(top..=bottom.max(top)).map(|(row, _)| *row).collect(),
        }
    }
}

/// Where 0.1's reading places each cell of a sheet whose rows or cells are out of order:
/// each row number's cells, as (row index, cell index in its block), in the order of the
/// file.
struct Positions {
    at: BTreeMap<u32, Vec<(u32, u32)>>,
}

impl Positions {
    /// `None` when every row's number is past the one before and every cell is in its own
    /// row: the index finds a row's cells then.
    fn of(decoded: &Decoded) -> Option<Positions> {
        let mut last = None;
        let ordered = decoded.rows().all(|row| {
            let number = row.entry.number();
            let after = last.is_none_or(|before| before < number);
            last = Some(number);
            after
        });
        let own_rows = || {
            decoded.rows().all(|row| {
                row.cells()
                    .all(|c| c.off_grid() || c.row(row.entry) == row.entry.number())
            })
        };
        if ordered && own_rows() {
            return None;
        }
        let mut at: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
        for row in decoded.rows() {
            let index = u32::try_from(row.index).unwrap_or(u32::MAX);
            for cell in row.cells().filter(|c| !c.off_grid()) {
                at.entry(cell.row(row.entry)).or_default().push((index, cell.at()));
            }
        }
        Some(Positions { at })
    }
}

#[cfg(test)]
mod tests;
