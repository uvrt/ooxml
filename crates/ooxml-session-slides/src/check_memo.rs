//! Owns: a deck's memo of its checks ([`CheckMemos`]): the facts `check` found of the
//! newest version it was asked of, kept by what each asked under the session's cache
//! budget, and handed to one call as that version's memo ([`VersionMemo`]). A newer version
//! drops what the one before kept; a call reading an older version is neither answered nor
//! kept, so no version is ever answered with another's facts.
//!
//! Must not: measure (the check does), or know what a key says.

use ooxml_derive::{CacheBudget, Memo, Weigh};
use ooxml_tools_slides::CheckMemo;
use serde_json::{Map, Value};
use std::sync::{Arc, Mutex, PoisonError};

/// A check's facts, weighed by their size as JSON.
#[derive(Clone)]
struct Kept(Arc<Map<String, Value>>);

impl Weigh for Kept {
    fn weight(&self) -> usize {
        // the facts as text: a fair measure of what the map holds
        serde_json::to_vec(&*self.0).map_or(0, |bytes| bytes.len())
    }
}

/// What the memo holds: the version (the store's sequence number) its facts are of.
struct Held {
    seq: u64,
    facts: Memo<String, Kept>,
}

/// A deck's memo of its checks.
pub(crate) struct CheckMemos {
    held: Mutex<Held>,
}

impl CheckMemos {
    /// An empty memo reserving from `budget`.
    pub(crate) fn new(budget: Arc<dyn CacheBudget>) -> CheckMemos {
        CheckMemos {
            held: Mutex::new(Held {
                seq: 0,
                facts: Memo::new(budget),
            }),
        }
    }

    /// The memo of the version numbered `seq` in the store.
    pub(crate) fn at(&self, seq: u64) -> VersionMemo<'_> {
        VersionMemo { memos: self, seq }
    }

    /// The memo held, moved on to `seq` where that is newer (what the version before kept
    /// dropped); `None` where `seq` is older than the version held.
    fn with<T>(&self, seq: u64, use_it: impl FnOnce(&mut Memo<String, Kept>) -> T) -> Option<T> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if seq > held.seq {
            held.facts.clear();
            held.seq = seq;
        }
        (seq == held.seq).then(|| use_it(&mut held.facts))
    }
}

/// One version's memo, as a call reading it is handed it.
pub(crate) struct VersionMemo<'a> {
    memos: &'a CheckMemos,
    seq: u64,
}

impl CheckMemo for VersionMemo<'_> {
    fn get(&self, key: &str) -> Option<Arc<Map<String, Value>>> {
        self.memos
            .with(self.seq, |facts| facts.get(&key.to_owned()))
            .flatten()
            .map(|kept| kept.0)
    }

    fn put(&self, key: String, facts: Arc<Map<String, Value>>) {
        self.memos.with(self.seq, |memo| memo.insert(key, Kept(facts)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ooxml_derive::Limit;

    fn facts(said: &str) -> Arc<Map<String, Value>> {
        let mut out = Map::new();
        out.insert("said".into(), Value::from(said));
        Arc::new(out)
    }

    #[test]
    fn a_version_is_answered_with_its_own_facts_only() {
        let memos = CheckMemos::new(Arc::new(Limit::new(1 << 20)));
        memos.at(3).put("all".into(), facts("v3"));
        assert_eq!(memos.at(3).get("all"), Some(facts("v3")));
        // an edit made version 4: the facts of 3 are gone, never served for 4
        assert_eq!(memos.at(4).get("all"), None);
        memos.at(4).put("all".into(), facts("v4"));
        // a call still reading 3 is neither answered nor kept
        assert_eq!(memos.at(3).get("all"), None);
        memos.at(3).put("all".into(), facts("v3 again"));
        assert_eq!(memos.at(4).get("all"), Some(facts("v4")));
    }
}
