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
use crate::store::rows::{columns, mark, SheetRows, TreeReason, TEXT};
use crate::SheetsError;
use ooxml_opc::{Piece, Pieces};
use ooxml_xml::{Element, Limits, Tree};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

/// What a held sheet keeps besides its root: the skeleton tree (for the part's prolog), the
/// rows' pieces, and what a row is parsed in.
#[derive(Debug)]
pub(super) struct Held {
    skeleton: Tree,
    children: Pieces,
    /// The start tag of an element declaring every namespace in scope in `sheetData`.
    scope: String,
    limits: Limits,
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
        let piece = self.children.get(place).filter(|p| p.key() != TEXT)?;
        let mut xml = Vec::with_capacity(self.scope.len() + piece.bytes().len() + 4);
        xml.extend_from_slice(self.scope.as_bytes());
        xml.extend_from_slice(piece.bytes());
        xml.extend_from_slice(b"</w>");
        let tree = ooxml_xml::parse(&xml, &self.limits).ok()?;
        let row = tree.root().child_elements().next().map(Arc::clone);
        row
    }
}

/// The rows of `children`, by number and place.
fn rows_of(children: &Pieces) -> Rows {
    Rows::from_vec(
        children
            .iter()
            .enumerate()
            .filter(|(_, p)| p.key() != TEXT)
            .map(|(place, p)| (p.key(), place))
            .collect(),
    )
}

impl SheetEdit {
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
        let index = rows_of(&rows.children);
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
        self.rows = rows_of(&held.children);
        let base = held.children.count();
        self.staged = Some(Staged {
            base,
            next: base,
            ..Staged::default()
        });
        Ok(())
    }

    /// The area the cells of a held sheet take, from its rows' marks (after a flush).
    pub(super) fn held_bounds(&self) -> Option<Bounds> {
        let held = self.held.as_ref()?;
        let mut bounds: Bounds = None;
        for piece in held.children.iter() {
            let Some((first, last)) = columns(piece.mark()) else {
                continue;
            };
            let row = u32::try_from(piece.key()).unwrap_or(0);
            bounds = Some(match bounds {
                None => (row, first, row, last),
                Some((r0, c0, r1, c1)) => (r0.min(row), c0.min(first), r1.max(row), c1.max(last)),
            });
        }
        Some(bounds)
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
/// marked with its cells' columns.
fn piece(row: &Element, number: i64) -> Result<Piece, SheetsError> {
    let found = cells(row)?;
    let span = found.iter().map(|c| c.0).min().zip(found.iter().map(|c| c.0).max());
    Ok(Piece::whole(row.write(), number, mark(span)))
}

/// The whole tree of a held sheet whose root is `root`, `sheetData` at `data`.
fn whole(held: &Held, root: &Arc<Element>, data: usize, part: &str) -> Result<Tree, SheetsError> {
    let tree = held.skeleton.with_root(Arc::clone(root));
    let Some((mut bytes, tail)) = tree.write_around(data) else {
        return Ok(tree);
    };
    for piece in held.children.iter() {
        bytes.extend_from_slice(piece.bytes());
    }
    bytes.extend_from_slice(&tail);
    ooxml_xml::parse(&bytes, &held.limits).map_err(|error| {
        SheetsError::Package(ooxml_opc::OpcError::Xml {
            part: part.to_owned(),
            error,
        })
    })
}
