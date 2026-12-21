//! Owns: [`DeckReads`], an open deck's versions read as decks ([`Deck`]), their parts'
//! models shared ([`PartModels`]), the versions read last kept by the version itself, within
//! a byte budget (`Limits.version_cache_bytes`, each read counted as [`Deck::weight`]) and at
//! most [`KEPT`] of them: one call reads the version it starts from, the version its edit
//! made and the one before it several times over (the edit, its checks, what it touched).
//! A version not kept is read by the newest kept read ([`Deck::read_from`]): an edit that
//! wrote no relationships nor the presentation part does not walk every slide's again.
//!
//! A version is never changed, so a deck kept for it never goes stale: it is kept by its
//! snapshot (held, so no other version takes its address) until newer reads push it out,
//! oldest first. A read that fails is not kept: it fails again, as it did.
//!
//! Must not: read a package that is no version of the deck through the kept reads, or keep
//! more than its budget.

use crate::model::DeckDoc;
use ooxml_opc::Package;
use ooxml_slides::{Deck, PartModels, SlidesError};
use ooxml_store::Snapshot;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

/// At most this many versions' decks are kept: those of a few writers' calls at once.
const KEPT: usize = 8;

/// The reads kept, newest first, with what each counts and their sum.
#[derive(Default)]
struct Kept {
    reads: VecDeque<(Snapshot<DeckDoc>, Deck, usize)>,
    bytes: usize,
}

/// An open deck's versions read as decks.
pub(crate) struct DeckReads {
    models: Arc<PartModels>,
    budget: usize,
    kept: Mutex<Kept>,
}

impl DeckReads {
    /// Reads whose parts' models are kept in `models`, at most `budget` bytes of them kept
    /// (`Limits.version_cache_bytes`).
    pub(crate) fn new(models: Arc<PartModels>, budget: u64) -> DeckReads {
        DeckReads {
            models,
            budget: usize::try_from(budget).unwrap_or(usize::MAX),
            kept: Mutex::new(Kept::default()),
        }
    }

    /// The version `version` read as a deck: kept, or read and kept.
    ///
    /// # Errors
    /// As [`Deck::read_with`].
    pub(crate) fn of(&self, version: &Snapshot<DeckDoc>) -> Result<Deck, SlidesError> {
        let found = self
            .kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .reads
            .iter()
            .find(|(kept, ..)| Arc::ptr_eq(kept, version))
            .map(|(_, deck, _)| deck.clone());
        if let Some(found) = found {
            return Ok(found);
        }
        let deck = self.read(version.doc().package())?;
        self.keep(version, deck.clone());
        Ok(deck)
    }

    /// Keep `deck`, the version `version` read (by [`DeckReads::read`]: the deck as opened),
    /// as [`DeckReads::of`] keeps what it reads: within the budget, newest first.
    pub(crate) fn keep(&self, version: &Snapshot<DeckDoc>, deck: Deck) {
        let weight = deck.weight();
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if weight <= self.budget && !kept.reads.iter().any(|(k, ..)| Arc::ptr_eq(k, version)) {
            while kept.reads.len() >= KEPT || kept.bytes + weight > self.budget {
                let Some((.., gone)) = kept.reads.pop_back() else {
                    break;
                };
                kept.bytes -= gone;
            }
            kept.bytes += weight;
            kept.reads.push_front((Arc::clone(version), deck, weight));
        }
    }

    /// `package` read as a deck, not kept (a version being made, or the package opened): by
    /// what the newest kept read read where it can ([`Deck::read_from`]).
    ///
    /// # Errors
    /// As [`Deck::read_with`].
    pub(crate) fn read(&self, package: &Package) -> Result<Deck, SlidesError> {
        let newest = self
            .kept
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .reads
            .front()
            .map(|(_, deck, _)| deck.clone());
        match newest {
            Some(before) => Deck::read_from(package.clone(), &before),
            None => Deck::read_with(package.clone(), Arc::clone(&self.models)),
        }
    }

    /// How many reads are kept, and the bytes they count.
    #[cfg(test)]
    pub(crate) fn kept(&self) -> (usize, usize) {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        (kept.reads.len(), kept.bytes)
    }
}
