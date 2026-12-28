//! Owns: the values of a workbook version's formula cells, calculated on demand
//! ([`Values::read`]) by `ooxml-formula` over the version's own cells: what a calculation may
//! take as input, what it may tell, and the results kept for the next.
//!
//! **Input.** A formula cell's saved value, where [`Cache::is_input`] says so; else the
//! formula, calculated. [`Calculated::unverified`] says that a value rests on a saved one Excel
//! would not vouch for ([`Workbook::calculation`]'s cache says which).
//!
//! **The clock.** `TODAY` and `NOW` give [`Reading::now`]. Where Excel keeps saved values it still
//! calculates the formulas it marked; here only those of them whose calculation rests on the
//! clock change ([`Port::live`]), and the others keep their saved value. Results are kept with
//! what of the clock they rest on, and only those let go at another moment.
//!
//! **What stays untold.** A cell hidden from the model, on a withheld sheet or holding a
//! redacted term is `withheld`, and so is all that reads it: an area that meets a hidden cell
//! too, blank or not. The cause names the formula that reads it, never the cell read, and no
//! name where that formula's text is itself withheld.
//!
//! **An edit.** Excel calculates every formula after one, so none of the saved values is an input
//! then. Of a formula that is not calculated here either, [`Values::outdated`] tells whether an
//! edit may have changed what it rests on: its saved value is given only where none did.
//!
//! Results are kept in the version's [`SourceCache`]: a new version starts with none, an undo
//! finds the ones of the version it brings back. One calculation runs at a time; another
//! caller waits, no lock held, until it ends, stops or panics, or its own is cancelled.
//!
//! Must not: calculate anything itself, change the workbook, or hold a lock while calculating.

mod grid;
mod names;
mod outdated;
mod saving;
mod serving;
mod tables;
mod versions;

use crate::address::format_cell;
use crate::book::{decode_xstring, read_xstring, Cache, SharedStrings, StaleReason};
use crate::cells::{number_of, shared_index, CellData, ReadSettings};
use crate::formula::brackets::Written;
use crate::source::{meet, Regions, SourceCache};
use crate::store::{CellRef, FormulaKind, Kind};
use crate::{Area, Cell, SheetsError, Workbook};
use grid::{filling, Block, Found, Grid};
use names::Names;
use ooxml_base::pystr::py_space;
use ooxml_base::{Cancel, LocalMoment, Resting};
use ooxml_formula::collate::Letters;
use ooxml_formula::{
    tokens, Calculation, Cells, Clock, Content, Formula, Formulas, Named, NotCalculated, Reached, Results, Setup,
    TokenKind,
};
pub use ooxml_formula::{ExcelError, Reason, Rests, Stopped, Value};
use ooxml_numfmt::Locale;
use outdated::{Edited, Since};
pub use saving::{given_again, saved_values, GivenValues, SavedValues};
pub(crate) use serving::Taken;
pub use serving::{Serving, Unserved};
use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tables::Placed;
use versions::Room;
pub use versions::Versions;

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
            bytes: 96 << 20,
        }
    }
}

/// What of the host's locale a calculation depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Host {
    /// It writes numbers with `.` before the decimals.
    point: bool,
    /// Where its alphabet has accented letters.
    letters: Letters,
    /// It is English and writes numbers as en-US does ([`Setup::english`]).
    english: bool,
}

impl Host {
    /// Of en-US.
    pub const EN_US: Host = Host {
        point: true,
        letters: Letters::Plain,
        english: true,
    };

    /// Of `locale`.
    #[must_use]
    pub fn of(locale: &Locale) -> Host {
        let point = locale.decimal_separator == '.';
        Host {
            point,
            letters: Letters::of(locale.primary_language()),
            english: point && locale.thousands_separator == ',' && locale.primary_language() == "en",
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
    /// What the workbook's versions keep of their calculations together.
    pub versions: &'a Versions,
    /// What of the host's locale it depends on.
    pub host: Host,
    /// The caller's cancellation.
    pub cancel: &'a dyn Cancel,
    /// How far it goes.
    pub limits: Limits,
    /// The moment `TODAY` and `NOW` give; `None`: they are not calculated.
    pub now: Option<LocalMoment>,
    /// Where what its values rest on is noted.
    pub seen: Option<&'a Seen>,
}

/// What of the clock the values one call calculated rest on: an answer made of them is another
/// at another moment ([`Resting`]).
#[derive(Debug, Default)]
pub struct Seen(AtomicU8);

impl Seen {
    pub(crate) fn add(&self, rests: Rests) {
        self.0.fetch_max(rests as u8, Ordering::Relaxed);
    }

    /// What it all rests on, calculated at `now`.
    #[must_use]
    pub fn resting(&self, now: Option<LocalMoment>) -> Resting {
        let rests = match self.0.load(Ordering::Relaxed) {
            0 => Rests::Neither,
            1 => Rests::Day,
            _ => Rests::Moment,
        };
        Resting { rests, now }
    }
}

impl<'a> Reading<'a> {
    /// This with the locale and the moment of `settings`.
    fn with(self, settings: &ReadSettings) -> Reading<'a> {
        Reading {
            host: Host::of(&settings.locale),
            now: settings.now,
            ..self
        }
    }

    /// The workbook as opened, where this version was edited since and Excel calculates it.
    fn edited_from(&self) -> Option<&'a Arc<Workbook>> {
        let edited = self.workbook.calculation().cache() == Cache::Stale(StaleReason::FullCalcOnLoad);
        let opened = self.versions.opened().filter(|_| edited)?;
        (!opened.package().same_parts(self.workbook.package())).then_some(opened)
    }

    fn clock(&self) -> Option<Clock> {
        let (today, now) = self.now?.serial(self.workbook.date1904());
        Some(Clock { today, now })
    }

    /// Whether a formula Excel marked may rest on the clock, in a workbook whose other saved
    /// values stay: any formula asks for it, or cells are hidden from the model, which are not
    /// to be told apart by this.
    fn live(&self) -> bool {
        let Reading { workbook, regions, .. } = self;
        workbook.calculation().cache() == Cache::Saved
            && (workbook.redaction().is_some() || regions.withholds() || workbook.asks_the_clock())
    }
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
    /// What of the clock it rests on.
    pub rests: Rests,
    /// The style of its cell.
    pub style: i64,
}

/// Why a read gave nothing.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CalculateError {
    /// It was cancelled, or went past its [`Limits`]; what it finished is kept.
    #[error("the calculation was stopped")]
    Stopped(Stopped),
    /// The workbook's names or shared strings cannot be read.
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
        let held = self.held.take().filter(|_| !std::thread::panicking());
        *self.values.lock() = held.map_or(State::Unmade, State::Kept);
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

    /// What the save before wrote of this version, where a save of `reading` writes the same.
    fn kept_saved(&self, reading: &Reading<'_>) -> Option<SavedValues> {
        let state = self.lock();
        let State::Kept(held) = &*state else { return None };
        let (host, (rests, saved, _)) = held.saved.as_ref()?;
        (*host == reading.host && rests.holds(reading.now)).then(|| saved.clone())
    }

    /// `saved`, what a save of `reading` wrote, kept with what was calculated for it.
    fn keep_saved(self: &Arc<Self>, reading: &Reading<'_>, saved: (Resting, SavedValues, usize)) {
        if let State::Kept(held) = &mut *self.lock() {
            held.saved = Some((reading.host, saved));
        }
        reading.versions.keep(self);
    }

    /// The values of `cells`, each on the sheet at its place in [`Workbook::sheets`].
    ///
    /// # Errors
    /// [`CalculateError`]; never for a cell's own sake, whose [`Calculated::value`] says why.
    pub fn read(
        self: &Arc<Self>,
        reading: &Reading<'_>,
        cells: &[(usize, Cell)],
    ) -> Result<Vec<Calculated>, CalculateError> {
        let (found, _) = self.read_each(reading, cells)?;
        let limit = |_| CalculateError::Stopped(Stopped::Limit);
        found.into_iter().collect::<Result<_, Past>>().map_err(limit)
    }

    /// The values of `cells`, or which of the read's [`Limits`] one is past; and how many cells
    /// were read for them.
    ///
    /// # Errors
    /// [`CalculateError`]; never [`Stopped::Limit`].
    pub fn read_each(self: &Arc<Self>, reading: &Reading<'_>, cells: &[(usize, Cell)]) -> Result<Each, CalculateError> {
        let read = self.run(reading, cells);
        reading.versions.keep(self);
        read
    }

    fn run(&self, reading: &Reading<'_>, cells: &[(usize, Cell)]) -> Result<Each, CalculateError> {
        let mut turn = self.turn(reading.cancel).map_err(CalculateError::Stopped)?;
        let held = match &mut turn.held {
            Some(held) => held,
            unmade => unmade.insert(Box::new(Held::new(reading)?)),
        };
        if held.host != reading.host {
            // what numbers read as text depends on it
            (held.host, held.results) = (reading.host, Results::default());
        }
        let clock = reading.clock();
        if held.clock != clock {
            held.results = std::mem::take(&mut held.results).at(held.clock, clock);
            held.clock = clock;
        }
        let mut setup = Setup {
            clock,
            keeps: held.live,
            cells: reading.limits.cells,
            bytes: reading.limits.bytes,
            en_us: reading.host.point,
            letters: reading.host.letters,
            english: reading.host.english,
            from_1904: reading.workbook.date1904(),
        };
        let results = std::mem::take(&mut held.results);
        let port = Port { reading, held };
        let calculation = |results, setup| Calculation::new(&port, reading.cancel, setup).with(results);
        let mut run = calculation(results, setup);
        let mut out = Vec::with_capacity(cells.len());
        let (mut stopped, mut spent) = (None, 0);
        for (sheet, cell) in cells {
            let at = on(u32::try_from(*sheet).unwrap_or(u32::MAX), *cell);
            let mut before = run.bytes();
            let mut value = run.value(at);
            // no room: again without what was kept for other cells, then as long as that finishes
            // more of what it rests on, so that a cell has no value only where none can be had
            let mut alone = before == 0;
            while value == Err(Stopped::Limit) && run.spent() <= setup.cells && !(alone && run.bytes() <= before) {
                spent += run.spent();
                setup.cells = setup.cells.saturating_sub(run.spent());
                let kept = run.into_results();
                let kept = if alone { kept } else { Results::default() };
                (alone, before) = (true, kept.bytes());
                run = calculation(kept, setup);
                value = run.value(at);
            }
            let value = match value {
                Ok(Value::NotCalculated(cause)) => Err(port.told(&cause)),
                Ok(value) => Ok(value),
                Err(Stopped::Limit) => {
                    let room = run.spent() <= setup.cells;
                    out.push(Err(if room { Past::Room } else { Past::Cells })); // those after it may be finished before
                    continue;
                }
                Err(why) => {
                    stopped = Some(why);
                    break;
                }
            };
            let (unverified, rests) = run.rests(at);
            reading.seen.iter().for_each(|seen| seen.add(rests));
            let style = port.found(at, |found| found.cell.style());
            out.push(Ok(Calculated {
                value,
                unverified,
                rests,
                style: style.unwrap_or_default(),
            }));
        }
        spent += run.spent();
        let results = run.into_results();
        held.results = results;
        stopped.map_or(Ok((out, spent)), |why| Err(CalculateError::Stopped(why)))
    }

    /// Whether an edit since the workbook was opened may have changed what each formula cell of
    /// `cells` rests on; not known, and so not said, of a workbook the versions do not have as
    /// opened.
    ///
    /// # Errors
    /// [`CalculateError`]; never [`Stopped::Limit`].
    pub fn outdated(
        self: &Arc<Self>,
        reading: &Reading<'_>,
        cells: &[(usize, Cell)],
    ) -> Result<Vec<bool>, CalculateError> {
        let Some(opened) = reading.edited_from().filter(|_| !cells.is_empty()) else {
            return Ok(vec![false; cells.len()]);
        };
        let out = self.since(reading, opened, |since| {
            let each = cells.iter().map(|(sheet, cell)| {
                let at = on(u32::try_from(*sheet).unwrap_or(u32::MAX), *cell);
                since.outdated(at)
            });
            each.collect()
        });
        reading.versions.keep(self);
        out
    }

    /// Whether the edits since the workbook was opened ask Excel to calculate it: formats alone
    /// do not, though the workbook asked for it as it was opened.
    ///
    /// # Errors
    /// [`CalculateError`]; never [`Stopped::Limit`].
    fn asked_for(self: &Arc<Self>, reading: &Reading<'_>) -> Result<bool, CalculateError> {
        let Some(opened) = reading.edited_from() else {
            return Ok(false);
        };
        if !opened.calculation().full_calc_on_load {
            return Ok(true);
        }
        let out = self.since(reading, opened, |since| since.any());
        reading.versions.keep(self);
        out
    }

    /// What `ask` finds of the edits since the workbook was `opened`.
    fn since<T>(
        &self,
        reading: &Reading<'_>,
        opened: &Arc<Workbook>,
        ask: impl FnOnce(&Since<'_>) -> Result<T, Stopped>,
    ) -> Result<T, CalculateError> {
        let mut turn = self.turn(reading.cancel).map_err(CalculateError::Stopped)?;
        let held = match &mut turn.held {
            Some(held) => held,
            unmade => unmade.insert(Box::new(Held::new(reading)?)),
        };
        let edited = match held.edited.take() {
            Some(edited) => edited,
            None => Box::new(Edited::new(reading.workbook, opened)?),
        };
        let since = Since {
            port: Port { reading, held },
            edited: &edited,
        };
        let out = ask(&since).map_err(CalculateError::Stopped);
        held.edited = Some(edited);
        out
    }

    /// The bytes it keeps; none while a caller calculates.
    fn bytes(&self) -> usize {
        match &*self.lock() {
            State::Kept(held) => held.bytes(),
            State::Unmade | State::Busy => 0,
        }
    }

    /// Room for what it keeps taken from the session's budget: false where it has none.
    fn reserve(&self, versions: &Versions) -> bool {
        match &mut *self.lock() {
            State::Kept(held) => {
                let bytes = held.bytes();
                held.room.get_or_insert_with(|| versions.room()).take(bytes)
            }
            State::Unmade | State::Busy => true,
        }
    }

    /// Lets go of all it keeps, unless a caller calculates.
    fn let_go(&self) {
        let mut state = self.lock();
        if let State::Kept(_) = &*state {
            let kept = std::mem::take(&mut *state);
            drop(state);
            drop(kept);
        }
    }
}

/// The limit a cell's calculation is past.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Past {
    /// The read's cells, all it was asked for together.
    Cells,
    /// The room for results, for this cell alone.
    Room,
}

/// The values a read gives, and the cells read for them.
type Each = (Vec<Result<Calculated, Past>>, u64);

/// What is kept between reads.
struct Held {
    results: Results,
    /// The locale the results were made with.
    host: Host,
    formulas: RefCell<Formulas>,
    /// Each sheet's cells, once one is read; `None` inside: it cannot be read.
    grids: Vec<OnceCell<Option<Grid>>>,
    /// Whether a filter hides rows of each sheet ([`filtered`]), once `SUBTOTAL` asks.
    filtered: Vec<OnceCell<bool>>,
    names: Names,
    strings: Arc<SharedStrings>,
    /// The shared strings that hold a redacted term.
    redacted: HashSet<usize>,
    /// The cells hidden from the model, by sheet.
    hidden: Vec<Vec<Area>>,
    /// What its formulas' saved values are worth.
    cache: Cache,
    /// [`Reading::live`].
    live: bool,
    /// The moment the results were made at.
    clock: Option<Clock>,
    /// Whether the text of the formula in each cell a cause named is withheld.
    judged: RefCell<HashMap<ooxml_formula::Cell, bool>>,
    /// What was edited since the workbook was opened, once a formula asked for it.
    edited: Option<Box<Edited>>,
    /// What the last save wrote, by [`Reading::host`], with what of the clock it rests on and
    /// the bytes it takes.
    saved: Option<(Host, (Resting, SavedValues, usize))>,
    /// What it takes of the session's budget, once it was asked for.
    room: Option<Room>,
}

impl Held {
    fn new(reading: &Reading<'_>) -> Result<Held, CalculateError> {
        let workbook = reading.workbook;
        let mut redacted = HashSet::new();
        if let Some(redaction) = workbook.redaction() {
            let strings = workbook.strings_as_stored()?;
            for index in 0..strings.len() {
                if index.is_multiple_of(1024) && reading.cancel.is_cancelled() {
                    return Err(CalculateError::Stopped(Stopped::Cancelled));
                }
                if strings.get(index).is_some_and(|text| redaction.holds(text)) {
                    redacted.insert(index);
                }
            }
        }
        let sheets = workbook.sheets();
        Ok(Held {
            results: Results::default(),
            host: reading.host,
            formulas: RefCell::default(),
            grids: sheets.iter().map(|_| OnceCell::new()).collect(),
            filtered: sheets.iter().map(|_| OnceCell::new()).collect(),
            names: Names::of(workbook)?,
            strings: workbook.strings()?,
            redacted,
            hidden: sheets.iter().map(|s| reading.regions.withheld(&s.name)).collect(),
            cache: workbook.calculation().cache(),
            live: reading.live(),
            clock: reading.clock(),
            judged: RefCell::default(),
            edited: None,
            saved: None,
            room: None,
        })
    }

    fn bytes(&self) -> usize {
        let judged = self.judged.borrow().capacity() * size_of::<(ooxml_formula::Cell, bool)>();
        let formulas = self.formulas.borrow().bytes() + judged;
        let edited = self.edited.as_ref().map_or(0, |edited| edited.bytes());
        let saved = self.saved.as_ref().map_or(0, |(_, (.., bytes))| *bytes);
        self.results.bytes() + edited + saved + formulas + self.names.bytes() + self.redacted.capacity() * 9
    }
}

/// Whether a filter hides rows of the sheet at place `sheet`, whose cells are `grid`: its own,
/// or a table's on it, has criteria, or it says so. Excel then takes every hidden row of the
/// sheet for a filtered one, wherever it is and whoever hid it.
fn filtered(workbook: &Workbook, sheet: u32, grid: &Grid) -> bool {
    let by_table = |name: &str| {
        let tables = workbook.tables().unwrap_or_default();
        tables.iter().any(|table| table.filtering && table.sheet == name)
    };
    let entry = workbook.sheets().get(sheet as usize);
    grid.index.filtered || entry.is_some_and(|entry| by_table(&entry.name))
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

/// A place among the sheets, as a calculation counts them.
fn place(at: Option<usize>) -> Result<u32, Reason> {
    at.and_then(|at| u32::try_from(at).ok()).ok_or(Reason::Reference)
}

fn plain(at: ooxml_formula::Cell) -> Cell {
    Cell {
        row: at.row,
        column: at.column,
    }
}

/// The number of the formula `found` at `at` among the workbook's.
fn number(grid: &Grid, found: &Found<'_>, at: ooxml_formula::Cell) -> Option<u64> {
    Some(u64::from(at.sheet) << 32 | u64::from(grid.number(found)?))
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
    /// The sheet `at` is on; else what stands for its cells.
    fn grid(&self, at: ooxml_formula::Cell) -> Result<&Grid, Content> {
        let unreadable = || refused(Reason::Unreadable, "sheet", at);
        let kept = self.held.grids.get(at.sheet as usize).ok_or_else(unreadable)?;
        if kept.get().is_none() {
            let workbook = self.reading.workbook;
            let part = workbook.sheets().get(at.sheet as usize).and_then(|s| s.part.as_deref());
            let store = part.and_then(|part| workbook.store(part).ok()?);
            let grid = match store.map(|store| self.reading.versions.grid(&store, self.reading.cancel)) {
                Some(Err(CalculateError::Stopped(_))) => return Err(Content::Stopped),
                read => read.and_then(Result::ok),
            };
            let _ = kept.set(grid); // empty until now
        }
        kept.get().and_then(Option::as_ref).ok_or_else(unreadable)
    }

    /// What `read` makes of the cell stored at `at`.
    fn found<T>(&self, at: ooxml_formula::Cell, read: impl FnOnce(&Found<'_>) -> T) -> Option<T> {
        Some(read(&self.grid(at).ok()?.at(plain(at))?))
    }

    /// The sheet of `area`, or the first cell of it the calculation may not read as stored and
    /// what it is instead: any where a hidden cell is met; a cell of a block whose values are
    /// not kept.
    fn open(&self, area: &ooxml_formula::Area) -> Result<&Grid, (ooxml_formula::Cell, Content)> {
        let (first, last) = (plain(area.first), plain(area.last));
        let cells = Area { first, last };
        let hidden = self.held.hidden.get(area.first.sheet as usize);
        if hidden.is_some_and(|hidden| hidden.iter().any(|h| meet(cells, *h))) {
            return Err((area.first, Content::Withheld));
        }
        let grid = self.grid(area.first).map_err(|barred| (area.first, barred))?;
        // a block over a hidden cell is never as saved: that would tell whether the cell is
        let over = |area: Area| hidden.is_some_and(|hidden| hidden.iter().any(|h| meet(area, *h)));
        let kept = |block: &Block| self.held.cache.is_input() && !over(block.area);
        let kept = |block: &Block| kept(block) && !(self.held.live && block.clocked);
        let block = match grid.barred(cells, kept, self.reading.cancel) {
            Ok(None) => return Ok(grid),
            Ok(Some(block)) => block,
            Err(_) => return Err((area.first, Content::Stopped)),
        };
        let at = Cell {
            row: first.row.max(block.area.first.row),
            column: first.column.max(block.area.first.column),
        };
        let at = on(area.first.sheet, at);
        Err((
            at,
            match refused(Reason::Unsupported, block.kind, at) {
                Content::Value(value) if self.held.live && block.clocked => Content::Resting(value),
                refused => refused,
            },
        ))
    }

    /// Whether a cell of `area` is hidden from the model.
    fn hides(&self, area: &ooxml_formula::Area) -> bool {
        let cells = Area {
            first: plain(area.first),
            last: plain(area.last),
        };
        let hidden = self.held.hidden.get(area.first.sheet as usize);
        hidden.is_some_and(|hidden| hidden.iter().any(|h| meet(cells, *h)))
    }

    /// The cells of a structured reference at `at`, `None` where Excel finds none, or `outside`
    /// for the formula's own row where the table has none there. Of hidden cells not even their
    /// place is told (`ROWS(Secret[])`), nor which columns a table that has any lacks.
    fn placed<E>(
        &self,
        placed: Placed,
        at: ooxml_formula::Cell,
        outside: E,
    ) -> Result<Result<ooxml_formula::Area, Option<E>>, Reason> {
        let told = |area: ooxml_formula::Area| {
            if self.hides(&area) {
                Err(Reason::Withheld)
            } else {
                Ok(area)
            }
        };
        match placed {
            Placed::Cells(area) => told(area).map(Ok),
            Placed::Row(area) => match Placed::row(area, at) {
                Some(row) => told(row).map(Ok),
                None => told(area).map(|_| Err(Some(outside))),
            },
            // a redacted name is not the one the formula says
            Placed::NoColumn(_) if self.reading.workbook.redaction().is_some() => Err(Reason::Withheld),
            Placed::NoColumn(table) => told(table).map(|_| Err(None)),
            Placed::Nothing => Ok(Err(None)),
        }
    }

    /// What a stored cell holds.
    fn content(&self, grid: &Grid, found: &Found<'_>, at: ooxml_formula::Cell) -> Content {
        let value = || self.value(found.cell, at);
        let Some(formula) = found.cell.formula() else {
            let cell = Area {
                first: found.at,
                last: found.at,
            };
            let filled = || grid.index.blocks.meeting(cell).next().is_some();
            return match value() {
                Some(Content::Value(value)) if self.held.cache != Cache::Saved && filled() => {
                    Content::Unverified(value)
                }
                value => value.unwrap_or(Content::Value(Value::Blank)),
            };
        };
        let number = || number(grid, found, at);
        // a formula's saved value is looked at where it may be taken
        let taken = self.held.cache == Cache::Saved || self.held.cache.is_input();
        match taken.then(value).flatten() {
            Some(Content::Value(value)) if self.held.cache == Cache::Saved => {
                let asked = self.held.live && formula.marked() && formula.kind() != FormulaKind::DataTable;
                return number()
                    .filter(|_| asked)
                    .map_or(Content::Value(value), Content::Formula);
            }
            Some(Content::Value(value)) if self.held.cache.is_input() => return Content::Unverified(value),
            Some(Content::Withheld) if self.held.cache.is_input() => return Content::Withheld,
            _ => {}
        }
        match (filling(&formula), number()) {
            (Some(kind), _) => refused(Reason::Unsupported, kind, at),
            (None, Some(number)) => Content::Formula(number),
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
        let read = self.written(grid, at);
        let rules = if self.reading.workbook.calculation().as_displayed {
            "precision_as_displayed"
        } else if grid.index.transition {
            "transition_evaluation"
        } else {
            return read;
        };
        Some(Arc::new(match read {
            Some(read) => read.refused(Reason::Unsupported, rules),
            None => Formula::not(Reason::Unsupported, rules),
        }))
    }

    /// [`Port::read`], whatever rules the workbook calculates by.
    fn written(&self, grid: &Grid, at: ooxml_formula::Cell) -> Option<Arc<Formula>> {
        let found = grid.at(plain(at))?;
        let formula = found.cell.formula()?;
        if formula.kind() == FormulaKind::Shared {
            if let Some(master) = grid.master(formula.group()?, found.place) {
                let read = || {
                    let read = self.parse(grid.text_of(master), on(at.sheet, master.at));
                    if read.structured() {
                        // Excel opened no file with one (measured)
                        return Arc::new(read.refused(Reason::Unmeasured, "shared_structured_reference"));
                    }
                    read
                };
                return Some(grid.index.formula_of(master, read));
            }
        }
        let read = self.parse(formula.text()?, at);
        Some(match filling(&formula) {
            Some(kind) => Arc::new(read.refused(Reason::Unsupported, kind)),
            None => read,
        })
    }

    fn parse(&self, text: &str, at: ooxml_formula::Cell) -> Arc<Formula> {
        let text = read_xstring(text);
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
        if let Some(judged) = self.held.judged.borrow().get(&at) {
            return *judged;
        }
        let text = || {
            let grid = self.grid(at).ok()?;
            let found = grid.at(plain(at))?;
            grid.formula_text(&found)
        };
        let sheet = workbook.sheets().get(at.sheet as usize).map_or("", |s| s.name.as_str());
        let withheld = text().is_none_or(|text| {
            self.withholds(&text)
                || regions.formula_withheld(workbook, cache, &text, sheet, plain(at), None)
                || regions.names_withheld_sheet(workbook, &text, Some(sheet))
        });
        self.held.judged.borrow_mut().insert(at, withheld);
        withheld
    }
}

impl Cells for Port<'_> {
    fn cell(&self, at: ooxml_formula::Cell) -> Content {
        match self.open(&ooxml_formula::Area { first: at, last: at }) {
            Err((_, barred)) => barred,
            Ok(grid) => match grid.at(plain(at)) {
                Some(found) => self.content(grid, &found, at),
                None => Content::Value(Value::Blank),
            },
        }
    }

    fn formula(&self, at: ooxml_formula::Cell) -> Arc<Formula> {
        let read = self.grid(at).ok().and_then(|grid| self.read(grid, at));
        read.unwrap_or_else(|| Arc::new(Formula::not(Reason::Unreadable, "formula")))
    }

    fn next(
        &self,
        area: &ooxml_formula::Area,
        after: Option<ooxml_formula::Cell>,
    ) -> Option<(ooxml_formula::Cell, Content)> {
        let grid = match after {
            None => match self.open(area) {
                Ok(grid) => grid,
                Err(barred) => return Some(barred),
            },
            Some(_) => self.grid(area.first).ok()?,
        };
        let cells = Area {
            first: plain(area.first),
            last: plain(area.last),
        };
        let Ok(found) = grid.next(cells, after.map(plain), self.reading.cancel) else {
            return Some((area.first, Content::Stopped));
        };
        let found = found?;
        let at = on(area.first.sheet, found.at);
        Some((at, self.content(grid, &found, at)))
    }

    fn sheet(&self, prefix: &str) -> Result<u32, Reason> {
        self.held.names.sheet(self.reading.workbook, prefix)
    }

    fn named(&self, text: &str, at: ooxml_formula::Cell) -> Result<Named, Reason> {
        let (names, workbook) = (&self.held.names, self.reading.workbook);
        if !text.contains('[') {
            return names.area(workbook, text, at.sheet).map(Named::Cells);
        }
        let placed = names.tables(workbook).place(text, Written::Formula, at)?;
        let found = self.placed(placed, at, ExcelError::Value)?;
        Ok(found.map_or_else(|e| Named::Error(e.unwrap_or(ExcelError::Reference)), Named::Cells))
    }

    fn name_formula(&self, text: &str, at: ooxml_formula::Cell) -> Option<Arc<Formula>> {
        let first = Cell { row: 1, column: 1 };
        let read = |formula: &str| self.parse(formula, on(at.sheet, first));
        let Reading { workbook, regions, .. } = *self.reading;
        let found = self.held.names.formula(workbook, text, at.sheet, read)?;
        // the constant of a withheld sheet's own name is told of as its cells are
        if found.constant() && !regions.withheld_sheets().is_empty() {
            let scope = self.held.names.name(workbook, text, at.sheet).ok()?.scope.as_deref();
            if scope.is_some_and(|sheet| regions.sheet_withheld(sheet)) {
                return Some(Arc::new(Formula::not(Reason::Withheld, "")));
            }
        }
        Some(found)
    }

    fn written(&self, text: &str, at: ooxml_formula::Cell) -> Result<Option<ooxml_formula::Area>, Reason> {
        let placed = self.held.names.written(self.reading.workbook, text, at)?;
        Ok(self.placed(placed, at, ())?.ok())
    }

    fn saved(&self, at: ooxml_formula::Cell) -> Option<Value> {
        let grid = self.grid(at).ok()?;
        let found = grid.at(plain(at))?;
        match self.value(found.cell, at)? {
            Content::Value(value) if found.cell.formula()?.marked() => Some(value),
            _ => None,
        }
    }

    fn left_out(&self, at: ooxml_formula::Cell, by_hand: bool) -> bool {
        let Ok(grid) = self.grid(at) else { return false };
        let Some(found) = grid.at(plain(at)) else { return false };
        let by_filter = || {
            let known = self.held.filtered.get(at.sheet as usize);
            known.is_some_and(|known| *known.get_or_init(|| filtered(self.reading.workbook, at.sheet, grid)))
        };
        let itself = || self.written(grid, at).is_some_and(|formula| formula.is_subtotal());
        (grid.hidden(&found) && (by_hand || by_filter())) || (found.cell.formula().is_some() && itself())
    }

    fn reached(&self, text: &str, at: ooxml_formula::Cell) -> Reached {
        self.held.names.reached(self.reading.workbook, text, at)
    }

    fn withholds(&self, text: &str) -> bool {
        self.reading.workbook.redaction().is_some_and(|r| r.holds(text))
    }
}
