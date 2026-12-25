//! Owns: the cells a structured reference (`Sales[Qty]`) names in one workbook version
//! ([`Tables`]), for all of `calculated`: what a formula calculates with, and whether an edit
//! changed it. What the text between its brackets says is [`Brackets`]' to read; a spelling Excel
//! was not measured with is refused.
//!
//! Two modules read these texts for themselves, for another question: `source/reach.rs`, whether
//! a text may reach a hidden cell, so that it takes too much where this reads nothing; and
//! `restructure/refs.rs`, which columns a text names, to write it anew. Whatever is placed here,
//! `reach.rs` reaches too (a test of the calculation holds them together).
//!
//! Must not: read a cell, or decide what is hidden.

use super::{place, plain, whole};
use crate::book::Table;
use crate::formula::brackets::{lettered, Brackets, Unmeasured, Written};
use crate::Workbook;
use ooxml_base::pystr::casefold;
use ooxml_formula::{Area, Cell, Reason};
use std::cell::{Cell as Count, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

/// The most texts kept: a formula may make any number of them for `INDIRECT`.
const MOST_TEXTS: usize = 4096;

/// What a structured reference names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Placed {
    /// These cells.
    Cells(Area),
    /// Of these cells those in the formula's own row.
    Row(Area),
    /// Nothing: the table over these cells has no column of that name.
    NoColumn(Area),
    /// Nothing.
    Nothing,
}

/// The tables of a workbook version, by name.
pub(super) struct Tables {
    tables: Arc<[Table]>,
    /// Whether they could not be read: then none is known not to be there.
    unread: bool,
    /// The place of each one's sheet.
    sheets: Vec<Option<u32>>,
    by_name: HashMap<String, usize>,
    /// Each text read, by the table a text without a name stands in.
    known: RefCell<HashMap<(Written, Option<usize>), Known>>,
    bytes: Count<usize>,
}

type Known = HashMap<Box<str>, Result<Placed, Reason>>;

impl Tables {
    pub(super) fn of(workbook: &Workbook) -> Tables {
        let read = workbook.tables();
        let unread = read.is_err();
        let tables = read.unwrap_or_default();
        let sheet = |t: &Table| place(workbook.sheets().iter().position(|s| s.name == t.sheet)).ok();
        let mut by_name = HashMap::new();
        for (at, table) in tables.iter().enumerate() {
            by_name.entry(casefold(&table.name)).or_insert(at);
        }
        Tables {
            sheets: tables.iter().map(sheet).collect(),
            by_name,
            known: RefCell::default(),
            bytes: Count::new(0),
            unread,
            tables,
        }
    }

    /// About the bytes of what it keeps.
    pub(super) fn bytes(&self) -> usize {
        self.bytes.get()
    }

    /// The table `text` names, or the one around `at` where it names none.
    fn table(&self, text: &str, at: Cell) -> Option<usize> {
        match text.split_once('[') {
            Some(("", _)) => {
                let around = |(table, on): (&Table, &Option<u32>)| {
                    *on == Some(at.sheet) && table.area.is_some_and(|area| area.contains(plain(at)))
                };
                self.tables.iter().zip(&self.sheets).position(around)
            }
            named => self
                .by_name
                .get(&casefold(named.map_or(text, |(name, _)| name)))
                .copied(),
        }
    }

    /// All the cells of the table `text`, a structured reference in a formula at `at`, names.
    pub(super) fn whole(&self, text: &str, at: Cell) -> Option<Area> {
        let table = self.table(text, at)?;
        Some(whole((*self.sheets.get(table)?)?, self.tables.get(table)?.area?))
    }

    /// What `text`, a structured reference or a table's name alone, stands for at `at`.
    ///
    /// # Errors
    /// Why it is not known.
    pub(super) fn place(&self, text: &str, written: Written, at: Cell) -> Result<Placed, Reason> {
        let around = match text.starts_with('[') {
            true if written == Written::Text => return Ok(Placed::Nothing),
            // which `reach.rs` takes for another workbook
            true if text.trim_matches(['[', ']']).bytes().all(|b| b.is_ascii_digit()) => return Err(SPELLING),
            true => Some(self.table(text, at).ok_or(Reason::Reference)?),
            false => None,
        };
        let key = (written, around);
        if let Some(known) = self.known.borrow().get(&key).and_then(|k| k.get(text)) {
            return *known;
        }
        let found = self.read(text, written, at);
        let mut known = self.known.borrow_mut();
        let known = known.entry(key).or_default();
        if known.len() < MOST_TEXTS {
            self.bytes.set(self.bytes.get() + 96 + text.len());
            known.insert(text.into(), found);
        }
        found
    }

    fn read(&self, text: &str, written: Written, at: Cell) -> Result<Placed, Reason> {
        let place = match self.table(text, at) {
            Some(place) => place,
            None if self.unread => return Err(Reason::Reference),
            None => return Ok(Placed::Nothing),
        };
        let brackets = match text.split_once('[') {
            None => Some(Brackets::default()),
            Some((_, inside)) => Brackets::read(inside, written).map_err(|Unmeasured| SPELLING)?,
        };
        let table = self.tables.get(place).ok_or(Reason::Reference)?;
        let sheet = self.sheets.get(place).copied().flatten().ok_or(Reason::Reference)?;
        brackets.map_or(Ok(Placed::Nothing), |brackets| placed(&brackets, table, sheet))
    }
}

impl Placed {
    /// Of its cells those in the row of `at`, where they are its own row's.
    pub(super) fn row(area: Area, at: Cell) -> Option<Area> {
        let on = |column| Cell {
            sheet: area.first.sheet,
            row: at.row,
            column,
        };
        (area.first.row..=area.last.row).contains(&at.row).then(|| Area {
            first: on(area.first.column),
            last: on(area.last.column),
        })
    }
}

/// A spelling Excel was not measured with, there.
const SPELLING: Reason = Reason::Unmeasured;

/// The cells of `table` on `sheet` that `brackets` name.
fn placed(brackets: &Brackets, table: &Table, sheet: u32) -> Result<Placed, Reason> {
    let area = table.area.ok_or(Reason::Reference)?;
    let row = |rows: i64| match rows {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(Reason::Unsupported), // Excel makes no such table
    };
    let (headers, totals) = (row(table.header_rows)?, row(table.totals_rows)?);
    let mut cells = area;
    if let Some((first, last)) = &brackets.columns {
        let (Some(a), Some(b)) = (column(table, first)?, column(table, last)?) else {
            return Ok(Placed::NoColumn(whole(sheet, area)));
        };
        let left = area.first.column;
        (cells.first.column, cells.last.column) = (left + a.min(b), left + a.max(b));
    }
    let (top, bottom) = (area.first.row, area.last.row);
    let data = (top + u32::from(headers), bottom.saturating_sub(u32::from(totals)));
    if data.0 > data.1 {
        return Err(Reason::Unsupported); // nor one without a row for data
    }
    // without a header or totals row, what stands beside it alone
    let rows = match (
        brackets.all,
        brackets.headers,
        brackets.data,
        brackets.totals,
        brackets.row,
    ) {
        (false, false, _, false, false) => data,
        (true, false, false, false, false) => (top, bottom),
        (false, true, false, false, false) if headers => (top, top),
        (false, true, true, false, false) => (top, data.1),
        (false, false, false, true, false) if totals => (bottom, bottom),
        (false, false, true, true, false) => (data.0, bottom),
        (false, false, false, false, true) => data,
        _ => return Ok(Placed::Nothing),
    };
    (cells.first.row, cells.last.row) = rows;
    let cells = whole(sheet, cells);
    Ok(if brackets.row {
        Placed::Row(cells)
    } else {
        Placed::Cells(cells)
    })
}

/// The place of the column `name` among those of `table`, if it has one.
fn column(table: &Table, name: &str) -> Result<Option<u32>, Reason> {
    let folded = casefold(name);
    let found = table.columns.iter().position(|c| casefold(c) == folded);
    let found = found.map(|at| place(Some(at))).transpose()?;
    let left = table.area.map_or(0, |area| area.first.column);
    if !table.flags.is_empty() && found.is_none_or(|at| lettered(table, left + at, name)) {
        return Err(Reason::Unsupported);
    }
    Ok(found)
}
