//! Owns: the text of a table's cells written one after another in one edit ([`TableText`]):
//! the table found, stamped and opened once, each cell read and written in it, and closed into
//! its part when the edit is done with it ([`TableText::finish`]); the values written by
//! reference kept on the table's frame, its facts record followed cell by cell and stored
//! once; and the cells' labels, read once and following the writes ([`TableText::labelled`]).
//!
//! Nothing outlives the edit: a table left without [`TableText::finish`] (a refusal) has
//! written nothing of what it holds.
//!
//! Must not: say where a cell is or refuse one (the tools do), or lay text out.

use super::cells::table_of;
use super::facts::{body_text, facts_at, Spot};
use super::{cell_symbol_written, cell_written, text_address, told, Found, Made};
use crate::edit::Working;
use crate::labels::Labels;
use ooxml_drawingml::text_edit::{NewText, Told};
use ooxml_drawingml::text_format::SymbolFace;
use ooxml_slides::provenance::tags::FACTS_TAG;
use ooxml_slides::provenance::{Cell, FactsFollowed};
use ooxml_slides::reshape::{element_at, node_path, replaced_at};
use ooxml_slides::table as model;
use ooxml_tools::written::Written;
use ooxml_tools::ToolError;
use ooxml_xml::owned::Owned;
use ooxml_xml::{Element, Tree};
use std::sync::Arc;

/// A table whose cells' text an edit writes.
pub(crate) struct TableText<'f> {
    found: &'f Found,
    /// The table opened, until something else has to read or write its part.
    open: Option<Open>,
    /// Whether the edit stamped the table (its first write does).
    stamped: bool,
    facts: Facts,
    /// What is told of the texts written, by cell.
    told: Vec<(String, Told)>,
    /// The labels of the rows and of the columns, once one was asked for.
    rows: Option<Labels>,
    columns: Option<Labels>,
}

/// The table's facts record while its cells are written.
#[derive(Default)]
struct Facts {
    /// The record followed; `None` until a write reads it.
    followed: Option<FactsFollowed>,
    /// Whether the edit stored a record on the table, so that a later one only replaces it.
    stored: bool,
    /// Whether the record followed is not stored yet.
    behind: bool,
}

/// The table opened in its part.
struct Open {
    tree: Tree,
    /// Where its frame is in the part.
    nodes: Vec<usize>,
    frame: Owned,
    /// Where its rows are in it.
    rows: Vec<usize>,
    changed: bool,
}

/// The table in an opened frame.
fn table_in(frame: &mut Owned) -> Option<&mut Owned> {
    frame.child("graphic")?.child("graphicData")?.child("tbl")
}

impl Open {
    /// The table `found`, as the edit has left it; `None` where its part has no such shape or
    /// the shape holds no table.
    fn of(working: &mut Working, found: &Found) -> Result<Option<Open>, ToolError> {
        working.reads_shape(&found.part, &found.local);
        let tree = working.tree(&found.part)?;
        let index = working.index(&tree);
        let root = tree.root();
        let nodes = index.find(&found.local).and_then(|s| node_path(root, &s.path));
        let Some((nodes, frame)) = nodes.and_then(|n| element_at(root, &n).map(|f| (n.clone(), f))) else {
            return Ok(None);
        };
        if table_of(frame).is_none() {
            return Ok(None);
        }
        let mut frame = Owned::open(frame);
        let rows = table_in(&mut frame).map(|t| t.places("tr")).unwrap_or_default();
        Ok(Some(Open {
            tree,
            nodes,
            frame,
            rows,
            changed: false,
        }))
    }

    /// The cell `(row, column)`, opened.
    fn cell(&mut self, (row, column): Cell) -> Option<&mut Owned> {
        let row = table_in(&mut self.frame)?.at(*self.rows.get(row)?)?;
        let place = *row.places("tc").get(column)?;
        row.at(place)
    }

    /// The cell's text; `None` where there is no such cell.
    fn text(&mut self, cell: Cell) -> Option<String> {
        self.cell(cell).map(|tc| body_text(tc.read_child("txBody").as_deref()))
    }
}

impl<'f> TableText<'f> {
    /// The table `found`.
    pub(crate) fn of(found: &'f Found) -> TableText<'f> {
        TableText {
            found,
            open: None,
            stamped: false,
            facts: Facts::default(),
            told: Vec::new(),
            rows: None,
            columns: None,
        }
    }

    fn opened(&mut self, working: &mut Working) -> Result<Option<&mut Open>, ToolError> {
        if self.open.is_none() {
            self.open = Open::of(working, self.found)?;
        }
        Ok(self.open.as_mut())
    }

    /// The table closed into its part, what was written in it with it.
    fn close(&mut self, working: &mut Working) {
        let Some(open) = self.open.take().filter(|o| o.changed) else {
            return;
        };
        if let Some(root) = replaced_at(open.tree.root(), &open.nodes, open.frame.close()) {
            working.put(&self.found.part, open.tree.with_root(Arc::new(root)));
        }
    }

    /// The text of `cell` as the edit has left it; `None` where there is no such cell.
    ///
    /// # Errors
    /// As [`Working::tree`].
    pub(crate) fn text(&mut self, working: &mut Working, cell: Cell) -> Result<Option<String>, ToolError> {
        Ok(self.opened(working)?.and_then(|open| open.text(cell)))
    }

    /// `cell` written by `change`, which says whether it changed it: the table's id stamped on
    /// its first mutation, the labels read from the cell following.
    fn change(
        &mut self,
        working: &mut Working,
        cell: Cell,
        change: impl FnOnce(&mut Owned) -> bool,
    ) -> Result<(), ToolError> {
        if !self.stamped {
            self.close(working);
            // (the relationships the part refers to watched too: once, as a cell's text written
            // refers to none that is new)
            working.mutating(&self.found.part, &self.found.local)?;
            self.stamped = true;
        }
        let Some(open) = self.opened(working)? else {
            return Ok(());
        };
        if !open.cell(cell).is_some_and(change) {
            return Ok(());
        }
        open.changed = true;
        if self.rows.is_none() && self.columns.is_none() {
            return Ok(());
        }
        let text = self.text(working, cell)?.unwrap_or_default();
        for labels in [&mut self.rows, &mut self.columns].into_iter().flatten() {
            labels.written(cell, &text);
        }
        Ok(())
    }

    /// `cell`'s text rewritten as `new` says ([`super::rewrite`]), a cell with no text body given one.
    ///
    /// # Errors
    /// As [`Working::tree`].
    pub(crate) fn rewrite(&mut self, working: &mut Working, cell: Cell, new: &NewText<'_>) -> Result<Made, ToolError> {
        let mut made = Made::default();
        self.change(working, cell, |tc| cell_written(tc, new, &mut made))?;
        Ok(made)
    }

    /// `cell` written as the plain `text`, what is told of it kept ([`Self::said`]).
    ///
    /// # Errors
    /// As [`Working::tree`].
    pub(crate) fn write(&mut self, working: &mut Working, cell: Cell, text: &str) -> Result<(), ToolError> {
        let made = self.rewrite(working, cell, &NewText::Plain(text))?;
        let address = text_address(self.found, Some(cell));
        self.told.extend(made.told.into_iter().map(|t| (address.clone(), t)));
        Ok(())
    }

    /// What a reply says of the texts written ([`told::said`]).
    pub(crate) fn said(&self) -> Vec<String> {
        told::said(&self.told)
    }

    /// `cell`'s first character, `ch`, made a run of its own in symbol face `face`
    /// ([`cell_symbol_written`]).
    ///
    /// # Errors
    /// As [`Working::tree`].
    pub(crate) fn write_symbol(
        &mut self,
        working: &mut Working,
        cell: Cell,
        ch: char,
        face: &SymbolFace,
    ) -> Result<(), ToolError> {
        self.change(working, cell, |tc| cell_symbol_written(tc, ch, face))
    }

    /// The text of `cell` was written (`before`, the text it had; `None`: no such cell): the
    /// facts `placed` (each with its offset in the cell's text) kept beside what the write
    /// left of the cell's old ones, as [`Spot::written`] keeps one cell's.
    ///
    /// A record the edit is the first to store, or drops, is stored at once, where it is
    /// written among the edit's other parts; one that only replaces it, by [`Self::finish`].
    ///
    /// # Errors
    /// As [`Spot::written`].
    pub(crate) fn wrote(
        &mut self,
        working: &mut Working,
        cell: Cell,
        before: Option<&str>,
        placed: &[(usize, &Written)],
    ) -> Result<(), ToolError> {
        let (Some(before), Some(after)) = (before, self.text(working, cell)?) else {
            return Ok(());
        };
        let followed = match &mut self.facts.followed {
            Some(followed) => followed,
            unread => {
                let kept = Spot::of(self.found, None).record(working, FACTS_TAG)?;
                unread.insert(FactsFollowed::of(kept.as_ref()))
            }
        };
        if !followed.written(Some(cell), before, &after, &facts_at(&after, placed)) {
            return Ok(());
        }
        let dropped = followed.is_empty();
        self.facts.behind = true;
        if self.facts.stored && !dropped {
            return Ok(());
        }
        self.store_facts(working)?;
        // (read again by the next write, which depends on the tags part it is in now)
        self.facts.followed = None;
        self.facts.stored = !dropped;
        Ok(())
    }

    /// The record followed stored, where it is not yet.
    fn store_facts(&mut self, working: &mut Working) -> Result<(), ToolError> {
        self.close(working);
        if let Some(followed) = self.facts.followed.as_ref().filter(|_| self.facts.behind) {
            Spot::of(self.found, None).store(working, FACTS_TAG, followed.record().as_ref())?;
        }
        self.facts.behind = false;
        Ok(())
    }

    /// The labels of the rows (`by_row`: the text of column 0) or of the columns (row 0's), as
    /// the edit has left them.
    ///
    /// # Errors
    /// As [`Working::tree`].
    pub(crate) fn labelled(&mut self, working: &mut Working, by_row: bool) -> Result<&Labels, ToolError> {
        let held = if by_row { &self.rows } else { &self.columns };
        let read = match held {
            Some(_) => None,
            None => {
                let open = self.opened(working)?;
                let table = open.and_then(|o| o.frame.child("graphic")?.child("graphicData")?.read_child("tbl"));
                Some(table.as_deref().map(|t| labels_of(t, by_row)).unwrap_or_default())
            }
        };
        let held = if by_row { &mut self.rows } else { &mut self.columns };
        Ok(match read {
            Some(read) => held.insert(read),
            None => held.get_or_insert_default(),
        })
    }

    /// What was written in the table put in its part, and its facts stored: the table is the
    /// edit's again.
    ///
    /// # Errors
    /// As [`Spot::store`].
    pub(crate) fn finish(mut self, working: &mut Working) -> Result<(), ToolError> {
        self.store_facts(working)
    }
}

/// `table`'s row or column labels.
fn labels_of(table: &Element, by_row: bool) -> Labels {
    #[cfg(test)]
    crate::edit::work::did(|w| w.label_readings += 1);
    let cells = if by_row {
        model::row_label_cells(table, 0)
    } else {
        model::column_label_cells(table, 0)
    };
    let texts = model::cell_texts(table, &cells);
    Labels::new(cells, texts)
}

#[cfg(test)]
mod tests;
