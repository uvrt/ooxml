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
//! no formula, value or inline string. A cell moved ([`SheetEdit::move_cell`]) is two plain
//! writes on the same terms: the cell it lands on, and the one it left, emptied. Anything else
//! that changes the sheet (a format alone, a cell cleared, a shared formula released, a chart
//! tool's `set_value`) drops the log for good, and the layout with it. The area is known while
//! every cell put in grows it and no cell taken out on its edge is still out (a cell taken out
//! and put back, as a totals row moved down and its old row written, leaves the area as it
//! was); else the next measure passes over every row.
//!
//! Must not: read a value, or decide what a reader's facts are.

use super::super::nodes::element_at;
use super::rows::Rows;
use super::{Bounds, SheetEdit};
use crate::address::names::cell_parts;
use crate::items::is_main;
use crate::{Cell, SheetsError, MAX_ROW};
use ooxml_base::pystr::py_int;
use ooxml_opc::Package;
use ooxml_xml::Element;
use std::collections::HashSet;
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
    /// Each row's number and place, in document order (shared with the versions before).
    pub(crate) rows: Rows,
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

    /// The root's `sheetData`.
    pub(crate) fn sheet_data(&self) -> Option<&Arc<Element>> {
        element_at(&self.root, self.index.data)
    }

    /// The row numbered `number`, as this version holds it.
    pub(crate) fn row(&self, number: u32) -> Option<&Arc<Element>> {
        let place = self.index.rows.place_of(i64::from(number))?;
        element_at(self.sheet_data()?, place)
    }

    /// Whether the rows are numbered in ascending order (new rows are put in by number).
    pub(crate) fn ascending(&self) -> bool {
        self.index.stageable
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
    /// The area the cells take, while the log is kept and it is known (and nothing is
    /// [`PlainLog::pending`]).
    bounds: Option<Bounds>,
    /// The cells taken out on the edge of the area since it was last known, not put back:
    /// while there are any, the area is not known (it may have shrunk).
    pending: HashSet<Cell>,
}

impl PlainLog {
    /// The log of a sheet whose `sheetData` is `data`: kept only where every row states its
    /// number on the grid.
    /// A sheet without rows holds no cells: its area is known (none) from the start, so a new
    /// sheet written is not measured again over every row it was given.
    pub(crate) fn of(data: &Element) -> PlainLog {
        let mut rows = data.child_elements().filter(|e| is_main(e, "row")).peekable();
        let empty = rows.peek().is_none();
        let numbered = rows.all(|row| {
            row.attribute(None, "r")
                .and_then(py_int)
                .is_some_and(|n| (1..=i64::from(MAX_ROW)).contains(&n))
        });
        PlainLog {
            cells: numbered.then(Vec::new),
            checked: HashSet::new(),
            numbered,
            bounds: empty.then_some(None),
            pending: HashSet::new(),
        }
    }

    /// The log of a sheet whose every row states its number on the grid ([`PlainLog::of`]
    /// found without reading its rows), `empty` where it has none.
    pub(crate) fn numbered(empty: bool) -> PlainLog {
        PlainLog {
            cells: Some(Vec::new()),
            checked: HashSet::new(),
            numbered: true,
            bounds: empty.then_some(None),
            pending: HashSet::new(),
        }
    }

    /// The log of a sheet opened on a carried layout: kept, its area as the layout knows it.
    pub(crate) fn carried(bounds: Option<Bounds>) -> PlainLog {
        PlainLog {
            cells: Some(Vec::new()),
            checked: HashSet::new(),
            numbered: true,
            bounds,
            pending: HashSet::new(),
        }
    }

    fn drop_log(&mut self) {
        self.cells = None;
        self.bounds = None;
        self.pending.clear();
    }

    /// The area the cells take, where known.
    pub(crate) fn bounds(&self) -> Option<Bounds> {
        self.bounds.filter(|_| self.pending.is_empty())
    }

    /// The area measured now, `bounds`, while the log is kept.
    pub(crate) fn measured(&mut self, bounds: Bounds) {
        if self.cells.is_some() {
            self.bounds = Some(bounds);
            self.pending.clear();
        }
    }

    /// `cell` logged, `filled` (a value or a formula) or not, put in (`created`) or taken
    /// out (`emptied`); the area kept as far as it is known.
    fn log(&mut self, cell: Cell, filled: bool, created: bool, emptied: bool) {
        if let Some(cells) = self.cells.as_mut() {
            cells.push((cell, filled));
        }
        if created && !self.pending.is_empty() {
            self.pending.remove(&cell);
        }
        self.bounds = match self.bounds {
            Some(bounds) if created => Some(Some(grown(bounds, cell))),
            Some(Some(area)) if emptied && on_edge(area, cell) => {
                self.pending.insert(cell);
                Some(Some(area))
            }
            Some(None) if emptied => None,
            other => other,
        };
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

/// Whether a pass reads the cell `node` as holding a value or a formula, where its kind
/// alone tells (a moved cell is not read again): a formula does; a cell of text (`s`, `str`,
/// `inlineStr`) with its value element does (a shared string the table lacks is a sheet
/// whose facts carry nothing); a cell with no formula, value or inline string does not.
/// `None` for anything else (a number, a boolean, an error or a date, whose text decides).
fn holds_by_kind(node: &Element) -> Option<bool> {
    let has = |name: &str| node.child_elements().any(|e| is_main(e, name));
    let (f, v, is) = (has("f"), has("v"), has("is"));
    if f {
        return Some(true);
    }
    match node.attribute(None, "t") {
        _ if !v && !is => Some(false),
        Some("s" | "str") if v => Some(true),
        Some("inlineStr") => Some(true),
        _ => None,
    }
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
        log.log(cell, filled, created, emptied);
    }

    /// Note the plain writes of a row made whole: each cell `made` (whether it is filled now,
    /// and the cell as written, holding no formula) put in the row `row` as written. What
    /// [`SheetEdit::note_plain`] of each cell in turn notes, the row's references read once.
    pub(super) fn note_plain_row(&mut self, made: &[(Cell, bool, Arc<Element>)], row: &Element) {
        let log = &mut self.plain;
        let Some(&(first, _, _)) = made.first() else {
            return;
        };
        if log.cells.is_none() {
            return;
        }
        // (a cell made holds no formula: none is an array's)
        let blanks_agree = made.iter().all(|(_, filled, written)| {
            *filled
                || !written
                    .child_elements()
                    .any(|e| is_main(e, "f") || is_main(e, "v") || is_main(e, "is"))
        });
        let row_referenced = log.checked.contains(&first.row) || referenced(row);
        if !blanks_agree || !row_referenced {
            log.drop_log();
            return;
        }
        log.checked.insert(first.row);
        for (cell, filled, _) in made {
            log.log(*cell, *filled, true, false);
        }
    }

    /// Note a cell moved `from` one place `to` another: the cell `moved` and the row it was
    /// in (`None`: nothing there), what `to` held before and its row (`old`), and the row it
    /// landed in, as written; the log dropped where the move breaks a plain write's terms (a
    /// row whose cells do not all state their `r`, an array formula moved or moved over, a
    /// moved cell whose kind does not tell whether it holds a value).
    pub(super) fn note_moved(
        &mut self,
        (from, to): (Cell, Cell),
        moved: Option<(&Element, &Element)>,
        old: Option<(&Element, &Element)>,
        landed: Option<&Element>,
    ) {
        let log = &mut self.plain;
        if log.cells.is_none() {
            return;
        }
        let rows_referenced = [moved.map(|(_, row)| row), old.map(|(_, row)| row), landed]
            .into_iter()
            .flatten()
            .all(referenced);
        let arrays =
            moved.is_some_and(|(node, _)| array_formula(node)) || old.is_some_and(|(node, _)| array_formula(node));
        let holds = moved.map(|(node, _)| holds_by_kind(node));
        if !rows_referenced || arrays || holds == Some(None) {
            log.drop_log();
            return;
        }
        if old.is_some() {
            log.log(to, false, false, true);
        }
        if let Some(filled) = holds.flatten() {
            log.log(from, false, false, true);
            log.log(to, filled, true, false);
        }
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
                stageable: self.staged.is_some() || self.stageable(),
                bounds: self.plain.bounds(),
            },
        }
    }

    /// The plain writes made, and the layout written, for the sheet's facts and layout
    /// carried; after the sheet is finished (flushed and measured).
    pub(crate) fn writes(&self) -> SheetWrites {
        let cells = self.plain.cells.clone();
        SheetWrites {
            part: self.part.clone(),
            // a held sheet's version holds no tree for a layout to be the layout of
            layout: (cells.is_some() && self.held.is_none()).then(|| Arc::new(self.layout())),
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
