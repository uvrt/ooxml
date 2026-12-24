//! Owns: the results a calculation keeps ([`Results`]), by the number the host gives each
//! formula cell: in pages, so that a sheet's million formulas take little more than a value
//! each, and a few cells asked for take a page. What rests on the clock is let go alone
//! ([`Results::at`]).
//!
//! Must not: know a cell, or calculate.

use crate::columns::{Column, Want};
use crate::value::{Cell, Clock, On, Value};
use foldhash::fast::RandomState;
use ooxml_base::Rests;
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
    /// A bit for each result, for each thing it may rest on: a value
    /// [`crate::Content::Unverified`] gave, the day, the moment.
    on: [[u64; PAGE / 64]; 3],
}

/// The bytes a value holds beside its page: a cause or text shared with another result is
/// counted there.
fn beside(slot: &Slot) -> usize {
    match slot {
        Slot::Done(Value::Text(text)) if Arc::strong_count(text) == 1 => 16 + text.len(),
        Slot::Done(Value::NotCalculated(cause)) if Arc::strong_count(cause) == 1 => {
            16 + size_of_val(&**cause) + cause.name.capacity()
        }
        _ => 0,
    }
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
    /// These for a calculation at `now`, made at `then`: without those that may be others now.
    #[must_use]
    pub fn at(mut self, then: Option<Clock>, now: Option<Clock>) -> Results {
        if then == now {
            return self;
        }
        let same_day = then.map(|clock| clock.today) == now.map(|clock| clock.today);
        let mut freed = 0;
        for page in self.pages.values_mut() {
            let [unverified, day, moment] = &mut page.on;
            let words = unverified.iter_mut().zip(day).zip(moment);
            for (slots, ((unverified, day), moment)) in page.slots.chunks_mut(64).zip(words) {
                let mut old = if same_day { *moment } else { *moment | *day };
                (*unverified, *day, *moment) = (*unverified & !old, *day & !old, *moment & !old);
                while old != 0 {
                    if let Some(slot) = slots.get_mut(old.trailing_zeros() as usize) {
                        freed += beside(slot);
                        *slot = Slot::Empty;
                    }
                    old &= old - 1;
                }
            }
        }
        self.beside = self.beside.saturating_sub(freed);
        self.columns
            .retain(|_, column| column.rests() < if same_day { Rests::Moment } else { Rests::Day });
        self.ranges = self.columns.values().map(|column| column.bytes()).sum();
        self
    }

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

    pub(crate) fn on(&self, number: u64) -> On {
        let (page, at) = place(number);
        let Some(page) = self.pages.get(&page) else {
            return On::default();
        };
        let [unverified, day, moment] = page
            .on
            .map(|bits| bits.get(at / 64).is_some_and(|b| b >> (at % 64) & 1 == 1));
        On {
            unverified,
            rests: match (moment, day) {
                (true, _) => Rests::Moment,
                (false, true) => Rests::Day,
                (false, false) => Rests::Neither,
            },
        }
    }

    pub(crate) fn set(&mut self, number: u64, slot: Slot, on: On) {
        self.beside += beside(&slot);
        let (page, at) = place(number);
        let page = self.pages.entry(page).or_insert_with(|| {
            Box::new(Page {
                slots: [const { Slot::Empty }; PAGE],
                on: [[0; PAGE / 64]; 3],
            })
        });
        if let Some(place) = page.slots.get_mut(at) {
            *place = slot;
        }
        let marks = [on.unverified, on.rests == Rests::Day, on.rests == Rests::Moment];
        for (bits, _) in page.on.iter_mut().zip(marks).filter(|(_, mark)| *mark) {
            if let Some(bits) = bits.get_mut(at / 64) {
                *bits |= 1 << (at % 64);
            }
        }
    }
}
