//! What a refused command drew, kept without a step ([`Store::keep`]): a made-up document
//! with a value and a ledger of ids drawn, which no step takes back. The draw is published
//! with the head's number and no step, undo and redo keep it, a transaction that read the
//! ledger before it is prepared again, and a change that a step takes back is not kept.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::still;
use ooxml_store::{Caller, Command, DocModel, Error, KeySet, Store, StoreConfig, StoreError, Txn, TxnOwner};
use std::collections::BTreeSet;
use std::sync::Arc;

/// A value, and the ids drawn so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Drawn {
    value: i64,
    ledger: Arc<BTreeSet<u64>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Value,
    Ledger,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Change {
    Set(i64),
    Draw(u64),
    /// Draws taken back: what an inverse of a draw is (nothing).
    Nothing,
}

#[derive(Debug, thiserror::Error)]
#[error("never")]
struct Never;

impl DocModel for Drawn {
    type Key = Key;
    type Change = Change;
    type Error = Never;
    type Setup = ();
    type Delta = ();

    fn delta(_: &Self, _: &Self) {}

    fn apply(&mut self, change: &Change) -> Result<(), Never> {
        match change {
            Change::Set(value) => self.value = *value,
            Change::Draw(id) => {
                Arc::make_mut(&mut self.ledger).insert(*id);
            }
            Change::Nothing => {}
        }
        Ok(())
    }

    fn inverse(&self, change: &Change) -> Result<Change, Never> {
        Ok(match change {
            Change::Set(_) => Change::Set(self.value),
            Change::Draw(_) | Change::Nothing => Change::Nothing,
        })
    }

    fn agrees(&self, other: &Self, keys: &KeySet<Key>) -> bool {
        // the ledger is kept: only the value is compared
        !keys.contains(&Key::Value) || self.value == other.value
    }

    fn written(change: &Change, into: &mut KeySet<Key>) {
        match change {
            Change::Set(_) => into.insert(Key::Value),
            Change::Draw(_) => into.insert(Key::Ledger),
            Change::Nothing => {}
        }
    }

    fn merged(change: &Change, into: &mut KeySet<Key>) {
        if let Change::Draw(_) = change {
            into.insert(Key::Ledger);
        }
    }

    fn kept(key: &Key) -> bool {
        *key == Key::Ledger
    }

    fn carry(&mut self, head: &Self) {
        let mut ledger = (*self.ledger).clone();
        ledger.extend(head.ledger.iter().copied());
        self.ledger = Arc::new(ledger);
    }
}

/// Set the value and draw the next id, kept, as a tool's edit that makes something does.
struct Make(i64);

impl Command<Drawn> for Make {
    type Out = u64;
    type Error = Error<Drawn>;

    fn validate(&self, _doc: &Drawn) -> Result<(), Error<Drawn>> {
        Ok(())
    }

    fn prepare(&self, tx: &mut Txn<'_, Drawn>) -> Result<u64, Error<Drawn>> {
        tx.read(Key::Ledger);
        // (the working version: a batch's earlier op may have drawn)
        let id = next_id(tx.doc());
        tx.keep(Change::Draw(id))?;
        tx.write(Change::Set(self.0))?;
        Ok(id)
    }
}

/// The lowest id the ledger has not drawn, from 1.
fn next_id(doc: &Drawn) -> u64 {
    (1..).find(|id| !doc.ledger.contains(id)).unwrap()
}

fn store() -> Store<Drawn> {
    Store::new(Drawn::default(), StoreConfig::default(), still())
}

#[test]
fn a_draw_kept_has_the_heads_number_and_no_step_and_undo_and_redo_keep_it() {
    let store = store();
    let w = Caller::named("w");
    assert_eq!(store.run(&w, &Make(10)).unwrap().out, 1);
    let head = store.snapshot();
    assert_eq!(head.number(), 1);
    let kept = store.keep(vec![Change::Draw(2)]).unwrap().unwrap();
    assert_eq!(kept.number(), 1, "no new version for a caller");
    assert!(kept.seq() > head.seq());
    assert_eq!(store.steps().len(), 1, "no step");
    assert!(kept.doc().ledger.contains(&2));
    // the next draw passes it
    assert_eq!(store.run(&w, &Make(20)).unwrap().out, 3);
    store.undo().unwrap();
    store.undo().unwrap();
    let undone = store.snapshot();
    assert_eq!((undone.doc().value, undone.number()), (0, 0));
    assert_eq!(
        *undone.doc().ledger,
        BTreeSet::from([1, 2, 3]),
        "undo keeps every id drawn"
    );
    store.redo().unwrap();
    let redone = store.snapshot();
    assert_eq!(
        (redone.doc().value, redone.number()),
        (10, 1),
        "redo is exact past the kept draw"
    );
    assert_eq!(store.run(&w, &Make(30)).unwrap().out, 4);
}

#[test]
fn a_transaction_that_read_the_ledger_before_a_kept_draw_is_prepared_again() {
    let store = store();
    let mut tx = store.begin(&());
    tx.read(Key::Ledger);
    tx.write(Change::Draw(1)).unwrap();
    store.keep(vec![Change::Draw(1)]).unwrap();
    assert!(store.commit(&Caller::named("w"), tx).is_none(), "a conflict");
    assert_eq!(store.run(&Caller::named("w"), &Make(1)).unwrap().out, 2);
}

#[test]
fn only_a_ledgers_write_is_kept() {
    let store = store();
    let head = store.snapshot();
    match store.keep(vec![Change::Draw(1), Change::Set(5)]) {
        Err(StoreError::NotLedger { keys }) => assert_eq!(keys, KeySet::of([Key::Value])),
        other => panic!("{other:?}"),
    }
    assert!(Arc::ptr_eq(&store.snapshot(), &head), "nothing kept");
    assert!(store.keep(Vec::new()).unwrap().is_none());
    assert!(Arc::ptr_eq(&store.snapshot(), &head));
}

/// Draw the next id, kept, then refuse, as a tool's edit that fails after drawing does.
struct DrawThenRefuse;

impl Command<Drawn> for DrawThenRefuse {
    type Out = ();
    type Error = Error<Drawn>;

    fn validate(&self, _doc: &Drawn) -> Result<(), Error<Drawn>> {
        Ok(())
    }

    fn prepare(&self, tx: &mut Txn<'_, Drawn>) -> Result<(), Error<Drawn>> {
        tx.read(Key::Ledger);
        let id = next_id(tx.doc());
        tx.keep(Change::Draw(id))?;
        tx.write(Change::Set(99))?;
        Err(StoreError::NothingToUndo)
    }
}

#[test]
fn what_a_refused_command_kept_stays_drawn_and_nothing_else_does() {
    for optimistic_tries in [3, 0] {
        // (0: prepared behind the gate at once, the gate held as the draw is kept)
        let config = StoreConfig {
            optimistic_tries,
            ..StoreConfig::default()
        };
        let store = Store::new(Drawn::default(), config, still());
        let w = Caller::named("w");
        assert!(store.run(&w, &DrawThenRefuse).is_err());
        let head = store.snapshot();
        assert_eq!(
            (head.doc().value, head.number()),
            (0, 0),
            "its other writes are not kept"
        );
        assert_eq!(*head.doc().ledger, BTreeSet::from([1]));
        assert!(store.steps().is_empty());
        assert_eq!(store.run(&w, &Make(5)).unwrap().out, 2);
    }
}

#[test]
fn an_op_rolled_back_keeps_what_it_kept_and_a_refused_batch_keeps_every_ops() {
    let store = store();
    let w = Caller::named("w");
    // a batch: one op applies, one refuses; it commits
    store
        .run_txn(&w, &(), |tx| {
            tx.run_op(&Make(1))?;
            assert!(tx.run_op(&DrawThenRefuse).is_err());
            assert_eq!(tx.doc().value, 1, "the refused op's write taken back");
            assert_eq!(*tx.doc().ledger, BTreeSet::from([1, 2]), "its draw kept");
            Ok::<_, Error<Drawn>>(())
        })
        .unwrap();
    assert_eq!(*store.snapshot().doc().ledger, BTreeSet::from([1, 2]));
    // an atomic batch: one op applies, then the batch is refused: both draws kept
    let refused = store.run_txn(&w, &(), |tx| {
        tx.run_op(&Make(2))?;
        tx.run_op(&DrawThenRefuse)
    });
    assert!(refused.is_err());
    let head = store.snapshot();
    assert_eq!((head.doc().value, head.number()), (1, 1));
    assert_eq!(*head.doc().ledger, BTreeSet::from([1, 2, 3, 4]));
    assert_eq!(store.run(&w, &Make(3)).unwrap().out, 5);
}

#[test]
fn a_transaction_keeps_only_a_ledgers_write() {
    let store = store();
    let mut tx = store.begin(&());
    assert!(matches!(tx.keep(Change::Set(1)), Err(StoreError::NotLedger { .. })));
    assert!(tx.is_empty(), "nothing written");
}

#[test]
fn a_held_transaction_dropped_keeps_what_its_commands_kept() {
    let store = store();
    let w = Caller::named("w");
    let owner = TxnOwner::new(1);
    store.open_txn(owner, &()).unwrap();
    // a batch's ops in the held transaction: one makes, one draws and is rolled back
    store.in_txn(owner, |tx| tx.run_op(&Make(1)).unwrap()).unwrap();
    store
        .in_txn(owner, |tx| assert!(tx.run_op(&DrawThenRefuse).is_err()))
        .unwrap();
    assert!(store.drop_txn(owner));
    let head = store.snapshot();
    assert_eq!((head.doc().value, head.number()), (0, 0), "nothing else published");
    assert!(store.steps().is_empty());
    assert_eq!(*head.doc().ledger, BTreeSet::from([1, 2]), "both draws kept");
    assert_eq!(store.run(&w, &Make(5)).unwrap().out, 3);
}
