//! Owns: [`DeckDoc`], a deck as the session's store keeps it: its package (by part, as
//! [`PackageDoc`] keeps one) and the ids it has seen since it was opened ([`SeenIds`], main's
//! ruling 2026-12-02), each change a part's ([`DeckChange::Part`]) or an addition to the
//! ledger ([`DeckChange::Seen`]); and what a store's undo, redo and commits need of it.
//!
//! The ledger is kept (a step taken back never takes back an id it handed out: the store
//! carries it into undo's and redo's versions) and merged (two writers adding to one slide's
//! ids give the serial result in either order). Only published draws are kept: see
//! [`SeenIds`]. It is not saved: after a reopen only the file's ids count.
//!
//! Must not: draw an id (the deck's commands do, from [`SeenIds`]) or read a part's content.

use crate::undo_scope::SlideScopes;
use ooxml_opc::Package;
use ooxml_session::{Holds, ModelError, PackageDoc, PartChange, UndoScopes};
use ooxml_slides::{LedgerKey, Seen, SeenIds};
use ooxml_store::{DocModel, KeySet, Store};

/// What a change writes and a transaction reads.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum DeckKey {
    /// A part, by name.
    Part(String),
    /// The shape ids seen on a slide or part.
    Seen(LedgerKey),
    /// The slide ids seen.
    SlideIds,
}

/// One change to a deck.
#[derive(Debug, Clone)]
pub enum DeckChange {
    /// A part's.
    Part(PartChange),
    /// Ids seen (drawn, or in a part as a draw found it).
    Seen(Seen),
}

/// A deck at one version.
#[derive(Debug, Clone)]
pub struct DeckDoc {
    package: PackageDoc,
    seen: SeenIds,
}

impl DeckDoc {
    /// The deck opened as `package`: nothing seen beyond its own ids.
    #[must_use]
    pub fn opened(package: Package) -> DeckDoc {
        DeckDoc {
            seen: SeenIds::opened(package.clone()),
            package: PackageDoc::new(package),
        }
    }

    /// The package at this version.
    #[must_use]
    pub fn package(&self) -> &Package {
        self.package.package()
    }

    /// The ids seen up to this version.
    #[must_use]
    pub fn seen(&self) -> &SeenIds {
        &self.seen
    }
}

impl DocModel for DeckDoc {
    type Key = DeckKey;
    type Change = DeckChange;
    type Error = ModelError;
    type Setup = ();
    type Delta = ();

    fn delta(_: &Self, _: &Self) {}

    fn apply(&mut self, change: &DeckChange) -> Result<(), ModelError> {
        match change {
            DeckChange::Part(change) => self.package.apply(change),
            DeckChange::Seen(seen) => {
                self.seen.add(seen);
                Ok(())
            }
        }
    }

    fn inverse(&self, change: &DeckChange) -> Result<DeckChange, ModelError> {
        Ok(match change {
            DeckChange::Part(change) => DeckChange::Part(self.package.inverse(change)?),
            // nothing seen is taken back
            DeckChange::Seen(_) => DeckChange::Seen(Seen::default()),
        })
    }

    fn agrees(&self, other: &Self, keys: &KeySet<DeckKey>) -> bool {
        // the ledger is kept: it agrees whatever a step did; parts are compared as packages are
        let parts = match keys.keys() {
            Some(keys) => KeySet::of(keys.iter().filter_map(|key| match key {
                DeckKey::Part(part) => Some(part.clone()),
                DeckKey::Seen(_) | DeckKey::SlideIds => None,
            })),
            None => KeySet::Everything,
        };
        self.package.agrees(&other.package, &parts)
    }

    fn written(change: &DeckChange, into: &mut KeySet<DeckKey>) {
        match change {
            DeckChange::Part(change) => into.insert(DeckKey::Part(change.part())),
            DeckChange::Seen(seen) => seen_keys(seen, into),
        }
    }

    fn kept(key: &DeckKey) -> bool {
        matches!(key, DeckKey::Seen(_) | DeckKey::SlideIds)
    }

    fn merged(change: &DeckChange, into: &mut KeySet<DeckKey>) {
        if let DeckChange::Seen(seen) = change {
            seen_keys(seen, into);
        }
    }

    fn carry(&mut self, head: &Self) {
        self.seen.carry(&head.seen);
    }
}

/// The ledger keys `seen` adds to.
fn seen_keys(seen: &Seen, into: &mut KeySet<DeckKey>) {
    for key in seen.keys() {
        into.insert(DeckKey::Seen(key.clone()));
    }
    if !seen.slides.is_empty() {
        into.insert(DeckKey::SlideIds);
    }
}

impl Holds<DeckDoc> for Store<DeckDoc> {
    fn store(&self) -> &Store<DeckDoc> {
        self
    }

    fn package(doc: &DeckDoc) -> &Package {
        doc.package()
    }

    fn undo_scopes(&self) -> Option<&dyn UndoScopes<DeckDoc>> {
        Some(&SlideScopes)
    }
}

#[cfg(test)]
mod tests;
