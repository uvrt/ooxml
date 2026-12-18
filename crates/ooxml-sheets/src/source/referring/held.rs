//! Owns: the formulas of one worksheet that refer to cells by address, as [`super::referring`]
//! reads them ([`AddressFormulas`]), held by a version's [`SourceCache`] for the sheet's root
//! by identity, so that a totals row moved on every append does not parse every formula of
//! the workbook again (phase 5, A2: each append parsed them all, the table's calculated column
//! growing by its rows each time).
//!
//! **The invariant.** What a version holds for a sheet is what [`AddressFormulas::scan`] finds
//! of its root: every `f` below it, in document order, whose text refers to cells by address
//! (a formula that does not can reach no area). It is carried to the next version
//! ([`AddressFormulas::after`]) where the sheet's root is the same, as it is; and where only
//! plain writes changed it ([`SheetWrites`]): the formulas of the cells written taken out, and
//! each one's formula now, read from the root written, put in by its place. That is document
//! order only while every formula of `sheetData` states its cell's `r`, the rows ascend and the
//! cells of each row written ascend; otherwise nothing is carried and the next version scans.
//!
//! Must not: give a formula's text anywhere.

use super::{by_address, spread};
use crate::items::{is, leading_text};
use crate::source::SourceCache;
use crate::write::{SheetLayout, SheetWrites};
use crate::Cell;
use ooxml_xml::Element;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, PoisonError};

/// A formula that refers to cells by address: its cell's `r` as written, the cell it names,
/// its text, and how far a shared formula's group spreads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) at: String,
    pub(crate) cell: Option<Cell>,
    pub(crate) text: String,
    pub(crate) spread: (u32, u32),
}

/// The formulas of a worksheet's root that refer to cells by address, in document order.
#[derive(Debug)]
pub(crate) struct AddressFormulas {
    root: Arc<Element>,
    /// Those before `sheetData`'s, those of its cells, and those after.
    before: Vec<Found>,
    data: Option<BTreeMap<(u32, u32), Vec<Found>>>,
    /// `sheetData`'s in document order, where they are not by place (`data` is `None`).
    unordered: Vec<Found>,
    after: Vec<Found>,
}

impl AddressFormulas {
    /// The formulas of `root` (a worksheet's) that refer to cells by address.
    pub(crate) fn scan(root: &Arc<Element>) -> AddressFormulas {
        let mut held = AddressFormulas {
            root: Arc::clone(root),
            before: Vec::new(),
            data: Some(BTreeMap::new()),
            unordered: Vec::new(),
            after: Vec::new(),
        };
        let mut seen_data = false;
        for child in root.child_elements() {
            if is(child, "sheetData") && !seen_data {
                seen_data = true;
                let mut found = Vec::new();
                formulas(child, &mut found);
                held.set_data(found);
                continue;
            }
            let out = if seen_data { &mut held.after } else { &mut held.before };
            if is(child, "f") {
                // a formula right below the root, as `formulas` finds it there
                out.extend(found_of(child, root));
            }
            formulas(child, out);
        }
        held
    }

    /// `sheetData`'s formulas, kept by place where each names its cell and they come in
    /// the cells' order.
    fn set_data(&mut self, found: Vec<Found>) {
        let keys: Option<Vec<(u32, u32)>> = found.iter().map(|f| f.cell.map(key)).collect();
        let ordered = keys.is_some_and(|keys| keys.iter().zip(keys.iter().skip(1)).all(|(a, b)| a <= b));
        if ordered {
            let mut data: BTreeMap<(u32, u32), Vec<Found>> = BTreeMap::new();
            for one in found {
                if let Some(cell) = one.cell {
                    data.entry(key(cell)).or_default().push(one);
                }
            }
            self.data = Some(data.into());
        } else {
            self.data = None;
            self.unordered = found;
        }
    }

    /// Whether these are the formulas of `root`.
    pub(crate) fn is_for(&self, root: &Arc<Element>) -> bool {
        Arc::ptr_eq(&self.root, root)
    }

    /// Every formula, in document order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Found> {
        let data: Box<dyn Iterator<Item = &Found>> = match &self.data {
            Some(data) => Box::new(data.values().flatten()),
            None => Box::new(self.unordered.iter()),
        };
        self.before.iter().chain(data).chain(self.after.iter())
    }

    /// These formulas after the plain `writes` that made `layout`'s root of this root;
    /// `None` where they cannot be told without a scan.
    pub(crate) fn after(&self, writes: &SheetWrites, layout: &SheetLayout) -> Option<AddressFormulas> {
        let cells = writes.cells.as_ref()?;
        let data = self.data.as_ref()?;
        if !layout.ascending() {
            return None;
        }
        let written: BTreeSet<(u32, u32)> = cells.iter().map(|(cell, _)| key(*cell)).collect();
        let mut data = data.clone();
        for at in &written {
            data.remove(at);
        }
        let mut rows_checked = BTreeSet::new();
        for &(row_number, column) in &written {
            let Some(row) = layout.row(row_number) else { continue };
            if rows_checked.insert(row_number) && !ascending_cells(row) {
                return None;
            }
            let wanted = Cell {
                row: row_number,
                column,
            };
            let Some(node) = row
                .child_elements()
                .find(|c| is(c, "c") && c.attribute(None, "r").and_then(|r| Cell::parse(r).ok()) == Some(wanted))
            else {
                continue;
            };
            let mut found = Vec::new();
            formulas(node, &mut found);
            if !found.is_empty() {
                data.insert((row_number, column), found);
            }
        }
        Some(AddressFormulas {
            root: Arc::clone(layout.root()),
            before: self.before.clone(),
            data: Some(data),
            unordered: Vec::new(),
            after: self.after.clone(),
        })
    }
}

/// Every `f` below `element` (lxml's `iter`), in document order, that refers to cells by
/// address, with the cell holding it.
fn formulas(element: &Element, out: &mut Vec<Found>) {
    for child in element.child_elements() {
        if is(child, "f") {
            if let Some(found) = found_of(child, element) {
                out.push(found);
            }
        }
        formulas(child, out);
    }
}

/// The formula `formula` of `cell`, where its text refers to cells by address.
fn found_of(formula: &Element, cell: &Element) -> Option<Found> {
    let text = leading_text(formula)?;
    if !by_address(&text) {
        return None;
    }
    let at = cell.attribute(None, "r").unwrap_or_default().to_owned();
    Some(Found {
        cell: (!at.is_empty()).then(|| Cell::parse(&at).ok()).flatten(),
        at,
        text,
        spread: spread(formula),
    })
}

/// A cell's place in document order, in a sheet whose rows and cells ascend.
fn key(cell: Cell) -> (u32, u32) {
    (cell.row, cell.column)
}

/// Whether each cell of `row` states its `r` and they ascend.
fn ascending_cells(row: &Element) -> bool {
    let mut last = 0;
    row.child_elements().filter(|c| is(c, "c")).all(|c| {
        match c.attribute(None, "r").and_then(|r| Cell::parse(r).ok()) {
            Some(cell) if cell.column > last => {
                last = cell.column;
                true
            }
            _ => false,
        }
    })
}

impl SourceCache {
    /// The formulas of the sheet `part`, whose root is `root`, that refer to cells by
    /// address: held, or scanned now and held.
    pub(crate) fn address_formulas(&self, part: &str, root: &Arc<Element>) -> Arc<AddressFormulas> {
        let mut held = self.formulas.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(found) = held.get(part).filter(|f| f.is_for(root)) {
            return Arc::clone(found);
        }
        let found = Arc::new(AddressFormulas::scan(root));
        held.insert(part.to_owned(), Arc::clone(&found));
        found
    }

    /// The formulas held of each sheet (tests, and the carry).
    pub(crate) fn formulas_held(&self) -> Vec<(String, Arc<AddressFormulas>)> {
        self.formulas
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(part, found)| (part.clone(), Arc::clone(found)))
            .collect()
    }
}
