//! Owns: the bytes a session keeps once per content beside its blobs ([`KeptStore`]: a
//! fetched asset, an SVG's drawn fallback), keyed by a SHA-256 of what they were made from,
//! counted with the registered blobs against the session's total and let go, oldest first,
//! when a blob or newer bytes need the room.
//!
//! Must not: hand out a handle (these are never blobs a tool lists), or refuse: bytes that
//! do not fit are handed back without being kept.

use ooxml_tools::blobs::Kept;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Debug, Default)]
struct Inner {
    bytes: HashMap<[u8; 32], Arc<[u8]>>,
    order: VecDeque<[u8; 32]>,
    kept: u64,
    /// What the registered blobs hold.
    blobs: u64,
    total: u64,
}

impl Inner {
    /// Let the oldest go until `wanted` more bytes fit; whether they do.
    fn room_for(&mut self, wanted: u64) -> bool {
        while self.kept + self.blobs + wanted > self.total {
            let Some(oldest) = self.order.pop_front() else {
                return false;
            };
            if let Some(gone) = self.bytes.remove(&oldest) {
                self.kept -= gone.len() as u64;
            }
        }
        true
    }
}

/// The bytes a session keeps once per content: one store per session, shared by the calls
/// that read it (a clone is the same store).
#[derive(Debug, Clone, Default)]
pub struct KeptStore {
    inner: Arc<Mutex<Inner>>,
}

impl KeptStore {
    /// An empty store within the session's `total` of blobs.
    #[must_use]
    pub fn new(total: u64) -> KeptStore {
        KeptStore {
            inner: Arc::new(Mutex::new(Inner {
                total,
                ..Inner::default()
            })),
        }
    }

    fn inner(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What it keeps, in bytes.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        self.inner().kept
    }

    /// The registered blobs hold `bytes` now: what is kept beside them is let go, oldest
    /// first, until both fit in the total.
    pub fn blobs_hold(&self, bytes: u64) {
        let mut inner = self.inner();
        inner.blobs = bytes;
        inner.room_for(0);
    }
}

impl Kept for KeptStore {
    fn get(&self, key: &[u8; 32]) -> Option<Arc<[u8]>> {
        self.inner().bytes.get(key).cloned()
    }

    fn keep(&self, key: [u8; 32], data: Arc<[u8]>) -> Arc<[u8]> {
        let mut inner = self.inner();
        if let Some(found) = inner.bytes.get(&key) {
            return Arc::clone(found);
        }
        if inner.room_for(data.len() as u64) {
            inner.kept += data.len() as u64;
            inner.order.push_back(key);
            inner.bytes.insert(key, Arc::clone(&data));
        }
        data
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn the_oldest_goes_when_room_is_needed() {
        let store = KeptStore::new(10);
        let bytes = |n: usize| -> Arc<[u8]> { Arc::from(vec![0u8; n]) };
        store.keep([1; 32], bytes(4));
        store.keep([2; 32], bytes(4));
        assert_eq!(store.bytes(), 8);
        store.keep([3; 32], bytes(4));
        assert!(store.get(&[1; 32]).is_none(), "the oldest let go");
        assert_eq!(store.bytes(), 8);
        store.blobs_hold(6);
        assert_eq!(store.bytes(), 4, "a blob's room comes first");
        let big = store.keep([4; 32], bytes(11));
        assert_eq!(big.len(), 11, "handed back, not kept");
        assert!(store.get(&[4; 32]).is_none());
    }
}
