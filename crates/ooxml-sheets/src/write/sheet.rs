//! Owns: one sheet being written (ooxml-edit's `Worksheet.set_value` and what it keeps in
//! step): a cell found by walking its row, made where there is none (its row made in order),
//! its value replaced by a number, a shared or inline string or nothing, a row's `spans`
//! kept true, an emptied cell (and an emptied row) taken out, and at the end the sheet's
//! `dimension` measured again over every cell.
//!
//! The chart tools' `set_value` refuses a cell holding a formula
//! ([`SheetsError::Unsupported`]), as before; the model-level writes (`cells`: formulas,
//! booleans, formats, shared formula groups) are ooxml-edit's `Worksheet.write`.
//!
//! Must not: evaluate a formula.

use super::nodes::{
    append_child, element, element_at, insert_child, places, remove_child, replace_child, text_element, with_attr,
    without_attr,
};
use super::strings::Strings;
use super::Write;
use crate::items::{child, is};
use crate::sheet::read_cell;
use crate::{Area, Cell, SheetsError, Value};
use ooxml_base::pystr::py_int;
use ooxml_xml::{Atom, Element, Node};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

mod block;
mod cells;
mod content;
mod filter;
mod held;
mod layout;
mod locks;
mod merges;
mod moves;
mod plain;
mod rows;

pub use block::RowCell;
pub use cells::{Cached, CellWrite, SharedGroup, MAX_TEXT};
pub use content::CellContent;
pub(crate) use held::Finished;
pub use layout::{ColumnRun, ColumnRuns};
pub use locks::Locked;
use plain::PlainLog;
pub use plain::{SheetLayout, SheetWrites};
#[cfg(test)]
pub(crate) use rows::walks as row_walks;
use rows::Rows;

/// The area a sheet's cells take, as measured: top, left, bottom, right (`None`: no cells).
pub(crate) type Bounds = Option<(u32, u32, u32, u32)>;

/// A sheet being written: its root, its `sheetData`'s place, and its rows by number.
///
/// **Staged rows.** Where `sheetData` holds only rows (and the text between them) numbered
/// in ascending order, as Excel writes it, a write does not rebuild `sheetData` (nor the
/// root): an existing row written is kept as its new element by place, a new row is kept by
/// number with the gap between the rows of `sheetData` it was made in, and both are read
/// back from there. [`SheetEdit::flush`] is the one point that
/// puts them into `sheetData`, once, in a single merge; it runs before anything reads
/// `sheetData` as a whole: [`SheetEdit::root`] (what a finished writer saves),
/// [`SheetEdit::measure`], the locked-cell scan and the shared formula scan. The root's other
/// children (`cols`, `dimension`, `sheetProtection`...) are always current. Any other
/// `sheetData` (rows out of order, repeated or numbered 0, or other nodes among them) is
/// written in place, one row at a time, as before.
#[derive(Debug)]
pub(crate) struct SheetEdit {
    /// The part.
    pub(crate) part: String,
    /// The worksheet's root as written so far, its `sheetData` without the staged rows.
    root: Arc<Element>,
    /// Where `sheetData` is among the root's children.
    data: usize,
    /// Each row's number and place in `sheetData` (as last flushed), in document order.
    rows: Rows,
    /// The rows written since the last flush; `None`: `sheetData` is written in place.
    staged: Option<Staged>,
    /// Whether a cell was written.
    pub(crate) changed: bool,
    /// Whether a formula was written, replaced or released (the calculation chain goes).
    pub(crate) formulas_changed: bool,
    /// How many more cells hold a shared string than when the sheet was opened.
    pub(crate) string_cells: i64,
    /// The plain writes made, while only plain writes changed the sheet ([`SheetWrites`]).
    plain: PlainLog,
    /// The rows' bytes, where the sheet is held as them rather than as a tree
    /// ([`SheetEdit::held`]).
    held: Option<held::Held>,
    /// The whole tree parsed from a held sheet ([`SheetEdit::materialize`]), for its prolog.
    tree: Option<ooxml_xml::Tree>,
    /// Why the sheet is a tree rather than its rows' bytes, where it was held or could be.
    pub(crate) tree_reason: Option<crate::store::rows::TreeReason>,
}

/// The rows a [`SheetEdit`] has written since its last flush.
#[derive(Debug, Default)]
struct Staged {
    /// The places given to new rows start here (`sheetData`'s children when last flushed).
    base: usize,
    /// The next place a new row takes.
    next: usize,
    /// The rows written (`Some`) or taken out (`None`), by place: rows of `sheetData`, and
    /// new rows (places from `base` on).
    rows: HashMap<usize, Option<Arc<Element>>>,
    /// The new rows by number: each one's place, and the gap it was made in (the place of
    /// the row of `sheetData` it goes before, [`END`] after them all).
    new: BTreeMap<i64, (usize, usize)>,
    /// The numbers of the rows of `sheetData` taken out.
    gone: HashSet<i64>,
}

/// The gap after every row of `sheetData` and the text that follows them.
const END: usize = usize::MAX;

impl Staged {
    fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.new.is_empty()
    }
}

impl SheetEdit {
    /// The sheet `part` whose root is `root`.
    ///
    /// # Errors
    /// [`SheetsError::NoSheetData`] (named `name`), or a row number that is not one.
    pub(crate) fn new(part: String, name: &str, root: Arc<Element>) -> Result<SheetEdit, SheetsError> {
        let data = places(&root, "sheetData")
            .next()
            .map(|(i, _)| i)
            .ok_or_else(|| SheetsError::NoSheetData(name.to_owned()))?;
        let mut sheet = SheetEdit {
            part,
            root,
            data,
            rows: Rows::default(),
            staged: None,
            changed: false,
            formulas_changed: false,
            string_cells: 0,
            plain: PlainLog::default(),
            held: None,
            tree: None,
            tree_reason: None,
        };
        sheet.plain = PlainLog::of(sheet.sheet_data());
        sheet.index()?;
        if sheet.stageable() {
            let base = sheet.sheet_data().children().len();
            sheet.staged = Some(Staged {
                base,
                next: base,
                ..Staged::default()
            });
        }
        Ok(sheet)
    }

    /// The sheet a writer opens on `layout`'s root, found as the layout holds it, no row
    /// passed over.
    pub(crate) fn from_layout(layout: &SheetLayout) -> SheetEdit {
        let index = layout.index();
        let staged = index.stageable.then(|| {
            let base = element_at(layout.root(), index.data).map_or(0, |d| d.children().len());
            Staged {
                base,
                next: base,
                ..Staged::default()
            }
        });
        SheetEdit {
            part: layout.part().to_owned(),
            root: Arc::clone(layout.root()),
            data: index.data,
            rows: index.rows.clone(),
            staged,
            changed: false,
            formulas_changed: false,
            string_cells: 0,
            plain: PlainLog::carried(index.bounds),
            held: None,
            tree: None,
            tree_reason: None,
        }
    }

    /// Whether rows can be staged: `sheetData` holds rows and text only, the rows numbered
    /// 1 and up in ascending order (so a new row's place is its number's, whatever the order
    /// rows are made in).
    fn stageable(&self) -> bool {
        self.ascending()
            && self
                .sheet_data()
                .children()
                .iter()
                .all(|n| matches!(n, Node::Text(_)) || n.as_element().is_some_and(|e| is(e, "row")))
    }

    /// Whether the rows are numbered 1 and up in ascending order.
    fn ascending(&self) -> bool {
        self.rows.ascending()
    }

    fn sheet_data(&self) -> &Arc<Element> {
        // the place was found when the sheet was opened, and only rows change below it
        element_at(&self.root, self.data).unwrap_or(&self.root)
    }

    fn index(&mut self) -> Result<(), SheetsError> {
        let mut rows = Vec::new();
        let mut number = 0i64;
        for (place, row) in places(self.sheet_data(), "row") {
            number = match row.attribute(None, "r").filter(|r| !r.is_empty()) {
                None => number + 1,
                Some(given) => py_int(given).ok_or_else(|| SheetsError::RowNumber {
                    part: self.part.clone(),
                    text: given.to_owned(),
                })?,
            };
            rows.push((number, place));
        }
        self.rows = Rows::from_vec(rows);
        Ok(())
    }

    /// The root with every staged row in `sheetData` ([`SheetEdit::flush`]).
    ///
    /// # Errors
    /// As [`SheetEdit::flush`].
    pub(crate) fn root(&mut self) -> Result<&Arc<Element>, SheetsError> {
        self.materialize(crate::store::rows::TreeReason::Root)?;
        self.flush()?;
        Ok(&self.root)
    }

    /// Put the staged rows into `sheetData`, the one place they go in: spliced in where they
    /// only replace rows and add rows after the last ([`SheetEdit::splice_appended`]), else
    /// merged in one pass ([`SheetEdit::merge`]). Nothing happens where nothing is staged.
    ///
    /// # Errors
    /// A row number that is not one.
    pub(crate) fn flush(&mut self) -> Result<(), SheetsError> {
        if self.held.is_some() {
            return self.flush_held();
        }
        let Some(staged) = self.staged.as_mut().filter(|s| !s.is_empty()) else {
            return Ok(());
        };
        let staged = std::mem::take(staged);
        if Self::appends_only(&staged) {
            self.splice_appended(&staged);
        } else {
            self.merge(&staged)?;
        }
        let length = self.sheet_data().children().len();
        self.staged = Some(Staged {
            base: length,
            next: length,
            ..Staged::default()
        });
        Ok(())
    }

    /// Whether `staged` only replaces rows of `sheetData` and adds rows after them all (what
    /// appending to a table at the sheet's end stages): no row taken out, none put between.
    fn appends_only(staged: &Staged) -> bool {
        staged.gone.is_empty()
            && staged.new.values().all(|(_, gap)| *gap == END)
            && staged
                .rows
                .iter()
                .all(|(place, row)| row.is_some() || *place >= staged.base)
    }

    /// [`SheetEdit::flush`] of rows replaced and rows added after the last: each replaced row
    /// spliced in at its place and the new rows after every node, in their numbers' order, so
    /// the new `sheetData` shares all but the edited chunks of its children with the version
    /// before (r61-append: rebuilding them cost the table's size on every append, and each
    /// version kept by undo held its own copy); the index grown by the new rows alone.
    fn splice_appended(&mut self, staged: &Staged) {
        let data = Arc::clone(self.sheet_data());
        let mut children = data.children().clone();
        let mut replaced: Vec<(usize, &Arc<Element>)> = staged
            .rows
            .iter()
            .filter(|(place, _)| **place < staged.base)
            .filter_map(|(place, row)| row.as_ref().map(|row| (*place, row)))
            .collect();
        replaced.sort_unstable_by_key(|(place, _)| *place);
        for (place, row) in replaced {
            let node = Node::Element(Arc::clone(row));
            children = children.splice(place..place + 1, vec![node]).unwrap_or(children);
        }
        let end = children.len();
        let mut added = Vec::with_capacity(staged.new.len());
        for (number, (place, _)) in &staged.new {
            if let Some(Some(row)) = staged.rows.get(place) {
                self.rows.push(*number, end + added.len());
                added.push(Node::Element(Arc::clone(row)));
            }
        }
        children = children.splice(end..end, added).unwrap_or(children);
        self.set_data(data.with_children(children));
    }

    /// [`SheetEdit::flush`] of anything else: one pass over `sheetData`'s children, each row
    /// written replaced (a row taken out left out, the text around it kept), and the new rows
    /// in the gaps they were made in, in their numbers' order (where `new_row` would have put
    /// each one when it was made); then the rows indexed again.
    ///
    /// # Errors
    /// A row number that is not one.
    fn merge(&mut self, staged: &Staged) -> Result<(), SheetsError> {
        let data = Arc::clone(self.sheet_data());
        let mut gaps: BTreeMap<usize, Vec<(i64, Node)>> = BTreeMap::new();
        for (number, (place, gap)) in &staged.new {
            if let Some(Some(row)) = staged.rows.get(place) {
                gaps.entry(*gap)
                    .or_default()
                    .push((*number, Node::Element(Arc::clone(row))));
            }
        }
        let mut out: Vec<Node> = Vec::with_capacity(data.children().len() + staged.new.len());
        // where every row states its number, the rows are indexed as they are put in (as
        // `index` would number them); else indexed again after
        let mut indexed: Vec<(i64, usize)> = Vec::with_capacity(self.rows.len() + staged.new.len());
        let mut gap_rows = |gap: usize, out: &mut Vec<Node>, indexed: &mut Vec<(i64, usize)>| {
            for (number, row) in gaps.remove(&gap).unwrap_or_default() {
                indexed.push((number, out.len()));
                out.push(row);
            }
        };
        let mut rows = self.rows.iter().collect::<Vec<_>>().into_iter().peekable();
        for (place, node) in data.children().iter().enumerate() {
            let Some((number, _)) = rows.next_if(|(_, at)| *at == place) else {
                out.push(node.clone());
                continue;
            };
            // the new rows made before this row, whether it is kept or not
            gap_rows(place, &mut out, &mut indexed);
            let kept = match staged.rows.get(&place) {
                Some(None) => None,
                Some(Some(row)) => Some(Node::Element(Arc::clone(row))),
                None => Some(node.clone()),
            };
            if let Some(kept) = kept {
                indexed.push((number, out.len()));
                out.push(kept);
            }
        }
        gap_rows(END, &mut out, &mut indexed);
        self.set_data(data.with_children(ooxml_xml::Children::from_vec(out)));
        if self.plain.numbered {
            self.rows = Rows::from_vec(indexed);
            Ok(())
        } else {
            self.index()
        }
    }

    /// The place of row `number` (the first of that number).
    pub(super) fn row_place(&self, number: i64) -> Option<usize> {
        if let Some(staged) = &self.staged {
            if let Some((place, _)) = staged.new.get(&number) {
                return Some(*place);
            }
            if staged.gone.contains(&number) {
                return None;
            }
        }
        self.rows.place_of(number)
    }

    pub(super) fn row(&self, place: usize) -> Option<Arc<Element>> {
        if let Some(row) = self.staged.as_ref().and_then(|s| s.rows.get(&place)) {
            return row.clone();
        }
        match &self.held {
            Some(held) => held.row(place),
            None => element_at(self.sheet_data(), place).cloned(),
        }
    }

    /// The place of `cell` in its row, and the cell; `None` where there is none.
    pub(super) fn find(&self, cell: Cell) -> Result<Option<(usize, usize, Arc<Element>)>, SheetsError> {
        let Some(place) = self.row_place(i64::from(cell.row)) else {
            return Ok(None);
        };
        let Some(row) = self.row(place) else { return Ok(None) };
        // every cell's reference read, as a row with one that is none is refused
        let mut found = None;
        for each in columns(&row) {
            let (column, at, node) = each?;
            if found.is_none() && column == cell.column {
                found = Some((place, at, Arc::clone(node)));
            }
        }
        Ok(found)
    }

    /// The cell `cell`'s value, its shared strings looked up in `strings`.
    ///
    /// # Errors
    /// As [`read_cell`].
    pub(crate) fn value(&self, cell: Cell, strings: Option<&Strings>) -> Result<Option<Value>, SheetsError> {
        match self.find(cell)? {
            None => Ok(None),
            Some((_, _, node)) => read_cell(&node, &self.part, &|index| shared(strings, index)),
        }
    }

    /// Write `value` into `cell` (ooxml-edit's `Worksheet.set_value`): a new cell takes the
    /// style of `style_from` where that cell has one; a cell already holding the value is
    /// left as it is.
    ///
    /// # Errors
    /// [`SheetsError::Unsupported`] for a cell holding a formula; a cell or row reference
    /// that cannot be read.
    pub(crate) fn set_value(
        &mut self,
        cell: Cell,
        value: &Write,
        style_from: Option<Cell>,
        strings: &mut Option<Strings>,
    ) -> Result<(), SheetsError> {
        self.not_plain();
        let (place, at, node) = match self.find(cell)? {
            Some((place, at, node)) => {
                if child(&node, "f").is_some() {
                    return Err(SheetsError::Unsupported(format!(
                        "{}: a cell holding a formula",
                        cell.reference()?
                    )));
                }
                if self.holds_value(&node, &CellWrite::from(value), strings.as_ref(), false)? {
                    return Ok(());
                }
                (place, at, node)
            }
            None => {
                if matches!(value, Write::Blank) {
                    return Ok(());
                }
                let style = match style_from {
                    Some(from) => self
                        .find(from)?
                        .and_then(|(_, _, n)| n.attribute(None, "s").map(str::to_owned)),
                    None => None,
                };
                let reference = cell.reference()?;
                let mut attributes = vec![("r", reference.as_str())];
                if let Some(style) = style.as_deref() {
                    attributes.push(("s", style));
                }
                self.create(cell, &attributes)?
            }
        };
        let mut written = without_values(&node);
        written = match value {
            Write::Blank => without_attr(&written, "t"),
            Write::Text(text) => match strings.as_mut() {
                Some(table) => {
                    let index = table.add(text).to_string();
                    let raw = element(&written, "v", &[], vec![Node::Text(Atom::from(index.as_str()))]);
                    append_child(&with_attr(&written, "t", "s"), raw)
                }
                None => {
                    let inline = element(
                        &written,
                        "is",
                        &[],
                        vec![Node::Element(Arc::new(text_element(&written, text)))],
                    );
                    append_child(&with_attr(&written, "t", "inlineStr"), inline)
                }
            },
            Write::Number(number) => {
                let raw = element(
                    &written,
                    "v",
                    &[],
                    vec![Node::Text(Atom::from(ooxml_base::pyfmt::number_text(*number)))],
                );
                append_child(&without_attr(&written, "t"), raw)
            }
        };
        let emptied =
            matches!(value, Write::Blank) && written.attribute(None, "s").is_none() && written.children().is_empty();
        let row = self
            .row(place)
            .ok_or_else(|| SheetsError::NoSheetData(self.part.clone()))?;
        if emptied {
            self.take_out(place, at)?;
        } else {
            self.put_row(place, replace_child(&row, at, Node::Element(Arc::new(written))));
        }
        self.changed = true;
        Ok(())
    }

    /// Make the cell `cell` with `attributes`, its row made where there is none: the row's
    /// place, the cell's place in it, and the cell.
    fn create(&mut self, cell: Cell, attributes: &[(&str, &str)]) -> Result<(usize, usize, Arc<Element>), SheetsError> {
        let node = self.bare_cell(cell, attributes)?;
        self.place(cell, node)
    }

    /// A new cell for `cell` with `attributes` and nothing in it, named as its row names its
    /// cells (the row made where there is none), not yet put in.
    ///
    /// # Errors
    /// A row number that is not one.
    fn bare_cell(&mut self, cell: Cell, attributes: &[(&str, &str)]) -> Result<Element, SheetsError> {
        let place = match self.row_place(i64::from(cell.row)) {
            Some(place) => place,
            None => self.new_row(i64::from(cell.row))?,
        };
        let row = self
            .row(place)
            .ok_or_else(|| SheetsError::NoSheetData(self.part.clone()))?;
        Ok(element(&row, "c", attributes, Vec::new()))
    }

    /// Put the cell `node` at `cell` (`_place`): in its row, made where there is none, before
    /// the first cell after it (else before the row's `extLst`, else last), the row's spans
    /// kept true. The row's place, the cell's place in it, and the cell.
    fn place(&mut self, cell: Cell, node: Element) -> Result<(usize, usize, Arc<Element>), SheetsError> {
        let place = match self.row_place(i64::from(cell.row)) {
            Some(place) => place,
            None => self.new_row(i64::from(cell.row))?,
        };
        let row = self
            .row(place)
            .ok_or_else(|| SheetsError::NoSheetData(self.part.clone()))?;
        let node = Arc::new(node);
        let mut after = None;
        for each in columns(&row) {
            let (column, at, _) = each?;
            if after.is_none() && column > cell.column {
                after = Some(at);
            }
        }
        let at = after
            .or_else(|| places(&row, "extLst").next().map(|(i, _)| i))
            .unwrap_or(row.children().len());
        let row = insert_child(&row, at, Node::Element(Arc::clone(&node)));
        self.put_row(place, spans(&row)?);
        Ok((place, at, node))
    }

    /// A new row `number`, before the first row numbered after it (where the rows ascend; in
    /// document order otherwise), else after the last row: its place. A staged sheet keeps it
    /// by number until [`SheetEdit::flush`], which puts it there.
    fn new_row(&mut self, number: i64) -> Result<usize, SheetsError> {
        let data = Arc::clone(self.sheet_data());
        let row = element(&data, "row", &[("r", &number.to_string())], Vec::new());
        if let Some(staged) = self.staged.as_mut() {
            // before the first row numbered after it: a row of sheetData's gap, a new row's
            let old = self.rows.numbered_from(number).find(|(n, _)| !staged.gone.contains(n));
            let new = staged.new.range(number..).next().map(|(n, (_, gap))| (*n, *gap));
            let gap = match (old, new) {
                (Some((o, place)), Some((n, gap))) => {
                    if o < n {
                        place
                    } else {
                        gap
                    }
                }
                (Some((_, place)), None) => place,
                (None, Some((_, gap))) => gap,
                (None, None) => END,
            };
            let place = staged.next;
            staged.next += 1;
            staged.new.insert(number, (place, gap));
            staged.rows.insert(place, Some(Arc::new(row)));
            return Ok(place);
        }
        let before = if self.ascending() {
            self.rows.iter().find(|(n, _)| *n >= number)
        } else {
            self.rows.iter().find(|(n, _)| *n > number)
        };
        let at = match (before, self.rows.last()) {
            (Some((_, place)), _) => place,
            // after the last row and the text that follows it (lxml's `addnext` keeps a tail)
            (None, Some((_, last))) => {
                let nodes = data.children();
                (last + 1..nodes.len())
                    .find(|&i| !matches!(nodes.get(i), Some(Node::Text(_))))
                    .unwrap_or(nodes.len())
            }
            (None, None) => data.children().len(),
        };
        self.set_data(insert_child(&data, at, Node::Element(Arc::new(row))));
        self.index()?;
        Ok(at)
    }

    /// The row at `place` replaced by `row`.
    fn put_row(&mut self, place: usize, row: Element) {
        if let Some(staged) = self.staged.as_mut() {
            staged.rows.insert(place, Some(Arc::new(row)));
            return;
        }
        let data = replace_child(self.sheet_data(), place, Node::Element(Arc::new(row)));
        self.set_data(data);
    }

    /// The row at `place` taken out (the text around it kept).
    ///
    /// # Errors
    /// A row number that is not one.
    fn remove_row(&mut self, place: usize) -> Result<(), SheetsError> {
        let Some(staged) = self.staged.as_mut() else {
            self.set_data(remove_child(self.sheet_data(), place));
            return self.index();
        };
        staged.rows.insert(place, None);
        if place >= staged.base {
            staged.new.retain(|_, (at, _)| *at != place);
        } else if let Some(number) = self.rows.number_at(place) {
            // a staged sheet's rows ascend: the number is this row's alone
            staged.gone.insert(number);
        }
        Ok(())
    }

    fn set_data(&mut self, data: Element) {
        self.root = Arc::new(replace_child(&self.root, self.data, Node::Element(Arc::new(data))));
    }

    /// The `dimension` measured again over every cell (`A1` for a sheet without any), where
    /// the sheet states one (`_update_dimension` after a write).
    ///
    /// # Errors
    /// A cell reference that cannot be read.
    pub(crate) fn measure(&mut self) -> Result<(), SheetsError> {
        self.flush()?;
        let Some((at, dimension)) = places(&self.root, "dimension").next() else {
            return Ok(());
        };
        let dimension = Arc::clone(dimension);
        let bounds = match self.plain.bounds() {
            Some(bounds) => bounds,
            None => {
                let bounds = self.scan_bounds()?;
                self.plain.measured(bounds);
                bounds
            }
        };
        let wanted = match bounds {
            None => "A1".to_owned(),
            Some((r0, c0, r1, c1)) => Area {
                first: Cell { row: r0, column: c0 },
                last: Cell { row: r1, column: c1 },
            }
            .reference()?,
        };
        if dimension.attribute(None, "ref") != Some(wanted.as_str()) {
            let changed = with_attr(&dimension, "ref", &wanted);
            self.root = Arc::new(replace_child(&self.root, at, Node::Element(Arc::new(changed))));
        }
        Ok(())
    }

    /// The area every cell takes: each row's number, and the columns of its cells.
    ///
    /// # Errors
    /// A cell reference that cannot be read.
    fn scan_bounds(&self) -> Result<Bounds, SheetsError> {
        if let Some(bounds) = self.held_bounds() {
            return Ok(bounds);
        }
        let mut bounds: Bounds = None;
        for (number, place) in self.rows.iter() {
            let Some(row) = self.row(place) else { continue };
            let found = cells(&row)?;
            let (Some(first), Some(last)) = (found.iter().map(|c| c.0).min(), found.iter().map(|c| c.0).max()) else {
                continue;
            };
            let number = u32::try_from(number).unwrap_or(0);
            bounds = Some(match bounds {
                None => (number, first, number, last),
                Some((r0, c0, r1, c1)) => (r0.min(number), c0.min(first), r1.max(number), c1.max(last)),
            });
        }
        Ok(bounds)
    }
}

/// A shared string's text from `strings`.
pub(super) fn shared(strings: Option<&Strings>, index: i64) -> Result<String, SheetsError> {
    strings
        .and_then(|s| s.text(index))
        .map(str::to_owned)
        .ok_or(SheetsError::NoSharedString(index))
}

/// A row's cells: each one's column, place in the row, and the cell (a cell without `r` is
/// the one after the cell before it).
fn cells(row: &Element) -> Result<Vec<(u32, usize, Arc<Element>)>, SheetsError> {
    columns(row)
        .map(|c| c.map(|(column, at, node)| (column, at, Arc::clone(node))))
        .collect()
}

/// A row's cells as [`cells`] gives them, one at a time, none copied.
fn columns(row: &Element) -> impl Iterator<Item = Result<(u32, usize, &Arc<Element>), SheetsError>> {
    let mut column = 0u32;
    places(row, "c").map(move |(at, node)| {
        column = match node.attribute(None, "r").filter(|r| !r.is_empty()) {
            None => column.saturating_add(1),
            Some(given) => Cell::parse(given)?.column,
        };
        Ok((column, at, node))
    })
}

/// `node` without its value (`v`) and inline string (`is`).
fn without_values(node: &Element) -> Element {
    let kept: Vec<Node> = node
        .children()
        .iter()
        .filter(|n| !n.as_element().is_some_and(|e| is(e, "v") || is(e, "is")))
        .cloned()
        .collect();
    node.with_children(ooxml_xml::Children::from_vec(kept))
}

/// `row` with its optional `spans` (first and last used column) true (`_update_spans`).
fn spans(row: &Element) -> Result<Element, SheetsError> {
    if row.attribute(None, "spans").is_none() {
        return Ok(row.clone());
    }
    let columns: Vec<u32> = columns(row).map(|c| c.map(|c| c.0)).collect::<Result<_, _>>()?;
    let (Some(low), Some(high)) = (columns.iter().min(), columns.iter().max()) else {
        return Ok(row.clone());
    };
    Ok(with_attr(row, "spans", &format!("{low}:{high}")))
}

#[cfg(test)]
mod tests;
