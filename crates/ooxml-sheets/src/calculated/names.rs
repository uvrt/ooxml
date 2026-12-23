//! Owns: the one area a defined name or a structured reference stands for ([`Names`]): a name
//! of the formula's sheet before the workbook's, an Excel table's data, headers or totals, one
//! column or a run of them, or the formula's own row. What is not one fixed area (a constant, a
//! formula, a relative name, a union) or may not be the table's (a repeated column) is not
//! resolved.
//!
//! Must not: read a cell, or say which it did not find beyond what the formula says itself.

use super::whole;
use crate::address::SheetRef;
use crate::book::{fold_name, DefinedName, Table};
use crate::formula::read_prefix;
use crate::{Cell, SheetsError, Workbook};
use ooxml_base::pystr::casefold;
use ooxml_formula::{tokens, Reason, TokenKind};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// What a text stands for in the formulas of a sheet.
#[derive(Clone, Copy)]
enum Target {
    Area(ooxml_formula::Area),
    /// The formula's own row of this area.
    Row(ooxml_formula::Area),
}

type Known = HashMap<Box<str>, Result<Target, Reason>>;

/// The names and tables of a workbook version.
pub(super) struct Names {
    names: Arc<[DefinedName]>,
    tables: Arc<[Table]>,
    /// Each text resolved, by the formula's sheet.
    known: RefCell<HashMap<u32, Known>>,
    /// Each sheet prefix resolved.
    sheets: RefCell<HashMap<Box<str>, Result<u32, Reason>>>,
}

/// A structured reference's brackets, read.
#[derive(Default)]
struct Brackets {
    items: Vec<String>,
    /// The first column and the last.
    columns: Option<(String, String)>,
}

impl Names {
    pub(super) fn of(workbook: &Workbook) -> Result<Names, SheetsError> {
        Ok(Names {
            names: workbook.defined_names()?,
            tables: workbook.tables()?,
            known: RefCell::default(),
            sheets: RefCell::default(),
        })
    }

    /// The sheet a reference's prefix names.
    pub(super) fn sheet(&self, workbook: &Workbook, prefix: &str) -> Result<u32, Reason> {
        if let Some(known) = self.sheets.borrow().get(prefix) {
            return *known;
        }
        let found = match read_prefix(&format!("{prefix}!")) {
            Some(read) if read.book || read.last.is_some() => Err(Reason::Unsupported),
            Some(read) => {
                let name = fold_name(&read.first);
                let sheets = workbook.sheets().iter();
                let at = sheets
                    .clone()
                    .position(|s| s.kind.as_deref() == Some("worksheet") && fold_name(s.stored_name()) == name);
                at.and_then(|at| u32::try_from(at).ok()).ok_or(Reason::Reference)
            }
            None => Err(Reason::Reference),
        };
        self.sheets.borrow_mut().insert(prefix.into(), found);
        found
    }

    /// The cells `text` stands for in a formula at `at`.
    pub(super) fn area(
        &self,
        workbook: &Workbook,
        text: &str,
        at: ooxml_formula::Cell,
    ) -> Result<ooxml_formula::Area, Reason> {
        let known = self.known.borrow().get(&at.sheet).and_then(|k| k.get(text)).copied();
        let target = known.unwrap_or_else(|| {
            let found = self.resolve(workbook, text, at);
            // `[Price]` is the table's the formula is in: another cell's may be another
            if !text.starts_with('[') {
                self.known
                    .borrow_mut()
                    .entry(at.sheet)
                    .or_default()
                    .insert(text.into(), found);
            }
            found
        })?;
        match target {
            Target::Area(area) => Ok(area),
            Target::Row(mut area) => {
                if area.first.sheet != at.sheet || !(area.first.row..=area.last.row).contains(&at.row) {
                    return Err(Reason::Unmeasured);
                }
                (area.first.row, area.last.row) = (at.row, at.row);
                Ok(area)
            }
        }
    }

    fn resolve(&self, workbook: &Workbook, text: &str, at: ooxml_formula::Cell) -> Result<Target, Reason> {
        let Some((table, brackets)) = text.split_once('[') else {
            return match self.name(workbook, text, at.sheet)? {
                Some(name) => fixed(workbook, name).map(Target::Area),
                None => {
                    let table = self.table(|t| casefold(&t.name) == casefold(text))?;
                    target(workbook, table, &Brackets::default())
                }
            };
        };
        let table = table.trim_matches(' ');
        let own = workbook.sheets().get(at.sheet as usize).map(|s| s.name.as_str());
        let cell = Cell {
            row: at.row,
            column: at.column,
        };
        let table = self.table(|t| {
            if table.is_empty() {
                Some(t.sheet.as_str()) == own && t.area.is_some_and(|a| a.contains(cell))
            } else {
                casefold(&t.name) == casefold(table)
            }
        })?;
        let brackets = brackets.strip_suffix(']').and_then(read).ok_or(Reason::Unsupported)?;
        target(workbook, table, &brackets)
    }

    fn table(&self, is: impl Fn(&Table) -> bool) -> Result<&Table, Reason> {
        self.tables.iter().find(|t| is(t)).ok_or(Reason::Reference)
    }

    /// The defined name `text` names (`Rate`, `Stock!Rate`) on `sheet`.
    fn name(&self, workbook: &Workbook, text: &str, sheet: u32) -> Result<Option<&DefinedName>, Reason> {
        let (sheet, name) = match text.rsplit_once('!') {
            Some((prefix, name)) => (self.sheet(workbook, prefix)?, name),
            None => (sheet, text),
        };
        let scope = workbook.sheets().get(sheet as usize).map(|s| s.name.as_str());
        let folded = casefold(name);
        let named = |scope: Option<&str>| {
            let mut names = self.names.iter().filter(|n| n.bad_scope.is_none());
            names.find(|n| n.scope.as_deref() == scope && casefold(&n.name) == folded)
        };
        match named(scope) {
            Some(local) => Ok(Some(local)),
            None if text.contains('!') => Err(Reason::Reference),
            None => Ok(named(None)),
        }
    }
}

/// The area of a name that is one and has `$` before every part (without, it moves with the
/// formula that names it).
fn fixed(workbook: &Workbook, name: &DefinedName) -> Result<ooxml_formula::Area, Reason> {
    let range = name.range.as_ref().map_err(|_| Reason::Reference)?;
    let found = tokens(name.formula.trim()).map_err(|_| Reason::Reference)?;
    let mut references = found.iter().filter(|t| t.kind == TokenKind::Ref);
    let anchored = |side: &str| {
        let parts = side.contains(|c: char| c.is_ascii_alphabetic()) as usize
            + side.contains(|c: char| c.is_ascii_digit()) as usize;
        side.matches('$').count() == parts
    };
    if !references.next().is_some_and(|t| t.body().split(':').all(anchored)) {
        return Err(Reason::Reference);
    }
    let on = workbook.sheets().iter().position(|s| match range.sheet() {
        SheetRef::Name(name) => s.name == *name,
        SheetRef::Id(id) => s.id == Some(i64::from(*id)),
    });
    let sheet = on.and_then(|at| u32::try_from(at).ok()).ok_or(Reason::Reference)?;
    Ok(whole(sheet, range.area()))
}

/// What `brackets` name of `table`.
fn target(workbook: &Workbook, table: &Table, brackets: &Brackets) -> Result<Target, Reason> {
    let on = workbook.sheets().iter().position(|s| s.name == table.sheet);
    let sheet = on.and_then(|at| u32::try_from(at).ok()).ok_or(Reason::Reference)?;
    // a table read with something odd may have a column that is not the one Excel means
    let mut area = table.area.filter(|_| table.flags.is_empty()).ok_or(Reason::Reference)?;
    let (headers, totals) = match (table.header_rows, table.totals_rows) {
        (headers @ 0..=1, totals @ 0..=1) => (u32::from(headers == 1), u32::from(totals == 1)),
        _ => return Err(Reason::Reference),
    };
    if let Some((first, last)) = &brackets.columns {
        let place = |column: &String| {
            let folded = casefold(column);
            let at = table.columns.iter().position(|c| casefold(c) == folded);
            at.and_then(|at| u32::try_from(at).ok()).ok_or(Reason::Reference)
        };
        let (a, b) = (place(first)?, place(last)?);
        let left = area.first.column;
        (area.first.column, area.last.column) = (left + a.min(b), left + a.max(b));
    }
    let (top, bottom) = (area.first.row, area.last.row);
    let data = (top + headers, bottom.saturating_sub(totals));
    let items: Vec<String> = brackets.items.iter().map(|i| i.to_lowercase()).collect();
    let items: Vec<&str> = items.iter().map(String::as_str).collect();
    let (first, last) = match items.as_slice() {
        [] | ["#data"] | ["#this row"] => data,
        ["#all"] => (top, bottom),
        ["#headers"] if headers == 1 => (top, top),
        ["#totals"] if totals == 1 => (bottom, bottom),
        ["#headers", "#data"] if headers == 1 => (top, data.1),
        ["#data", "#totals"] if totals == 1 => (data.0, bottom),
        _ => return Err(Reason::Unsupported),
    };
    if first > last {
        return Err(Reason::Reference);
    }
    (area.first.row, area.last.row) = (first, last);
    let area = whole(sheet, area);
    Ok(if items == ["#this row"] {
        Target::Row(area)
    } else {
        Target::Area(area)
    })
}

/// What stands between a structured reference's outer brackets (`Price`, `@Price`, `#All`,
/// `[#This Row],[First]:[Last]`); `None` for what is not read.
fn read(inner: &str) -> Option<Brackets> {
    let mut out = Brackets::default();
    let mut text = inner.trim_matches(' ');
    if let Some(rest) = text.strip_prefix('@') {
        out.items.push("#This Row".to_owned());
        text = rest;
    }
    if text.is_empty() {
        return Some(out);
    }
    if !text.starts_with('[') {
        let (name, rest) = piece(text);
        if !rest.is_empty() {
            return None;
        }
        out.add(text, name, None)?;
        return Some(out);
    }
    let mut joined = None;
    loop {
        let raw = text.strip_prefix('[')?;
        let (name, rest) = piece(raw);
        out.add(raw, name, joined)?;
        text = rest.strip_prefix(']')?.trim_start_matches(' ');
        joined = text.chars().next();
        if joined.is_none() {
            return Some(out);
        }
        text = text.strip_prefix([',', ':'])?.trim_start_matches(' ');
    }
}

impl Brackets {
    /// The item or column `name`, written as `raw` starts, after the separator `joined`.
    fn add(&mut self, raw: &str, name: String, joined: Option<char>) -> Option<()> {
        match (&mut self.columns, joined) {
            (None, None | Some(',')) if raw.starts_with('#') => self.items.push(name),
            (None, None | Some(',')) => self.columns = Some((name.clone(), name)),
            (Some((first, last)), Some(':')) if first == last && !raw.starts_with('#') => *last = name,
            _ => return None,
        }
        Some(())
    }
}

/// The text up to a bracket, `'` before a character that stands for itself; and the rest.
fn piece(text: &str) -> (String, &str) {
    let mut out = String::new();
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '[' | ']' => return (out, text.get(at..).unwrap_or_default()),
            '\'' => out.extend(chars.next().map(|(_, c)| c)),
            c => out.push(c),
        }
    }
    (out, "")
}
