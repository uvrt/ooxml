//! Owns: a sheet part's cells, held compactly and read when asked ([`SheetStore`]): one pass
//! over the part when the store is built ([`index`]) checks the whole part and indexes its
//! rows -- each row's number and flags, a place to read on from every [`BLOCK_ROWS`] rows, and
//! the root's other children (`dimension`, `cols`, `mergeCells`...) -- and decodes no cell.
//! A block of rows is decoded into untyped cells ([`RawCell`], about 20 bytes each, and the
//! texts their values are read from) the first time a reader reaches it, once, behind a
//! [`OnceLock`]: safe and shared under parallel readers.
//!
//! One store serves every reader of the sheet: xlsx-agent 0.1's (`cells::read_cells`, which
//! types the cells with its settings, its locale and the redaction, outside the store) and
//! ooxml-edit's (the chart tools' [`crate::Worksheet`]), each with its own rules -- which
//! rows and cells it sees (0.1 reads SpreadsheetML's strict namespace, ooxml-edit only the
//! transitional), how it numbers them, and which `v` and `is` it reads. A [`crate::Workbook`]
//! builds a sheet's store once ([`crate::Workbook::store`]), and it is rebuilt with each saved
//! version.
//!
//! Must not: type a value, or hold the part's tree.

mod block;
mod index;

pub(crate) use block::{CellRef, EditRef, FormulaKind, FormulaRef, Kind, RowBlock};
pub(crate) use index::RowEntry;

use crate::{Cell, SheetsError};
use index::{EditNumber, Index};
use ooxml_xml::{Element, Limits, Mark, PartText, XmlError};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};

/// How many rows a block holds.
pub(crate) const BLOCK_ROWS: usize = 256;

type Once<T> = OnceLock<Result<T, SheetsError>>;

/// A sheet part's rows, indexed, and its cells, decoded a block of rows at a time when first
/// read.
pub(crate) struct SheetStore {
    part: String,
    text: PartText,
    limits: Limits,
    index: Index,
    blocks: Vec<Once<Arc<RowBlock>>>,
    /// ooxml-edit's rows by number: the first of each number.
    edit_rows: Once<HashMap<i64, u32>>,
    /// Where each cell is on the grid, as 0.1 places it, for a sheet whose rows and cells
    /// are not in order ([`SheetStore::find`]).
    positions: OnceLock<Option<Positions>>,
}

impl std::fmt::Debug for SheetStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SheetStore")
            .field("part", &self.part)
            .field("rows", &self.index.rows.len())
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

/// A row of the sheet as a reader meets it: its entry in the index and its cells.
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
}

impl SheetStore {
    /// The store of the sheet `part`, from its `bytes`: the part checked whole and its rows
    /// indexed.
    ///
    /// # Errors
    /// The part's XML error.
    pub(crate) fn build(part: &str, bytes: &[u8], limits: &Limits) -> Result<SheetStore, SheetsError> {
        let text = PartText::decode(bytes).map_err(|e| xml_error(part, e))?;
        let index = index::index(&text, limits).map_err(|e| xml_error(part, e))?;
        let blocks = (0..index.marks.len()).map(|_| OnceLock::new()).collect();
        Ok(SheetStore {
            part: part.to_owned(),
            text,
            limits: *limits,
            index,
            blocks,
            edit_rows: OnceLock::new(),
            positions: OnceLock::new(),
        })
    }

    /// What it holds now.
    pub(crate) fn held(&self) -> crate::book::HeldCells {
        let decoded = self.blocks.iter().filter_map(|b| b.get().and_then(|b| b.as_ref().ok()));
        let (bytes, cells) = decoded.fold((0, 0), |(bytes, cells), block| {
            (bytes + block.bytes(), cells + block.cells())
        });
        crate::book::HeldCells {
            text: self.text.len(),
            index: self.index.bytes(),
            decoded: bytes,
            cells,
        }
    }

    /// The sheet's part.
    pub(crate) fn part(&self) -> &str {
        &self.part
    }

    /// Whether the part has a `sheetData`.
    pub(crate) fn has_data(&self) -> bool {
        self.index.has_data
    }

    /// The root's children other than `sheetData`, in the order of the file, each with how
    /// many rows come before it.
    pub(crate) fn others(&self) -> &[(usize, Arc<Element>)] {
        &self.index.others
    }

    /// The block of rows `k`, decoded now unless decoded before.
    fn block(&self, k: usize) -> Result<Arc<RowBlock>, SheetsError> {
        let (Some(slot), Some(mark)) = (self.blocks.get(k), self.index.marks.get(k)) else {
            return Err(xml_error(
                &self.part,
                XmlError::Syntax {
                    offset: 0,
                    message: "a block of rows past the sheet's",
                },
            ));
        };
        slot.get_or_init(|| self.decode(k, mark).map(Arc::new)).clone()
    }

    fn decode(&self, k: usize, mark: &Mark) -> Result<RowBlock, SheetsError> {
        let first = k * BLOCK_ROWS;
        let rows = self.index.rows.get(first..).unwrap_or_default();
        let rows = rows.get(..BLOCK_ROWS.min(rows.len())).unwrap_or_default();
        block::decode(&self.text, &self.limits, mark, rows).map_err(|e| xml_error(&self.part, e))
    }

    /// Hand each row, from the row at `from` on, to `visit` in the order of the file, until
    /// it returns `false`; whether every row was handed out.
    ///
    /// # Errors
    /// A block's XML error.
    pub(crate) fn rows_from(
        &self,
        from: usize,
        visit: &mut dyn FnMut(RowView<'_>) -> bool,
    ) -> Result<bool, SheetsError> {
        let rows = &self.index.rows;
        let mut k = from / BLOCK_ROWS;
        while k * BLOCK_ROWS < rows.len() {
            let block = self.block(k)?;
            let first = k * BLOCK_ROWS;
            let start = from.max(first);
            for index in start..rows.len().min(first + BLOCK_ROWS) {
                let Some(entry) = rows.get(index) else { break };
                if !visit(block.row(index - first, index, entry)) {
                    return Ok(false);
                }
            }
            k += 1;
        }
        Ok(true)
    }

    /// The row at `index`, in the order of the file, with its block.
    fn row_at(&self, index: usize) -> Result<Option<(Arc<RowBlock>, usize)>, SheetsError> {
        if index >= self.index.rows.len() {
            return Ok(None);
        }
        let block = self.block(index / BLOCK_ROWS)?;
        Ok(Some((block, index)))
    }

    /// The cell ooxml-edit reads at `cell` (`Worksheet.value`): its row is the first row of
    /// that number (rows and cells with no `r` numbered after the one before), and its cells
    /// are walked up to it, so a malformed reference after it is never read.
    ///
    /// # Errors
    /// A row number that is not one, a cell reference on the way that is not one, or a
    /// block's XML error.
    pub(crate) fn edit_cell<T>(
        &self,
        cell: Cell,
        read: impl FnOnce(CellRef<'_>) -> Result<T, SheetsError>,
    ) -> Result<Option<T>, SheetsError> {
        let rows = self
            .edit_rows
            .get_or_init(|| self.number_edit_rows())
            .as_ref()
            .map_err(Clone::clone)?;
        let Some(&index) = rows.get(&i64::from(cell.row)) else {
            return Ok(None);
        };
        let Some((block, index)) = self.row_at(index as usize)? else {
            return Ok(None);
        };
        let Some(entry) = self.index.rows.get(index) else {
            return Ok(None);
        };
        let row = block.row(index % BLOCK_ROWS, index, entry);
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

    /// ooxml-edit's rows by number: its rows are the transitional `row`s, each numbered by its
    /// `r` or after the one before; the first of a number kept.
    fn number_edit_rows(&self) -> Result<HashMap<i64, u32>, SheetsError> {
        let mut by_number = HashMap::new();
        let mut number = 0i64;
        for (index, entry) in self.index.rows.iter().enumerate() {
            if entry.strict() {
                continue;
            }
            number = match entry.edit_number() {
                EditNumber::Next => number + 1,
                EditNumber::Given(given) => given,
                EditNumber::Bad => {
                    return Err(SheetsError::RowNumber {
                        part: self.part.clone(),
                        text: self.index.bad_number(index).to_owned(),
                    })
                }
            };
            by_number
                .entry(number)
                .or_insert(u32::try_from(index).unwrap_or(u32::MAX));
        }
        Ok(by_number)
    }

    /// Every block decoded, for readers that read the cells by their place.
    ///
    /// # Errors
    /// A block's XML error.
    pub(crate) fn decoded(self: &Arc<Self>) -> Result<Decoded, SheetsError> {
        let blocks = (0..self.blocks.len())
            .map(|k| self.block(k))
            .collect::<Result<_, _>>()?;
        Ok(Decoded {
            store: Arc::clone(self),
            blocks,
        })
    }
}

/// A store with every block decoded: its cells read by where 0.1's reading places them.
pub(crate) struct Decoded {
    store: Arc<SheetStore>,
    blocks: Vec<Arc<RowBlock>>,
}

impl Decoded {
    /// The row at `index`, in the order of the file.
    fn row<'s>(&'s self, index: usize) -> Option<RowView<'s>> {
        let entry = self.store.index.rows.get(index)?;
        let block = self.blocks.get(index / BLOCK_ROWS)?;
        Some(block.row(index % BLOCK_ROWS, index, entry))
    }

    /// Every row, in the order of the file.
    fn rows(&self) -> impl Iterator<Item = RowView<'_>> {
        (0..self.store.index.rows.len()).filter_map(|index| self.row(index))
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
                let rows = &self.store.index.rows;
                if let Some(view) = rows
                    .binary_search_by_key(&row, RowEntry::number)
                    .ok()
                    .and_then(|i| self.row(i))
                {
                    for cell in view.cells().filter(|c| !c.off_grid()) {
                        visit(view, cell);
                    }
                }
            }
            Some(positions) => {
                for (index, at) in positions.at.get(&row).into_iter().flatten() {
                    if let (Some(view), Some(block)) =
                        (self.row(*index as usize), self.blocks.get(*index as usize / BLOCK_ROWS))
                    {
                        visit(view, block.cell(*at));
                    }
                }
            }
        }
    }

    /// The numbers of the rows from `top` to `bottom` that 0.1's reading places a cell in,
    /// in order.
    pub(crate) fn rows_between(&self, top: u32, bottom: u32) -> Vec<u32> {
        match self.positions() {
            None => {
                let rows = &self.store.index.rows;
                let start = rows.partition_point(|r| r.number() < top);
                (start..rows.len())
                    .filter_map(|index| self.row(index))
                    .take_while(|view| view.entry.number() <= bottom)
                    .filter(|view| view.cells().any(|c| !c.off_grid()))
                    .map(|view| view.entry.number())
                    .collect()
            }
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
        let rows = &decoded.store.index.rows;
        let ordered = rows.windows(2).all(|w| matches!(w, [a, b] if a.number() < b.number()));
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
