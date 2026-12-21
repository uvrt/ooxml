//! Owns: [`PartMap`], a small persistent sorted map from part name to a value: entries in
//! sorted chunks of at most [`CHUNK_MAX`], shared between versions, so a version that
//! changes one part copies one chunk and the list of chunks, not the package's every entry.
//!
//! Must not: know what the values are.
//!
//! (A persistent map crate was considered: imbl, the approved candidate, is MPL-2.0, which
//! the licence policy of design section 2.7 does not allow for a dependency.)

use std::sync::Arc;

/// Most entries in a chunk; a chunk that grows past it is split in two.
const CHUNK_MAX: usize = 32;

type Chunk<V> = Arc<[(Arc<str>, V)]>;

/// A persistent sorted map from names to `V`.
#[derive(Debug, Clone)]
pub(crate) struct PartMap<V> {
    chunks: Arc<[Chunk<V>]>,
}

impl<V> Default for PartMap<V> {
    fn default() -> Self {
        PartMap { chunks: Arc::new([]) }
    }
}

impl<V: Clone> PartMap<V> {
    /// The chunk that holds `key`, or would: the last whose first key is not after it.
    fn chunk_of(&self, key: &str) -> usize {
        self.chunks
            .partition_point(|c| c.first().is_some_and(|(k, _)| &**k <= key))
            .saturating_sub(1)
    }

    /// The value of `key`.
    pub(crate) fn get(&self, key: &str) -> Option<&V> {
        let chunk = self.chunks.get(self.chunk_of(key))?;
        let at = chunk.binary_search_by(|(k, _)| (**k).cmp(key)).ok()?;
        chunk.get(at).map(|(_, v)| v)
    }

    /// Whether `key` is in the map.
    pub(crate) fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Every entry, in key order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&str, &V)> {
        self.chunks.iter().flat_map(|c| c.iter().map(|(k, v)| (&**k, v)))
    }

    /// The entries in which this map and `other` may differ, in key order: each key of
    /// either that is not in a chunk the two share, with its value here and in `other`
    /// (`None` where that map has no such key). A shared chunk is skipped unread, so two
    /// versions of one map are compared at the cost of the chunks the changes between them
    /// copied; an entry returned may still hold an equal value in both.
    pub(crate) fn differing<'a>(&'a self, other: &'a PartMap<V>) -> Vec<(&'a str, Option<&'a V>, Option<&'a V>)> {
        let mut out = Vec::new();
        let (mut mine, mut theirs) = (Cursor::new(&self.chunks), Cursor::new(&other.chunks));
        loop {
            if let (Some(a), Some(b)) = (mine.whole_chunk(), theirs.whole_chunk()) {
                if Arc::ptr_eq(a, b) {
                    mine.skip_chunk();
                    theirs.skip_chunk();
                    continue;
                }
            }
            match (mine.entry(), theirs.entry()) {
                (None, None) => break,
                (Some((k, v)), None) => {
                    out.push((&**k, Some(v), None));
                    mine.step();
                }
                (None, Some((k, v))) => {
                    out.push((&**k, None, Some(v)));
                    theirs.step();
                }
                (Some((ka, va)), Some((kb, vb))) => match ka.cmp(kb) {
                    std::cmp::Ordering::Less => {
                        out.push((&**ka, Some(va), None));
                        mine.step();
                    }
                    std::cmp::Ordering::Greater => {
                        out.push((&**kb, None, Some(vb)));
                        theirs.step();
                    }
                    std::cmp::Ordering::Equal => {
                        out.push((&**ka, Some(va), Some(vb)));
                        mine.step();
                        theirs.step();
                    }
                },
            }
        }
        out
    }

    /// A map of `entries` built at once (a package as opened): sorted, in chunks of half
    /// [`CHUNK_MAX`] (room to grow, as a split leaves them), without the chunk copied per
    /// entry that [`PartMap::insert`] makes. `Err` with the first key given twice.
    pub(crate) fn from_entries(mut entries: Vec<(String, V)>) -> Result<PartMap<V>, String> {
        entries.sort_by(|(a, _), (b, _)| a.cmp(b));
        if let Some(twice) = entries
            .windows(2)
            .find(|w| w.first().map(|e| &e.0) == w.get(1).map(|e| &e.0))
        {
            return Err(twice.first().map(|e| e.0.clone()).unwrap_or_default());
        }
        let mut chunks: Vec<Chunk<V>> = Vec::with_capacity(entries.len().div_ceil(CHUNK_MAX / 2));
        let mut entries = entries.into_iter().map(|(k, v)| (Arc::<str>::from(k), v)).peekable();
        while entries.peek().is_some() {
            chunks.push(entries.by_ref().take(CHUNK_MAX / 2).collect());
        }
        Ok(PartMap { chunks: chunks.into() })
    }

    /// This map with `key` set to `value`, and the value it replaced.
    pub(crate) fn insert(&self, key: &str, value: V) -> (PartMap<V>, Option<V>) {
        let ci = self.chunk_of(key);
        let mut entries: Vec<(Arc<str>, V)> = self.chunks.get(ci).map(|c| c.to_vec()).unwrap_or_default();
        let old = match entries.binary_search_by(|(k, _)| (**k).cmp(key)) {
            Ok(i) => entries.get_mut(i).map(|slot| std::mem::replace(&mut slot.1, value)),
            Err(i) => {
                entries.insert(i, (Arc::from(key), value));
                None
            }
        };
        let replacement: Vec<Chunk<V>> = if entries.len() > CHUNK_MAX {
            let tail = entries.split_off(entries.len() / 2);
            vec![entries.into(), tail.into()]
        } else {
            vec![entries.into()]
        };
        (self.with_chunks(ci, replacement), old)
    }

    /// This map without `key`, and the value removed; `None` when it has no `key`.
    pub(crate) fn remove(&self, key: &str) -> Option<(PartMap<V>, V)> {
        let ci = self.chunk_of(key);
        let mut entries = self.chunks.get(ci)?.to_vec();
        let at = entries.binary_search_by(|(k, _)| (**k).cmp(key)).ok()?;
        let (_, value) = entries.remove(at);
        let replacement = if entries.is_empty() {
            Vec::new()
        } else {
            vec![entries.into()]
        };
        Some((self.with_chunks(ci, replacement), value))
    }

    /// The chunk list with chunk `ci` replaced by `replacement` (it is appended when the
    /// map is empty).
    fn with_chunks(&self, ci: usize, replacement: Vec<Chunk<V>>) -> PartMap<V> {
        let end = (ci + 1).min(self.chunks.len());
        let chunks: Vec<Chunk<V>> = self
            .chunks
            .iter()
            .take(ci)
            .cloned()
            .chain(replacement)
            .chain(self.chunks.iter().skip(end).cloned())
            .collect();
        PartMap { chunks: chunks.into() }
    }
}

/// A place in a map's entries, walked in key order: a chunk and an entry in it.
struct Cursor<'a, V> {
    chunks: &'a [Chunk<V>],
    chunk: usize,
    at: usize,
}

impl<'a, V> Cursor<'a, V> {
    fn new(chunks: &'a [Chunk<V>]) -> Cursor<'a, V> {
        let mut cursor = Cursor {
            chunks,
            chunk: 0,
            at: 0,
        };
        cursor.settle();
        cursor
    }

    /// Past the end of an exhausted (or empty) chunk, to the next entry's.
    fn settle(&mut self) {
        while self.chunks.get(self.chunk).is_some_and(|c| self.at >= c.len()) {
            self.chunk += 1;
            self.at = 0;
        }
    }

    /// The chunk it stands at the start of, where it does.
    fn whole_chunk(&self) -> Option<&'a Chunk<V>> {
        if self.at == 0 {
            self.chunks.get(self.chunk)
        } else {
            None
        }
    }

    fn entry(&self) -> Option<&'a (Arc<str>, V)> {
        self.chunks.get(self.chunk)?.get(self.at)
    }

    fn step(&mut self) {
        self.at += 1;
        self.settle();
    }

    fn skip_chunk(&mut self) {
        self.chunk += 1;
        self.at = 0;
        self.settle();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn behaves_as_a_sorted_map_and_shares_versions() {
        let mut map: PartMap<usize> = PartMap::default();
        let mut model = BTreeMap::new();
        let mut versions = Vec::new();
        for i in 0..500usize {
            let key = format!("part{:03}", (i * 7919) % 300);
            if i % 5 == 4 {
                let removed = map.remove(&key);
                assert_eq!(removed.as_ref().map(|(_, v)| *v), model.remove(&key));
                if let Some((m, _)) = removed {
                    map = m;
                }
            } else {
                let (m, old) = map.insert(&key, i);
                assert_eq!(old, model.insert(key.clone(), i));
                map = m;
            }
            versions.push((map.clone(), model.clone()));
        }
        for (m, model) in versions.iter().step_by(37) {
            let got: Vec<(String, usize)> = m.iter().map(|(k, v)| (k.to_owned(), *v)).collect();
            let want: Vec<(String, usize)> = model.iter().map(|(k, v)| (k.clone(), *v)).collect();
            assert_eq!(got, want);
            for (k, v) in model {
                assert_eq!(m.get(k), Some(v));
            }
            assert!(!m.contains_key("absent"));
        }
    }

    #[test]
    fn a_map_built_at_once_is_the_map_inserted_entry_by_entry() {
        let keys: Vec<String> = (0..300usize).map(|i| format!("part{:03}", (i * 7919) % 300)).collect();
        let built = PartMap::from_entries(keys.iter().enumerate().map(|(i, k)| (k.clone(), i)).collect()).unwrap();
        let mut inserted: PartMap<usize> = PartMap::default();
        for (i, k) in keys.iter().enumerate() {
            inserted = inserted.insert(k, i).0;
        }
        let all = |m: &PartMap<usize>| m.iter().map(|(k, v)| (k.to_owned(), *v)).collect::<Vec<_>>();
        assert_eq!(all(&built), all(&inserted));
        // it grows, shrinks and compares as any other map
        let (grown, _) = built.insert("part150a", 7);
        assert_eq!(grown.get("part150a"), Some(&7));
        let names: Vec<&str> = grown
            .differing(&built)
            .into_iter()
            .map(|(k, ..)| k)
            .filter(|k| *k == "part150a")
            .collect();
        assert_eq!(names, ["part150a"]);
        assert_eq!(PartMap::<usize>::from_entries(Vec::new()).unwrap().iter().count(), 0);
        let twice = PartMap::from_entries(vec![("b".to_owned(), 1), ("a".to_owned(), 2), ("b".to_owned(), 3)]);
        assert_eq!(twice.err().as_deref(), Some("b"));
    }

    #[test]
    fn differing_names_every_entry_not_shared() {
        let mut map: PartMap<usize> = PartMap::default();
        let mut versions = Vec::new();
        for i in 0..400usize {
            let key = format!("part{:03}", (i * 7919) % 250);
            map = if i % 6 == 5 {
                map.remove(&key).map_or(map, |(m, _)| m)
            } else {
                map.insert(&key, i).0
            };
            versions.push(map.clone());
        }
        for (a, b) in versions
            .iter()
            .zip(versions.iter().skip(1))
            .chain([(&versions[10], &versions[390])])
        {
            let found = a.differing(b);
            let keys: Vec<&str> = found.iter().map(|(k, _, _)| *k).collect();
            let mut sorted = keys.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(keys, sorted, "in key order, once each");
            for (k, mine, theirs) in &found {
                assert_eq!((*mine, *theirs), (a.get(k), b.get(k)));
            }
            // every key whose value differs, or that one map lacks, is named
            let all: BTreeSet<&str> = a.iter().chain(b.iter()).map(|(k, _)| k).collect();
            for k in all {
                if a.get(k) != b.get(k) {
                    assert!(keys.contains(&k), "{k} differs and is named");
                }
            }
        }
        // one version against the next copies one chunk's entries at most
        let (a, b) = (&versions[200], &versions[201]);
        assert!(a.differing(b).len() <= 2 * CHUNK_MAX, "shared chunks are skipped");
        assert!(a.differing(a).is_empty());
    }
}
