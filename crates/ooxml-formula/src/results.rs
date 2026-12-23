//! Owns: the results a calculation keeps ([`Results`]), by the number the host gives each
//! formula cell: in pages, so that a sheet's million formulas take little more than a value
//! each, and a few cells asked for take a page.
//!
//! Must not: know a cell, or calculate.

use crate::value::Value;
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

/// Values calculated, kept between the calculations of one version of a host's cells.
#[derive(Debug, Default)]
pub struct Results {
    pages: HashMap<u64, Box<Page>, RandomState>,
    /// What the values hold beside their pages.
    beside: usize,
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
        self.pages.capacity() * (size_of::<(u64, Box<Page>)>() + 1) + self.pages.len() * size_of::<Page>() + self.beside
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
