//! Owns: a read's formula cells given their calculated values ([`Calculating`]): only those
//! with no saved value Excel would keep, and never a cell hidden from the model; and what a
//! page says of the ones not calculated ([`Causes`]: `not_calculated`), once for each reason.
//!
//! Must not: calculate where nothing asks for it, or say anything of a cell the page leaves
//! out.

use super::page::ReadValue;
use super::read_error;
use super::size::size;
use crate::call::BookCall;
use ooxml_base::Cancel;
use ooxml_sheets::calculated::{CalculateError, Limits, Reading, Serving, Unserved};
use ooxml_sheets::cells::TypedCell;
use ooxml_sheets::source::{SourceError, TableCells};
use ooxml_sheets::Area;
use ooxml_tools::{Failure, ToolError};
use serde_json::{Map, Value};

/// The most entries `not_calculated` lists.
const LISTED: usize = 10;
/// The room `cut.not_calculated` takes.
const CUT_ROOM: isize = 28;

/// One read's calculation, as its rows ask for it.
pub(super) struct Calculating<'c> {
    serving: Serving<'c>,
    /// The areas hidden from the model, by the sheet as an address writes it.
    hidden: Vec<(String, Vec<Area>)>,
    /// The sheet looked up last, as an address writes it, and its place.
    sheet: (String, usize),
}

impl<'c> Calculating<'c> {
    pub(super) fn new(call: &BookCall<'c>, hidden: Vec<(String, Vec<Area>)>, cancel: &'c dyn Cancel) -> Self {
        let reading = Reading {
            workbook: call.book,
            regions: call.regions,
            cache: call.sources,
            versions: call.versions,
            point: true, // the settings' ([`Serving::new`])
            cancel,
            limits: Limits::default(),
        };
        Calculating {
            serving: Serving::new(reading, call.settings),
            hidden,
            sheet: (String::new(), usize::MAX),
        }
    }

    /// The cells of `row` that ask for it given their calculated values; for each not
    /// calculated, its place in `row` and why.
    ///
    /// # Errors
    /// The call was cancelled, or the workbook cannot be read.
    pub(super) fn serve<'t>(
        &mut self,
        call: &BookCall<'_>,
        row: impl Iterator<Item = &'t mut TypedCell>,
    ) -> Result<Vec<(usize, Unserved)>, ToolError> {
        let (mut places, mut asked) = (Vec::new(), Vec::new());
        for (place, cell) in row.enumerate().filter(|(_, cell)| Serving::wants(cell)) {
            let sheet = cell.address.rsplit_once('!').map_or("", |(sheet, _)| sheet);
            let hidden = |(s, areas): &(String, Vec<Area>)| s == sheet && areas.iter().any(|a| a.contains(cell.cell));
            if self.hidden.iter().any(hidden) {
                continue;
            }
            if self.sheet.1 == usize::MAX || self.sheet.0 != sheet {
                let Some(at) = call.book.sheets().iter().position(|s| s.written() == sheet) else {
                    continue;
                };
                self.sheet = (sheet.to_owned(), at);
            }
            places.push(place);
            asked.push((self.sheet.1, cell));
        }
        if asked.is_empty() {
            return Ok(Vec::new());
        }
        let found = self.serving.serve(&mut asked).map_err(|error| match error {
            CalculateError::Stopped(_) => ToolError::failure(
                Failure::Timeout,
                "xlsx_read stopped before it finished (the call was cancelled or ran past its deadline)",
            ),
            CalculateError::Sheets(error) => read_error(call, SourceError::from(error)),
        })?;
        let unserved = places.into_iter().zip(found);
        Ok(unserved.filter_map(|(place, why)| Some((place, why?))).collect())
    }

    /// The cells of a table's row `position` (its columns `offsets`) that ask for it, each
    /// with its calculated value; and why the others have none, by offset.
    ///
    /// # Errors
    /// As [`Calculating::serve`].
    pub(super) fn table_row(
        &mut self,
        call: &BookCall<'_>,
        cells: &TableCells<'_>,
        position: usize,
        offsets: impl Iterator<Item = usize>,
    ) -> Result<Served, ToolError> {
        let mut own: Vec<(usize, TypedCell)> = offsets
            .filter_map(|offset| Some((offset, asking(cells, position, offset)?)))
            .collect();
        let why = self.serve(call, own.iter_mut().map(|(_, cell)| cell))?;
        let why: Vec<_> = why
            .into_iter()
            .filter_map(|(k, why)| Some((own.get(k)?.0, why)))
            .collect();
        own.retain(|(offset, _)| why.iter().all(|(o, _)| o != offset));
        for (offset, cell) in &mut own {
            // a merged area's other cell: its first's value at its own place
            if let Some(copy) = cells.cell(position, *offset).filter(|c| c.formula.is_none()) {
                (cell.cell, cell.hidden, cell.formula) = (copy.cell, copy.hidden, None);
                cell.address.clone_from(&copy.address);
            }
        }
        Ok(Served { cells: own, why })
    }
}

/// A table row's cells calculated, and why others were not, each by its column's offset.
#[derive(Default)]
pub(super) struct Served {
    pub(super) cells: Vec<(usize, TypedCell)>,
    pub(super) why: Vec<(usize, Unserved)>,
}

/// The cell at `position` and `offset` where it asks for its calculated value; for one a
/// merged area's first cell gives its value, that first cell.
fn asking(cells: &TableCells<'_>, position: usize, offset: usize) -> Option<TypedCell> {
    let cell = cells.cell(position, offset)?;
    if cell.formula.is_some() || cells.region.fills.is_empty() {
        return Serving::wants(cell).then(|| cell.clone());
    }
    let fill = cells.region.fills.iter().find(|area| area.contains(cell.cell))?;
    let up = usize::try_from(cell.cell.row - fill.first.row).ok()?;
    let first = cells.cell(position.checked_sub(up)?, offset)?;
    let filled = (&first.v, first.t, first.issue) == (&cell.v, cell.t, cell.issue);
    (filled && Serving::wants(first)).then(|| first.clone())
}

/// Why the cells a page gives are not calculated: an entry for each reason and name, with the
/// first cell it arose in and how many cells of the page it leaves so.
pub(super) struct Causes {
    entries: Vec<Entry>,
    /// The cells no entry says it of.
    more: usize,
    /// The characters the entries take, and the most they may.
    size: isize,
    most: isize,
}

struct Entry {
    reason: &'static str,
    name: String,
    at: String,
    count: usize,
    /// How many of them are given with an old saved value.
    old: usize,
}

impl Entry {
    fn of(value: &ReadValue, why: &Unserved) -> Entry {
        let old = usize::from(value.json.get("v").is_some_and(|v| !v.is_null()));
        let (reason, name, at) = match why {
            Unserved::Cause(cause) => (cause.reason.as_str(), cause.name.clone(), cause.at.clone()),
            Unserved::Limit => ("limit", String::new(), value.a().to_owned()),
        };
        Entry {
            reason,
            name,
            at,
            count: 1,
            old,
        }
    }

    fn given(&self) -> Value {
        let mut out = Map::new();
        out.insert("reason".into(), Value::from(self.reason));
        if !self.name.is_empty() {
            out.insert("name".into(), Value::from(self.name.as_str()));
        }
        out.insert("at".into(), Value::from(self.at.as_str()));
        out.insert("count".into(), Value::from(self.count));
        if self.old > 0 {
            out.insert("old_values".into(), Value::from(self.old));
        }
        Value::Object(out)
    }

    /// The characters it takes, whatever it counts.
    fn room(&self) -> isize {
        let most = Entry {
            reason: self.reason,
            name: self.name.clone(),
            at: self.at.clone(),
            count: 9_999_999,
            old: 9_999_999,
        };
        isize::try_from(size(&most.given()) + 1).unwrap_or(isize::MAX)
    }
}

impl Causes {
    /// None yet, for a page of `budget` characters: they take a quarter of it at most.
    pub(super) fn within(budget: isize) -> Causes {
        Causes {
            entries: Vec::new(),
            more: 0,
            size: 0,
            most: budget / 4,
        }
    }

    /// The characters they take now.
    pub(super) fn size(&self) -> isize {
        self.size
    }

    /// These with the cells of `row` the page may give, hidden ones aside; `None` where no
    /// cell of it adds any.
    pub(super) fn with<'v>(&self, row: impl Iterator<Item = &'v ReadValue>) -> Option<Causes> {
        let mut out: Option<Causes> = None;
        for value in row {
            let Some(why) = &value.why else { continue };
            out.get_or_insert_with(|| self.copy()).add(value, why);
        }
        out
    }

    fn copy(&self) -> Causes {
        let entries = self.entries.iter().map(|e| Entry {
            reason: e.reason,
            name: e.name.clone(),
            at: e.at.clone(),
            ..*e
        });
        Causes {
            entries: entries.collect(),
            ..*self
        }
    }

    fn add(&mut self, value: &ReadValue, why: &Unserved) {
        let entry = Entry::of(value, why);
        let known = self
            .entries
            .iter_mut()
            .find(|e| e.reason == entry.reason && e.name == entry.name);
        if let Some(known) = known {
            known.count += 1;
            known.old += entry.old;
            return;
        }
        if self.size == 0 {
            self.size = isize::try_from(size(&Value::from("not_calculated"))).unwrap_or(isize::MAX) + 4 + CUT_ROOM;
        }
        let room = entry.room();
        if self.entries.len() < LISTED && self.size.saturating_add(room) <= self.most {
            self.size += room;
            self.entries.push(entry);
        } else {
            self.more += 1;
        }
    }

    /// `not_calculated` (`None`: nothing to say), and the cells it says nothing of.
    pub(super) fn given(&self) -> (Option<Value>, usize) {
        let listed = (!self.entries.is_empty()).then(|| self.entries.iter().map(Entry::given).collect());
        (listed, self.more)
    }
}
