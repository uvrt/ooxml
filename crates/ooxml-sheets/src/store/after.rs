//! Owns: a sheet's store made from the one of the version before ([`SheetStore::after`]): the
//! rows that are the same by identity (the part's pieces say which: [`Pieces::since`]; of a part
//! held as a tree, its rows' elements) keep their decoded cells, a block none of whose rows
//! changed shared whole, and only the rows written are read, with what the part holds around its
//! rows, by the same scan that reads any part. What it holds is what a store that read the whole
//! part to its end holds, but for where its blocks begin.
//!
//! A row's cells are its own bytes', read in the names in scope around it, and its number is its
//! own `r` (every row has one, or the part is read whole): nothing else of the part is in them. A
//! shared string and a style are kept as the numbers written.
//!
//! Must not: guess. Where a whole read could tell otherwise there is no store (`None`), and the
//! part is read whole.

use super::index::{EditNumber, Placed};
use super::rows::data_place;
use super::{Decoded, RowBlock, RowEntry, SheetStore, MAX_BLOCK_ROWS, MIN_BLOCK_ROWS};
use crate::items::is_main;
use ooxml_base::pystr::py_int;
use ooxml_opc::{PartVersion, Piece, Pieces, Stretch};
use ooxml_xml::{Element, Limits, Node, Tree};
use std::ops::Range;
use std::sync::{Arc, PoisonError};

/// The most rows written that are read at once: past them a page read soon after would wait for
/// rows it does not ask for, and the edit itself cost more than reading the part again.
const MOST_WRITTEN: usize = 4 * MAX_BLOCK_ROWS;

/// The blocks of a store as they are put together.
#[derive(Default)]
struct Blocks {
    done: Vec<Placed>,
    rows: usize,
    /// The rows after `done`'s, copied so far.
    open: RowBlock,
}

impl Blocks {
    fn push(&mut self, block: Arc<RowBlock>) {
        let first = self.rows;
        self.rows += block.rows();
        self.done.push(Placed { first, block });
    }

    /// The rows `rows` of `block`, of the version before, put after the others: shared where
    /// they are all of it.
    fn put(&mut self, block: &Placed, rows: Range<usize>) {
        if rows == (0..block.rows()) {
            self.close();
            return self.push(Arc::clone(&block.block));
        }
        self.copy(block, rows);
    }

    fn copy(&mut self, block: &Placed, rows: Range<usize>) {
        for k in rows {
            self.open.copy_row(block, k);
            if self.open.rows() >= 2 * MAX_BLOCK_ROWS {
                self.close();
            }
        }
    }

    /// The rows copied made a block; a few of them made one with the block before, so that many
    /// small edits leave no block for each.
    fn close(&mut self) {
        let mut rows = std::mem::take(&mut self.open);
        if rows.rows() == 0 {
            return;
        }
        let few = |last: &Placed| rows.rows() < MIN_BLOCK_ROWS && last.rows() + rows.rows() <= 2 * MAX_BLOCK_ROWS;
        if self.done.last().is_some_and(few) {
            if let Some(last) = self.done.pop() {
                self.rows = last.first;
                let mut both = RowBlock::default();
                (0..last.rows()).for_each(|k| both.copy_row(&last, k));
                let few = rows.finish();
                (0..few.rows()).for_each(|k| both.copy_row(&few, k));
                rows = both;
            }
        }
        self.push(Arc::new(rows.finish()));
    }
}

/// Rows next to each other, against the version before.
enum Rows {
    /// Rows it has too, by their places in it.
    Same(Range<usize>),
    /// Rows written since.
    New(Vec<Piece>),
}

/// A sheet part as it is now: its text up to its rows and from their end on, and its rows.
struct Part {
    head: Vec<u8>,
    tail: Vec<u8>,
    rows: Vec<Rows>,
}

impl Part {
    /// `now` against what it `was`, whose rows `old` holds: by the pieces it is held as, or by
    /// the trees both are read as; `None` where neither tells.
    fn since(old: &Decoded, was: &PartVersion, now: &PartVersion) -> Option<Part> {
        if let PartVersion::Pieces(pieces) = now {
            if let Some(part) = Part::of_pieces(old, was, pieces) {
                return Some(part);
            }
        }
        Part::of_trees(old, was.known_tree()?, now.known_tree()?)
    }

    fn of_pieces(old: &Decoded, was: &PartVersion, now: &Pieces) -> Option<Part> {
        let place = |number: i64| {
            let number = u32::try_from(number).ok()?;
            let at = old.first_from(number);
            (old.row(at)?.entry.number() == number).then_some(at)
        };
        let mut rows: Vec<Rows> = Vec::new();
        for stretch in now.since(was) {
            match (stretch, rows.last_mut()) {
                (Stretch::New(pieces), _) => rows.push(Rows::New(pieces)),
                (Stretch::Same { first, last, count }, before) => {
                    let same = place(first)?..place(last)? + 1;
                    if same.len() != count {
                        return None;
                    }
                    // one with those just before it: a block is shared where all of it is the same
                    match before {
                        Some(Rows::Same(rows)) if rows.end == same.start => rows.end = same.end,
                        _ => rows.push(Rows::Same(same)),
                    }
                }
            }
        }
        Some(Part {
            rows,
            head: now.head().to_vec(),
            tail: now.tail().to_vec(),
        })
    }

    fn of_trees(old: &Decoded, was: &Tree, now: &Tree) -> Option<Part> {
        let data = data_place(now)?;
        let (head, tail) = now.write_around(data)?;
        let children = |tree: &Tree, at: usize| Some(tree.root().children().get(at)?.as_element()?.children().clone());
        let (before, after) = (children(was, data_place(was)?)?, children(now, data)?);
        let number = |row: &Element| py_int(row.attribute(None, "r")?);
        // no row the same is looked into: each is one, where the version before has as many
        let mut before = before.iter().filter_map(Node::as_element).enumerate().peekable();
        let mut rows: Vec<Rows> = Vec::new();
        for node in after.iter() {
            let Some(row) = node.as_element() else {
                node.as_text()?;
                continue;
            };
            let mut key = None;
            let same = loop {
                let Some((at, known)) = before.peek() else { break None };
                let at = *at;
                if Arc::ptr_eq(known, row) {
                    before.next();
                    break Some(at);
                }
                let (theirs, own) = (number(known)?, number(row)?);
                key = Some(own);
                if theirs > own {
                    break None;
                }
                before.next(); // written again, or taken out
                if theirs == own {
                    break None;
                }
            };
            match (same, rows.last_mut()) {
                (Some(at), Some(Rows::Same(rows))) if rows.end == at => rows.end += 1,
                (Some(at), _) => rows.push(Rows::Same(at..at + 1)),
                (None, last) => {
                    if !is_main(row, "row") {
                        return None;
                    }
                    let key = key.map_or_else(|| number(row), Some)?;
                    let piece = Piece::whole(row.write(), key, None);
                    match last {
                        Some(Rows::New(pieces)) => pieces.push(piece),
                        _ => rows.push(Rows::New(vec![piece])),
                    }
                }
            }
        }
        let count = was.root().children().get(data_place(was)?)?.as_element()?;
        (count.child_elements().count() == old.rows).then_some(Part { head, tail, rows })
    }
}

impl SheetStore {
    /// The store of the sheet once it is `now`, made from `before`, its store as it was `was`,
    /// both read within `limits`; `None` where the part is to be read whole.
    pub(crate) fn after(
        before: &Arc<SheetStore>,
        was: &PartVersion,
        now: &PartVersion,
        limits: &Limits,
    ) -> Option<SheetStore> {
        let old = before.held_whole()?;
        // each row's number is its own `r`, and past the one before
        let mut last = 0;
        let mut own = |entry: &RowEntry| {
            let before = std::mem::replace(&mut last, entry.number());
            before < last && entry.edit_number() == EditNumber::Given(i64::from(last))
        };
        if !old.blocks.iter().flat_map(|b| b.entries()).all(&mut own) {
            return None;
        }
        let part = Part::since(&old, was, now)?;
        let pieces = part.rows.iter().flat_map(|rows| match rows {
            Rows::New(pieces) => pieces.as_slice(),
            Rows::Same(_) => &[],
        });
        let written: Vec<_> = pieces.cloned().collect();
        let count = written.len();
        if count > MOST_WRITTEN || !part.rows.iter().any(|r| matches!(r, Rows::Same(_))) {
            return None;
        }
        let only = Pieces::new(part.head, written, part.tail);
        let fresh = Arc::new(SheetStore::build(&before.part, only.reader(), limits));
        let new = fresh.decoded().ok()?;
        let nodes = {
            let (was, read) = (before.state(), fresh.state());
            if read.scope != was.scope || new.rows != count {
                return None;
            }
            was.nodes + read.nodes // at most: the rows gone are in it
        };
        if nodes > limits.max_nodes {
            return None; // a whole read counts them, and refuses the part where they are too many
        }
        let (mut blocks, mut next, mut kept) = (Blocks::default(), 0, 0);
        for rows in part.rows {
            match rows {
                Rows::New(pieces) => {
                    // each numbered by its own `r`, not by the row it was read after here
                    let own = |(at, piece): (usize, &Piece)| {
                        new.row(at).is_some_and(|row| {
                            let key = piece.key();
                            i64::from(row.entry.number()) == key && row.entry.edit_number() == EditNumber::Given(key)
                        })
                    };
                    if !(next..).zip(&pieces).all(own) {
                        return None;
                    }
                    new.each(next..next + pieces.len(), &mut |block, rows| blocks.copy(block, rows))?;
                    next += pieces.len();
                }
                Rows::Same(rows) => {
                    kept += rows.len();
                    old.each(rows, &mut |block, rows| blocks.put(block, rows))?;
                }
            }
        }
        blocks.close();
        drop(new);
        Some(SheetStore {
            kept,
            ..SheetStore::around(fresh, (blocks.done, blocks.rows), nodes)?
        })
    }

    /// `read`, a store read to its end, with the rows in `blocks` (and how many) in place of its
    /// own, and `nodes` as its count.
    pub(super) fn around(
        read: Arc<SheetStore>,
        (blocks, rows): (Vec<Placed>, usize),
        nodes: usize,
    ) -> Option<SheetStore> {
        {
            let mut read = read.read.write().unwrap_or_else(PoisonError::into_inner);
            let before = read.data?;
            // what comes after the rows comes after all of them
            read.others.iter_mut().skip(before).for_each(|(at, _)| *at = rows);
            (read.blocks, read.rows, read.nodes) = (blocks, rows, nodes);
        }
        Arc::into_inner(read)
    }
}

#[cfg(test)]
#[path = "after_tests.rs"]
mod tests;
#[cfg(test)]
pub(super) use tests::told;
