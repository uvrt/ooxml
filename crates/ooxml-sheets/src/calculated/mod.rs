//! Owns: the values of a workbook version's formula cells, calculated on demand
//! ([`Values::read`]) by `ooxml-formula` over the version's own cells: what a calculation may
//! take as input, what it may tell, and the results kept for the next.
//!
//! **Input.** A formula cell's saved value, where [`Cache::is_input`] says so; else the
//! formula, calculated. [`Calculated::unverified`] says that a value rests on a saved one Excel
//! would not vouch for ([`Workbook::calculation`]'s cache says which).
//!
//! **What stays untold.** A cell hidden from the model, on a withheld sheet or holding a
//! redacted term is `withheld`, and so is all that reads it: an area that meets a hidden cell
//! too, blank or not. The cause names the formula that reads it, never the cell read, and no
//! name where that formula's text is itself withheld.
//!
//! Results are kept in the version's [`SourceCache`]: a new version starts with none, an undo
//! finds the ones of the version it brings back. One calculation runs at a time; another
//! caller waits, no lock held, until it ends, stops or panics, or its own is cancelled.
//!
//! Must not: calculate anything itself, change the workbook, or hold a lock while calculating.

mod grid;
mod names;

use crate::address::format_cell;
use crate::book::{decode_xstring, Cache, SharedStrings};
use crate::cells::{number_of, shared_index, CellData};
use crate::source::{meet, Regions, SourceCache};
use crate::store::{CellRef, FormulaKind, Kind};
use crate::{Area, Cell, SheetsError, Workbook};
use grid::{filling, Found, Grid};
use names::Names;
use ooxml_base::held::{Charge, CALCULATED_VALUES};
use ooxml_base::pystr::py_space;
use ooxml_base::Cancel;
use ooxml_formula::{tokens, Calculation, Cells, Content, Formula, Formulas, NotCalculated, Results, Setup, TokenKind};
pub use ooxml_formula::{ExcelError, Reason, Stopped, Value};
use std::cell::{OnceCell, RefCell};
use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How often a caller waiting for another's calculation looks at its own cancellation.
const LOOK_EVERY: Duration = Duration::from_millis(20);

/// How far one read goes.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// The most cells read and formulas calculated.
    pub cells: u64,
    /// The most bytes of results kept for the version. Past it they are let go and made again:
    /// that costs time, and a read that needs more at once is [`Stopped::Limit`].
    pub bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            cells: 50_000_000,
            bytes: 128 << 20,
        }
    }
}

/// The workbook version a read is of, and how it runs.
#[derive(Clone, Copy)]
pub struct Reading<'a> {
    /// The workbook.
    pub workbook: &'a Workbook,
    /// Its regions: what is hidden from the model.
    pub regions: &'a Regions,
    /// What reading the version keeps.
    pub cache: &'a SourceCache,
    /// Whether the host's locale writes numbers with `.` before the decimals.
    pub point: bool,
    /// The caller's cancellation.
    pub cancel: &'a dyn Cancel,
    /// How far it goes.
    pub limits: Limits,
}

/// Why a cell's value is not calculated, as a reply may tell it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cause {
    /// Why.
    pub reason: Reason,
    /// The function, feature, input or reference; empty where there is none, or where the
    /// formula's text is withheld.
    pub name: String,
    /// The address of the first cell it arose in.
    pub at: String,
}

/// A cell's value.
#[derive(Debug, Clone, PartialEq)]
pub struct Calculated {
    /// The value, or why there is none.
    pub value: Result<Value, Cause>,
    /// It is, or rests on, a saved value Excel would not vouch for.
    pub unverified: bool,
}

/// Why a read gave nothing.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CalculateError {
    /// It was cancelled, or went past its [`Limits`]; what it finished is kept.
    #[error("the calculation was stopped")]
    Stopped(Stopped),
    /// The workbook's names, tables or shared strings cannot be read.
    #[error(transparent)]
    Sheets(#[from] SheetsError),
}

/// What one version of a workbook keeps of its calculations.
#[derive(Default)]
pub struct Values {
    state: Mutex<State>,
    ended: Condvar,
}

#[derive(Default)]
enum State {
    #[default]
    Unmade,
    /// A caller calculates.
    Busy,
    Kept(Box<Held>),
}

/// The version's turn to calculate: given back, whatever happens, as it drops.
struct Turn<'v> {
    values: &'v Values,
    held: Option<Box<Held>>,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        *self.values.lock() = self.held.take().map_or(State::Unmade, State::Kept);
        self.values.ended.notify_all();
    }
}

impl Values {
    /// Those of the version `cache` belongs to.
    #[must_use]
    pub fn of(cache: &SourceCache) -> Arc<Values> {
        match cache.kept(|| Ok::<_, std::convert::Infallible>(Values::default())) {
            Ok(values) => values,
            Err(never) => match never {},
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn turn(&self, cancel: &dyn Cancel) -> Result<Turn<'_>, Stopped> {
        let mut state = self.lock();
        loop {
            let held = match std::mem::replace(&mut *state, State::Busy) {
                State::Unmade => None,
                State::Kept(held) => Some(held),
                State::Busy => {
                    if cancel.is_cancelled() {
                        return Err(Stopped::Cancelled);
                    }
                    let waited = self.ended.wait_timeout(state, LOOK_EVERY);
                    state = waited.unwrap_or_else(PoisonError::into_inner).0;
                    continue;
                }
            };
            return Ok(Turn { values: self, held });
        }
    }

    /// The values of `cells`, each on the sheet at its place in [`Workbook::sheets`].
    ///
    /// # Errors
    /// [`CalculateError`]; never for a cell's own sake, whose [`Calculated::value`] says why.
    pub fn read(&self, reading: &Reading<'_>, cells: &[(usize, Cell)]) -> Result<Vec<Calculated>, CalculateError> {
        let mut turn = self.turn(reading.cancel).map_err(CalculateError::Stopped)?;
        let held = match &mut turn.held {
            Some(held) => held,
            unmade => unmade.insert(Box::new(Held::new(reading)?)),
        };
        let setup = Setup {
            cells: reading.limits.cells,
            bytes: reading.limits.bytes,
            en_us: reading.point,
        };
        let results = std::mem::take(&mut held.results);
        let mut full = results.bytes() > 0;
        let port = Port { reading, held };
        let calculation = |results| Calculation::new(&port, reading.cancel, setup).with(results);
        let mut run = calculation(results);
        let mut out = Vec::with_capacity(cells.len());
        let mut stopped = None;
        for (sheet, cell) in cells {
            let at = on(u32::try_from(*sheet).unwrap_or(u32::MAX), *cell);
            let mut value = run.value(at);
            if value == Err(Stopped::Limit) && full && run.bytes() > setup.bytes {
                // what earlier reads kept fills it: once, start again without them
                full = false;
                run = calculation(Results::default());
                value = run.value(at);
            }
            match value {
                Ok(value) => out.push(Calculated {
                    unverified: run.unverified(at),
                    value: match value {
                        Value::NotCalculated(cause) => Err(port.told(&cause)),
                        value => Ok(value),
                    },
                }),
                Err(why) => {
                    stopped = Some(why);
                    break;
                }
            }
        }
        let results = run.into_results();
        held.results = results;
        held.charge.set(held.bytes());
        stopped.map_or(Ok(out), |why| Err(CalculateError::Stopped(why)))
    }
}

/// What is kept between reads.
struct Held {
    results: Results,
    formulas: RefCell<Formulas>,
    /// Each sheet's cells, once one is read; `None` inside: it cannot be read.
    grids: Vec<OnceCell<Option<Grid>>>,
    names: Names,
    strings: Arc<SharedStrings>,
    /// The shared strings that hold a redacted term.
    redacted: HashSet<usize>,
    /// The cells hidden from the model, by sheet.
    hidden: Vec<Vec<Area>>,
    /// What its formulas' saved values are worth.
    cache: Cache,
    charge: Charge,
}

impl Held {
    fn new(reading: &Reading<'_>) -> Result<Held, SheetsError> {
        let workbook = reading.workbook;
        let mut redacted = HashSet::new();
        if let Some(redaction) = workbook.redaction() {
            let strings = workbook.strings_as_stored()?;
            redacted.extend((0..strings.len()).filter(|i| strings.get(*i).is_some_and(|t| redaction.holds(t))));
        }
        let sheets = workbook.sheets();
        Ok(Held {
            results: Results::default(),
            formulas: RefCell::default(),
            grids: sheets.iter().map(|_| OnceCell::new()).collect(),
            names: Names::of(workbook)?,
            strings: workbook.strings()?,
            redacted,
            hidden: sheets.iter().map(|s| reading.regions.withheld(&s.name)).collect(),
            cache: workbook.calculation().cache(),
            charge: Charge::new(&CALCULATED_VALUES, 0),
        })
    }

    fn bytes(&self) -> usize {
        let grids = self.grids.iter().filter_map(|g| g.get()?.as_ref()).map(Grid::bytes);
        self.results.bytes() + self.formulas.borrow().bytes() + grids.sum::<usize>()
    }
}

fn on(sheet: u32, cell: Cell) -> ooxml_formula::Cell {
    ooxml_formula::Cell {
        sheet,
        row: cell.row,
        column: cell.column,
    }
}

fn whole(sheet: u32, area: Area) -> ooxml_formula::Area {
    ooxml_formula::Area {
        first: on(sheet, area.first),
        last: on(sheet, area.last),
    }
}

fn plain(at: ooxml_formula::Cell) -> Cell {
    Cell {
        row: at.row,
        column: at.column,
    }
}

/// A cell that has no value to take, and why.
fn refused(reason: Reason, name: &str, at: ooxml_formula::Cell) -> Content {
    Content::Value(Value::NotCalculated(Arc::new(NotCalculated::new(reason, name, at))))
}

/// The version's cells as the calculation reads them.
struct Port<'a> {
    reading: &'a Reading<'a>,
    held: &'a Held,
}

impl Port<'_> {
    fn grid(&self, sheet: u32) -> Option<&Grid> {
        let workbook = self.reading.workbook;
        let grid = self.held.grids.get(sheet as usize)?.get_or_init(|| {
            let part = workbook.sheets().get(sheet as usize)?.part.as_deref()?;
            Grid::new(&workbook.store(part).ok()??).ok()
        });
        grid.as_ref()
    }

    /// The first cell of `area` the calculation may not read as stored, and what it is
    /// instead: any where a hidden cell is met; a cell of a block whose values are not kept.
    fn barred(&self, area: &ooxml_formula::Area) -> Option<(ooxml_formula::Cell, Content)> {
        let (first, last) = (plain(area.first), plain(area.last));
        let cells = Area { first, last };
        let hidden = self.held.hidden.get(area.first.sheet as usize);
        if hidden.is_some_and(|hidden| hidden.iter().any(|h| meet(cells, *h))) {
            return Some((area.first, Content::Withheld));
        }
        let Some(grid) = self.grid(area.first.sheet) else {
            return Some((area.first, refused(Reason::Unreadable, "sheet", area.first)));
        };
        let kept = self.held.cache.is_input();
        let block = grid.blocks.iter().find(|b| !(kept && b.saved) && meet(cells, b.area))?;
        let at = Cell {
            row: first.row.max(block.area.first.row),
            column: first.column.max(block.area.first.column),
        };
        let at = on(area.first.sheet, at);
        Some((at, refused(Reason::Unsupported, block.kind, at)))
    }

    /// What a stored cell holds.
    fn content(&self, grid: &Grid, found: &Found<'_>, at: ooxml_formula::Cell) -> Content {
        let value = self.value(found.cell, at);
        let Some(formula) = found.cell.formula() else {
            let filled = || grid.blocks.iter().any(|b| b.area.contains(found.at));
            return match value {
                Some(Content::Value(value)) if self.held.cache != Cache::Saved && filled() => {
                    Content::Unverified(value)
                }
                value => value.unwrap_or(Content::Value(Value::Blank)),
            };
        };
        match value {
            Some(Content::Value(value)) if self.held.cache == Cache::Saved => return Content::Value(value),
            Some(Content::Value(value)) if self.held.cache.is_input() => return Content::Unverified(value),
            Some(Content::Withheld) if self.held.cache.is_input() => return Content::Withheld,
            _ => {}
        }
        match (filling(&formula), grid.number(found)) {
            (Some(kind), _) => refused(Reason::Unsupported, kind, at),
            (None, Some(number)) => Content::Formula(u64::from(at.sheet) << 32 | u64::from(number)),
            (None, None) => refused(Reason::Unreadable, "formula", at),
        }
    }

    /// The value a cell stores, a formula's saved one too; `None` for none.
    fn value(&self, cell: CellRef<'_>, at: ooxml_formula::Cell) -> Option<Content> {
        let v = cell.v();
        let trimmed = v.map(|v| v.trim_matches(py_space)).filter(|v| !v.is_empty());
        let unreadable = || refused(Reason::Unreadable, "value", at);
        let text = |text: String| {
            if self.withholds(&text) {
                Content::Withheld
            } else {
                Content::Value(Value::Text(text.into()))
            }
        };
        Some(match cell.kind() {
            Kind::Number => match number_of(v.filter(|v| !v.is_empty())?) {
                #[allow(clippy::cast_precision_loss)] // as Excel reads it: the nearest double
                Some(CellData::Integer(n)) => Content::Value(Value::Number(n as f64)),
                Some(CellData::Float(n)) => Content::Value(Value::Number(n)),
                _ => unreadable(),
            },
            Kind::Shared => match shared_index(v) {
                Some(index) if self.held.redacted.contains(&index) => Content::Withheld,
                index => match index.and_then(|i| self.held.strings.get(i)) {
                    Some(text) => Content::Value(Value::Text(text.into())),
                    None => unreadable(),
                },
            },
            Kind::Inline => text(decode_xstring(cell.is().or(v)?)),
            Kind::Str => text(decode_xstring(v?)),
            Kind::Bool => match trimmed? {
                "1" | "true" => Content::Value(Value::Bool(true)),
                "0" | "false" => Content::Value(Value::Bool(false)),
                _ => unreadable(),
            },
            Kind::Error => match ExcelError::from_code(trimmed?) {
                Some(error) => Content::Value(Value::Error(error)),
                None => refused(Reason::Unsupported, trimmed?, at),
            },
            Kind::Date => {
                trimmed?;
                refused(Reason::Unmeasured, "iso_date", at)
            }
        })
    }

    /// The formula of a cell: a shared group's read where its text is.
    fn read(&self, grid: &Grid, at: ooxml_formula::Cell) -> Option<Arc<Formula>> {
        if self.reading.workbook.calculation().as_displayed {
            return Some(Arc::new(Formula::not(Reason::Unsupported, "precision_as_displayed")));
        }
        if grid.transition {
            return Some(Arc::new(Formula::not(Reason::Unsupported, "transition_evaluation")));
        }
        let found = grid.at(plain(at))?;
        let formula = found.cell.formula()?;
        if formula.kind() == FormulaKind::Shared {
            if let Some(master) = grid.master(formula.group()?, found.place) {
                let read = || self.parse(grid.text_of(master), on(at.sheet, master.at));
                return Some(Arc::clone(master.formula.get_or_init(read)));
            }
        }
        Some(self.parse(formula.text()?, at))
    }

    fn parse(&self, text: &str, at: ooxml_formula::Cell) -> Arc<Formula> {
        let text = decode_xstring(text);
        // a string in the formula tells what is redacted as a cell does
        if self.withholds(&text) {
            let strings = tokens(&text).unwrap_or_default();
            if strings
                .iter()
                .any(|t| t.kind == TokenKind::String && self.withholds(&t.text))
            {
                return Arc::new(Formula::not(Reason::Withheld, ""));
            }
        }
        self.held.formulas.borrow_mut().read(&text, at)
    }

    /// A cause as a reply may tell it.
    fn told(&self, cause: &NotCalculated) -> Cause {
        let sheet = self.reading.workbook.sheets().get(cause.at.sheet as usize);
        let written = sheet.map(crate::book::SheetEntry::written).unwrap_or_default();
        Cause {
            reason: cause.reason,
            name: if cause.name.is_empty() || self.text_withheld(cause.at) {
                String::new()
            } else {
                cause.name.clone()
            },
            at: format_cell(&written, cause.at.row, cause.at.column),
        }
    }

    /// Whether the text of the formula at `at` is one no reply gives.
    fn text_withheld(&self, at: ooxml_formula::Cell) -> bool {
        let Reading {
            workbook,
            regions,
            cache,
            ..
        } = *self.reading;
        if workbook.redaction().is_none() && !regions.withholds() {
            return false;
        }
        let text = || {
            let grid = self.grid(at.sheet)?;
            let found = grid.at(plain(at))?;
            let formula = found.cell.formula()?;
            let group = formula.group().filter(|_| formula.kind() == FormulaKind::Shared);
            let Some(master) = group.and_then(|g| grid.master(g, found.place)) else {
                return Some(decode_xstring(formula.text()?));
            };
            let rows = i64::from(at.row) - i64::from(master.at.row);
            let columns = i64::from(at.column) - i64::from(master.at.column);
            ooxml_formula::shift(&decode_xstring(grid.text_of(master)), rows, columns).ok()
        };
        let sheet = workbook.sheets().get(at.sheet as usize).map_or("", |s| s.name.as_str());
        text().is_none_or(|text| {
            self.withholds(&text)
                || regions.formula_withheld(workbook, cache, &text, sheet, plain(at), None)
                || regions.names_withheld_sheet(workbook, &text, Some(sheet))
        })
    }
}

impl Cells for Port<'_> {
    fn cell(&self, at: ooxml_formula::Cell) -> Content {
        if let Some((_, barred)) = self.barred(&ooxml_formula::Area { first: at, last: at }) {
            return barred;
        }
        let found = self.grid(at.sheet).and_then(|grid| Some((grid, grid.at(plain(at))?)));
        found.map_or(Content::Value(Value::Blank), |(grid, found)| {
            self.content(grid, &found, at)
        })
    }

    fn formula(&self, at: ooxml_formula::Cell) -> Arc<Formula> {
        let read = self.grid(at.sheet).and_then(|grid| self.read(grid, at));
        read.unwrap_or_else(|| Arc::new(Formula::not(Reason::Unreadable, "formula")))
    }

    fn next(
        &self,
        area: &ooxml_formula::Area,
        after: Option<ooxml_formula::Cell>,
    ) -> Option<(ooxml_formula::Cell, Content)> {
        let sheet = area.first.sheet;
        if after.is_none() {
            if let Some(barred) = self.barred(area) {
                return Some(barred);
            }
        }
        let cells = Area {
            first: plain(area.first),
            last: plain(area.last),
        };
        let grid = self.grid(sheet)?;
        let found = grid.next(cells, after.map(plain))?;
        let at = on(sheet, found.at);
        Some((at, self.content(grid, &found, at)))
    }

    fn sheet(&self, prefix: &str) -> Result<u32, Reason> {
        self.held.names.sheet(self.reading.workbook, prefix)
    }

    fn named(&self, text: &str, at: ooxml_formula::Cell) -> Result<ooxml_formula::Area, Reason> {
        self.held.names.area(self.reading.workbook, text, at)
    }

    fn withholds(&self, text: &str) -> bool {
        self.reading.workbook.redaction().is_some_and(|r| r.holds(text))
    }
}
