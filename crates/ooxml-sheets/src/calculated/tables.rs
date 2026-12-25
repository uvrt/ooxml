//! Owns: the cells a structured reference (`Sales[Qty]`) names in one workbook version
//! ([`Tables`]), for all of `calculated`: what a formula calculates with, and whether an edit
//! changed it. Excel reads one in a formula's text and in an `INDIRECT` text each in its own way
//! ([`Written`]); each spelling was measured (calculated-excel.json, the books `tables...`), and
//! one that was not is refused.
//!
//! Two modules read these texts for themselves, for another question: `source/reach.rs`, whether
//! a text may reach a hidden cell, so that it takes too much where this reads nothing; and
//! `restructure/refs.rs`, which columns a text names, to write it anew. Whatever is placed here,
//! `reach.rs` reaches too (a test of the calculation holds them together).
//!
//! Must not: read a cell, or decide what is hidden.

use super::{place, plain, whole};
use crate::address::column_letters;
use crate::book::Table;
use crate::Workbook;
use ooxml_base::pystr::casefold;
use ooxml_formula::{Area, Cell, Reason};
use std::cell::{Cell as Count, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

/// The most texts kept: a formula may make any number of them for `INDIRECT`.
const MOST_TEXTS: usize = 4096;

/// Where a structured reference is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Written {
    /// In a formula, as a file holds it: `@` is no sign there (`Sales[@Qty]` is `#REF!`).
    Formula,
    /// In a text for `INDIRECT`, as typed: always with its table's name.
    Text,
}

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

/// What stands between a reference's outer brackets.
#[derive(Debug, Default)]
struct Brackets {
    all: bool,
    headers: bool,
    data: bool,
    totals: bool,
    row: bool,
    /// The first column and the last.
    columns: Option<(String, String)>,
}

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
            Some((_, inside)) => Brackets::read(inside, written)?,
        };
        let table = self.tables.get(place).ok_or(Reason::Reference)?;
        let sheet = self.sheets.get(place).copied().flatten().ok_or(Reason::Reference)?;
        brackets.map_or(Ok(Placed::Nothing), |brackets| brackets.of(table, sheet))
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

impl Brackets {
    /// What follows the first bracket (`Qty]`, `[#Headers],[Item]:[Qty]]`); `None`: Excel finds no
    /// reference by it.
    fn read(inside: &str, written: Written) -> Result<Option<Brackets>, Reason> {
        let typed = written == Written::Text;
        let mut out = Brackets::default();
        let start = inside.trim_start_matches(' ');
        if let Some(own) = start.strip_prefix('@') {
            let word = own.trim_start_matches(' ');
            if !typed {
                // read as a column's name, which no unescaped `@` begins
                let is_word = !word.starts_with(['[', ']']);
                return if is_word { Ok(None) } else { Err(SPELLING) };
            }
            out.row = true;
            if own == "]" {
                return Ok(Some(out));
            }
            if !word.starts_with('[') {
                if word.contains('\'') {
                    return Err(SPELLING);
                }
                let name = word.strip_suffix(']').map(|word| word.trim_end_matches(' '));
                let name = name.filter(|name| !name.is_empty() && !name.contains(['[', ']', '#', '@']));
                out.columns = name.map(|name| (name.to_owned(), name.to_owned()));
                return Ok(out.columns.is_some().then_some(out));
            }
            // its columns alone: with an item, or more than one run of them, it is none
            let others = |out: &Brackets| out.all || out.headers || out.data || out.totals;
            let own = out.list(word)? && !others(&out) && out.columns.is_some();
            return Ok(own.then_some(out));
        }
        let reads = if start.starts_with('[') {
            if !typed && spaced(inside) {
                return Err(SPELLING);
            }
            out.list(start)?
        } else if start == "]" {
            if !typed && inside != "]" {
                return Err(SPELLING);
            }
            true
        } else {
            match piece(inside)? {
                Some((name, "]")) => out.add(name, None),
                _ => false,
            }
        };
        match reads && out.fits() {
            true => Ok(Some(out)),
            false if typed => Ok(None),
            false => Err(SPELLING), // Excel may not open the file
        }
    }

    /// Whether its items may stand together: the data with what is beside it, or one alone.
    fn fits(&self) -> bool {
        let one = |item: bool| u8::from(item);
        one(self.all) + one(self.row) + one(self.headers) + one(self.totals) <= u8::from(!self.data)
            || (self.data && !self.all && !self.row && !(self.headers && self.totals))
    }

    /// Each `[...]` of a list, its last bracket the reference's own; whether it reads as one.
    fn list(&mut self, mut text: &str) -> Result<bool, Reason> {
        let mut joined = None;
        loop {
            let Some((name, rest)) = text.strip_prefix('[').map(piece).transpose()?.flatten() else {
                return Ok(false);
            };
            let Some(rest) = rest.strip_prefix(']') else {
                return Ok(false);
            };
            if !self.add(name, joined) {
                return Ok(false);
            }
            let after = rest.trim_start_matches(' ');
            if after == "]" {
                return Ok(true);
            }
            // spaces beside a comma, none beside a colon
            (joined, text) = match (after.strip_prefix(','), rest.strip_prefix(':')) {
                (Some(next), _) => (Some(','), next.trim_start_matches(' ')),
                (None, Some(next)) => (Some(':'), next),
                (None, None) => return Ok(false),
            };
        }
    }

    /// The item or column `name` after the separator `joined`; whether it may stand there.
    fn add(&mut self, name: Name, joined: Option<char>) -> bool {
        let name = match name {
            Name::Item(item) if joined != Some(':') => {
                let seen = match item.to_lowercase().as_str() {
                    "#all" => &mut self.all,
                    "#headers" => &mut self.headers,
                    "#data" => &mut self.data,
                    "#totals" => &mut self.totals,
                    "#this row" => &mut self.row,
                    _ => return false,
                };
                *seen = true;
                return true;
            }
            Name::Column(name) if !name.is_empty() => name,
            _ => return false,
        };
        match (&mut self.columns, joined) {
            (None, None | Some(',')) => self.columns = Some((name.clone(), name)),
            (Some((first, last)), Some(':')) if first == last => *last = name,
            _ => return false,
        }
        true
    }

    /// The cells of `table` on `sheet`.
    fn of(&self, table: &Table, sheet: u32) -> Result<Placed, Reason> {
        let area = table.area.ok_or(Reason::Reference)?;
        let row = |rows: i64| match rows {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Reason::Unsupported), // Excel makes no such table
        };
        let (headers, totals) = (row(table.header_rows)?, row(table.totals_rows)?);
        let mut cells = area;
        if let Some((first, last)) = &self.columns {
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
        let rows = match (self.all, self.headers, self.data, self.totals, self.row) {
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
        Ok(if self.row {
            Placed::Row(cells)
        } else {
            Placed::Cells(cells)
        })
    }
}

/// The place of the column `name` among those of `table`, if it has one.
fn column(table: &Table, name: &str) -> Result<Option<u32>, Reason> {
    let folded = casefold(name);
    let found = table.columns.iter().position(|c| casefold(c) == folded);
    let found = found.map(|at| place(Some(at))).transpose()?;
    // of one with columns without a name, or two of the same, some are called by their letters
    let lettered = |at: u32| {
        let letters = table.area.and_then(|area| column_letters(area.first.column + at).ok());
        letters.is_none_or(|letters| folded == casefold(&format!("Column {letters}")))
    };
    if !table.flags.is_empty() && found.is_none_or(lettered) {
        return Err(Reason::Unsupported);
    }
    Ok(found)
}

/// Whether a list's text has spaces beside its brackets that no file was measured with: any but
/// those after a comma.
fn spaced(list: &str) -> bool {
    let mut before = '[';
    let (mut inner, mut escaped) = (false, false);
    for c in list.chars() {
        if !inner && c == ' ' {
            if !matches!(before, ',' | ' ') {
                return true;
            }
        } else if !escaped && matches!(c, '[' | ']') {
            inner = c == '[';
        }
        escaped = !escaped && c == '\'';
        before = c;
    }
    false
}

/// What one pair of brackets holds.
enum Name {
    /// `#Headers`, as written.
    Item(String),
    Column(String),
}

/// The text up to a bracket, `'` before each character that stands for itself, and the rest;
/// `None` where a sign stands without one.
fn piece(text: &str) -> Result<Option<(Name, &str)>, Reason> {
    let item = text.starts_with('#');
    let mut out = String::new();
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '[' | ']' => {
                let name = if item { Name::Item(out) } else { Name::Column(out) };
                return Ok(text.get(at..).map(|rest| (name, rest)));
            }
            '\'' => out.extend(chars.next().map(|(_, c)| c)),
            '#' if at > 0 => return Ok(None),
            '@' if at > 0 => return Err(SPELLING),
            '@' => return Ok(None),
            c => out.push(c),
        }
    }
    Ok(None)
}
