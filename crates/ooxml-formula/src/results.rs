//! Owns: the results a calculation keeps ([`Results`]), by the number the host gives each
//! formula cell: in pages, so that a sheet's million formulas take little more than a value
//! each, and a few cells asked for take a page.
//!
//! Must not: know a cell, or calculate.

use crate::columns::{Column, Want};
use crate::value::{Cell, Value};
use foldhash::fast::RandomState;
use std::collections::HashMap;
use std::sync::Arc;

/// How many formulas a page holds.
const PAGE: usize = 256;

#[derive(Debug)]
pub(crate) enum Slot {
    Empty,
    Open,
    Done(Value),
}

#[derive(Debug)]
struct Page {
    slots: [Slot; PAGE],
    /// A bit for each: the result rests on a value [`crate::Content::Unverified`] gave.
    unverified: [u64; PAGE / 64],
}

/// Values calculated, kept between the calculations of one version of a host's cells. They
/// belong to that version whole, sheet by sheet too: a value, and what is kept of a range
/// read, may rest on any other sheet, so none of it may be carried to another version, not
/// even for a sheet that is the same in both.
#[derive(Debug, Default)]
pub struct Results {
    pages: HashMap<u64, Box<Page>, RandomState>,
    /// What the values hold beside their pages.
    beside: usize,
    /// The ranges read, by first cell, last column and what for; and their bytes. Of this
    /// version alone: their cells may be formulas that refer to other sheets.
    columns: HashMap<(Cell, u32, Want), Arc<Column>, RandomState>,
    ranges: usize,
}

fn place(number: u64) -> (u64, usize) {
    (
        number / PAGE as u64,
        usize::try_from(number % PAGE as u64).unwrap_or_default(),
    )
}

impl Results {
    /// The bytes it takes.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.pages.capacity() * (size_of::<(u64, Box<Page>)>() + 1)
            + self.pages.len() * size_of::<Page>()
            + self.beside
            + self.ranges
    }

    /// A range taken out, to read on; new where it was not kept.
    pub(crate) fn take_column(&mut self, name: (Cell, u32, Want)) -> Arc<Column> {
        let Some(column) = self.columns.remove(&name) else {
            return Arc::default();
        };
        self.ranges = self.ranges.saturating_sub(column.bytes());
        column
    }

    /// A range kept, alone where all would take more than `most` bytes.
    pub(crate) fn keep_column(&mut self, name: (Cell, u32, Want), column: &Arc<Column>, most: usize) {
        if self.ranges + column.bytes() > most {
            self.drop_columns();
        }
        self.ranges += column.bytes();
        self.columns.insert(name, Arc::clone(column));
    }

    pub(crate) fn holds(&self, name: (Cell, u32, Want), column: &Arc<Column>) -> bool {
        self.columns.get(&name).is_some_and(|kept| Arc::ptr_eq(kept, column))
    }

    /// Every range but the ones a function is looking at, whose bytes still count.
    pub(crate) fn drop_columns(&mut self) {
        self.columns.retain(|_, column| Arc::strong_count(column) > 1);
        self.columns.shrink_to_fit();
        self.ranges = self.columns.values().map(|column| column.bytes()).sum();
    }

    pub(crate) fn get(&self, number: u64) -> &Slot {
        let (page, at) = place(number);
        let page = self.pages.get(&page);
        page.and_then(|p| p.slots.get(at)).unwrap_or(&Slot::Empty)
    }

    pub(crate) fn unverified(&self, number: u64) -> bool {
        let (page, at) = place(number);
        let bits = self.pages.get(&page).and_then(|p| p.unverified.get(at / 64));
        bits.is_some_and(|bits| bits >> (at % 64) & 1 == 1)
    }

    pub(crate) fn set(&mut self, number: u64, slot: Slot, unverified: bool) {
        // a cause or text shared with another result is counted there
        self.beside += match &slot {
            Slot::Done(Value::Text(text)) if Arc::strong_count(text) == 1 => 16 + text.len(),
            Slot::Done(Value::NotCalculated(cause)) if Arc::strong_count(cause) == 1 => {
                16 + size_of_val(&**cause) + cause.name.capacity()
            }
            _ => 0,
        };
        let (page, at) = place(number);
        let page = self.pages.entry(page).or_insert_with(|| {
            Box::new(Page {
                slots: [const { Slot::Empty }; PAGE],
                unverified: [0; PAGE / 64],
            })
        });
        if let Some(place) = page.slots.get_mut(at) {
            *place = slot;
        }
        if let Some(bits) = page.unverified.get_mut(at / 64).filter(|_| unverified) {
            *bits |= 1 << (at % 64);
        }
    }
}
