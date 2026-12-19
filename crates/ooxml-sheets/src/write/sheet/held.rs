//! Owns: a [`SheetEdit`] on a sheet held as its rows' bytes ([`SheetRows`], efficiency step
//! E3): its root is the part's skeleton (every child but `sheetData`'s rows), a row is parsed
//! from its bytes when it is read, the rows written are staged as in any staged sheet, and
//! [`SheetEdit::flush`] splices them into the pieces rather than into a tree. What it saves is
//! byte for byte what the whole tree written saves: the rows not written are kept as they are,
//! and they were checked to be in the write contract's form when the sheet was scanned.
//!
//! An operation that reads every row as a tree (a shared formula's members, an area's cells,
//! the unlocked cells, the whole root) parses the whole sheet once, for a reason it names
//! ([`TreeReason`]), and the sheet is a tree from then on.
//!
//! Must not: parse a row it is not asked for, or the whole sheet without a named reason.

use super::rows::Rows;
use super::{cells, Bounds, SheetEdit, Staged, END};
use crate::store::rows::{SheetRows, TreeReason, TEXT};
use crate::SheetsError;
use ooxml_opc::{Piece, Pieces};
use ooxml_xml::{Element, Limits, Tree};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::{Arc, Mutex};

/// What a held sheet keeps besides its root: the skeleton tree (for the part's prolog), the
/// rows' pieces, and what a row is parsed in.
#[derive(Debug)]
pub(super) struct Held {
    skeleton: Tree,
    children: Pieces,
    /// The start tag of an element declaring every namespace in scope in `sheetData`.
    scope: String,
    limits: Limits,
    /// The rows parsed since the last flush, by place: a row read again (a cell's value,
    /// then its style, then the write) is parsed once.
    parsed: Mutex<HashMap<usize, Arc<Element>>>,
    /// A row's bytes that could not be read from the part's entry: the edit's error at its
    /// flush (never a row taken for absent).
    failed: Mutex<Option<ooxml_opc::OpcError>>,
}

/// A finished sheet, as its package takes it.
pub(crate) enum Finished {
    /// Its rows' pieces.
    Pieces(Pieces),
    /// A whole tree.
    Tree(Tree),
    /// Its root, the part's prolog as the package holds it.
    Root(Arc<Element>),
}

impl Held {
    /// The row at `place`, parsed from its bytes.
    pub(super) fn row(&self, place: usize) -> Option<Arc<Element>> {
        let mut parsed = self.parsed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(row) = parsed.get(&place) {
            return Some(Arc::clone(row));
        }
        let row = self.parse_row(place)?;
        parsed.insert(place, Arc::clone(&row));
        Some(row)
    }

    fn parse_row(&self, place: usize) -> Option<Arc<Element>> {
        let piece = self.children.get(place).filter(|p| p.key() != TEXT)?;
        match piece.bytes() {
            Ok(bytes) => self.parse_bytes(&bytes),
            Err(error) => {
                self.fail(error);
                None
            }
        }
    }

    fn parse_bytes(&self, bytes: &[u8]) -> Option<Arc<Element>> {
        let mut xml = Vec::with_capacity(self.scope.len() + bytes.len() + 4);
        xml.extend_from_slice(self.scope.as_bytes());
        xml.extend_from_slice(bytes);
        xml.extend_from_slice(b"</w>");
        let tree = ooxml_xml::parse(&xml, &self.limits).ok()?;
        let row = tree.root().child_elements().next().map(Arc::clone);
        row
    }

    fn fail(&self, error: ooxml_opc::OpcError) {
        self.failed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_or_insert(error);
    }

    /// The rows at `places` parsed ahead of their reads: those read from the part's entry
    /// read together, in the order of the part, each stretch of it inflated once (a write's
    /// rows near each other cost one stretch, not one each).
    pub(super) fn read_ahead(&self, places: &[usize]) {
        let mut parsed = self.parsed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut wanted: Vec<(usize, &Arc<ooxml_zip::EntryMarks>, Range<u64>)> = places
            .iter()
            .filter(|place| !parsed.contains_key(place))
            .filter_map(|&place| {
                let piece = self.children.get(place).filter(|p| p.key() != TEXT)?;
                let (marks, range) = piece.marked_range()?;
                Some((place, marks, range))
            })
            .collect();
        wanted.sort_by_key(|(_, _, range)| range.start);
        wanted.dedup_by_key(|(place, _, _)| *place);
        let mut reader: Option<(&Arc<ooxml_zip::EntryMarks>, ooxml_zip::RangeReader)> = None;
        let mut bytes = Vec::new();
        for (place, marks, range) in wanted {
            if !reader.as_ref().is_some_and(|(m, _)| Arc::ptr_eq(m, marks)) {
                reader = Some((marks, marks.ranges()));
            }
            let Some((_, ranges)) = reader.as_mut() else { continue };
            bytes.clear();
            if let Err(error) = ranges.read_into(range, &mut bytes) {
                self.fail(error.into());
                return;
            }
            if let Some(row) = self.parse_bytes(&bytes) {
                parsed.insert(place, row);
            }
        }
    }
}

impl SheetEdit {
    /// The rows numbered `rows` read ahead ([`Held::read_ahead`]), where the sheet is held as
    /// its rows.
    pub(crate) fn read_ahead(&self, rows: &[u32]) {
        if let Some(held) = &self.held {
            let places: Vec<usize> = rows.iter().filter_map(|&r| self.row_place(i64::from(r))).collect();
            held.read_ahead(&places);
        }
    }

    /// The sheet `part` held as `rows`, parsed within `limits`.
    pub(crate) fn held(part: String, rows: SheetRows, limits: Limits) -> SheetEdit {
        let root = Arc::clone(rows.skeleton.root());
        let data = super::element_at(&root, rows.data).cloned();
        let mut scope: BTreeMap<Option<String>, String> = BTreeMap::new();
        for element in std::iter::once(&root).chain(data.as_ref()) {
            for ns in element.namespaces() {
                scope.insert(ns.prefix.as_ref().map(ToString::to_string), ns.uri.to_string());
            }
        }
        let mut start = String::from("<w");
        for (prefix, uri) in &scope {
            start.push_str(" xmlns");
            if let Some(prefix) = prefix {
                start.push(':');
                start.push_str(prefix);
            }
            start.push_str("=\"");
            start.push_str(&ooxml_xml::escape::lxml_attribute(uri));
            start.push('"');
        }
        start.push('>');
        let base = rows.children.count();
        // the pieces are the index: carried with the version, not listed again
        let index = Rows::held(rows.children.clone());
        let empty = index.len() == 0;
        SheetEdit {
            part,
            root,
            data: rows.data,
            rows: index,
            staged: Some(Staged {
                base,
                next: base,
                ..Staged::default()
            }),
            changed: false,
            formulas_changed: false,
            string_cells: 0,
            plain: super::PlainLog::numbered(empty),
            held: Some(Held {
                skeleton: rows.skeleton,
                children: rows.children,
                scope: start,
                limits,
                parsed: Mutex::default(),
                failed: Mutex::default(),
            }),
            tree: None,
            tree_reason: None,
        }
    }

    /// [`SheetEdit::flush`] of a held sheet: the staged rows spliced into its pieces, each
    /// written row written as the tree writer writes it, the new rows in the gaps they were
    /// made in, in their numbers' order (as [`SheetEdit::merge`] puts them in a tree).
    ///
    /// # Errors
    /// A written row whose cells' references cannot be read.
    pub(super) fn flush_held(&mut self) -> Result<(), SheetsError> {
        let (Some(held), Some(staged)) = (self.held.as_mut(), self.staged.as_mut()) else {
            return Ok(());
        };
        let failed = held.failed.get_mut().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(error) = failed.take() {
            return Err(SheetsError::Package(error));
        }
        if staged.is_empty() {
            return Ok(());
        }
        let staged = std::mem::take(staged);
        let mut gaps: BTreeMap<usize, Vec<Piece>> = BTreeMap::new();
        for (number, (place, gap)) in &staged.new {
            if let Some(Some(row)) = staged.rows.get(place) {
                gaps.entry(*gap).or_default().push(piece(row, *number)?);
            }
        }
        let mut replaced: BTreeMap<usize, Option<Piece>> = BTreeMap::new();
        for (place, row) in staged.rows.iter().filter(|(place, _)| **place < staged.base) {
            let written = match row {
                Some(row) => Some(piece(row, self.rows.number_at(*place).unwrap_or(0))?),
                None => None,
            };
            replaced.insert(*place, written);
        }
        let mut places: Vec<usize> = gaps.keys().chain(replaced.keys()).copied().collect();
        places.sort_unstable();
        places.dedup();
        let mut splices: Vec<(Range<usize>, Vec<Piece>)> = Vec::with_capacity(places.len());
        for place in places {
            let at = if place == END { staged.base } else { place };
            let mut put = gaps.remove(&place).unwrap_or_default();
            let end = match replaced.remove(&place) {
                Some(row) => {
                    put.extend(row);
                    at + 1
                }
                None => at,
            };
            splices.push((at..end, put));
        }
        held.children = held.children.spliced(Vec::new(), splices, Vec::new());
        // the places moved
        held.parsed
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.rows = Rows::held(held.children.clone());
        let base = held.children.count();
        self.staged = Some(Staged {
            base,
            next: base,
            ..Staged::default()
        });
        Ok(())
    }

    /// The area the cells of a held sheet take, from its pieces' extent (after a flush): what
    /// each chunk's rows come to, kept as the chunk was made, no row read.
    pub(super) fn held_bounds(&self) -> Option<Bounds> {
        let held = self.held.as_ref()?;
        Some(held.children.extent().map(|extent| {
            let (r0, r1) = extent.keys;
            let row = |r: i64| u32::try_from(r).unwrap_or(0);
            (row(r0), extent.span.0, row(r1), extent.span.1)
        }))
    }

    /// The sheet's whole tree from here on, parsed once from its pieces, for `reason`.
    ///
    /// # Errors
    /// The part's XML error, or a row number that is not one.
    pub(crate) fn materialize(&mut self, reason: TreeReason) -> Result<(), SheetsError> {
        if self.held.is_none() {
            return Ok(());
        }
        self.flush_held()?;
        let Some(held) = self.held.take() else { return Ok(()) };
        let tree = whole(&held, &self.root, self.data, &self.part)?;
        self.root = Arc::clone(tree.root());
        self.tree = Some(tree);
        self.tree_reason = Some(reason);
        self.index()?;
        let base = self.sheet_data().children().len();
        self.staged = self.stageable().then(|| Staged {
            base,
            next: base,
            ..Staged::default()
        });
        Ok(())
    }

    /// The sheet finished (flushed and measured before), as its package takes it.
    ///
    /// # Errors
    /// As [`SheetEdit::flush`].
    pub(crate) fn finished(&mut self) -> Result<Finished, SheetsError> {
        self.flush()?;
        if let Some(held) = &self.held {
            let tree = held.skeleton.with_root(Arc::clone(&self.root));
            if held.children.count() == 0 {
                return Ok(Finished::Tree(tree));
            }
            let (head, tail) = tree
                .write_around(self.data)
                .ok_or_else(|| SheetsError::NoSheetData(self.part.clone()))?;
            return Ok(Finished::Pieces(held.children.spliced(head, Vec::new(), tail)));
        }
        Ok(match &self.tree {
            Some(tree) => Finished::Tree(tree.with_root(Arc::clone(&self.root))),
            None => Finished::Root(Arc::clone(&self.root)),
        })
    }
}

/// A written row as a piece: its bytes as the tree writer writes them, keyed by `number`,
/// spanning its cells' columns.
fn piece(row: &Element, number: i64) -> Result<Piece, SheetsError> {
    let found = cells(row)?;
    let span = found.iter().map(|c| c.0).min().zip(found.iter().map(|c| c.0).max());
    Ok(Piece::whole(row.write(), number, span))
}

/// The whole tree of a held sheet whose root is `root`, `sheetData` at `data`.
fn whole(held: &Held, root: &Arc<Element>, data: usize, part: &str) -> Result<Tree, SheetsError> {
    let tree = held.skeleton.with_root(Arc::clone(root));
    let Some((mut bytes, tail)) = tree.write_around(data) else {
        return Ok(tree);
    };
    held.children.append_pieces(&mut bytes)?;
    bytes.extend_from_slice(&tail);
    ooxml_xml::parse(&bytes, &held.limits).map_err(|error| {
        SheetsError::Package(ooxml_opc::OpcError::Xml {
            part: part.to_owned(),
            error,
        })
    })
}
