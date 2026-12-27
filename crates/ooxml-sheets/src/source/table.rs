//! Owns: a table's cells as a read tool reads them ([`read_table`] into [`TableCells`]):
//! xlsx-agent 0.1's `xlsx_read` of a `t:` address -- the table, what the address selects
//! (one value too), and each selected cell typed, cleaned where a declared column's rules
//! changed it -- read through the version's [`SourceCache`], so a page after a page reads
//! nothing again. A formula cell is as saved until [`TableCells::serve`] is asked for it; a key
//! is always the value a read gives.
//!
//! Must not: shape a result, or refuse what a source refuses beyond the address (one value is
//! a read).

use super::grid::CleanedCell;
use super::served::Overlay;
use super::span::written;
use super::{
    KeyIndex, Region, RegionCells, Selected, Served, SourceError, SourceErrorKind, TableReading, Uncalculated,
};
use crate::address::{format_cell, TableAddress};
use crate::calculated::Serving;
use crate::cells::TypedCell;
use crate::clean::Cleaned;
use crate::{Area, Cell};
use std::borrow::Cow;
use std::sync::Arc;

/// What a column's rules made of one value a read gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CleanedValue<'a> {
    /// The value cleaned (`None`: blank).
    pub value: Option<&'a Cleaned>,
    /// Whether a rule changed it.
    pub changed: bool,
    /// Whether its text held a declared extract's label but no value the pattern found.
    pub unmatched: bool,
    /// Whether it is a number read as its shown text, where what Excel shows is not
    /// measured (read blank).
    pub unmeasured: bool,
}

impl CleanedCell {
    /// It as a read gives it.
    #[must_use]
    pub fn given(&self) -> CleanedValue<'_> {
        CleanedValue {
            value: self.value.as_ref(),
            changed: self.changed,
            unmatched: self.unmatched,
            unmeasured: self.unmeasured,
        }
    }
}

/// Each data row's key in a table's key column (0.1's `KeyIndex`), as [`TableCells::row_keys`]
/// gives it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RowKeys {
    /// The key column's name.
    pub column: String,
    /// Each data row's key, row 1 first (`None`: a blank or a value no key can be).
    pub keys: Vec<Option<String>>,
    /// Every data row has a key, and no two share one.
    pub unique: bool,
}

/// A table's selected cells, read.
pub struct TableCells<'r> {
    /// The table, name or region the address names.
    pub region: Cow<'r, Region>,
    /// What the address selects in it.
    pub selected: Selected,
    cells: Option<Arc<RegionCells>>,
    on: TableReading<'r>,
    served: Overlay,
}

impl std::fmt::Debug for TableCells<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TableCells")
            .field("region", &self.region.name)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl TableCells<'_> {
    /// The formula cells of the columns `offsets` in the data rows `positions` (from 1) that
    /// have no saved value a read keeps given their calculated ones, for every read of these
    /// cells from here on; the others stay as saved, and [`TableCells::uncalculated`] says why.
    ///
    /// # Errors
    /// The call was cancelled; the workbook's parts unreadable.
    pub fn serve(
        &mut self,
        offsets: impl IntoIterator<Item = usize>,
        positions: impl Iterator<Item = usize> + Clone,
    ) -> Result<(), SourceError> {
        self.serve_within(offsets, positions, &mut { usize::MAX })
    }

    /// [`TableCells::serve`] for `room` cells at most, taken from it: a column that asks for
    /// more than are left is left as saved, by its limit.
    ///
    /// # Errors
    /// As [`TableCells::serve`].
    pub fn serve_within(
        &mut self,
        offsets: impl IntoIterator<Item = usize>,
        positions: impl Iterator<Item = usize> + Clone,
        room: &mut usize,
    ) -> Result<(), SourceError> {
        let Some(cells) = &self.cells else { return Ok(()) };
        let offsets = offsets.into_iter();
        self.served
            .serve((&self.region, cells), &self.on, offsets, positions, room)
    }

    /// Every cell of the columns `offsets` [`served`](TableCells::serve).
    ///
    /// # Errors
    /// As [`TableCells::serve`].
    pub fn serve_columns(&mut self, offsets: impl IntoIterator<Item = usize>) -> Result<(), SourceError> {
        let rows = self.region.rows();
        self.serve(offsets, 1..=rows)
    }

    /// Why cells asked for are not calculated.
    #[must_use]
    pub fn uncalculated(&self) -> &Uncalculated {
        &self.served.why
    }

    /// [`TableCells::uncalculated`], none left: those of what is served next are apart.
    pub fn take_uncalculated(&mut self) -> Uncalculated {
        std::mem::take(&mut self.served.why)
    }

    /// The cells of the data row `position` and the columns `offsets` that ask for it with their
    /// calculated values, `serving` going on; nothing kept for another read.
    ///
    /// # Errors
    /// As [`TableCells::serve`].
    pub fn served_row(
        &self,
        serving: &mut Serving<'_>,
        position: usize,
        offsets: impl Iterator<Item = usize>,
    ) -> Result<Served, SourceError> {
        let Some(cells) = &self.cells else {
            return Ok(Served::default());
        };
        let places: Vec<_> = offsets.filter(|o| cells.grid.asks(*o)).map(|o| (position, o)).collect();
        cells.served(&self.region, serving, &places)
    }

    /// The cell at data row `position` (from 1) and column `offset` (from 0), when its
    /// sheet stores one.
    #[must_use]
    pub fn cell(&self, position: usize, offset: usize) -> Option<Cow<'_, TypedCell>> {
        let cell = self.cells.as_ref()?.grid.cell(position, offset)?;
        Some(match self.served.over((position, offset), cell) {
            Some(given) => Cow::Owned(given),
            None => Cow::Borrowed(cell),
        })
    }

    /// What the rules made of the value at `position` and `offset`, when they changed it or
    /// made it a list.
    #[must_use]
    pub fn cleaned(&self, position: usize, offset: usize) -> Option<CleanedValue<'_>> {
        let place = (position, offset);
        let cleaned = match self.served.cleaned(place) {
            Some(cleaned) => cleaned,
            None => self.cells.as_ref()?.grid.cleaned(position, offset),
        };
        Some(cleaned?.given())
    }

    /// What the rules of the column at `offset` make of `cell`, one of its cells given another
    /// value (a calculated one), when they change it or make it a list.
    #[must_use]
    pub fn clean_as(&self, offset: usize, cell: &TypedCell) -> Option<CleanedCell> {
        let on = (self.on.reading.workbook, self.on.settings);
        self.cells.as_ref()?.grid.clean_as(offset, cell, on)
    }

    /// Where the value at `position` and `offset` lies: its own sheet, as an address writes
    /// it, and its cell (a declared table's cell on the sheet it lies on).
    #[must_use]
    pub fn place(&self, position: usize, offset: usize) -> Option<(String, Cell)> {
        let data = self.region.data()?;
        let row = data.first.row + u32::try_from(position.checked_sub(1)?).ok()?;
        let column = data.first.column + u32::try_from(offset).ok()?;
        match &self.region.span {
            None => Some((written(&self.region.sheet), Cell { row, column })),
            Some(span) => {
                let own = Area {
                    first: Cell { row, column },
                    last: Cell { row, column },
                };
                let (sheet, area) = span.located(own).into_iter().next()?;
                Some((written(sheet), area.first))
            }
        }
    }

    /// The table's key columns as 0.1 named the ones a row by key may be looked up in
    /// (`key_column`, else `key_columns`): its declared key alone, else the only column that
    /// can be one, else every column that can be (every data cell a key, no two the same).
    ///
    /// # Errors
    /// As [`TableCells::serve`].
    pub fn key_columns(&self) -> Result<Vec<String>, SourceError> {
        match &self.region.key {
            Some(key) => Ok(vec![key.clone()]),
            None => self.key_candidates(),
        }
    }

    /// The columns that can be the table's key, in its order: every data cell a key, no two
    /// the same (0.1's `key_columns`); none without data rows read, and none left as saved by
    /// [`TableCells::serve_within`]'s limit.
    ///
    /// # Errors
    /// As [`TableCells::serve`].
    pub fn key_candidates(&self) -> Result<Vec<String>, SourceError> {
        let Some(cells) = &self.cells else {
            return Ok(Vec::new());
        };
        let found = cells
            .key_candidates(&self.region, &self.on, |offset| self.served.past(offset))?
            .into_iter();
        Ok(found.filter_map(|i| self.region.columns.get(i).cloned()).collect())
    }

    /// The key of data row `position` (from 1) in the table's key column (declared, or the
    /// only one), when every row's key is unique (0.1's `key_index(...).unique`).
    ///
    /// # Errors
    /// The call was cancelled.
    pub fn unique_key(&self, position: usize) -> Result<Option<String>, SourceError> {
        let Some(cells) = &self.cells else { return Ok(None) };
        let index = match cells.key(&self.region, &self.on) {
            Ok(index) if index.unique() => index,
            Err(e) if e.kind == SourceErrorKind::Stopped => return Err(e),
            _ => return Ok(None),
        };
        Ok(position
            .checked_sub(1)
            .and_then(|p| index.keys.get(p).cloned().flatten()))
    }

    /// The table's key column where it names every row once and rows are read.
    pub(super) fn unique_index(&self) -> Result<Option<Arc<KeyIndex>>, SourceError> {
        let Some(cells) = self.cells.as_ref().filter(|_| !self.selected.positions.is_empty()) else {
            return Ok(None);
        };
        match cells.key(&self.region, &self.on) {
            Err(error) if error.kind == SourceErrorKind::Stopped => Err(error),
            found => Ok(found.ok().filter(|k| k.unique())),
        }
    }

    /// Each data row's key in the column called `column`, else in the table's key column
    /// (its declared key, else the only column that can be one); none without data rows
    /// read.
    ///
    /// # Errors
    /// No such column; no key column (`no_key_column`, the columns that can be one its
    /// options).
    pub fn row_keys(&self, column: Option<&str>) -> Result<RowKeys, SourceError> {
        let Some(cells) = &self.cells else {
            return Ok(RowKeys::default());
        };
        let index = match column {
            Some(name) => {
                let mut keyed = self.region.as_ref().clone();
                let offset = self.region.column_index(name)?;
                keyed.key = self.region.columns.get(offset).cloned();
                cells.key(&keyed, &self.on)?
            }
            None => cells.key(&self.region, &self.on)?,
        };
        Ok(RowKeys {
            column: index.column.clone(),
            keys: index.keys.clone(),
            unique: index.unique(),
        })
    }

    /// The shared formula groups the read of the table's rows passed (none for a table over
    /// several sheets): each group's text as written and the range it fills.
    #[must_use]
    pub fn groups(&self) -> Option<&crate::cells::SharedGroups> {
        Some(self.cells.as_ref()?.grid.groups())
    }

    /// [`Self::place`]'s address, `Stock!F2`.
    #[must_use]
    pub fn address(&self, position: usize, offset: usize) -> Option<String> {
        self.place(position, offset)
            .map(|(sheet, cell)| format_cell(&sheet, cell.row, cell.column))
    }
}

/// Every data row of `region` (one found already: a table, name, declared table or
/// detected region), its cells kept in the version's cache, as [`read_table`] reads the whole
/// of it.
///
/// # Errors
/// The workbook's parts unreadable.
pub fn read_region<'r>(on: TableReading<'r>, region: &'r Region) -> Result<TableCells<'r>, SourceError> {
    let positions: Vec<usize> = (1..=region.rows()).collect();
    let cells = if positions.is_empty() {
        None
    } else {
        Some(on.reading.cache.cells(on.reading.workbook, region, on.settings)?)
    };
    Ok(TableCells {
        region: Cow::Borrowed(region),
        selected: Selected {
            address: region.whole_text(),
            kind: "table",
            column: None,
            positions,
            near: Vec::new(),
        },
        cells,
        on,
        served: Overlay::default(),
    })
}

/// The table `address` names in the version `on` reads, what it selects -- a whole table, a
/// column, rows by position, range or key, or one value -- and its data cells, kept in the
/// version's cache. `key` names the key column a row by key is looked up in, in place of the
/// table's own.
///
/// # Errors
/// What [`Regions::find`](super::Regions::find) and resolving the address refuse; a `key` the
/// table has no column for; the call cancelled; the workbook's parts unreadable.
pub fn read_table<'r>(
    on: TableReading<'r>,
    address: &TableAddress,
    key: Option<&str>,
) -> Result<TableCells<'r>, SourceError> {
    let (workbook, cache, settings) = (on.reading.workbook, on.reading.cache, on.settings);
    let mut region = on.reading.regions.find(workbook, address, cache, settings)?;
    if let Some(key) = key {
        let index = region.column_index(key)?;
        let name = region.columns.get(index).cloned();
        region.to_mut().key = name;
    }
    let mut read: Option<Arc<RegionCells>> = None;
    let selected = {
        let mut keys = |r: &Region| {
            let cells = match &read {
                Some(found) => Arc::clone(found),
                None => {
                    let found = cache.cells(workbook, r, settings)?;
                    read = Some(Arc::clone(&found));
                    found
                }
            };
            cells.key(r, &on)
        };
        region.resolve(address, &mut keys)?
    };
    let cells = match read {
        Some(found) => Some(found),
        None if selected.positions.is_empty() => None,
        None => Some(cache.cells(workbook, &region, settings)?),
    };
    Ok(TableCells {
        region,
        selected,
        cells,
        on,
        served: Overlay::default(),
    })
}
