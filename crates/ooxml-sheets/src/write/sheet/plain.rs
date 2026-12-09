//! Owns: the log of a sheet's plain cell writes ([`SheetWrites`]): each cell a
//! [`SheetEdit::write`] changed, with whether it holds a value or a formula now, from which a
//! reader carries the sheet's facts to the version written
//! ([`crate::cells::SheetFacts::after`]) instead of reading the whole sheet again; and the
//! writer's own view of the sheet carried the same way ([`SheetLayout`]): its rows by number
//! and the area its cells take (what the `dimension` is measured as), kept up to date by
//! each plain write, so the next version's writer neither indexes nor measures every row.
//!
//! The log is kept only while a write cannot have moved or retyped any cell it did not write:
//! every row of `sheetData` (transitional or strict) states its number in `r`, on the grid,
//! and every cell of each row written states its `r`, so a cell or row put in places nothing
//! else differently; a cell written held no array or data-table formula; a blank written left
//! no formula, value or inline string. Anything else that changes the sheet (a format alone,
//! a cell moved or cleared, a shared formula released, a chart tool's `set_value`) drops the
//! log for good, and the layout with it. The area is known while every cell put in grows it
//! and no cell taken out lay on its edge; else the next measure passes over every row.
//!
//! Must not: read a value, or decide what a reader's facts are.

use super::{Bounds, SheetEdit};
use crate::address::names::cell_parts;
use crate::items::is_main;
use crate::{Cell, SheetsError, MAX_ROW};
use ooxml_opc::Package;
use ooxml_xml::view::py_int;
use ooxml_xml::Element;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// The plain writes a [`SheetEdit`] made to one sheet, in order.
#[derive(Debug, Clone)]
pub struct SheetWrites {
    /// The sheet's part.
    pub part: String,
    /// Each cell written, and whether it holds a value or a formula now; `None` where
    /// something other than plain writes changed the sheet (no facts carry then).
    pub cells: Option<Vec<(Cell, bool)>>,
    /// The writer's view of the sheet as written, where the writes were plain.
    pub layout: Option<Arc<SheetLayout>>,
}

/// A writer's view of one version of a sheet: its root (the version's, by identity), its rows
/// by number and place, whether new rows can be staged, and the area its cells take where
/// known. What a [`SheetEdit`] opened on that root finds, without passing over its rows.
#[derive(Debug)]
pub struct SheetLayout {
    part: String,
    root: Arc<Element>,
    index: RowIndex,
}

/// What a [`SheetLayout`] holds of the rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RowIndex {
    /// Where `sheetData` is among the root's children.
    pub(crate) data: usize,
    /// Each row's number and place, in document order.
    pub(crate) rows: Vec<(i64, usize)>,
    /// The place of the first row of each number.
    pub(crate) numbers: BTreeMap<i64, usize>,
    /// Whether new rows are staged.
    pub(crate) stageable: bool,
    /// The area the cells take, as measured (`Some(None)`: no cells); `None`: not known.
    pub(crate) bounds: Option<Bounds>,
}

impl SheetLayout {
    /// The sheet's part.
    #[must_use]
    pub fn part(&self) -> &str {
        &self.part
    }

    /// Whether this is the layout of `root`, the sheet `part`'s (the same tree).
    pub(crate) fn is_for(&self, part: &str, root: &Arc<Element>) -> bool {
        self.part == part && Arc::ptr_eq(&self.root, root)
    }

    pub(crate) fn root(&self) -> &Arc<Element> {
        &self.root
    }

    pub(crate) fn index(&self) -> &RowIndex {
        &self.index
    }

    /// The layout a writer finds of the sheet `part` of `package` opening it afresh, its area
    /// measured over every row; `None` where there is no such part.
    ///
    /// # Errors
    /// As a writer opening the sheet, or measuring it.
    pub fn read(package: &Package, part: &str) -> Result<Option<SheetLayout>, SheetsError> {
        let Some(tree) = package.tree(part)? else {
            return Ok(None);
        };
        let sheet = SheetEdit::new(part.to_owned(), part, Arc::clone(tree.root()))?;
        let bounds = sheet.scan_bounds()?;
        let mut layout = sheet.layout();
        layout.index.bounds = Some(bounds);
        Ok(Some(layout))
    }

    /// Whether this layout agrees with `fresh` (one [`SheetLayout::read`] made): the same
    /// rows, and the same area where this one knows it.
    #[must_use]
    pub fn agrees(&self, fresh: &SheetLayout) -> bool {
        let (mine, theirs) = (&self.index, &fresh.index);
        self.part == fresh.part
            && RowIndex {
                bounds: None,
                ..mine.clone()
            } == RowIndex {
                bounds: None,
                ..theirs.clone()
            }
            && (mine.bounds.is_none() || mine.bounds == theirs.bounds)
    }

    /// Whether this layout knows the area the cells take.
    #[must_use]
    pub fn knows_area(&self) -> bool {
        self.index.bounds.is_some()
    }
}

/// The log as a [`SheetEdit`] keeps it.
#[derive(Debug, Default)]
pub(crate) struct PlainLog {
    /// The cells written; `None` once the log is dropped.
    pub(crate) cells: Option<Vec<(Cell, bool)>>,
    /// The rows whose cells were found to state their `r`.
    checked: HashSet<u32>,
    /// Whether every row states its number on the grid (when the sheet was opened; rows
    /// written since always do).
    pub(crate) numbered: bool,
    /// The area the cells take, while the log is kept and it is known.
    pub(crate) bounds: Option<Bounds>,
}

impl PlainLog {
    /// The log of a sheet whose `sheetData` is `data`: kept only where every row states its
    /// number on the grid.
    pub(crate) fn of(data: &Element) -> PlainLog {
        let numbered = data.child_elements().filter(|e| is_main(e, "row")).all(|row| {
            row.attribute(None, "r")
                .and_then(py_int)
                .is_some_and(|n| (1..=i64::from(MAX_ROW)).contains(&n))
        });
        PlainLog {
            cells: numbered.then(Vec::new),
            checked: HashSet::new(),
            numbered,
            bounds: None,
        }
    }

    /// The log of a sheet opened on a carried layout: kept, its area as the layout knows it.
    pub(crate) fn carried(bounds: Option<Bounds>) -> PlainLog {
        PlainLog {
            cells: Some(Vec::new()),
            checked: HashSet::new(),
            numbered: true,
            bounds,
        }
    }

    fn drop_log(&mut self) {
        self.cells = None;
        self.bounds = None;
    }
}

/// Whether every cell of `row` states its `r` as a reference.
fn referenced(row: &Element) -> bool {
    row.child_elements().filter(|e| is_main(e, "c")).all(|c| {
        c.attribute(None, "r")
            .filter(|r| !r.is_empty())
            .and_then(cell_parts)
            .is_some()
    })
}

/// Whether `node` holds an array or data-table formula.
fn array_formula(node: &Element) -> bool {
    node.child_elements()
        .filter(|e| is_main(e, "f"))
        .any(|f| matches!(f.attribute(None, "t"), Some("array" | "dataTable")))
}

impl SheetEdit {
    /// Note a plain write of `cell` (whether it is `filled` now, `created` or `emptied` and
    /// taken out), its cell `written` in the row `row` (as written), what was there before
    /// `old`; the log dropped where the write breaks its terms.
    pub(super) fn note_plain(
        &mut self,
        cell: Cell,
        change: (bool, bool, bool),
        written: &Element,
        row: &Element,
        old: &Element,
    ) {
        let (filled, created, emptied) = change;
        let log = &mut self.plain;
        if log.cells.is_none() {
            return;
        }
        let blank_agrees = filled
            || !written
                .child_elements()
                .any(|e| is_main(e, "f") || is_main(e, "v") || is_main(e, "is"));
        let row_referenced = log.checked.contains(&cell.row) || referenced(row);
        if !blank_agrees || !row_referenced || array_formula(old) {
            log.drop_log();
            return;
        }
        log.checked.insert(cell.row);
        if let Some(cells) = log.cells.as_mut() {
            cells.push((cell, filled));
        }
        log.bounds = match log.bounds {
            Some(bounds) if created => Some(Some(grown(bounds, cell))),
            Some(Some(area)) if emptied && on_edge(area, cell) => None,
            Some(None) if emptied => None,
            other => other,
        };
    }

    /// Drop the log: something other than a plain write changed the sheet.
    pub(super) fn not_plain(&mut self) {
        self.plain.drop_log();
    }

    /// The writer's view of the sheet now ([`SheetLayout`]).
    fn layout(&self) -> SheetLayout {
        SheetLayout {
            part: self.part.clone(),
            root: Arc::clone(&self.root),
            index: RowIndex {
                data: self.data,
                rows: self.rows.clone(),
                numbers: self.numbers.clone(),
                stageable: self.staged.is_some() || self.stageable(),
                bounds: self.plain.bounds,
            },
        }
    }

    /// The plain writes made, and the layout written, for the sheet's facts and layout
    /// carried; after the sheet is finished (flushed and measured).
    pub(crate) fn writes(&self) -> SheetWrites {
        let cells = self.plain.cells.clone();
        SheetWrites {
            part: self.part.clone(),
            layout: cells.is_some().then(|| Arc::new(self.layout())),
            cells,
        }
    }
}

/// `bounds` (top, left, bottom, right) grown to hold `cell`.
fn grown(bounds: Bounds, cell: Cell) -> (u32, u32, u32, u32) {
    let (row, column) = (cell.row, cell.column);
    match bounds {
        None => (row, column, row, column),
        Some((r0, c0, r1, c1)) => (r0.min(row), c0.min(column), r1.max(row), c1.max(column)),
    }
}

/// Whether `cell` is in `area` (top, left, bottom, right) on one of its edges.
fn on_edge((r0, c0, r1, c1): (u32, u32, u32, u32), cell: Cell) -> bool {
    (r0..=r1).contains(&cell.row)
        && (c0..=c1).contains(&cell.column)
        && (cell.row == r0 || cell.row == r1 || cell.column == c0 || cell.column == c1)
}
