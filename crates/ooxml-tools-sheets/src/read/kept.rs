//! Owns: the last [`KEPT`](super::query::KEPT) results of a paged tool on one workbook
//! version, by the call that made them ([`Kept`]): a check or comparison is made once and
//! kept, in the version's cache, for its next pages (0.1's `Workbook._queries`), and made again
//! at a moment it does not hold at.
//!
//! Must not: make a result.

use super::query::KEPT;
use ooxml_base::{LocalMoment, Resting};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

/// The last [`KEPT`] results of one kind, by the call that made them, the latest last.
#[derive(Debug)]
pub(super) struct Kept<T>(Mutex<VecDeque<Entry<T>>>);

/// A result, its call, and what of the clock it rests on.
type Entry<T> = (String, Arc<T>, Resting);

impl<T> Default for Kept<T> {
    fn default() -> Kept<T> {
        Kept(Mutex::new(VecDeque::new()))
    }
}

impl<T> Kept<T> {
    /// The result `key` made, now the latest; `None` when not kept, or another at `now`.
    pub(super) fn get(&self, key: &str, now: Option<LocalMoment>) -> Option<Arc<T>> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let at = kept.iter().position(|(k, _, on)| k == key && on.holds(now))?;
        let entry = kept.remove(at)?;
        let found = Arc::clone(&entry.1);
        kept.push_back(entry);
        Some(found)
    }

    /// `found`, which rests on `on`, kept as the latest; the oldest dropped past [`KEPT`].
    pub(super) fn keep(&self, key: String, found: Arc<T>, on: Resting) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(k, ..)| *k != key);
        kept.push_back((key, found, on));
        while kept.len() > KEPT {
            kept.pop_front();
        }
    }
}
