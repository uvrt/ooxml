//! A step keeps its changes pinned to what they drew where it was committed
//! ([`DocModel::pin`]): a scoped undo that takes out an earlier step rebuilds the later
//! steps' states with the ids they first drew, so a later exact take-out publishes no block
//! renamed. A model with the default pin (none) rebuilds them as its changes say, drawing
//! anew where they draw: the store adds nothing of its own.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common;

use common::still;
use ooxml_store::{Caller, Command, DocModel, Error, KeySet, Snapshot, Store, StoreConfig, Txn};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Named blocks in slots, each named by an id drawn from a ledger where the block is added
/// (as Word draws a paragraph's textId where a splice is applied). `PIN`: whether the model
/// pins what it draws ([`DocModel::pin`]) or keeps the default.
#[derive(Debug, Clone, Default)]
struct Blocks<const PIN: bool> {
    slots: Arc<BTreeMap<u8, (u64, String)>>,
    ledger: Arc<BTreeSet<u64>>,
}

impl<const PIN: bool> Blocks<PIN> {
    fn id(&self, slot: u8) -> Option<u64> {
        self.slots.get(&slot).map(|(id, _)| *id)
    }

    fn next(&self) -> u64 {
        self.ledger.iter().next_back().map_or(1, |id| id + 1)
    }
}

#[derive(Debug, Clone)]
enum Change {
    /// A block put in `slot`: named `id`, or by the next id the ledger gives where applied.
    Add { slot: u8, text: String, id: Option<u64> },
    /// The slot as given (an inverse).
    Put { slot: u8, block: Option<(u64, String)> },
}

#[derive(Debug, thiserror::Error)]
#[error("never")]
struct Never;

impl<const PIN: bool> DocModel for Blocks<PIN> {
    type Key = u8;
    type Change = Change;
    type Error = Never;
    type Setup = ();
    type Delta = ();

    fn delta(_: &Self, _: &Self) {}

    fn apply(&mut self, change: &Change) -> Result<(), Never> {
        match change {
            Change::Add { slot, text, id } => {
                let id = id.unwrap_or_else(|| self.next());
                Arc::make_mut(&mut self.ledger).insert(id);
                Arc::make_mut(&mut self.slots).insert(*slot, (id, text.clone()));
            }
            Change::Put { slot, block } => {
                let slots = Arc::make_mut(&mut self.slots);
                match block {
                    Some(block) => slots.insert(*slot, block.clone()),
                    None => slots.remove(slot),
                };
            }
        }
        Ok(())
    }

    fn inverse(&self, change: &Change) -> Result<Change, Never> {
        let slot = match change {
            Change::Add { slot, .. } | Change::Put { slot, .. } => *slot,
        };
        Ok(Change::Put {
            slot,
            block: self.slots.get(&slot).cloned(),
        })
    }

    fn pin(&self, change: &Change) -> Result<Change, Never> {
        Ok(match change {
            Change::Add { slot, text, id: None } if PIN => Change::Add {
                slot: *slot,
                text: text.clone(),
                id: Some(self.next()),
            },
            _ => change.clone(),
        })
    }

    // exact, and so checked by debug builds, only where it pins: unpinned, an exact take-out
    // publishes a rewritten state whose ids its change set does not make (the defect)
    const AGREES_EXACTLY: bool = PIN;

    fn agrees(&self, other: &Self, keys: &KeySet<u8>) -> bool {
        match keys.keys() {
            Some(keys) => keys.iter().all(|k| self.slots.get(k) == other.slots.get(k)),
            None => self.slots == other.slots,
        }
    }

    fn written(change: &Change, into: &mut KeySet<u8>) {
        match change {
            Change::Add { slot, .. } | Change::Put { slot, .. } => into.insert(*slot),
        }
    }

    fn carry(&mut self, head: &Self) {
        let mut ledger = (*self.ledger).clone();
        ledger.extend(head.ledger.iter().copied());
        self.ledger = Arc::new(ledger);
    }
}

struct Add(u8, &'static str);

impl<const PIN: bool> Command<Blocks<PIN>> for Add {
    type Out = ();
    type Error = Error<Blocks<PIN>>;

    fn validate(&self, _doc: &Blocks<PIN>) -> Result<(), Error<Blocks<PIN>>> {
        Ok(())
    }

    fn prepare(&self, tx: &mut Txn<'_, Blocks<PIN>>) -> Result<(), Error<Blocks<PIN>>> {
        tx.write(Change::Add {
            slot: self.0,
            text: self.1.to_owned(),
            id: None,
        })
    }
}

/// Three writers add a block each; the first one's step is taken out from under the other
/// two, then the newest is taken out exactly (its rewritten "before" published as it is).
/// The ids slot 1 holds: at its commit, after the first take-out, after the second.
fn slot_one_ids<const PIN: bool>() -> [Option<u64>; 3] {
    let store = Store::new(Blocks::<PIN>::default(), StoreConfig::default(), still());
    let first = store.run(&Caller::named("a"), &Add(0, "alpha")).unwrap().version.seq();
    let second = store.run(&Caller::named("b"), &Add(1, "beta")).unwrap().version;
    let third = store.run(&Caller::named("c"), &Add(2, "gamma")).unwrap().version.seq();
    let committed = second.doc().id(1);
    let out = store.undo_step(first, &KeySet::new()).unwrap().version;
    assert_eq!(out.doc().id(0), None);
    let exact: Snapshot<Blocks<PIN>> = store.undo_step(third, &KeySet::new()).unwrap().version;
    assert_eq!(exact.doc().id(2), None);
    assert_eq!(store.taken_out().len(), 2);
    [committed, out.doc().id(1), exact.doc().id(1)]
}

#[test]
fn a_take_out_keeps_the_ids_later_steps_first_drew() {
    // slot 1's block drew 2 at its commit; the take-outs keep it so named
    assert_eq!(slot_one_ids::<true>(), [Some(2), Some(2), Some(2)]);
}

#[test]
fn the_default_pin_rebuilds_as_the_changes_say() {
    // without a pin the rewrite applies the step's changes as committed: the id is drawn
    // anew on the rewritten state (from the head's ledger, 1 to 3 given), and the exact
    // take-out publishes it -- what a model that draws where a change is applied must pin
    assert_eq!(slot_one_ids::<false>(), [Some(2), Some(2), Some(4)]);
}

/// An exact undo's change set is the step's inverses as made at its commit while its
/// "before" is the version they were made on, and its pinned changes' inverses once a
/// take-out rewrote it: debug builds check the first are the second's
/// (`history::same_inverses`). Either way the undo brings back the "before".
#[test]
fn an_exact_undo_takes_back_the_pinned_changes() {
    let store = Store::new(Blocks::<true>::default(), StoreConfig::default(), still());
    let first = store.run(&Caller::named("a"), &Add(0, "alpha")).unwrap().version.seq();
    store.run(&Caller::named("b"), &Add(1, "beta")).unwrap();
    // the step's own "before": its inverses as committed
    let undone = store.undo().unwrap().version;
    assert_eq!((undone.doc().id(0), undone.doc().id(1)), (Some(1), None));
    let redone = store.redo().unwrap().version;
    assert_eq!(redone.doc().id(1), Some(2));
    // b's "before" rewritten by a's take-out: its pinned changes' inverses there
    let out = store.undo_step(first, &KeySet::new()).unwrap().version;
    assert_eq!((out.doc().id(0), out.doc().id(1)), (None, Some(2)));
    let undone = store.undo().unwrap().version;
    assert_eq!((undone.doc().id(0), undone.doc().id(1)), (None, None));
    let redone = store.redo().unwrap().version;
    assert_eq!(redone.doc().id(1), Some(2));
}
