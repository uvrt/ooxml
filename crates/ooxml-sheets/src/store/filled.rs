//! Owns: the cells of a sheet kept as the plain pass over its rows meets them ([`Filled`],
//! [`super::quick`]), and the sheet's store made of them ([`Filled::store`]): the one that
//! reading the part whole makes, for the cost of the pass the first edit needs anyway.
//!
//! **What it takes** of what the pass takes: a cell's `v` and `f` of text alone, its `is` of one
//! `t` of text alone, every attribute read here written without a reference. Anything else lets
//! go of the cells ([`Filled::store`] is `None`) and never of the pass: the sheet is then read
//! as any other when its cells are asked for.
//!
//! Must not: read a tag or a text the pass did not check, or decode a cell in a way of its own
//! ([`CellRead`]'s).

use super::block::{CellRead, RowBlock};
use super::index::{block_rows, row_entry, Placed};
use super::SheetStore;
use ooxml_xml::{plain_text_into, Limits, PlainTag};
use std::sync::Arc;

/// What of a cell the element being read is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Child {
    Value,
    Formula,
    /// An `is`, before its `t`.
    Inline,
    /// An `is` and its `t`.
    InlineText,
    /// Anything else, passed over.
    Other,
}

/// The rows' cells so far.
pub(super) struct Filled {
    done: Vec<Placed>,
    rows: usize,
    block: RowBlock,
    cell: CellRead,
    /// The row's number and the column of its last cell.
    number: u32,
    column: u32,
    /// Whether the row's child being read is a `c`, and what is read of it.
    in_cell: bool,
    child: Child,
}

impl Filled {
    pub(super) fn new() -> Filled {
        Filled {
            done: Vec::new(),
            rows: 0,
            block: RowBlock::default(),
            cell: CellRead::default(),
            number: 0,
            column: 0,
            in_cell: false,
            child: Child::Other,
        }
    }

    /// The row `tag` starts; `None` here and below: not to be kept.
    pub(super) fn row(&mut self, tag: &PlainTag<'_>) -> Option<()> {
        let [r, hidden, custom, height] = given(tag, ["r", "hidden", "customHeight", "ht"])?;
        let attribute = |name: &str| match name {
            "r" => r,
            "hidden" => hidden,
            "customHeight" => custom,
            _ => height,
        };
        let (entry, bad) = row_entry(false, attribute, self.number);
        if bad.is_some() {
            return None;
        }
        if self.block.rows() >= block_rows(self.rows) {
            self.close(true);
        }
        (self.number, self.column) = (entry.number(), 0);
        self.block.start_row(entry);
        Some(())
    }

    /// The rows read so far a block; `more` come.
    fn close(&mut self, more: bool) {
        let first = self.rows;
        self.rows += self.block.rows();
        let next = if more {
            RowBlock::sized(block_rows(self.rows), &self.block)
        } else {
            RowBlock::default()
        };
        let block = Arc::new(std::mem::replace(&mut self.block, next).finish());
        self.done.push(Placed { first, block });
    }

    /// An element of the row starts, `depth` open around it (a child of the row at 1).
    pub(super) fn start(&mut self, tag: &PlainTag<'_>, depth: usize) -> Option<()> {
        if depth == 1 {
            self.in_cell = tag.name() == "c";
            if self.in_cell {
                self.cell.start(false, given(tag, ["r", "s", "t"])?);
            }
            return Some(());
        }
        if !self.in_cell {
            return Some(());
        }
        self.child = match (depth, tag.name(), self.child) {
            (2, "f", _) => {
                if tag.attributes().any(|(_, value)| value.contains('&')) {
                    return None;
                }
                self.cell.formula(|name| tag.attribute(name));
                Child::Formula
            }
            (2, name @ ("v" | "is"), _) => {
                self.cell.text().clear();
                if name == "v" {
                    Child::Value
                } else {
                    Child::Inline
                }
            }
            (2, ..) | (_, _, Child::Other) => Child::Other,
            (3, "t", Child::Inline) => Child::InlineText,
            _ => return None,
        };
        Some(())
    }

    /// The text of the element started last.
    pub(super) fn text(&mut self, run: &str) -> Option<()> {
        match self.child {
            _ if !self.in_cell => {}
            Child::Value | Child::InlineText => plain_text_into(run, self.cell.text()),
            Child::Formula => plain_text_into(run, self.cell.formula_text()),
            Child::Inline => return None,
            Child::Other => {}
        }
        Some(())
    }

    /// An element of the row ends, `open` still open (the row's own at 1).
    pub(super) fn ended(&mut self, open: usize) {
        if !self.in_cell {
            return;
        }
        if open == 2 {
            match std::mem::replace(&mut self.child, Child::Other) {
                Child::Value => self.cell.filled(false),
                Child::Inline | Child::InlineText => self.cell.filled(true),
                Child::Formula | Child::Other => {}
            }
        } else if open == 1 {
            self.in_cell = false;
            self.column = self.cell.commit(self.number, self.column, &mut self.block);
        }
    }

    /// The store of the sheet `part`, whose text without its rows is `outline`, read within
    /// `limits`; its rows are of `nodes` nodes. `None` where a whole read could find something else.
    pub(super) fn store(mut self, part: &str, outline: Vec<u8>, nodes: usize, limits: &Limits) -> Option<SheetStore> {
        if self.block.rows() > 0 {
            self.close(false);
        }
        let around = Arc::new(SheetStore::build(part, std::io::Cursor::new(outline), limits));
        if around.decoded().ok()?.rows != 0 {
            return None; // another `sheetData`
        }
        let nodes = around.state().nodes + nodes;
        if nodes > limits.max_nodes {
            return None;
        }
        SheetStore::around(around, (self.done, self.rows), nodes)
    }
}

/// The attributes `names` of `tag`, unless one is written with a reference.
fn given<'t, const N: usize>(tag: &PlainTag<'t>, names: [&str; N]) -> Option<[Option<&'t str>; N]> {
    let mut out = [None; N];
    for (name, value) in tag.attributes() {
        if let Some(slot) = names.iter().position(|n| *n == name).and_then(|at| out.get_mut(at)) {
            if value.contains('&') {
                return None;
            }
            *slot = Some(value);
        }
    }
    Some(out)
}
