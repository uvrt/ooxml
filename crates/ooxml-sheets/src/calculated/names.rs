//! Owns: what a defined name stands for ([`Names`]): a name of the formula's sheet before the
//! workbook's; one area, or a formula that gives a reference (`OFFSET(...)`). What is neither (a
//! constant, a relative name, a union) is not resolved, nor is a structured reference; a table's
//! name alone is no name, as in Excel.
//!
//! Must not: read a cell, or say which it did not find beyond what the formula says itself.

use super::whole;
use crate::address::SheetRef;
use crate::book::{fold_name, DefinedName};
use crate::formula::read_prefix;
use crate::{SheetsError, Workbook};
use ooxml_base::pystr::casefold;
use ooxml_formula::{tokens, Area, Formula, Reached, Reason, Token, TokenKind};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

/// The most sheet prefixes kept: a formula may make any number of them for `INDIRECT`.
const MOST_PREFIXES: usize = 4096;

/// What each text stands for, or why it is not resolved.
type Known<T> = HashMap<Box<str>, Result<T, Reason>>;

/// The names of a workbook version.
pub(super) struct Names {
    names: Arc<[DefinedName]>,
    /// The places of those by each name, folded.
    by_name: OnceCell<HashMap<String, Vec<usize>>>,
    /// Each text resolved, by the formula's sheet.
    known: RefCell<HashMap<u32, Known<Area>>>,
    /// The formula of each text that is not one area, the same way.
    formulas: RefCell<HashMap<u32, Known<Arc<Formula>>>>,
    /// Each sheet prefix resolved.
    sheets: RefCell<Known<u32>>,
    bytes: Cell<usize>,
}

impl Names {
    pub(super) fn of(workbook: &Workbook) -> Result<Names, SheetsError> {
        Ok(Names {
            names: workbook.defined_names()?,
            by_name: OnceCell::new(),
            known: RefCell::default(),
            formulas: RefCell::default(),
            sheets: RefCell::default(),
            bytes: Cell::new(0),
        })
    }

    /// About the bytes of what it resolved.
    pub(super) fn bytes(&self) -> usize {
        self.bytes.get()
    }

    /// A text to keep, counted.
    fn kept(&self, text: &str) -> Box<str> {
        self.bytes.set(self.bytes.get() + 64 + text.len());
        text.into()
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
                let is = |s: &crate::book::SheetEntry| {
                    s.kind.as_deref() == Some("worksheet") && fold_name(s.stored_name()) == name
                };
                place(workbook.sheets().iter().position(is))
            }
            None => Err(Reason::Reference),
        };
        let mut sheets = self.sheets.borrow_mut();
        if sheets.len() < MOST_PREFIXES {
            sheets.insert(self.kept(prefix), found);
        }
        found
    }

    /// The cells `text` stands for in a formula on `sheet`.
    pub(super) fn area(&self, workbook: &Workbook, text: &str, sheet: u32) -> Result<Area, Reason> {
        if text.contains('[') {
            return Err(Reason::Unsupported); // a structured reference, or another workbook's name
        }
        if let Some(known) = self.known.borrow().get(&sheet).and_then(|k| k.get(text)) {
            return *known;
        }
        let found = self.name(workbook, text, sheet).and_then(|name| fixed(workbook, name));
        let mut known = self.known.borrow_mut();
        known.entry(sheet).or_default().insert(self.kept(text), found);
        found
    }

    /// The formula of the name `text`, no area, where it gives a reference: `read` for the
    /// workbook's first cell, from which every reference in it is fixed.
    pub(super) fn formula(
        &self,
        workbook: &Workbook,
        text: &str,
        sheet: u32,
        read: impl FnOnce(&str) -> Arc<Formula>,
    ) -> Option<Arc<Formula>> {
        if let Some(known) = self.formulas.borrow().get(&sheet).and_then(|k| k.get(text)) {
            return known.clone().ok();
        }
        let name = self.name(workbook, text, sheet).ok();
        let name = name.filter(|name| self.stands_alone(&name.formula));
        let found = name.map(|name| read(&name.formula)).filter(|f| f.refers());
        let mut formulas = self.formulas.borrow_mut();
        let kept = found.clone().ok_or(Reason::Reference);
        formulas.entry(sheet).or_default().insert(self.kept(text), kept);
        found
    }

    /// Whether a name's formula says the same wherever it is named, or what is known of it: each
    /// reference with its sheet and `$`, no name a sheet has its own of. `ROW` and `COLUMN` give
    /// arrays in a name, of which `OFFSET` makes many references.
    fn stands_alone(&self, formula: &str) -> bool {
        let one = |token: &Token| match token.kind {
            TokenKind::Ref => !token.sheet.is_empty() && anchored(token),
            TokenKind::Name => {
                let mut names = self.by_name(&token.text);
                names.all(|name| name.scope.is_none())
            }
            TokenKind::Function => !["ROW", "COLUMN"].iter().any(|f| token.text.eq_ignore_ascii_case(f)),
            _ => true,
        };
        !formula.contains('[') && tokens(formula).is_ok_and(|found| found.iter().all(one))
    }

    /// The cells of the name a text spells for `INDIRECT`, which takes one that is a reference
    /// itself and none whose formula gives one; `None`: there is no reference by it.
    pub(super) fn written(&self, workbook: &Workbook, text: &str, sheet: u32) -> Result<Option<Area>, Reason> {
        let Ok(name) = self.name(workbook, text, sheet) else {
            let table = casefold(text.rsplit_once('!').map_or(text, |(_, name)| name));
            let tables = workbook.tables().map_err(|_| Reason::Reference)?;
            let is_table = tables.iter().any(|t| casefold(&t.name) == table);
            return if is_table { Err(Reason::Unsupported) } else { Ok(None) };
        };
        if let Ok(area) = fixed(workbook, name) {
            return Ok(Some(area));
        }
        // of one reference alone, moving or a table's, or of another name: not measured
        let found = tokens(name.formula.trim()).map_err(|_| Reason::Reference)?;
        let one = |token: &Token| matches!(token.kind, TokenKind::Ref | TokenKind::Structured | TokenKind::Name);
        if found.len() <= 2 && found.iter().any(one) {
            Err(Reason::Reference)
        } else {
            Ok(None)
        }
    }

    /// What `text`, not one area, may rest on: a structured reference on its whole table, a name
    /// on the clock where its own formula asks for it.
    pub(super) fn reached(&self, workbook: &Workbook, text: &str, sheet: u32) -> Reached {
        if let Some((table, _)) = text.split_once('[') {
            let folded = casefold(table);
            let tables = workbook.tables().unwrap_or_default();
            let table = tables.iter().find(|t| casefold(&t.name) == folded);
            let cells = table.and_then(|t| {
                let on = place(workbook.sheets().iter().position(|s| s.name == t.sheet)).ok()?;
                Some(whole(on, t.area?))
            });
            return cells.map_or(Reached::Nothing, Reached::Cells);
        }
        match self.name(workbook, text, sheet) {
            Ok(name) if asks_the_clock(&name.formula) => Reached::Clock,
            _ => Reached::Nothing,
        }
    }

    /// The defined name `text` names (`Rate`, `Stock!Rate`) on `sheet`: the sheet's own, else
    /// the workbook's (measured with a prefix too).
    pub(super) fn name(&self, workbook: &Workbook, text: &str, sheet: u32) -> Result<&DefinedName, Reason> {
        let (sheet, name) = match text.rsplit_once('!') {
            Some((prefix, name)) => (self.sheet(workbook, prefix)?, name),
            None => (sheet, text),
        };
        let own = workbook.sheets().get(sheet as usize).map(|s| s.name.as_str());
        let named = |scope: Option<&str>| self.by_name(name).find(|n| n.scope.as_deref() == scope);
        named(own).or_else(|| named(None)).ok_or(Reason::Reference)
    }

    /// The workbook's and the sheets' names `name`, case aside.
    fn by_name(&self, name: &str) -> impl Iterator<Item = &DefinedName> {
        let places = self.by_name.get_or_init(|| {
            let mut places = HashMap::<_, Vec<_>>::new();
            for (place, name) in self.names.iter().enumerate().filter(|(_, n)| n.bad_scope.is_none()) {
                places.entry(casefold(&name.name)).or_default().push(place);
            }
            places
        });
        let places = places.get(&casefold(name)).into_iter().flatten();
        places.filter_map(|place| self.names.get(*place))
    }
}

/// Whether a formula's text calls `TODAY` or `NOW`, as Excel writes them.
pub(super) fn asks_the_clock(text: &str) -> bool {
    crate::book::asks_the_clock(text.as_bytes())
}

fn place(at: Option<usize>) -> Result<u32, Reason> {
    at.and_then(|at| u32::try_from(at).ok()).ok_or(Reason::Reference)
}

/// Whether a reference has `$` before every part.
fn anchored(reference: &Token) -> bool {
    reference.body().split(':').all(|side| {
        let has = |is: fn(&char) -> bool| usize::from(side.chars().any(|c| is(&c)));
        side.matches('$').count() == has(char::is_ascii_alphabetic) + has(char::is_ascii_digit)
    })
}

/// The area of a name that is one and has `$` before every part (without, it moves with the
/// formula that names it).
fn fixed(workbook: &Workbook, name: &DefinedName) -> Result<Area, Reason> {
    let range = name.range.as_ref().map_err(|_| Reason::Reference)?;
    let found = tokens(name.formula.trim()).map_err(|_| Reason::Reference)?;
    let reference = found.iter().find(|t| t.kind == TokenKind::Ref);
    if !reference.is_some_and(anchored) {
        return Err(Reason::Reference);
    }
    let sheet = place(workbook.sheets().iter().position(|s| match range.sheet() {
        SheetRef::Name(name) => s.name == *name,
        SheetRef::Id(id) => s.id == Some(i64::from(*id)),
    }))?;
    Ok(whole(sheet, range.area()))
}
