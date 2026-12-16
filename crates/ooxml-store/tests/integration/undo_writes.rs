//! An undo writes what its changes write, on every path: a made-up document whose inverse
//! changes write a key the step did not (as Word keys a block put back with its neighbours),
//! and a transaction prepared before the undo that read that key is prepared again rather
//! than committed by rebase on what it read (lane p5-flake: the Word undo seeds' Entangled).
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::still;
use ooxml_store::{Caller, DocModel, KeySet, Store, StoreConfig};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Values by key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Cells(Arc<BTreeMap<u32, i64>>);

/// `key` gets `value`; it also writes `beside` (only an inverse names one).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Put {
    key: u32,
    value: i64,
    beside: Option<u32>,
}

#[derive(Debug, thiserror::Error)]
#[error("never")]
struct Never;

/// The key an inverse of a change to `key` also writes.
fn beside(key: u32) -> u32 {
    key + 100
}

impl DocModel for Cells {
    type Key = u32;
    type Change = Put;
    type Error = Never;
    type Setup = ();
    type Delta = ();

    fn delta(_: &Self, _: &Self) {}

    fn apply(&mut self, change: &Put) -> Result<(), Never> {
        Arc::make_mut(&mut self.0).insert(change.key, change.value);
        Ok(())
    }

    fn inverse(&self, change: &Put) -> Result<Put, Never> {
        Ok(Put {
            key: change.key,
            value: self.0.get(&change.key).copied().unwrap_or(0),
            beside: Some(beside(change.key)),
        })
    }

    fn agrees(&self, other: &Self, keys: &KeySet<u32>) -> bool {
        match keys.keys() {
            Some(keys) => keys.iter().all(|k| self.0.get(k) == other.0.get(k)),
            None => self == other,
        }
    }

    fn written(change: &Put, into: &mut KeySet<u32>) {
        into.insert(change.key);
        if let Some(key) = change.beside {
            into.insert(key);
        }
    }
}

fn put(store: &Store<Cells>, key: u32, value: i64) -> ooxml_store::Seq {
    let mut tx = store.begin(&());
    tx.write(Put {
        key,
        value,
        beside: None,
    })
    .unwrap();
    store.commit(&Caller::named("one"), tx).unwrap().version.seq()
}

/// A step on key 1 undone while a transaction that read key 101 (beside it) and wrote key 5
/// was prepared: `newer` steps on another key published in between (the undo moved past
/// them) or none (the undo exact). The transaction conflicts either way.
fn prepared_across_an_undo(newer: usize) {
    let store = Store::new(Cells::default(), StoreConfig::default(), still());
    let step = put(&store, 1, 10);
    for n in 0..newer {
        put(&store, 2, i64::try_from(n).unwrap());
    }
    let mut tx = store.begin(&());
    tx.read(beside(1));
    tx.write(Put {
        key: 5,
        value: 50,
        beside: None,
    })
    .unwrap();
    let undone = store.undo_step(step, &KeySet::new()).unwrap();
    assert!(
        undone.writes.keys().unwrap().contains(&beside(1)),
        "{:?}",
        undone.writes
    );
    assert!(
        store.commit(&Caller::named("two"), tx).is_none(),
        "{newer} newer steps: a read of what the undo wrote is a conflict"
    );
}

#[test]
fn an_exact_undo_writes_what_its_inverses_write() {
    prepared_across_an_undo(0);
}

#[test]
fn an_undo_moved_past_later_steps_writes_what_its_inverses_write() {
    prepared_across_an_undo(2);
}
