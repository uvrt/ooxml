//! Owns: the bytes the process's caches hold, by kind of cache ([`Account`], [`held`]): each
//! entry a cache keeps carries a [`Charge`] against its kind's account, which it gives back as
//! it drops, so what an account says is what is alive, whoever owns the cache and however it
//! goes (evicted, its owner closed, its session dropped).
//!
//! Must not: hold anything but counts. The rule for the whole workspace (round 70, A1): a
//! process-wide static holds counters or weak references only; every cache is owned by a host,
//! a session or a document, bounded in bytes, dropped with its owner, and charged here.

use std::sync::atomic::{AtomicUsize, Ordering};

/// The bytes the caches of one kind hold, every owner's together.
#[derive(Debug)]
pub struct Account {
    name: &'static str,
    bytes: AtomicUsize,
}

impl Account {
    const fn new(name: &'static str) -> Account {
        Account {
            name,
            bytes: AtomicUsize::new(0),
        }
    }

    /// The name it is reported under ([`held`]).
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// The bytes it holds now.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.bytes.load(Ordering::Acquire)
    }

    /// `bytes` more held, outside a [`Charge`] (a cache that counts its own total: it gives
    /// them back with [`Account::sub`]).
    pub fn add(&self, bytes: usize) {
        self.bytes.fetch_add(bytes, Ordering::AcqRel);
    }

    /// `bytes` given back that [`Account::add`] counted.
    pub fn sub(&self, bytes: usize) {
        // (never below zero: a count given back twice is a bug, not a wrap to 2^64)
        let mut now = self.bytes.load(Ordering::Acquire);
        loop {
            let after = now.saturating_sub(bytes);
            match self
                .bytes
                .compare_exchange_weak(now, after, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return,
                Err(seen) => now = seen,
            }
        }
    }
}

/// A deck's pictures held for drawing: their bytes as read and as prepared, and their halved
/// levels (`ooxml_raster::HeldPictures`).
pub static DECK_PICTURES: Account = Account::new("deck_pictures");
/// The pixmaps of the leading members slides share (`ooxml_raster::Backdrops`).
pub static DECK_BACKDROPS: Account = Account::new("deck_backdrops");
/// The pictures written as `data:` URIs a drawing's passes rewrote (sRGB, sized in pixels).
pub static DECK_PICTURE_PASSES: Account = Account::new("deck_picture_passes");
/// The font files a host's decks draw with, read into memory (`ooxml_slides_render::RasterFonts`).
pub static DECK_FONTS: Account = Account::new("deck_fonts");
/// A deck's embedded faces, decoded and kept with the raster that draws with them.
pub static DECK_FACES: Account = Account::new("deck_faces");
/// What sessions' documents keep that can be made again, within each session's memory budget
/// (page paint, kept layouts, drawn images).
pub static SESSION_CACHES: Account = Account::new("session_caches");
/// What sessions' documents hold beside the budget: the memos of the versions in use.
pub static SESSION_MEMOS: Account = Account::new("session_memos");

/// What workbooks' versions keep of their sheets' whole-sheet facts (used range, merged areas,
/// array blocks, rules, protection: `ooxml_sheets::source::SourceCache`), no cell among them.
pub static SHEET_FACTS: Account = Account::new("sheet_facts");
/// What workbooks' versions hold of the sheets they hold as their rows (`ooxml_opc::Pieces`):
/// the rows' index, and the marks a row not written is read again from (`ooxml_zip::EntryMarks`).
pub static SHEET_ROWS: Account = Account::new("sheet_rows");
/// What workbooks' versions keep of the values calculated for their formulas
/// (`ooxml_sheets::calculated`).
pub static CALCULATED_VALUES: Account = Account::new("calculated_values");

/// Every account, in the order [`held`] reports them.
pub static ACCOUNTS: [&Account; 10] = [
    &DECK_PICTURES,
    &DECK_BACKDROPS,
    &DECK_PICTURE_PASSES,
    &DECK_FONTS,
    &DECK_FACES,
    &SESSION_CACHES,
    &SESSION_MEMOS,
    &SHEET_FACTS,
    &SHEET_ROWS,
    &CALCULATED_VALUES,
];

/// The bytes each account holds now, by its name.
#[must_use]
pub fn held() -> Vec<(&'static str, usize)> {
    ACCOUNTS.iter().map(|a| (a.name, a.bytes())).collect()
}

/// Bytes held against an [`Account`] while it lives: given back as it drops.
#[derive(Debug)]
pub struct Charge {
    account: &'static Account,
    bytes: usize,
}

impl Charge {
    /// `bytes` held against `account`.
    #[must_use]
    pub fn new(account: &'static Account, bytes: usize) -> Charge {
        account.add(bytes);
        Charge { account, bytes }
    }

    /// The bytes it holds.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// It holds `bytes` now.
    pub fn set(&mut self, bytes: usize) {
        if bytes >= self.bytes {
            self.account.add(bytes - self.bytes);
        } else {
            self.account.sub(self.bytes - bytes);
        }
        self.bytes = bytes;
    }
}

impl Drop for Charge {
    fn drop(&mut self) {
        self.account.sub(self.bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST: Account = Account::new("test");

    #[test]
    fn a_charge_gives_its_bytes_back_as_it_drops() {
        let mut one = Charge::new(&TEST, 10);
        let two = Charge::new(&TEST, 5);
        assert_eq!(TEST.bytes(), 15);
        one.set(4);
        assert_eq!(TEST.bytes(), 9);
        one.set(20);
        assert_eq!(TEST.bytes(), 25);
        drop(two);
        assert_eq!((TEST.bytes(), one.bytes()), (20, 20));
        drop(one);
        assert_eq!(TEST.bytes(), 0);
        TEST.sub(3);
        assert_eq!(TEST.bytes(), 0);
    }
}
