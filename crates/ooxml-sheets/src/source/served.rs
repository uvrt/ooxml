//! Owns: a table's cells as every reader of values sees them: a formula cell's calculated value
//! in place of one Excel would not keep ([`Serving`], the one place that decides it), and why
//! the others have none ([`Uncalculated`]). A call's [`TableReading`] says of which version, and
//! how far; the columns it asks for are calculated in batches and held beside the grid as saved,
//! each value and its status alone, until the call ends ([`Overlay`]). What the version keeps of
//! them is [`Values`](crate::calculated::Values)' alone, let go as its other results are.
//!
//! Must not: calculate for a column no cell of asks for it, or keep a value past the call.

use super::grid::{CleanedCell, Grid};
use super::{key_text, KeyFinder, Region, RegionCells, SourceError};
use crate::book::Cache;
use crate::calculated::{
    given_again, saved_values, CalculateError, GivenValues, Host, Limits, Reading, SavedValues, Seen, Serving, Taken,
    Unserved, Versions,
};
use crate::cells::{CellData, Filled, Issue, ReadSettings, TypedCell, ValueType};
use crate::clean::Cleaned;
use crate::source::{Regions, SourceCache};
use crate::Workbook;
use ooxml_base::Cancel;
use std::sync::Arc;

/// The cells calculated at once.
const BATCH: usize = 4_096;
/// The most reasons [`Uncalculated`] lists.
const REASONS: usize = 10;
/// In [`Column::at`]: a cell that asked and was not calculated.
const UNSERVED: u32 = u32::MAX;

/// The version of a workbook a call reads tables of, and how.
#[derive(Clone, Copy)]
pub struct TableReading<'a> {
    pub(super) reading: Reading<'a>,
    pub(super) settings: &'a ReadSettings,
}

impl<'a> TableReading<'a> {
    /// `workbook`'s tables among `regions`, its cells read with `settings` and kept in `cache`
    /// (all this version's), its formulas' values with those of `versions`; `cancel` ends it.
    #[must_use]
    pub fn new(
        (workbook, regions): (&'a Workbook, &'a Regions),
        (settings, cache): (&'a ReadSettings, &'a SourceCache),
        versions: &'a Versions,
        cancel: &'a dyn Cancel,
    ) -> TableReading<'a> {
        TableReading {
            reading: Reading {
                workbook,
                regions,
                cache,
                versions,
                host: Host::EN_US, // the settings' ([`Serving::new`])
                cancel,
                limits: Limits::default(),
                now: None, // the settings' too
                seen: None,
            },
            settings,
        }
    }

    /// These noting in `seen` what the values calculated for them rest on.
    #[must_use]
    pub fn noting(mut self, seen: &'a Seen) -> TableReading<'a> {
        self.reading.seen = Some(seen);
        self
    }

    /// The workbook as a save writes it: its formula cells with the values a read gives, its
    /// shared strings as Excel saves them ([`crate::write::compact_on_save`]).
    ///
    /// # Errors
    /// It was cancelled, or a part cannot be read.
    pub fn saved(&self) -> Result<SavedValues, CalculateError> {
        saved_values(&self.reading.whole(self.settings))
    }

    /// The values the save `saved` of this version gave its cells, of the calculation: what the
    /// file it made is checked against.
    ///
    /// # Errors
    /// As [`TableReading::saved`].
    pub fn given(&self, saved: &SavedValues) -> Result<Arc<GivenValues>, CalculateError> {
        given_again(&self.reading.whole(self.settings), saved)
    }

    /// One read's calculation, nothing calculated yet.
    #[must_use]
    pub fn serving(&self) -> Serving<'a> {
        Serving::new(self.reading, self.settings)
    }
}

/// A cell of a table by its data row (from 1) and its column (from 0).
type Place = (usize, usize);

/// Cells of a table calculated, and why others were not, each by its place.
#[derive(Default)]
pub struct Served {
    /// The cells, each with its calculated value, or without the one an edit outdated.
    pub cells: Vec<(Place, TypedCell)>,
    /// Why each one that asked and is not calculated is not.
    pub why: Vec<(Place, Unserved)>,
}

/// Why formula cells an answer rests on are not calculated: an entry for each reason and name,
/// in the order first met.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Uncalculated {
    /// The first [`REASONS`].
    pub entries: Vec<Uncalculable>,
    /// The cells no entry counts.
    pub more: usize,
}

/// A reason formula cells are not calculated, and how many are not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uncalculable {
    /// Why.
    pub reason: &'static str,
    /// The function, feature, input or reference; empty where there is none.
    pub name: String,
    /// The first cell it arose in.
    pub at: String,
    /// How many cells.
    pub count: usize,
    /// How many of them are given with an old saved value.
    pub old: usize,
    /// How many of them had one that an edit outdated, taken out: Excel calculates them as it
    /// opens the workbook.
    pub outdated: usize,
}

impl Uncalculable {
    /// Why the cell at `address` is not calculated; `old`: it is given with its saved value.
    #[must_use]
    pub fn of(why: &Unserved, address: &str, old: bool) -> Uncalculable {
        let (reason, name, at) = match why {
            Unserved::Cause(cause) => (cause.reason.as_str(), cause.name.clone(), cause.at.clone()),
            Unserved::Limit => ("limit", String::new(), address.to_owned()),
            Unserved::Outdated(why) => {
                return Uncalculable {
                    outdated: 1,
                    ..Uncalculable::of(why, address, false)
                }
            }
        };
        Uncalculable {
            reason,
            name,
            at,
            count: 1,
            old: usize::from(old),
            outdated: 0,
        }
    }
}

impl Uncalculated {
    /// Those of `other` too.
    pub fn add(&mut self, other: &Uncalculated) {
        self.more += other.more;
        for entry in &other.entries {
            self.count(entry.clone());
        }
    }

    /// How many cells.
    #[must_use]
    pub fn cells(&self) -> usize {
        self.more + self.entries.iter().map(|e| e.count).sum::<usize>()
    }

    /// How many of them are given with an old saved value.
    #[must_use]
    pub fn old(&self) -> usize {
        self.entries.iter().map(|e| e.old).sum()
    }

    /// One more.
    pub fn count(&mut self, entry: Uncalculable) {
        let same = |e: &&mut Uncalculable| e.reason == entry.reason && e.name == entry.name;
        if let Some(known) = self.entries.iter_mut().find(same) {
            (known.count, known.old) = (known.count + entry.count, known.old + entry.old);
            known.outdated += entry.outdated;
        } else if self.entries.len() < REASONS {
            self.entries.push(entry);
        } else {
            self.more += entry.count;
        }
    }
}

/// A calculated value, without what its cell is besides.
struct Given {
    v: CellData,
    t: ValueType,
    issue: Option<Issue>,
    serial: Option<f64>,
    format: Option<Arc<str>>,
    cache: Option<Cache>,
    filled: Option<Filled>,
    cleaned: Option<Box<CleanedCell>>,
}

/// A column's calculated values.
struct Column {
    offset: usize,
    /// By data row: 0 not asked for, [`UNSERVED`], else its place in `given`, from 1.
    at: Vec<u32>,
    given: Vec<Given>,
    /// Left as saved, by the call's limit.
    past: bool,
}

/// The values a call was given in place of the ones saved.
#[derive(Default)]
pub(super) struct Overlay {
    columns: Vec<Column>,
    pub(super) why: Uncalculated,
    /// What it holds, taken from the session's budget.
    taken: Option<Taken>,
}

impl Overlay {
    fn given(&self, (position, offset): Place) -> Option<&Given> {
        let column = self.columns.iter().find(|c| c.offset == offset)?;
        let at = *column.at.get(position.checked_sub(1)?)?;
        column.given.get((at as usize).checked_sub(1)?)
    }

    /// `cell`, the grid's at `place`, with the value given for it.
    pub(super) fn over(&self, place: Place, cell: &TypedCell) -> Option<TypedCell> {
        let given = self.given(place)?;
        let mut out = TypedCell {
            v: given.v.clone(),
            t: given.t,
            issue: given.issue,
            serial: given.serial,
            format: given.format.clone(),
            at_limit: false,
            rich: None,
            filled: given.filled,
            ..cell.clone()
        };
        if let (Some(formula), Some(cache)) = (&mut out.formula, given.cache) {
            formula.cache = cache;
        }
        Some(out)
    }

    /// Whether the column `offset` was left as saved, by the call's limit.
    pub(super) fn past(&self, offset: usize) -> bool {
        self.columns.iter().any(|c| c.offset == offset && c.past)
    }

    /// What the column's rules made of the value given at `place`, where one was.
    pub(super) fn cleaned(&self, place: Place) -> Option<Option<&CleanedCell>> {
        self.given(place).map(|g| g.cleaned.as_deref())
    }

    /// The cells of the columns `offsets` in the data rows `positions` that ask for it and did
    /// not before, calculated; at most `room` of them, a column with more left as it is saved.
    pub(super) fn serve(
        &mut self,
        (region, cells): (&Region, &RegionCells),
        on: &TableReading<'_>,
        offsets: impl Iterator<Item = usize>,
        positions: impl Iterator<Item = usize> + Clone,
        room: &mut usize,
    ) -> Result<(), SourceError> {
        let mut serving = on.serving();
        for offset in offsets.filter(|o| cells.grid.asks(*o)) {
            let at = match self.columns.iter().position(|c| c.offset == offset) {
                Some(at) => at,
                None => {
                    self.columns.push(Column {
                        offset,
                        at: vec![0; region.rows()],
                        given: Vec::new(),
                        past: false,
                    });
                    self.columns.len() - 1
                }
            };
            let Some(column) = self.columns.get_mut(at) else {
                continue;
            };
            let new = |column: &Column, p: usize| p.checked_sub(1).and_then(|p| column.at.get(p)) == Some(&0);
            let asking = positions
                .clone()
                .filter(|p| cells.asking(region, (*p, offset)).is_some());
            let fits = *room == usize::MAX || {
                let asks = asking.take(room.saturating_add(1)).count();
                let fits = asks <= *room;
                *room -= if fits { asks } else { 0 };
                column.past |= !fits;
                fits
            };
            let mut batch: Vec<Place> = Vec::with_capacity(BATCH);
            let mut left = positions.clone();
            loop {
                batch.clear();
                batch.extend(
                    left.by_ref()
                        .filter(|p| new(column, *p))
                        .map(|p| (p, offset))
                        .take(BATCH),
                );
                if batch.is_empty() {
                    break;
                }
                let served = if fits {
                    cells.served(region, &mut serving, &batch)?
                } else {
                    cells.unserved(region, &batch)
                };
                for ((position, _), cell) in served.cells {
                    let cleaned = cells.grid.clean_as(offset, &cell, (on.reading.workbook, on.settings));
                    column.given.push(Given {
                        cache: cell.formula.as_ref().map(|f| f.cache),
                        filled: cell.filled,
                        cleaned: cleaned.map(Box::new),
                        v: cell.v,
                        t: cell.t,
                        issue: cell.issue,
                        serial: cell.serial,
                        format: cell.format,
                    });
                    if let Some(slot) = column.at.get_mut(position - 1) {
                        *slot = u32::try_from(column.given.len()).unwrap_or(UNSERVED);
                    }
                }
                for ((position, _), why) in served.why {
                    if let Some(slot) = column.at.get_mut(position - 1).filter(|slot| **slot == 0) {
                        *slot = UNSERVED;
                    }
                    // a merged area's other cells are no formulas: its first is counted
                    if let Some(cell) = cells.grid.cell(position, offset).filter(|c| c.has_formula()) {
                        let old = match cells.grid.cleaned(position, offset) {
                            Some(cleaned) => cleaned.value.is_some(),
                            None => cell.v != CellData::Blank,
                        };
                        self.why.count(Uncalculable::of(&why, &cell.address, old));
                    }
                }
            }
        }
        let held = |c: &Column| c.at.capacity() * 4 + c.given.capacity() * size_of::<Given>();
        let bytes = self.columns.iter().map(held).sum();
        self.taken = (bytes > 0).then(|| serving.taken(bytes));
        Ok(())
    }
}

impl RegionCells {
    /// The cell at `place` where it asks for its calculated value; for one a merged area's
    /// first cell gives its value, that first cell.
    fn asking(&self, region: &Region, (position, offset): Place) -> Option<&TypedCell> {
        let cell = self.grid.cell(position, offset)?;
        if cell.has_formula() || region.fills.is_empty() {
            return Serving::wants(cell).then_some(cell);
        }
        let fill = region.fills.iter().find(|area| area.contains(cell.cell))?;
        let up = usize::try_from(cell.cell.row - fill.first.row).ok()?;
        let first = self.grid.cell(position.checked_sub(up)?, offset)?;
        let filled = (&first.v, first.t, first.issue) == (&cell.v, cell.t, cell.issue);
        (filled && Serving::wants(first)).then_some(first)
    }

    /// The cells at `places` that ask for it, each with its calculated value; and why the
    /// others have none.
    pub(super) fn served(
        &self,
        region: &Region,
        serving: &mut Serving<'_>,
        places: &[Place],
    ) -> Result<Served, SourceError> {
        let mut own: Vec<(Place, Option<TypedCell>)> = places
            .iter()
            .filter_map(|place| Some((*place, Some(self.asking(region, *place)?.clone()))))
            .collect();
        let found = serving.serve(own.iter_mut().filter_map(|(_, cell)| cell.as_mut()))?;
        let mut why = Vec::with_capacity(found.len());
        for (k, reason) in found {
            if let Some((place, cell)) = own.get_mut(k) {
                *cell = cell.take().filter(|c| !Serving::wants(c)); // its saved value stays, or not
                why.push((*place, reason));
            }
        }
        let mut cells = Vec::with_capacity(own.len() - why.len());
        for (place, cell) in own {
            // one hidden from the model is left as it was
            let Some(mut cell) = cell.filter(|c| !Serving::wants(c)) else {
                continue;
            };
            // a merged area's other cell: its first's value at its own place
            if let Some(copy) = self.grid.cell(place.0, place.1).filter(|c| !c.has_formula()) {
                (cell.cell, cell.hidden, cell.formula, cell.filled) = (copy.cell, copy.hidden, None, None);
                cell.address.clone_from(&copy.address);
            }
            cells.push((place, cell));
        }
        Ok(Served { cells, why })
    }

    /// The cells at `places` that ask for it, none calculated: past what the call may.
    fn unserved(&self, region: &Region, places: &[Place]) -> Served {
        let asking = places.iter().filter(|place| self.asking(region, **place).is_some());
        Served {
            cells: Vec::new(),
            why: asking.map(|place| (*place, Unserved::Limit)).collect(),
        }
    }

    /// Each data row's key in the column `offset`.
    pub(super) fn column_keys(
        &self,
        region: &Region,
        on: &TableReading<'_>,
        offset: usize,
    ) -> Result<Vec<Option<String>>, SourceError> {
        let mut keys: Vec<Option<String>> = (1..=region.rows()).map(|p| self.grid.key(p, offset)).collect();
        if self.grid.asks(offset) {
            let mut serving = on.serving();
            for first in (1..=region.rows()).step_by(BATCH) {
                self.calculated_keys(region, on, &mut serving, (first, &[offset]), |(position, _), key| {
                    if let Some(slot) = keys.get_mut(position - 1) {
                        *slot = key;
                    }
                })?;
            }
        }
        Ok(keys)
    }

    /// The columns that can be the table's key, by place: every data cell a key, no two the
    /// same (0.1's `key_columns`); none of those `past` what a call calculates.
    pub(super) fn key_candidates(
        &self,
        region: &Region,
        on: &TableReading<'_>,
        past: impl Fn(usize) -> bool,
    ) -> Result<Vec<usize>, SourceError> {
        let width = region.columns.len();
        let mut finder = KeyFinder::new(width);
        let mut serving = on.serving();
        for first in (1..=region.rows()).step_by(BATCH) {
            // a column is calculated as far as it can still be a key
            let asking: Vec<usize> = (0..width)
                .filter(|o| self.grid.asks(*o) && finder.open(*o) && !past(*o))
                .collect();
            let mut calculated: Vec<(Place, Option<String>)> = Vec::new();
            self.calculated_keys(region, on, &mut serving, (first, &asking), |place, key| {
                calculated.push((place, key));
            })?;
            let mut calculated = calculated.into_iter().peekable();
            for position in first..=region.rows().min(first + BATCH - 1) {
                finder.add((0..width).map(
                    |offset| match calculated.next_if(|(place, _)| *place == (position, offset)) {
                        Some((_, key)) => key,
                        None if past(offset) => None,
                        None => self.grid.key(position, offset),
                    },
                ));
            }
        }
        Ok(finder.keys())
    }

    /// The keys that the calculated values of the columns `offsets` are in the [`BATCH`] of rows
    /// from `first`, row by row.
    fn calculated_keys(
        &self,
        region: &Region,
        on: &TableReading<'_>,
        serving: &mut Serving<'_>,
        (first, offsets): (usize, &[usize]),
        mut take: impl FnMut(Place, Option<String>),
    ) -> Result<(), SourceError> {
        let rows = first..=region.rows().min(first + BATCH - 1);
        let places: Vec<Place> = rows.flat_map(|p| offsets.iter().map(move |o| (p, *o))).collect();
        for (place, cell) in self.served(region, serving, &places)?.cells {
            let cleaned = self.grid.clean_as(place.1, &cell, (on.reading.workbook, on.settings));
            let key = match cleaned.map(|c| c.value) {
                Some(Some(Cleaned::Text(text))) => Some(text),
                Some(_) => None,
                None => key_text(Some(&cell)),
            };
            take(place, key);
        }
        Ok(())
    }
}

/// Whether each column of `rows` has a cell that asks for its calculated value.
pub(super) fn asking(rows: &[Vec<Option<TypedCell>>], width: usize) -> Vec<bool> {
    let mut out = vec![false; width];
    for row in rows {
        for (asks, cell) in out.iter_mut().zip(row) {
            *asks = *asks || cell.as_ref().is_some_and(Serving::wants);
        }
    }
    out
}

impl Grid {
    /// Whether any cell of the column `offset` asks for its calculated value.
    pub(super) fn asks(&self, offset: usize) -> bool {
        self.asks.get(offset).copied().unwrap_or(false)
    }
}
