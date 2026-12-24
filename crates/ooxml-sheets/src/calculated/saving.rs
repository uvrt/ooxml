//! Owns: what a save writes in a workbook version's formula cells ([`saved_values`]): the value
//! every read gives, or none where they give none, so that no reader of the file is given one an
//! edit outdated. Only a workbook the edits asked Excel to calculate is written to, and of it
//! only the cells that hold another value.
//!
//! **Hidden cells.** The file is its owner's: a formula cell hidden from the model has its value
//! too, from a calculation of its own that hides nothing ([`Owner`]). It is given to hidden cells
//! alone. A cell the model may read that rests on a hidden one has none, as in every read: the
//! file may be opened again for the same model.
//!
//! Must not: change a cell without a formula that no formula fills, or say anything of a hidden cell.

use super::grid::changed::{held, Held};
use super::grid::{Found, Grid};
use super::{CalculateError, Calculated, Limits, Reading, Seen, Unserved, Value, Values, Versions};
use crate::address::format_cell;
use crate::book::SharedStrings;
use crate::cells::ReadSettings;
use crate::source::{Regions, SourceCache, Uncalculable, Uncalculated};
use crate::store::valued::valued;
use crate::store::{CellRef, Kind};
use crate::{Area, Cell, SheetsError, Workbook};
use ooxml_opc::Package;
use std::borrow::Cow;
use std::sync::Arc;

/// The most cells one save reads and calculates, however long that takes: the same workbook
/// always saves the same. Those past it have no value.
const MOST: Limits = Limits {
    cells: 200_000_000,
    bytes: 96 << 20,
};
/// The cells asked for at once.
const BATCH: usize = 16_384;

/// What a save writes.
#[derive(Debug, Clone, Default)]
pub struct SavedValues {
    /// The package with the values; `None` where every cell holds its own already.
    pub package: Option<Package>,
    /// Why the formula cells the model may read are not calculated: those counted as `old`
    /// keep a value no edit outdated, the others have none.
    pub why: Uncalculated,
}

/// [`saved_values`] within a save's limits.
pub(crate) fn saved_whole(reading: &Reading<'_>, settings: &ReadSettings) -> Result<SavedValues, CalculateError> {
    let limits = MOST;
    saved_values(&Reading { limits, ..*reading }.with(settings))
}

/// The version `reading` is of as a save writes it ([`crate::source::TableReading::saved`]).
///
/// # Errors
/// The read was cancelled, or a part cannot be read.
pub fn saved_values(reading: &Reading<'_>) -> Result<SavedValues, CalculateError> {
    let seen = Seen::default();
    let reading = Reading {
        seen: Some(&seen),
        ..*reading
    };
    let values = Values::of(reading.cache);
    if !values.asked_for(&reading)? {
        return Ok(SavedValues::default());
    }
    if let Some(kept) = values.kept_saved(&reading) {
        return Ok(kept);
    }
    let (out, bytes) = made(reading)?;
    values.keep_saved(&reading, (seen.resting(reading.now), out.clone(), bytes));
    Ok(out)
}

/// What a save writes of the version `reading` is of, and the bytes it takes.
fn made(reading: Reading<'_>) -> Result<(SavedValues, usize), CalculateError> {
    let (mut out, mut bytes) = (SavedValues::default(), 0);
    let workbook = reading.workbook;
    let strings = workbook.strings_as_stored()?;
    let hidden: Vec<Vec<Area>> = workbook
        .sheets()
        .iter()
        .map(|sheet| reading.regions.withheld(&sheet.name))
        .collect();
    for part in workbook.sheets().iter().filter_map(|sheet| sheet.part.as_deref()) {
        let _ = workbook.store(part); // read once for both: an error is met below
    }
    let owner = match reading.versions.opened() {
        Some(opened) if hidden.iter().any(|areas| !areas.is_empty()) => Some(Owner::new(workbook, opened)?),
        _ => None,
    };
    let mut shown = Pass::new(reading, &strings);
    let mut others = owner.as_ref().map(|owner| Pass::new(owner.reading(&reading), &strings));
    for (at, (sheet, hidden)) in workbook.sheets().iter().zip(&hidden).enumerate() {
        let Some(part) = sheet.part.as_deref().filter(|_| sheet.holds_cells()) else {
            continue;
        };
        let Some(store) = workbook.store(part).ok().flatten() else {
            continue; // no read gives a cell of it
        };
        let grid = match reading.versions.grid(&store, reading.cancel) {
            Err(CalculateError::Sheets(_)) => continue,
            grid => grid?,
        };
        let is_hidden = |cell: Cell| hidden.iter().any(|area| area.contains(cell));
        shown.sheet(&grid, (at, hidden), |cell| !is_hidden(cell))?;
        if let Some(others) = others.as_mut().filter(|_| !hidden.is_empty()) {
            others.sheet(&grid, (at, &[]), is_hidden)?;
            shown.values.append(&mut others.values);
        }
        if shown.values.is_empty() {
            continue;
        }
        shown.values.sort_by_key(|(cell, _)| (cell.row, cell.column));
        let package = out.package.as_ref().unwrap_or(workbook.package());
        let (package, size) = valued(package, part, workbook.xml_limits(), &shown.values)?;
        out.package = Some(package);
        bytes += size;
        shown.values.clear();
    }
    out.why = shown.why;
    Ok((out, bytes))
}

/// A workbook read as its owner may: nothing withheld, no term redacted; and what it keeps, no
/// longer than the save.
struct Owner {
    workbook: Workbook,
    regions: Regions,
    cache: SourceCache,
    versions: Versions,
}

impl Owner {
    fn new(workbook: &Workbook, opened: &Workbook) -> Result<Owner, SheetsError> {
        let whole = |of: &Workbook| {
            let whole = Workbook::from_package(of.package().clone())?;
            Ok::<_, SheetsError>(whole.with_xml_limits(*of.xml_limits()).with_read(&of.read_sheets()))
        };
        let versions = Versions::default();
        versions.opened_as(&Arc::new(whole(opened)?), &SourceCache::default());
        let workbook = whole(workbook)?;
        Ok(Owner {
            regions: Regions::of(&workbook)?,
            workbook,
            cache: SourceCache::default(),
            versions,
        })
    }

    fn reading<'a>(&'a self, as_asked: &Reading<'a>) -> Reading<'a> {
        Reading {
            workbook: &self.workbook,
            regions: &self.regions,
            cache: &self.cache,
            versions: &self.versions,
            ..*as_asked
        }
    }
}

/// The formula cells of a version as one reader is given them.
struct Pass<'a> {
    reading: Reading<'a>,
    strings: &'a SharedStrings,
    /// What the cells of the sheet are given that hold something else.
    values: Vec<(Cell, Value)>,
    why: Uncalculated,
}

impl<'a> Pass<'a> {
    fn new(reading: Reading<'a>, strings: &'a SharedStrings) -> Pass<'a> {
        Pass {
            reading,
            strings,
            values: Vec::new(),
            why: Uncalculated::default(),
        }
    }

    /// The cells of the sheet at `at`, `grid`, that are `asked` for; `hidden`: the cells of it
    /// this reader is told nothing of.
    fn sheet(
        &mut self,
        grid: &Grid,
        (at, hidden): (usize, &[Area]),
        asked: impl Fn(Cell) -> bool,
    ) -> Result<(), CalculateError> {
        let mut cells = grid
            .results()
            .filter(|(found, _)| asked(found.at))
            .map(|(found, first)| {
                // as a read asks for a cell a block fills
                let first = first.filter(|first| !hidden.iter().any(|area| area.contains(*first)));
                (found, (at, first.unwrap_or(found.at)))
            });
        loop {
            let (found, asked): (Vec<_>, Vec<_>) = cells.by_ref().take(BATCH).unzip();
            if found.is_empty() {
                return Ok(());
            }
            self.batch(&found, &asked)?;
        }
    }

    fn batch(&mut self, found: &[Found<'_>], asked: &[(usize, Cell)]) -> Result<(), CalculateError> {
        let values = Values::of(self.reading.cache);
        let (given, spent) = values.read_each(&self.reading, asked)?;
        self.reading.limits.cells = self.reading.limits.cells.saturating_sub(spent);
        let mut left = Vec::new();
        for ((found, asked), given) in found.iter().zip(asked).zip(given) {
            let why = match given {
                Ok(Calculated { value: Ok(value), .. }) if found.at == asked.1 => {
                    if !holds(found, &value, self.strings) {
                        self.values.push((found.at, value));
                    }
                    continue;
                }
                Ok(Calculated { value: Err(cause), .. }) => Unserved::Cause(cause),
                _ => Unserved::Limit,
            };
            left.push((found, *asked, why));
        }
        let saved = left.iter().filter(|(found, ..)| has_value(&found.cell));
        let saved: Vec<_> = saved.map(|(_, asked, _)| *asked).collect();
        let mut gone = values.outdated(&self.reading, &saved)?.into_iter();
        for (found, (sheet, _), why) in left {
            let saved = has_value(&found.cell);
            let why = if saved && gone.next() == Some(true) {
                self.values.push((found.at, Value::Blank));
                Unserved::Outdated(Box::new(why))
            } else if found.cell.formula().is_none() {
                continue; // a value a block fills, as saved
            } else {
                why
            };
            let sheet = self.reading.workbook.sheets().get(sheet);
            let sheet = sheet.map(crate::book::SheetEntry::written).unwrap_or_default();
            let address = format_cell(&sheet, found.at.row, found.at.column);
            self.why.count(Uncalculable::of(&why, &address, saved));
        }
        Ok(())
    }
}

/// Whether `cell` stores a value.
fn has_value(cell: &CellRef<'_>) -> bool {
    let v = cell.v().is_some_and(|v| !v.is_empty() || cell.kind() == Kind::Str);
    v || cell.is().is_some()
}

/// Whether `found` stores `value` already, however it is written.
fn holds(found: &Found<'_>, value: &Value, strings: &SharedStrings) -> bool {
    let value = match value {
        Value::Number(number) => Held::Number(*number),
        Value::Text(text) if text.is_empty() => return found.cell.kind() == Kind::Str && found.cell.v() == Some(""),
        Value::Text(text) => Held::Text(Cow::Borrowed(text)),
        Value::Bool(is) => Held::Other(Kind::Bool, if *is { "1" } else { "0" }),
        Value::Error(error) => Held::Other(Kind::Error, error.code()),
        Value::Blank | Value::NotCalculated(_) => return !has_value(&found.cell),
    };
    held(found, strings) == value
}
