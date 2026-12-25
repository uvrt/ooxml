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
use super::{CalculateError, Calculated, Limits, Reading, Seen, Stopped, Unserved, Value, Values, Versions};
use crate::address::format_cell;
use crate::book::SharedStrings;
use crate::cells::ReadSettings;
use crate::source::{Regions, SourceCache, Uncalculable, Uncalculated};
use crate::store::quick::READ;
use crate::store::valued::SheetValues;
use crate::store::{CellRef, Kind};
use crate::write::{written_on_save, Saving};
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
/// The most values of hidden cells kept to check what was written; past it they are calculated again.
const MOST_KEPT: usize = 1 << 20;

/// The values the cells of each sheet part are given that hold something else.
pub type GivenValues = Vec<(String, SheetValues)>;

/// What a save writes.
#[derive(Debug, Clone, Default)]
pub struct SavedValues {
    /// The package with the values, its shared strings as a save writes them; `None` where the
    /// version is saved as it is.
    pub package: Option<Package>,
    /// Why the formula cells the model may read are not calculated: those counted as `old`
    /// keep a value no edit outdated, the others have none.
    pub why: Uncalculated,
    again: Again,
}

/// How the values a save wrote are known again ([`given_again`]).
#[derive(Debug, Clone)]
enum Again {
    /// Asked of the calculation again.
    Ask,
    /// These those of the hidden cells, which a calculation of its own gave; the others asked.
    Hidden(Arc<GivenValues>),
    /// These all: the save went past a limit another asking may not.
    All(Arc<GivenValues>),
}

impl Default for Again {
    fn default() -> Again {
        Again::All(Arc::default())
    }
}

impl<'a> Reading<'a> {
    /// This within a save's limits, with `settings`.
    pub(crate) fn whole(&self, settings: &ReadSettings) -> Reading<'a> {
        let limits = MOST;
        Reading { limits, ..*self }.with(settings)
    }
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
    let asked = values.asked_for(&reading)?;
    if let Some(kept) = asked.then(|| values.kept_saved(&reading)).flatten() {
        return Ok(kept);
    }
    let given = if asked { given(reading, None)? } else { Given::default() };
    let again = match given.hidden {
        _ if !asked || given.limited => Again::All(Arc::new(given.values.clone())),
        Some(hidden) if hidden.iter().map(|(_, values)| values.len()).sum::<usize>() > MOST_KEPT => Again::Ask,
        Some(hidden) => Again::Hidden(Arc::new(hidden)),
        None => Again::Ask,
    };
    let out = SavedValues {
        package: written(&reading, given.values)?,
        why: given.why,
        again,
    };
    if asked {
        let bytes = out.bytes(reading.workbook.package());
        values.keep_saved(&reading, (seen.resting(reading.now), out.clone(), bytes));
    }
    Ok(out)
}

/// The package with `values`, or a stop.
fn written(reading: &Reading<'_>, values: GivenValues) -> Result<Option<Package>, CalculateError> {
    let saving = Saving {
        values,
        limits: *reading.workbook.xml_limits(),
        window: READ,
        cancel: reading.cancel,
    };
    let written = written_on_save(reading.workbook.package(), saving);
    if written.is_err() && reading.cancel.is_cancelled() {
        return Err(CalculateError::Stopped(Stopped::Cancelled));
    }
    Ok(written?)
}

/// The values `saved`, a save of the version `reading` is of, gave its cells: of the calculation,
/// not of what was written.
///
/// # Errors
/// As [`saved_values`].
pub fn given_again(reading: &Reading<'_>, saved: &SavedValues) -> Result<Arc<GivenValues>, CalculateError> {
    let known = match &saved.again {
        Again::All(values) => return Ok(Arc::clone(values)),
        Again::Hidden(values) => Some(&**values),
        Again::Ask => None,
    };
    Ok(Arc::new(given(*reading, known)?.values))
}

impl SavedValues {
    /// The bytes it takes beside the version of `package`.
    fn bytes(&self, package: &Package) -> usize {
        let list = |values: &GivenValues| -> usize {
            let sheets = values.iter().map(|(_, values)| values.capacity());
            sheets.sum::<usize>() * size_of::<(Cell, Value)>()
        };
        let values = match &self.again {
            Again::Ask => 0,
            Again::Hidden(values) | Again::All(values) => list(values),
        };
        let compressed = self.package.as_ref().map_or(0, |written| {
            let parts = written.changed_from(package).into_iter();
            let sizes = parts.filter_map(|part| Some(written.stored_entry(&part)?.compressed_size));
            usize::try_from(sizes.sum::<u64>()).unwrap_or(usize::MAX)
        });
        values + compressed
    }
}

/// What the formula cells of a version are given.
#[derive(Default)]
struct Given {
    values: GivenValues,
    /// Those of cells hidden from the model, where any are hidden.
    hidden: Option<GivenValues>,
    why: Uncalculated,
    /// Whether a cell has no value for a limit's sake.
    limited: bool,
}

/// What the cells of the version `reading` is of are given; `known`: the hidden ones' values.
fn given(reading: Reading<'_>, known: Option<&GivenValues>) -> Result<Given, CalculateError> {
    let mut out = Given::default();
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
        Some(opened) if known.is_none() && hidden.iter().any(|areas| !areas.is_empty()) => {
            out.hidden = Some(Vec::new());
            Some(Owner::new(workbook, opened)?)
        }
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
        let mut values = std::mem::take(&mut shown.values);
        if let Some(others) = others.as_mut().filter(|_| !hidden.is_empty()) {
            others.sheet(&grid, (at, &[]), is_hidden)?;
            let theirs = std::mem::take(&mut others.values);
            values.extend(theirs.iter().cloned());
            if let Some(hidden) = out.hidden.as_mut().filter(|_| !theirs.is_empty()) {
                hidden.push((part.to_owned(), theirs));
            }
        }
        let known = known.into_iter().flatten().filter(|(own, _)| own == part);
        values.extend(known.flat_map(|(_, values)| values.iter().cloned()));
        if !values.is_empty() {
            let place = |(cell, _): &(Cell, Value)| (cell.row, cell.column);
            if !values.is_sorted_by_key(place) {
                values.sort_by_key(place);
            }
            out.values.push((part.to_owned(), values));
        }
    }
    out.limited = shown.limited || others.is_some_and(|others| others.limited);
    out.why = shown.why;
    Ok(out)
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
    values: SheetValues,
    why: Uncalculated,
    limited: bool,
}

impl<'a> Pass<'a> {
    fn new(reading: Reading<'a>, strings: &'a SharedStrings) -> Pass<'a> {
        Pass {
            reading,
            strings,
            values: Vec::new(),
            why: Uncalculated::default(),
            limited: false,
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
            self.limited |= matches!(why, Unserved::Limit);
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
