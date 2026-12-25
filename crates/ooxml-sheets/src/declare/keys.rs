//! Owns: a declared table's keys (0.1's `_check_keys`): every data row has a key no other row
//! has, refused otherwise, naming the cells. Keys saved as a read keeps them are judged while
//! their table is declared; a key column with a formula that asks for its
//! calculated value waits until every table is known, since a later one may hide a cell it
//! reads, and is judged by the values the session's readers are given ([`Serving`]). A key not known then is no blank and no
//! double: it is counted, and why ([`UncheckedKeys`]).
//!
//! Must not: judge a key resting on the clock (unique today says nothing of tomorrow), or say
//! anything of a cell hidden from the model.

use super::cells::Reader;
use super::{refused, DeclareError};
use crate::book::Cache;
use crate::calculated::{CalculateError, Reason, Serving, Stopped, Unserved};
use crate::cells::{CellData, TypedCell};
use crate::config::TableSpec;
use crate::source::{key_text, Counted, Region, Uncalculable, Uncalculated};
use crate::{Area, Cell, Workbook};
use ooxml_base::pyfmt::repr_str;
use std::collections::HashMap;

/// The keys calculated at once.
const BATCH: u32 = 4_096;

/// The keys of a declared table that were not checked as its workbook opened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UncheckedKeys {
    /// The table's name.
    pub table: String,
    /// Its key column.
    pub column: String,
    /// Its data rows.
    pub rows: usize,
    /// Those not calculated, and why.
    pub why: Uncalculated,
    /// Those that rest on `TODAY` or `NOW`.
    pub clock: Counted,
    /// Those calculated from a saved value Excel would not vouch for.
    pub unverified: Counted,
}

impl UncheckedKeys {
    /// How many.
    #[must_use]
    pub fn count(&self) -> usize {
        self.why.cells() + self.clock.count + self.unverified.count
    }

    /// One more: the key at `cell`, not calculated for `why`.
    fn add(&mut self, cell: &TypedCell, why: &Unserved) {
        match why {
            Unserved::Cause(cause) if cause.reason == Reason::TimeZone => self.clock.add(&cell.address),
            why => {
                let old = cell.v != CellData::Blank;
                self.why.count(Uncalculable::of(why, &cell.address, old));
            }
        }
    }
}

/// What is known of a row's key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Known {
    /// Its value is the saved one.
    Saved,
    /// It is calculated; `true`: the file has another value saved.
    Calculated(bool),
    /// It is not.
    Not,
}

/// The key column of a table on its sheets.
struct KeyColumn<'r> {
    region: &'r Region,
    name: &'r str,
    /// Its column and first data row in the region's own cells.
    own: Cell,
    /// Its data rows in order: a sheet, the column there, the first row and the last.
    runs: Vec<(&'r str, u32, u32, u32)>,
}

impl<'r> KeyColumn<'r> {
    /// `region`'s, where it has a key.
    fn of(region: &'r Region) -> Result<Option<KeyColumn<'r>>, DeclareError> {
        let Some(name) = region.key.as_deref() else {
            return Ok(None);
        };
        let offset = region
            .column_index(name)
            .map_err(|e| DeclareError::Unreadable(e.message))?;
        let column = region.area.first.column + u32::try_from(offset).unwrap_or(0);
        let row = region.area.first.row + region.header_rows;
        let rows = u32::try_from(region.rows()).unwrap_or(0);
        let last = row + rows.saturating_sub(1);
        let runs = match &region.span {
            _ if rows == 0 => Vec::new(),
            None => vec![(region.sheet.as_str(), column, row, last)],
            Some(span) => {
                let column = span.columns.get(offset).copied().unwrap_or(column);
                let placed = span.runs(row, last).into_iter();
                placed
                    .filter_map(|run| Some((span.parts.get(run.part)?.sheet.as_str(), column, run.top, run.bottom)))
                    .collect()
            }
        };
        Ok(Some(KeyColumn {
            region,
            name,
            own: Cell { row, column },
            runs,
        }))
    }

    /// The address of the key of the data row `index` (from 0).
    fn cell(&self, index: usize) -> String {
        let at = Cell {
            row: self.own.row + u32::try_from(index).unwrap_or(0),
            column: self.own.column,
        };
        self.region.located(Area { first: at, last: at })
    }

    /// `keys`, a row each (`None`: a cell that is no key), `known` as far as they were
    /// calculated: refused where a row known has none, or shares one with another.
    fn judge(
        &self,
        (spec, reader, workbook): (&TableSpec, &Reader<'_>, &Workbook),
        keys: &[Option<String>],
        known: &[Known],
    ) -> Result<(), DeclareError> {
        let of = |index: usize| known.get(index).copied().unwrap_or(Known::Saved);
        let cells = |rows: &[usize]| rows.iter().take(50).map(|row| self.cell(*row)).collect();
        let at = format!("{}.key", spec.path);
        let missing: Vec<usize> = (0..keys.len())
            .filter(|i| matches!(keys.get(*i), Some(None)) && of(*i) != Known::Not)
            .collect();
        if let Some(first) = missing.first() {
            let message = format!(
                "{} rows have no key in column {} (blank, or not text or a whole number), the first at {}{}{}",
                missing.len(),
                repr_str(self.name),
                self.cell(*first),
                calculated_said(&missing, of),
                self.formulas_said(spec, (reader.anew(), workbook), &missing)?
            );
            return Err(refused("no_key", &at, message, cells(&missing)));
        }
        let duplicates = duplicates(keys);
        if let Some(rows) = duplicates.first() {
            let (one, two) = (rows.first().copied().unwrap_or(0), rows.get(1).copied().unwrap_or(0));
            let (which, are) = match duplicates.len() {
                1 => ("a key".to_owned(), "is"),
                count => (format!("{count} keys"), "are"),
            };
            let message = format!(
                "{which} of column {} {are} on more than one row: {} and {} hold the same{}",
                repr_str(self.name),
                self.cell(one),
                self.cell(two),
                calculated_said(rows, of)
            );
            return Err(refused("duplicate_key", &at, message, cells(rows)));
        }
        Ok(())
    }

    /// What a refusal adds where rows of `missing` hold only formulas in the columns shown (a total
    /// under the data, rows filled down below it); and where they are the table's last ones, the
    /// `last_row` that leaves them out.
    fn formulas_said(
        &self,
        spec: &TableSpec,
        (mut whole, workbook): (Reader<'_>, &Workbook),
        missing: &[usize],
    ) -> Result<String, DeclareError> {
        let area = self.region.area;
        let columns: Vec<u32> = match &self.region.span {
            Some(span) => span.columns.clone(),
            None => (area.first.column..=area.last.column).collect(),
        };
        let placed = |(sheet, _, top, bottom): &(&'r str, u32, u32, u32)| {
            let sheet = *sheet;
            (*top..=*bottom).map(move |row| (sheet, row))
        };
        let rows: Vec<(&str, u32)> = self.runs.iter().flat_map(placed).collect();
        let mut found = Vec::new();
        for index in missing {
            let Some((name, row)) = rows.get(*index) else { continue };
            let Some(entry) = workbook.sheets().iter().find(|s| s.name == *name) else {
                continue;
            };
            let cells = whole.sheet(entry)?;
            let mut held = columns.iter().filter_map(|c| cells.cell(*row, *c)).peekable();
            if held.peek().is_some() && held.all(|c| c.formula.is_some()) {
                found.push(*index);
            }
        }
        if found.is_empty() {
            return Ok(String::new());
        }
        let last = found.iter().rev().zip((0..rows.len()).rev());
        let first = last.take_while(|(row, at)| **row == *at).last();
        let above = first.and_then(|(row, _)| rows.get(row.checked_sub(1)?));
        let instead = match spec.capacity {
            Some(_) => " in place of capacity",
            None => "",
        };
        // a header found by its text takes no last_row, and one counts on every sheet of the table
        let above = above.filter(|_| spec.header_match.is_empty() && self.runs.len() == 1);
        let way = above.map_or_else(String::new, |(_, row)| {
            format!("; if the last of them are no data rows, last_row: {row}{instead} leaves them out")
        });
        Ok(format!("; {} of these rows hold only formulas{way}", found.len()))
    }
}

/// What a refusal adds where values at `rows` are calculated: the owner who looks into the file
/// sees the saved ones.
fn calculated_said(rows: &[usize], of: impl Fn(usize) -> Known) -> String {
    let count = |known: Known| rows.iter().filter(|row| of(**row) == known).count();
    let (other, same) = (count(Known::Calculated(true)), count(Known::Calculated(false)));
    if other + same == 0 {
        return String::new();
    }
    let which = match rows.len() {
        all if all == other + same => "these are calculated values".to_owned(),
        all => format!("{} of these {all} cells have a calculated value", other + same),
    };
    let saved = match other {
        0 => String::new(),
        n => format!(", and the file has another one saved in {n} of them"),
    };
    format!("; {which}{saved}")
}

/// The rows of each key that two rows or more share, in the order 0.1 met them: a key's second
/// row first.
fn duplicates(keys: &[Option<String>]) -> Vec<Vec<usize>> {
    // each key's first row, and its place in `out` once it has a second
    let mut met: HashMap<&str, (usize, Option<usize>)> = HashMap::new();
    let mut out: Vec<Vec<usize>> = Vec::new();
    for (index, key) in keys.iter().enumerate() {
        let Some(key) = key.as_deref() else { continue };
        let (first, place) = met.entry(key).or_insert((index, None));
        if *first == index {
            continue;
        }
        let place = *place.get_or_insert_with(|| {
            out.push(vec![*first]);
            out.len() - 1
        });
        if let Some(rows) = out.get_mut(place) {
            rows.push(index);
        }
    }
    out
}

/// The sheet columns the table's keys lie in.
pub(super) fn columns_of(region: &Region) -> Result<Vec<(String, u32)>, DeclareError> {
    let runs = KeyColumn::of(region)?.map_or_else(Vec::new, |c| c.runs);
    Ok(runs.into_iter().map(|(sheet, at, ..)| (sheet.to_owned(), at)).collect())
}

/// The table's keys checked, those that ask for it by the values `serving` gives: the ones not
/// known then. Without `serving`, `None` where one asks, and nothing is judged.
pub(super) fn check(
    region: &Region,
    spec: &TableSpec,
    (reader, workbook): (&mut Reader<'_>, &Workbook),
    mut serving: Option<Serving<'_>>,
) -> Result<Option<UncheckedKeys>, DeclareError> {
    let Some(column) = KeyColumn::of(region)? else {
        return Ok(Some(UncheckedKeys::default()));
    };
    let mut keys: Vec<Option<String>> = Vec::with_capacity(region.rows());
    let mut known: Vec<Known> = Vec::with_capacity(region.rows());
    let mut unchecked = UncheckedKeys {
        table: region.name.clone(),
        column: column.name.to_owned(),
        rows: region.rows(),
        ..UncheckedKeys::default()
    };
    for (name, at, top, bottom) in &column.runs {
        let entry = workbook.sheets().iter().find(|s| s.name == *name);
        let cells = entry.map(|entry| reader.sheet(entry)).transpose()?;
        for first in (*top..=*bottom).step_by(BATCH as usize) {
            let mut asked: Vec<(usize, TypedCell)> = Vec::new();
            for row in first..=(*bottom).min(first + (BATCH - 1)) {
                let cell = cells.and_then(|c| c.cell(row, *at));
                if let Some(cell) = cell.filter(|c| Serving::wants(c)) {
                    asked.push((keys.len(), cell.clone()));
                }
                keys.push(key_text(cell));
                known.push(Known::Saved);
            }
            if asked.is_empty() {
                continue;
            }
            let Some(serving) = &mut serving else {
                return Ok(None);
            };
            let saved: Vec<CellData> = asked.iter().map(|(_, cell)| cell.v.clone()).collect();
            let why = serving.serve(asked.iter_mut().map(|(_, cell)| cell))?;
            let mut why = why.into_iter().peekable();
            for (place, ((index, cell), saved)) in asked.iter().zip(saved).enumerate() {
                let (Some(key), Some(known)) = (keys.get_mut(*index), known.get_mut(*index)) else {
                    continue;
                };
                let now = key_text(Some(cell));
                *known = if let Some((_, why)) = why.next_if(|(at, _)| *at == place) {
                    unchecked.add(cell, &why);
                    Known::Not
                } else {
                    match cell.formula.as_ref().map(|f| f.cache) {
                        Some(Cache::Calculated(None)) => {
                            let another = now != *key || (now.is_none() && saved != cell.v);
                            Known::Calculated(saved != CellData::Blank && another)
                        }
                        Some(Cache::Calculated(Some(_))) => {
                            unchecked.unverified.add(&cell.address);
                            Known::Not
                        }
                        Some(cache) if cache.is_input() => Known::Saved,
                        None => Known::Saved, // a block's, and no edit outdated it
                        _ => Known::Not,      // hidden from the model, which no table's key is
                    }
                };
                *key = now.filter(|_| *known != Known::Not);
            }
        }
    }
    column.judge((spec, reader, workbook), &keys, &known)?;
    Ok(Some(unchecked))
}

impl From<CalculateError> for DeclareError {
    fn from(error: CalculateError) -> Self {
        match error {
            CalculateError::Stopped(Stopped::Cancelled) => DeclareError::Cancelled,
            other => DeclareError::Unreadable(other.to_string()),
        }
    }
}
