//! Owns: which formulas' saved values an edit since the workbook was opened may have outdated
//! ([`Edited`]): the cells that differ from the opened workbook's, a sheet at a time and once a
//! formula asks for it, and what the version's sheets, names and tables stand for where they
//! still stand for the same. `ooxml-formula` follows the references ([`Outdated`]).
//!
//! A formula that reads an area with a cell hidden from the model counts as outdated by any
//! edit: what is told of it does not depend on that cell.
//!
//! Must not: calculate, or say what of the opened workbook changed.

use super::grid::changed::{changed, Changed};
use super::names::Names;
use super::{on, plain, whole, CalculateError, Port, Reading};
use crate::address::column_letters;
use crate::book::{fold_name, SharedStrings, Table};
use crate::formula::read_prefix;
use crate::source::{meet, references, Reference};
use crate::store::{FormulaKind, FormulaRef};
use crate::{Area, Cell, Workbook};
use ooxml_base::pystr::casefold;
use ooxml_formula::{Changes, Formula, Outdated, Refers, Stopped};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

/// The most cells one question passes; what is not known by then counts as outdated.
const MOST: u64 = 50_000_000;

/// The names that stand for a part of the formula they are in: a parameter, a function.
const OF_THE_FORMULA: [&str; 2] = ["_xlpm.", "_xleta."];

/// What a name's or a structured reference's text stands for, wherever on a sheet.
#[derive(Clone)]
enum Meant {
    Refers(Refers),
    /// Of these cells those in the formula's own row (`#This Row`); and whether they are all as
    /// before, so that a formula beside them has none, as before.
    Row(ooxml_formula::Area, bool),
}

/// The edits of a workbook version since it was opened, as far as a formula asked for them.
pub(super) struct Edited {
    opened: Arc<Workbook>,
    names: Names,
    strings: Arc<SharedStrings>,
    /// Each sheet's changed cells, once one is asked for.
    sheets: Vec<OnceCell<Changed>>,
    /// Whether no cell, name, table or sheet is another.
    none: OnceCell<bool>,
    prefixes: RefCell<HashMap<Box<str>, Option<Range<u32>>>>,
    /// Each text resolved, by the formula's sheet.
    meant: RefCell<HashMap<u32, HashMap<Box<str>, Meant>>>,
    found: RefCell<Outdated>,
}

impl Edited {
    pub(super) fn new(workbook: &Workbook, opened: &Arc<Workbook>) -> Result<Edited, CalculateError> {
        Ok(Edited {
            names: Names::of(opened)?,
            strings: opened.strings()?,
            opened: Arc::clone(opened),
            sheets: workbook.sheets().iter().map(|_| OnceCell::new()).collect(),
            none: OnceCell::new(),
            prefixes: RefCell::default(),
            meant: RefCell::default(),
            found: RefCell::default(),
        })
    }

    /// The bytes it takes, the opened workbook's own aside.
    pub(super) fn bytes(&self) -> usize {
        let sheets = self.sheets.iter().filter_map(OnceCell::get);
        let meant = self.meant.borrow();
        let texts = meant.values().flat_map(HashMap::keys).map(|text| text.len() + 96);
        self.found.borrow().bytes() + sheets.map(Changed::bytes).sum::<usize>() + texts.sum::<usize>()
    }
}

/// `port`'s version beside the workbook as opened.
pub(super) struct Since<'a> {
    pub(super) port: Port<'a>,
    pub(super) edited: &'a Edited,
}

impl Since<'_> {
    /// Whether an edit may have outdated the saved value of the formula at `at`; of a cell
    /// without one that a block fills, whose first cell is not to be told of, whether any did.
    ///
    /// # Errors
    /// It was cancelled.
    pub(super) fn outdated(&self, at: ooxml_formula::Cell) -> Result<bool, Stopped> {
        let number = self.port.grid(at).ok().and_then(|grid| {
            let found = grid.at(plain(at))?;
            super::number(grid, &found, at)
        });
        let cancel = self.port.reading.cancel;
        let found = match number {
            _ if self.none() => Ok(false),
            Some(number) => {
                let mut kept = self.edited.found.borrow_mut();
                kept.is(self, (at, number), cancel, &mut { MOST })
            }
            None => Ok(true),
        };
        // a sheet that was not compared to its end counted as changed
        if cancel.is_cancelled() {
            self.edited.found.take();
            return Err(Stopped::Cancelled);
        }
        found
    }

    /// Whether the edits changed anything a formula can read.
    ///
    /// # Errors
    /// It was cancelled.
    pub(super) fn any(&self) -> Result<bool, Stopped> {
        let any = !self.none();
        if self.port.reading.cancel.is_cancelled() {
            return Err(Stopped::Cancelled);
        }
        Ok(any)
    }

    /// Whether the edits changed nothing a formula can read (formats alone).
    fn none(&self) -> bool {
        if let Some(known) = self.edited.none.get() {
            return *known;
        }
        let (now, before) = (self.port.reading.workbook, &*self.edited.opened);
        let sheets = |workbook: &Workbook| {
            let each = workbook.sheets().iter();
            each.map(|s| (s.name.clone(), s.part.clone())).collect::<Vec<_>>()
        };
        let same = sheets(now) == sheets(before)
            && now.defined_names().ok() == before.defined_names().ok()
            && now.tables().ok() == before.tables().ok()
            && (0_u32..)
                .zip(now.sheets())
                .all(|(sheet, _)| self.cells(sheet, Changed::is_none));
        // not kept where a cancellation decided it
        if !self.port.reading.cancel.is_cancelled() {
            let _ = self.edited.none.set(same);
        }
        same
    }

    /// What `of` says of the changed cells of `sheet`.
    fn cells(&self, sheet: u32, of: impl FnOnce(&Changed) -> bool) -> bool {
        let Some(kept) = self.edited.sheets.get(sheet as usize) else {
            return of(&Changed::All);
        };
        if let Some(known) = kept.get() {
            return of(known);
        }
        match self.compared(sheet) {
            Ok(found) => of(kept.get_or_init(|| found)),
            Err(_) => of(&Changed::All),
        }
    }

    /// The cells of `sheet` compared with those it was opened with.
    fn compared(&self, sheet: u32) -> Result<Changed, Stopped> {
        let Reading {
            workbook,
            versions,
            cancel,
            ..
        } = *self.port.reading;
        let opened = &self.edited.opened;
        let Some(part) = part(workbook, sheet) else {
            return Ok(Changed::All);
        };
        match (workbook.package().part(part), opened.package().part(part)) {
            (Some(now), Some(before)) if now.same(before) => return Ok(Changed::none()),
            (Some(_), Some(_)) => {}
            _ => return Ok(Changed::All),
        }
        let stopped = |_| {
            if cancel.is_cancelled() {
                Err(Stopped::Cancelled)
            } else {
                Ok(Changed::All)
            }
        };
        let now = match self.port.grid(on(sheet, Cell { row: 1, column: 1 })) {
            Ok(grid) => grid,
            Err(_) => return stopped(()),
        };
        let store = versions.opened_store(part, workbook);
        let Some(before) = store.and_then(|store| versions.grid(&store, cancel).ok()) else {
            return stopped(());
        };
        changed((now, &self.port.held.strings), (&before, &self.edited.strings), cancel)
    }

    /// The place among the opened workbook's sheets of this version's `sheet`.
    fn before(&self, sheet: u32) -> Option<u32> {
        let part = part(self.port.reading.workbook, sheet)?;
        let at = self
            .edited
            .opened
            .sheets()
            .iter()
            .position(|s| s.part.as_deref() == Some(part));
        u32::try_from(at?).ok()
    }

    /// [`Changes::sheets`], not looked up before.
    fn run(&self, prefix: &str) -> Option<Range<u32>> {
        if let Some(own) = book(prefix) {
            return (!own).then_some(0..0);
        }
        let read = read_prefix(&format!("{prefix}!"))?;
        let run = |workbook: &Workbook| {
            let place = |name: &str| {
                let name = fold_name(name);
                workbook
                    .sheets()
                    .iter()
                    .position(|s| fold_name(s.stored_name()) == name)
            };
            let first = place(&read.first)?;
            let last = read.last.as_deref().map_or(Some(first), place)?;
            Some(first.min(last)..first.max(last) + 1)
        };
        let (now, before) = (run(self.port.reading.workbook)?, run(&self.edited.opened)?);
        let parts = |workbook: &Workbook, run: &Range<usize>| {
            let sheets = workbook.sheets().get(run.clone()).unwrap_or_default();
            sheets.iter().map(|s| s.part.clone()).collect::<Vec<_>>()
        };
        let same = parts(self.port.reading.workbook, &now) == parts(&self.edited.opened, &before);
        let run = u32::try_from(now.start).ok()?..u32::try_from(now.end).ok()?;
        same.then_some(run)
    }

    /// What `text` stands for in a formula at `at`, not looked up before.
    fn meant(&self, text: &str, at: ooxml_formula::Cell) -> Meant {
        let unknown = Meant::Refers(Refers::Unknown);
        let of_it = |prefix: &&str| text.get(..prefix.len()).is_some_and(|t| t.eq_ignore_ascii_case(prefix));
        if OF_THE_FORMULA.iter().any(of_it) {
            return Meant::Refers(Refers::Nowhere);
        }
        if let Some(own) = book(text) {
            return if own { unknown } else { Meant::Refers(Refers::Nowhere) };
        }
        if text.contains('[') {
            return self.structured(text, at).unwrap_or(unknown);
        }
        let Some(sheet) = self.before(at.sheet) else {
            return unknown;
        };
        let now = self.port.held.names.name(self.port.reading.workbook, text, at.sheet);
        Meant::Refers(match (now, self.edited.names.name(&self.edited.opened, text, sheet)) {
            // a name's formula is written as from the first cell
            (Ok(now), Ok(before)) if now == before => {
                let first = Cell { row: 1, column: 1 };
                Refers::Formula(self.port.parse(&now.formula, on(at.sheet, first)))
            }
            (Err(_), Err(_)) => Refers::Nowhere,
            _ => Refers::Unknown,
        })
    }

    /// The cells of a structured reference to a table with the same columns as when opened;
    /// its rows may be more or fewer only where the formula's own is meant.
    fn structured(&self, text: &str, at: ooxml_formula::Cell) -> Option<Meant> {
        let (name, columns) = references(text).into_iter().find_map(|found| match found {
            Reference::Table { name, columns } => Some((name, columns)),
            _ => None,
        })?;
        let workbook = self.port.reading.workbook;
        let (tables, before) = (workbook.tables().ok()?, self.edited.opened.tables().ok()?);
        let sheet = |table: &Table| workbook.sheets().iter().position(|s| s.name == table.sheet);
        let table = match name.map(|name| casefold(&name)) {
            Some(name) => tables.iter().find(|t| casefold(&t.name) == name)?,
            None => tables.iter().find(|t| {
                t.area.is_some_and(|a| a.contains(plain(at))) && sheet(t) == usize::try_from(at.sheet).ok()
            })?,
        };
        let before = before.iter().find(|t| t.part == table.part)?;
        let (area, was) = (table.area?, before.area?);
        let same = casefold(&table.name) == casefold(&before.name)
            && table.columns == before.columns
            && (area.first, table.header_rows, table.totals_rows)
                == (was.first, before.header_rows, before.totals_rows);
        let items = text.replace("'#", "").to_lowercase();
        let own_row = items.contains("#this row") || items.contains("[@");
        if !same || !(own_row || area == was) {
            return None;
        }
        let mut places = Vec::with_capacity(columns.len());
        for column in &columns {
            let folded = casefold(column);
            let place = table.columns.iter().position(|c| casefold(c) == folded)?;
            places.push(area.first.column + u32::try_from(place).ok()?);
        }
        let mut cells = area;
        if let (Some(first), Some(last)) = (places.iter().min(), places.iter().max()) {
            (cells.first.column, cells.last.column) = (*first, *last);
        }
        if own_row || !items.contains('#') {
            cells.first.row += u32::try_from(table.header_rows).ok()?;
            cells.last.row = cells.last.row.checked_sub(u32::try_from(table.totals_rows).ok()?)?;
        }
        let cells = whole(u32::try_from(sheet(table)?).ok()?, cells);
        Some(if own_row {
            Meant::Row(cells, area == was)
        } else {
            Meant::Refers(Refers::Cells(cells))
        })
    }
}

/// Whether `text` starts with another workbook's index (`[1]`), and whether that is this
/// workbook's own (`[0]`); `None` for none.
fn book(text: &str) -> Option<bool> {
    let index = text.trim_start_matches('\'').strip_prefix('[')?.split_once(']')?.0;
    let digits = !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| index.bytes().all(|b| b == b'0'))
}

fn part(workbook: &Workbook, sheet: u32) -> Option<&str> {
    workbook.sheets().get(sheet as usize)?.part.as_deref()
}

/// What a data table's cells rest on, as a formula refers to it: the row above and the column
/// before them, and the cells its values are put in.
fn of_data_table(formula: &FormulaRef<'_>) -> Option<String> {
    let area = formula.reference().and_then(crate::cells::area_of)?;
    let name = |row: u32, column: u32| Some(format!("{}{row}", column_letters(column).ok()?));
    let (top, left) = (area.first.row.checked_sub(1)?, area.first.column.checked_sub(1)?);
    let corner = name(top, left)?;
    let mut parts = vec![
        format!("{corner}:{}", name(top, area.last.column)?),
        format!("{corner}:{}", name(area.last.row, left)?),
    ];
    parts.extend(formula.table().into_iter().take(2).flatten().map(str::to_owned));
    Some(format!("({})", parts.join(",")))
}

impl Changes for Since<'_> {
    fn changed(&self, area: &ooxml_formula::Area) -> bool {
        let cells = Area {
            first: plain(area.first),
            last: plain(area.last),
        };
        let hidden = self.port.held.hidden.get(area.first.sheet as usize);
        hidden.is_none_or(|hidden| hidden.iter().any(|h| meet(cells, *h)))
            || self.cells(area.first.sheet, |changed| changed.meets(cells))
    }

    fn hidden(&self, area: &ooxml_formula::Area) -> bool {
        self.cells(area.first.sheet, |changed| changed.hides(area.first.row, area.last.row))
    }

    fn formula(&self, at: ooxml_formula::Cell) -> Option<Arc<Formula>> {
        let grid = self.port.grid(at).ok()?;
        let found = grid.at(plain(at))?;
        let formula = found.cell.formula()?;
        if formula.kind() == FormulaKind::DataTable {
            return Some(self.port.parse(&of_data_table(&formula)?, at));
        }
        self.port.read(grid, at)
    }

    fn next(
        &self,
        area: &ooxml_formula::Area,
        after: Option<ooxml_formula::Cell>,
    ) -> Result<Option<(ooxml_formula::Cell, Option<u64>)>, Stopped> {
        let Ok(grid) = self.port.grid(area.first) else {
            return Ok(None); // a chart's sheet, the same as before
        };
        let cells = Area {
            first: plain(area.first),
            last: plain(area.last),
        };
        let found = grid.next(cells, after.map(plain), self.port.reading.cancel)?;
        Ok(found.map(|found| {
            let at = on(area.first.sheet, found.at);
            (at, super::number(grid, &found, at))
        }))
    }

    fn filling(&self, area: &ooxml_formula::Area) -> Vec<ooxml_formula::Cell> {
        let Ok(grid) = self.port.grid(area.first) else {
            return Vec::new();
        };
        let cells = Area {
            first: plain(area.first),
            last: plain(area.last),
        };
        let blocks = grid.index.blocks.meeting(cells);
        blocks
            .map(|(_, block)| on(area.first.sheet, block.area.first))
            .collect()
    }

    fn sheets(&self, prefix: &str) -> Option<Range<u32>> {
        if let Some(known) = self.edited.prefixes.borrow().get(prefix) {
            return known.clone();
        }
        let found = self.run(prefix);
        self.edited.prefixes.borrow_mut().insert(prefix.into(), found.clone());
        found
    }

    fn named(&self, text: &str, at: ooxml_formula::Cell) -> Refers {
        // without its table's name it stands for the one around the formula
        let kept = !text.starts_with('[');
        let known = self
            .edited
            .meant
            .borrow()
            .get(&at.sheet)
            .and_then(|k| k.get(text))
            .cloned();
        let meant = known.unwrap_or_else(|| {
            let found = self.meant(text, at);
            if kept {
                let mut meant = self.edited.meant.borrow_mut();
                meant.entry(at.sheet).or_default().insert(text.into(), found.clone());
            }
            found
        });
        match meant {
            Meant::Refers(refers) => refers,
            Meant::Row(cells, _)
                if at.sheet == cells.first.sheet && (cells.first.row..=cells.last.row).contains(&at.row) =>
            {
                let on = |column| ooxml_formula::Cell { column, ..at };
                Refers::Cells(ooxml_formula::Area {
                    first: on(cells.first.column),
                    last: on(cells.last.column),
                })
            }
            Meant::Row(_, true) => Refers::Nowhere,
            Meant::Row(..) => Refers::Unknown,
        }
    }
}
