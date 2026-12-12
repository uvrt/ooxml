//! The bounded cache of decoded column chunks a process's stores share.

use crate::{DataError, Limits};
use arrow_array::{Array, ArrayRef};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// A chunk's key: its store's id, its column and its chunk.
pub(crate) type ChunkKey = (u64, usize, usize);

/// Decoded column chunks, shared by the stores of a process and kept within a byte budget
/// (`Limits::cache_bytes`): the least recently used go first. A chunk is handed out behind
/// its `Arc`, so dropping it from the cache never frees an array still in use. The file's
/// bytes stay in the OS page cache, outside the process's resident memory.
///
/// Two threads asking for one chunk that is not kept may both read it; the first to finish
/// keeps it. No thread waits for another's read.
#[derive(Debug)]
pub struct ChunkCache {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    budget: u64,
    used: u64,
    tick: u64,
    entries: HashMap<ChunkKey, Entry>,
    /// The entries by their last use, oldest first.
    by_use: BTreeMap<u64, ChunkKey>,
}

#[derive(Debug)]
struct Entry {
    array: ArrayRef,
    bytes: u64,
    tick: u64,
}

impl ChunkCache {
    /// A cache of at most `budget` bytes of decoded arrays.
    #[must_use]
    pub fn new(budget: u64) -> Self {
        Self {
            inner: Mutex::new(Inner {
                budget,
                ..Inner::default()
            }),
        }
    }

    /// A cache of the host's `cache_bytes`.
    #[must_use]
    pub fn from_limits(limits: &Limits) -> Self {
        Self::new(limits.cache_bytes)
    }

    /// The most bytes of arrays it keeps.
    #[must_use]
    pub fn budget_bytes(&self) -> u64 {
        self.lock().budget
    }

    /// The bytes of the arrays kept.
    #[must_use]
    pub fn used_bytes(&self) -> u64 {
        self.lock().used
    }

    /// Drops every chunk of `store` it keeps: for a store closed, so its arrays' memory goes
    /// back at once rather than when newer chunks push them out. A chunk still in use by a
    /// query is freed when the query lets it go. The bytes dropped.
    pub fn forget(&self, store: &crate::Store) -> u64 {
        let ids: std::collections::HashSet<u64> = store.tables().map(crate::Table::id).collect();
        let mut inner = self.lock();
        let gone: Vec<ChunkKey> = inner.entries.keys().filter(|k| ids.contains(&k.0)).copied().collect();
        let mut freed = 0;
        for key in gone {
            if let Some(entry) = inner.entries.remove(&key) {
                inner.by_use.remove(&entry.tick);
                inner.used -= entry.bytes;
                freed += entry.bytes;
            }
        }
        freed
    }

    /// The chunk `key`, kept or `load`ed (outside the lock) and kept.
    pub(crate) fn get_or_load(
        &self,
        key: ChunkKey,
        load: impl FnOnce() -> Result<ArrayRef, DataError>,
    ) -> Result<ArrayRef, DataError> {
        if let Some(array) = self.lock().get(key) {
            return Ok(array);
        }
        let array = load()?;
        Ok(self.lock().put(key, array))
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while holding the lock leaves the maps consistent: each change is whole.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Inner {
    fn touch(&mut self) -> u64 {
        self.tick += 1;
        self.tick
    }

    fn get(&mut self, key: ChunkKey) -> Option<ArrayRef> {
        let tick = self.touch();
        let entry = self.entries.get_mut(&key)?;
        self.by_use.remove(&entry.tick);
        entry.tick = tick;
        self.by_use.insert(tick, key);
        Some(entry.array.clone())
    }

    /// Keeps `array` as `key` if it fits the budget, dropping the least recently used to
    /// make room; the array kept under `key` (another thread's, if it came first).
    fn put(&mut self, key: ChunkKey, array: ArrayRef) -> ArrayRef {
        if let Some(kept) = self.get(key) {
            return kept;
        }
        let bytes = array.get_array_memory_size() as u64;
        if bytes > self.budget {
            return array;
        }
        while self.used + bytes > self.budget {
            let Some((_, oldest)) = self.by_use.pop_first() else {
                break;
            };
            if let Some(gone) = self.entries.remove(&oldest) {
                self.used -= gone.bytes;
            }
        }
        let tick = self.touch();
        self.by_use.insert(tick, key);
        self.entries.insert(
            key,
            Entry {
                array: array.clone(),
                bytes,
                tick,
            },
        );
        self.used += bytes;
        array
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arrow_array::Int64Array;
    use std::sync::Arc;

    fn array(n: usize) -> ArrayRef {
        Arc::new(Int64Array::from(vec![7; n]))
    }

    #[test]
    fn the_least_recently_used_goes_first() {
        let size = array(1000).get_array_memory_size() as u64;
        let cache = ChunkCache::new(2 * size);
        let loads = std::cell::Cell::new(0);
        let get = |chunk| {
            cache
                .get_or_load((0, 0, chunk), || {
                    loads.set(loads.get() + 1);
                    Ok(array(1000))
                })
                .unwrap()
        };
        get(0);
        get(1);
        get(0); // 0 is now newer than 1
        get(2); // evicts 1
        assert_eq!(loads.get(), 3);
        get(0);
        assert_eq!(loads.get(), 3);
        get(1);
        assert_eq!(loads.get(), 4);
        assert!(cache.used_bytes() <= 2 * size);
    }

    #[test]
    fn a_store_forgotten_leaves_no_chunk_and_others_stay() {
        let dir = std::env::temp_dir().join(format!("ooxml-data-forget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache_dir = crate::CacheDir::new(dir.join("cache"), Limits::default()).unwrap();
        let open = |name: &str, text: &str| {
            let path = dir.join(name);
            std::fs::write(&path, text).unwrap();
            cache_dir
                .import_path(&path, &crate::Import::new(crate::Format::Csv))
                .unwrap()
                .store
        };
        let (a, b) = (open("a.csv", "n,m\n1,2\n"), open("b.csv", "n\n3\n"));
        let chunks = ChunkCache::new(1 << 20);
        for store in [&a, &b] {
            for column in 0..store.root().schema().fields().len() {
                store.root().column_chunk(column, 0, &chunks).unwrap();
            }
        }
        let before = chunks.used_bytes();
        let freed = chunks.forget(&a);
        assert!(freed > 0);
        assert_eq!(chunks.used_bytes(), before - freed);
        assert_eq!(chunks.forget(&a), 0);
        assert!(chunks.forget(&b) > 0);
        assert_eq!(chunks.used_bytes(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_chunk_larger_than_the_budget_is_handed_out_not_kept() {
        let cache = ChunkCache::new(16);
        let got = cache.get_or_load((0, 0, 0), || Ok(array(1000))).unwrap();
        assert_eq!(got.len(), 1000);
        assert_eq!(cache.used_bytes(), 0);
    }
}
