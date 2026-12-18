//! Owns: whether a sheet's rows come in order as far as a reader of an area reads them
//! ([`SheetStore::in_order`]), and where an area's rows start among them
//! ([`SheetStore::first_numbered`]), each row checked once per store: the scan goes on
//! from where the last question left it.
//!
//! Must not: read the part further than the question needs, or answer other than a scan
//! from the first row would.

use super::{Item, SheetStore};
use crate::items::local;
use crate::SheetsError;
use std::sync::PoisonError;

/// How far the store's rows are known to be in order: the rows before `next` are, each
/// row's number past the one before and each cell in its own row, with no `cols` among or
/// after them.
#[derive(Debug, Default)]
pub(super) struct Order {
    /// The place of the first row not checked yet.
    next: usize,
    /// The number of the last row checked.
    last: Option<u32>,
    /// The highest row a cell of the rows checked is in.
    top: Option<u32>,
    /// Where the check stopped: rows left, the part's end, or the first fault.
    stop: Stop,
}

#[derive(Debug, Default, Clone, Copy)]
enum Stop {
    /// Rows past `next` not checked yet.
    #[default]
    Open,
    /// Every row checked.
    End,
    /// The row at `next` is out of order however far a reader reads (its number not past
    /// the one before), or a `cols` comes after the first row.
    Broken,
    /// The row at `next` holds a cell of another row, this one: a reader that stops before
    /// it (at an area whose last row is above it) never meets the fault.
    Misplaced(u32),
}

impl Order {
    /// The answer for an area whose last row is `last`, when the rows checked give it.
    fn answer(&self, last: u32) -> Option<bool> {
        if self.top.is_some_and(|top| top > last) {
            return Some(true);
        }
        match self.stop {
            Stop::Open => None,
            Stop::End => Some(true),
            Stop::Broken => Some(false),
            Stop::Misplaced(row) => Some(row > last),
        }
    }
}

impl SheetStore {
    /// Whether a pass from the first row over an area whose last row is `last` meets the
    /// rows in order: each row's number past the one before, each cell in its own row, no
    /// `cols` after the first row, up to the first cell below `last`, where that pass stops.
    ///
    /// # Errors
    /// The part's XML error, met before the answer.
    pub(crate) fn in_order(&self, last: u32) -> Result<bool, SheetsError> {
        let mut order = self.order.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(answer) = order.answer(last) {
            return Ok(answer);
        }
        let from = order.next;
        let ended = self.items_from(from, true, &mut |item| check(&mut order, item, last))?;
        if ended && matches!(order.stop, Stop::Open) {
            order.stop = Stop::End;
        }
        Ok(order.answer(last).unwrap_or(true))
    }

    /// The place of the first row numbered `number` or after, among the rows
    /// [`Self::in_order`] found in order (the row after them when none is): asked after
    /// [`Self::in_order`] said yes for an area from `number` on.
    pub(crate) fn first_numbered(&self, number: u32) -> usize {
        let within = self.order.lock().unwrap_or_else(PoisonError::into_inner).next;
        let read = self.state();
        fn checked(b: &super::RowBlock, within: usize) -> Option<&[super::RowEntry]> {
            b.entries().get(..within.saturating_sub(b.first).min(b.rows()))
        }
        let blocks = read
            .blocks
            .get(..read.blocks.partition_point(|b| b.first < within))
            .unwrap_or_default();
        let at = blocks.partition_point(|b| {
            checked(b, within)
                .and_then(<[_]>::last)
                .is_some_and(|e| e.number() < number)
        });
        blocks.get(at).map_or(within, |b| {
            b.first + checked(b, within).map_or(0, |entries| entries.partition_point(|e| e.number() < number))
        })
    }
}

/// `item`, the next the part holds, checked into `order`; whether to read on: not once a
/// cell below `last` is met, the answer for it known.
fn check(order: &mut Order, item: Item<'_>, last: u32) -> bool {
    match item {
        Item::Other(element) => {
            if order.last.is_some() && local(element) == "cols" {
                order.stop = Stop::Broken;
                return false;
            }
            true
        }
        Item::Row(view) => {
            let number = view.entry.number();
            if order.last.is_some_and(|before| before >= number) {
                order.stop = Stop::Broken;
                return false;
            }
            for node in view.cells().filter(|node| !node.off_grid()) {
                let row = node.row(view.entry);
                if row != number {
                    order.stop = Stop::Misplaced(row);
                    return false;
                }
                order.top = Some(order.top.map_or(row, |top| top.max(row)));
            }
            order.last = Some(number);
            order.next = view.index + 1;
            order.top.is_none_or(|top| top <= last)
        }
    }
}
