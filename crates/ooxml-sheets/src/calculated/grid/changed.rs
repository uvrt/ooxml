//! Owns: which cells of a sheet hold another value or formula than in an earlier version of it
//! ([`Changed`]): the blocks of rows both versions share are not looked at, the others compared
//! cell by cell. A formula is compared by its text at its own cell, however a shared group
//! writes it, never by its saved value; a style is no difference. And which rows were hidden.
//!
//! Must not: say what a cell holds.

use super::{every, filling, Found, Grid};
use crate::book::{decode_xstring, SharedStrings};
use crate::cells::{number_of, shared_index, CellData};
use crate::store::{FormulaKind, Kind, Placed, RowEntry};
use crate::{Area, Cell};
use ooxml_base::Cancel;
use ooxml_formula::{shift, Stopped};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// How many cells are compared between two looks at the cancellation.
const CANCEL_EVERY: usize = 4_096;

/// What of a sheet changed.
#[derive(Debug)]
pub(in crate::calculated) enum Changed {
    Some {
        /// The rows, in order, of each column that has cells that did.
        cells: BTreeMap<u32, Vec<u32>>,
        /// The rows hidden, or shown again.
        hidden: BTreeSet<u32>,
    },
    /// Any cell may have.
    All,
}

impl Changed {
    /// Nothing.
    pub(in crate::calculated) fn none() -> Changed {
        Changed::Some {
            cells: BTreeMap::new(),
            hidden: BTreeSet::new(),
        }
    }

    /// Whether nothing did.
    pub(in crate::calculated) fn is_none(&self) -> bool {
        matches!(self, Changed::Some { cells, hidden } if cells.is_empty() && hidden.is_empty())
    }

    /// Whether a cell of `area` did.
    pub(in crate::calculated) fn meets(&self, area: Area) -> bool {
        let Changed::Some { cells, .. } = self else { return true };
        cells.range(area.first.column..=area.last.column).any(|(_, rows)| {
            let next = rows.partition_point(|row| *row < area.first.row);
            rows.get(next).is_some_and(|row| *row <= area.last.row)
        })
    }

    /// Whether a row from `first` to `last` was hidden or shown.
    pub(in crate::calculated) fn hides(&self, first: u32, last: u32) -> bool {
        match self {
            Changed::Some { hidden, .. } => hidden.range(first..=last).next().is_some(),
            Changed::All => true,
        }
    }

    /// The bytes it takes.
    pub(in crate::calculated) fn bytes(&self) -> usize {
        match self {
            Changed::Some { cells, hidden } => {
                cells.values().map(|rows| 48 + rows.capacity() * 4).sum::<usize>() + hidden.len() * 8
            }
            Changed::All => 0,
        }
    }
}

/// What a cell without a formula holds.
#[derive(PartialEq)]
pub(in crate::calculated) enum Held<'c> {
    Blank,
    Number(f64),
    Text(Cow<'c, str>),
    Other(Kind, &'c str),
}

/// What `found` holds, a formula's saved value aside.
pub(in crate::calculated) fn held<'c>(found: &Found<'c>, strings: &'c SharedStrings) -> Held<'c> {
    let (kind, v) = (found.cell.kind(), found.cell.v().filter(|v| !v.is_empty()));
    let other = |v| Held::Other(kind, v);
    let text = |text: Option<&str>| text.map_or(Held::Blank, |t| Held::Text(decode_xstring(t).into()));
    match kind {
        Kind::Inline => text(found.cell.is().or(v)),
        Kind::Str => text(v),
        Kind::Shared => match shared_index(v).and_then(|at| strings.get(at)) {
            Some(text) => Held::Text(text.into()),
            None => v.map_or(Held::Blank, other),
        },
        Kind::Number => match v.map(|v| (v, number_of(v))) {
            None => Held::Blank,
            #[allow(clippy::cast_precision_loss)] // as Excel reads it: the nearest double
            Some((_, Some(CellData::Integer(n)))) => Held::Number(n as f64),
            Some((_, Some(CellData::Float(n)))) => Held::Number(n),
            Some((v, _)) => other(v),
        },
        Kind::Bool | Kind::Error | Kind::Date => v.map_or(Held::Blank, other),
    }
}

/// A sheet's cells and the workbook's shared strings.
pub(in crate::calculated) type Side<'g> = (&'g Grid, &'g SharedStrings);

/// The cells of `now` that hold another value or formula than `before`; `filter`: a filter hides
/// rows in one of them alone, so that the hidden rows of both count as hidden since.
///
/// # Errors
/// A stop.
pub(in crate::calculated) fn changed(
    now: Side<'_>,
    before: Side<'_>,
    filter: bool,
    cancel: &dyn Cancel,
) -> Result<Changed, Stopped> {
    if now.0.index.order.is_some() || before.0.index.order.is_some() || !one_groups(now.0, before.0) {
        return Ok(Changed::All);
    }
    let (new, old) = (now.0.cells.blocks(), before.0.cells.blocks());
    let known: HashSet<_> = old.iter().map(Placed::identity).collect();
    let kept: HashSet<_> = new.iter().map(Placed::identity).filter(|b| known.contains(b)).collect();
    let other = |block: &Placed| !kept.contains(&block.identity());
    let shut = |blocks: &[Placed]| -> BTreeSet<u32> {
        let rows = blocks.iter().filter(|b| filter || other(b)).flat_map(|b| b.entries());
        rows.filter(|row| row.hidden()).map(RowEntry::number).collect()
    };
    let (one, two) = (shut(new), shut(old));
    let hidden = if filter {
        one.union(&two).copied().collect()
    } else {
        one.symmetric_difference(&two).copied().collect()
    };
    let mut new = every(new, other).peekable();
    let mut old = every(old, other).peekable();
    let mut cells: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for looked in 0_usize.. {
        if looked.is_multiple_of(CANCEL_EVERY) && cancel.is_cancelled() {
            return Err(Stopped::Cancelled);
        }
        let place = |found: Option<&Found<'_>>| found.map(|f| (f.at.row, f.at.column));
        let (one, two) = (place(new.peek()), place(old.peek()));
        let Some(at) = one.into_iter().chain(two).min() else {
            break;
        };
        let one = new.next_if(|f| (f.at.row, f.at.column) == at);
        let two = old.next_if(|f| (f.at.row, f.at.column) == at);
        if !same((one, now), (two, before)) {
            cells.entry(at.1).or_default().push(at.0);
        }
    }
    Ok(Changed::Some { cells, hidden })
}

/// Whether the shared groups that both sheets have stand for one formula in both.
fn one_groups(now: &Grid, before: &Grid) -> bool {
    now.index.masters.iter().all(|(group, masters)| {
        let Some(earlier) = before.index.masters.get(group) else {
            return true;
        };
        masters.len() == earlier.len()
            && masters.iter().zip(earlier).all(|(one, two)| {
                let (text, was) = (now.text_of(one), before.text_of(two));
                (one.at == two.at && text == was)
                    || moved(was, two.at, one.at).is_some_and(|was| was == decode_xstring(text))
            })
    })
}

/// The formula `text` of the cell `from`, as the cell `to` of its group has it.
fn moved(text: &str, from: Cell, to: Cell) -> Option<String> {
    let by = |to: u32, from: u32| i64::from(to) - i64::from(from);
    shift(&decode_xstring(text), by(to.row, from.row), by(to.column, from.column)).ok()
}

/// Whether two cells at one place hold the same; one not stored holds nothing.
fn same((one, now): (Option<Found<'_>>, Side<'_>), (two, before): (Option<Found<'_>>, Side<'_>)) -> bool {
    let formula = |found: &Option<Found<'_>>| found.as_ref().is_some_and(|f| f.cell.formula().is_some());
    if let (Some(one), Some(two), true, true) = (&one, &two, formula(&one), formula(&two)) {
        return one_formula((one, now.0), (two, before.0));
    }
    let blank = |found: &Option<Found<'_>>, strings| match found {
        Some(found) => held(found, strings) == Held::Blank,
        None => true,
    };
    !formula(&one)
        && !formula(&two)
        && match (&one, &two) {
            (Some(one), Some(two)) => held(one, now.1) == held(two, before.1),
            _ => blank(&one, now.1) && blank(&two, before.1),
        }
}

/// Whether two cells at one place hold one formula.
fn one_formula((one, now): (&Found<'_>, &Grid), (two, before): (&Found<'_>, &Grid)) -> bool {
    let (Some(a), Some(b)) = (one.cell.formula(), two.cell.formula()) else {
        return false;
    };
    if filling(&a).is_some() || filling(&b).is_some() {
        return a.kind() == b.kind()
            && a.text() == b.text()
            && a.reference() == b.reference()
            && a.table() == b.table();
    }
    let shared = a.kind() == FormulaKind::Shared && b.kind() == FormulaKind::Shared;
    // one group stands for one formula in both ([`one_groups`])
    (shared && a.group().is_some() && a.group() == b.group())
        || now
            .formula_text(one)
            .is_some_and(|text| before.formula_text(two) == Some(text))
}

impl Grid {
    /// The text of the formula of `found`, as its own cell has it.
    pub(in crate::calculated) fn formula_text(&self, found: &Found<'_>) -> Option<String> {
        let formula = found.cell.formula()?;
        let group = formula.group().filter(|_| formula.kind() == FormulaKind::Shared);
        match group.and_then(|group| self.master(group, found.place)) {
            Some(master) => moved(self.text_of(master), master.at, found.at),
            None => Some(decode_xstring(formula.text()?)),
        }
    }
}
