//! Another editor's commits (co-authoring refresh, `Store::receive`): a transaction prepared
//! before one that changed what it read is refused, not prepared again; a disjoint one is
//! rebased past it; the steps since its base that touch what it changed are handed back by
//! scoped undos, with every step entangled with them; plain undo and redo never take back
//! another editor's step and pass one only where they are not entangled with it.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common;

use common::{receive_widened, still, Adding, Cells, Change, DrawsThenRefused, Fail, Mix, Put, LEDGER, PLACED};
use ooxml_store::{Caller, DocModel, KeySet, Prepared, Received, Seq, StepInfo, Store, StoreConfig, StoreError, Txn};
use std::cell::Cell;

fn fresh() -> Store<Cells> {
    Store::new(Cells::default(), StoreConfig::default(), still())
}

fn put(store: &Store<Cells>, who: &str, cells: &[(u32, i64)]) -> Seq {
    store
        .run(&Caller::named(who), &Put(cells.to_vec()))
        .unwrap()
        .version
        .seq()
}

/// Another editor's commit of `cells`, made on `base`: it touches a step that wrote one of
/// them.
fn receive(store: &Store<Cells>, base: Seq, cells: &[(u32, i64)]) -> Result<Received<Cells>, Fail> {
    let keys = KeySet::of(cells.iter().map(|(cell, _)| *cell));
    store.receive(
        &Caller::foreign("Ada"),
        base,
        &(),
        |step: &StepInfo<u32>, _: &[std::sync::Arc<dyn ooxml_store::ReadPredicate<Cells>>]| {
            step.writes.intersects(&keys)
        },
        |tx: &mut Txn<'_, Cells>, _base| {
            for &(cell, value) in cells {
                tx.read(cell);
                tx.write(Change::Set(cell, Some(value)))?;
            }
            Ok(Prepared::Made)
        },
    )
}

/// A transaction reading `reads` and writing cell 9, during whose first preparation another
/// editor commits `theirs`.
fn prepared_across(store: &Store<Cells>, reads: &[u32], theirs: &[(u32, i64)]) -> Result<u32, Fail> {
    let first = Cell::new(true);
    let base = store.snapshot().seq();
    store
        .run_txn(&Caller::named("agent"), &(), |tx| {
            for &cell in reads {
                tx.read(cell);
            }
            tx.write(Change::Set(9, Some(1)))?;
            if first.replace(false) {
                receive(store, base, theirs)?;
            }
            Ok(())
        })
        .map(|done| done.attempts)
}

#[test]
fn a_transaction_that_read_what_another_editor_changed_is_refused_naming_it() {
    let store = fresh();
    put(&store, "agent", &[(1, 1), (2, 2)]);
    let refused = prepared_across(&store, &[1], &[(1, 10)]);
    match refused {
        Err(Fail::Store(StoreError::ForeignChange { editor, overlap, .. })) => {
            assert_eq!(&*editor, "Ada");
            assert_eq!(overlap, KeySet::of([1]));
        }
        other => panic!("not refused: {other:?}"),
    }
    assert_eq!(store.snapshot().doc().get(1), 10);
    assert_eq!(store.snapshot().doc().get(9), 0, "nothing of the refused transaction");
}

#[test]
fn a_disjoint_transaction_is_rebased_past_another_editors_commit() {
    let store = fresh();
    put(&store, "agent", &[(1, 1), (2, 2)]);
    let attempts = prepared_across(&store, &[2], &[(1, 10)]).unwrap();
    assert_eq!(attempts, 1, "rebased, not prepared again");
    let head = store.snapshot();
    assert_eq!((head.doc().get(1), head.doc().get(9)), (10, 1));
}

#[test]
fn steps_since_the_base_that_touch_it_are_handed_back_with_those_entangled() {
    let store = fresh();
    let base = put(&store, "a", &[(5, 5)]);
    let one = put(&store, "a", &[(1, 1)]);
    let two = put(&store, "b", &[(2, 2)]);
    // reads cell 1, which `one` wrote: entangled with it
    let three = store
        .run(
            &Caller::named("c"),
            &Mix {
                reads: vec![1],
                write: 3,
                add: 0,
                dawdle: false,
            },
        )
        .unwrap()
        .version
        .seq();
    let received = receive(&store, base, &[(1, 10)]).unwrap();
    let back: Vec<Seq> = received.handed_back.iter().map(|h| h.step.step).collect();
    assert_eq!(back, vec![three, one], "newest first, the entangled one with it");
    assert_eq!(&*received.handed_back[1].step.caller.clone().unwrap(), "a");
    let head = store.snapshot();
    assert_eq!(head.doc().get(1), 10, "theirs stands");
    assert_eq!(head.doc().get(2), 2, "a disjoint step stays");
    assert_eq!(head.doc().get(3), 0);
    assert!(store.steps().iter().any(|s| s.step == two));
    let theirs = store.steps().last().cloned().unwrap();
    assert!(theirs.foreign);
    assert_eq!(theirs.caller.as_deref(), Some("Ada"));
}

#[test]
fn a_base_the_store_no_longer_keeps_is_refused() {
    let store = Store::new(
        Cells::default(),
        StoreConfig {
            history_depth: 2,
            ..StoreConfig::default()
        },
        still(),
    );
    let old = put(&store, "a", &[(1, 1)]);
    for v in 0..4 {
        put(&store, "a", &[(2, v)]);
    }
    assert!(matches!(
        receive(&store, Seq(old.0 - 1), &[(1, 10)]),
        Err(Fail::Store(StoreError::NotKept { .. }))
    ));
}

#[test]
fn plain_undo_passes_another_editors_disjoint_step_and_redo_brings_it_back() {
    let store = fresh();
    put(&store, "a", &[(1, 1)]);
    let base = store.snapshot().seq();
    receive(&store, base, &[(2, 20)]).unwrap();
    store.undo().unwrap();
    let head = store.snapshot();
    assert_eq!((head.doc().get(1), head.doc().get(2)), (0, 20));
    assert!(matches!(store.undo(), Err(StoreError::NothingToUndo)));
    store.redo().unwrap();
    assert_eq!(store.snapshot().doc().get(1), 1);
}

#[test]
fn plain_undo_entangled_with_another_editors_step_is_refused() {
    let store = fresh();
    put(&store, "a", &[(1, 1)]);
    let base = store.snapshot().seq();
    receive(&store, base, &[(1, 10)]).unwrap();
    match store.undo() {
        Err(StoreError::ForeignChange { editor, overlap, .. }) => {
            assert_eq!(&*editor, "Ada");
            assert_eq!(overlap, KeySet::of([1]));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(store.snapshot().doc().get(1), 10, "nothing changed");
}

#[test]
fn another_editors_commit_keeps_plain_redo() {
    let store = fresh();
    put(&store, "a", &[(1, 1)]);
    store.undo().unwrap();
    let base = store.snapshot().seq();
    receive(&store, base, &[(2, 20)]).unwrap();
    store.redo().unwrap();
    let head = store.snapshot();
    assert_eq!((head.doc().get(1), head.doc().get(2)), (1, 20));
    // a commit of this session's drops what plain redo kept, as it drops plain redo
    store.undo().unwrap();
    put(&store, "a", &[(3, 3)]);
    assert!(matches!(store.redo(), Err(StoreError::NothingToRedo)));
}

#[test]
fn steps_writing_a_key_only_as_merges_are_not_entangled_by_it() {
    let store = fresh();
    let first = store.run(&Caller::named("a"), &Adding(1, 5)).unwrap().version.seq();
    store.run(&Caller::named("b"), &Adding(1, 7)).unwrap();
    // the first taken back past the second: each only added to the cell
    store.undo_step(first, &KeySet::new()).unwrap();
    assert_eq!(store.snapshot().doc().get(1), 7);
    // a plain write of it after a merge is entangled, as before
    let merged = store.run(&Caller::named("a"), &Adding(2, 1)).unwrap().version.seq();
    put(&store, "b", &[(2, 9)]);
    assert!(matches!(
        store.undo_step(merged, &KeySet::new()),
        Err(StoreError::Entangled { .. })
    ));
}

#[test]
fn another_editors_commit_hands_back_only_what_touches_it_past_merges() {
    let store = fresh();
    let base = store.snapshot().seq();
    // both add to cell 9 (a shared merge, as people listed), then each writes its own cell
    let one = store.run(&Caller::named("a"), &Adding(9, 1)).unwrap().version.seq();
    put(&store, "a", &[(1, 1)]);
    store.run(&Caller::named("b"), &Adding(9, 1)).unwrap();
    let two = put(&store, "b", &[(2, 2)]);
    let received = receive(&store, base, &[(2, 20)]).unwrap();
    let back: Vec<Seq> = received.handed_back.iter().map(|h| h.step.step).collect();
    assert_eq!(back, vec![two], "the adds to the shared cell tie no step to another");
    let _ = one;
    let head = store.snapshot();
    assert_eq!((head.doc().get(1), head.doc().get(2), head.doc().get(9)), (1, 20, 2));
}

/// Every cell holding `.0`, as a read by condition naming no keys.
#[derive(Debug)]
struct HoldingValue(i64);

impl ooxml_store::ReadPredicate<Cells> for HoldingValue {
    fn depends(&self, head: &Cells, key: &u32) -> bool {
        head.0.get(key) == Some(&self.0)
    }
}

/// Cell 50 set to how many cells hold `.0`, read by condition.
struct Counting(i64);

impl ooxml_store::Command<Cells> for Counting {
    type Out = ();
    type Error = Fail;

    fn validate(&self, _doc: &Cells) -> Result<(), Fail> {
        Ok(())
    }

    fn prepare(&self, tx: &mut Txn<'_, Cells>) -> Result<(), Fail> {
        tx.read_where(std::sync::Arc::new(HoldingValue(self.0)));
        let count = tx.doc().0.values().filter(|v| **v == self.0).count();
        for (cell, _) in tx.doc().0.clone().iter().filter(|(_, v)| **v == self.0) {
            tx.read(*cell);
        }
        tx.write(Change::Set(50, Some(i64::try_from(count).unwrap())))?;
        Ok(())
    }
}

#[test]
fn a_step_that_read_by_condition_is_tied_only_to_keys_that_meet_it() {
    let store = fresh();
    let other = put(&store, "a", &[(2, 8)]);
    let matching = put(&store, "a", &[(1, 7)]);
    store.run(&Caller::named("b"), &Counting(7)).unwrap();
    // cell 2 never held 7: the count does not rest on it
    store.undo_step(other, &KeySet::new()).unwrap();
    // cell 1 holds 7: the count rests on it
    assert!(matches!(
        store.undo_step(matching, &KeySet::new()),
        Err(StoreError::Entangled { .. })
    ));
}

#[test]
fn a_step_taken_back_once_what_another_editors_commit_touches_grew_is_taken_back_exactly() {
    // the first round takes back `two`; the second, `one`, whose undo cannot be moved past
    // what followed it: past `three`, taken back for it, and past `two` and its undo, taken
    // back in the first round. Only this receive's take-backs follow it then.
    let store = fresh();
    let base = store.snapshot().seq();
    let one = put(&store, "a", &[(PLACED, 1)]);
    let two = put(&store, "b", &[(2, 2)]);
    // an add, whose undo leaves the cell, at 0: the head never holds `one`'s "after" again
    let three = store.run(&Caller::named("c"), &Adding(3, 1)).unwrap().version.seq();
    let received = receive_widened(&store, base, &[(2, 20)], PLACED).unwrap();
    let back: Vec<Seq> = received.handed_back.iter().map(|h| h.step.step).collect();
    assert_eq!(back, vec![two, three, one]);
    let head = store.snapshot();
    assert_eq!(
        (head.doc().get(PLACED), head.doc().get(2), head.doc().get(3)),
        (0, 20, 0)
    );
}

#[test]
fn a_step_is_taken_back_exactly_after_an_older_step_was_taken_out() {
    // as above, after a scoped undo took out a step between `one` and `two`: the steps after
    // it, rewritten without it, are taken back as before, `one` exactly, and it stays out
    let store = fresh();
    let base = store.snapshot().seq();
    let one = put(&store, "a", &[(PLACED, 1)]);
    let zero = put(&store, "z", &[(9, 9)]);
    let two = put(&store, "b", &[(2, 2)]);
    let three = store.run(&Caller::named("c"), &Adding(3, 1)).unwrap().version.seq();
    store.undo_step(zero, &KeySet::new()).unwrap();
    let steps: Vec<Seq> = store.steps().iter().map(|s| s.step).collect();
    assert_eq!(steps, vec![one, two, three], "the later steps keep their names");
    let received = receive_widened(&store, base, &[(2, 20)], PLACED).unwrap();
    let back: Vec<Seq> = received.handed_back.iter().map(|h| h.step.step).collect();
    assert_eq!(back, vec![two, three, one]);
    let head = store.snapshot();
    assert_eq!(
        (
            head.doc().get(PLACED),
            head.doc().get(2),
            head.doc().get(3),
            head.doc().get(9)
        ),
        (0, 20, 0, 0)
    );
    stamps_cover_changes(&received, &head);
}

#[test]
fn a_take_back_from_under_later_steps_names_them_renumbered() {
    // `one` touches what Ada changed, `two` and `three` do not: taken back from under them,
    // they are renumbered as a scoped undo renumbers them, and the hand-back says so
    let store = fresh();
    let base = store.snapshot().seq();
    let one = put(&store, "a", &[(2, 1)]);
    let two = put(&store, "b", &[(5, 5)]);
    let three = put(&store, "c", &[(6, 6)]);
    let received = receive(&store, base, &[(2, 20)]).unwrap();
    assert_eq!(received.handed_back.len(), 1);
    let back = &received.handed_back[0];
    assert_eq!(back.step.step, one);
    let renumbered: Vec<(Seq, u64, u64)> = back.renumbered.iter().map(|r| (r.step, r.was, r.now)).collect();
    assert_eq!(renumbered, vec![(two, 2, 4), (three, 3, 5)]);
    let numbers: Vec<u64> = store.steps().iter().map(|s| s.number).collect();
    assert_eq!(numbers, vec![4, 5, 6], "the later steps, then Ada's");
}

#[test]
fn a_steps_versions_are_its_own_as_the_history_holds_them() {
    // each step undo can reach, by the version it made: the "before" and "after" its
    // listing numbers, rewritten by a take-back from under it; none for a step taken back
    let store = fresh();
    let base = store.snapshot().seq();
    let one = put(&store, "a", &[(2, 1)]);
    let two = put(&store, "b", &[(5, 5)]);
    receive(&store, base, &[(2, 20)]).unwrap();
    assert!(store.step_versions(one).is_none(), "taken back");
    for step in store.steps() {
        let (before, after) = store.step_versions(step.step).unwrap();
        assert_eq!((before.seq(), before.number()), (step.from, step.from_number));
        assert_eq!(after.number(), step.number);
    }
    let (_, after) = store.step_versions(two).unwrap();
    assert_ne!(after.seq(), two, "rewritten without the step taken back");
}

#[test]
fn a_step_is_taken_back_exactly_past_refused_calls_draws_and_keeps_them() {
    // as above, with two refused calls between the last step and the receive: their draws,
    // kept with no step, neither entangle the exact take-back of `one` nor are taken back
    let store = fresh();
    let base = store.snapshot().seq();
    let one = put(&store, "a", &[(PLACED, 1)]);
    let two = put(&store, "b", &[(2, 2)]);
    let three = store.run(&Caller::named("c"), &Adding(3, 1)).unwrap().version.seq();
    let w = Caller::named("w");
    assert!(store.run(&w, &DrawsThenRefused(LEDGER)).is_err());
    assert!(store.run(&w, &DrawsThenRefused(LEDGER + 1)).is_err());
    assert_eq!(store.steps().len(), 3, "the refused calls made no step");
    let received = receive_widened(&store, base, &[(2, 20)], PLACED).unwrap();
    let back: Vec<Seq> = received.handed_back.iter().map(|h| h.step.step).collect();
    assert_eq!(back, vec![two, three, one]);
    let head = store.snapshot();
    assert_eq!(
        (head.doc().get(PLACED), head.doc().get(2), head.doc().get(3)),
        (0, 20, 0)
    );
    assert_eq!(
        (head.doc().get(LEDGER), head.doc().get(LEDGER + 1)),
        (1, 1),
        "the draws stay"
    );
}

/// The versions' write stamps tell every key whose content changed: from each version a
/// step was handed back on, the keys stamped as written since it up to the head include every
/// cell the two hold differently (what a writer prepared on it is checked against).
fn stamps_cover_changes(received: &Received<Cells>, head: &ooxml_store::Snapshot<Cells>) {
    for h in &received.handed_back {
        let at = &h.version;
        let differ: Vec<u32> = Cells::delta(at.doc(), head.doc()).into_keys().collect();
        let stamped = head.keys_written_since(at.seq(), &KeySet::of(differ.iter().copied()));
        assert_eq!(
            stamped,
            KeySet::of(differ.iter().copied()),
            "since version {:?}",
            at.seq()
        );
    }
}

#[test]
fn a_step_taken_back_after_an_older_ones_undo_holds_none_of_its_content() {
    // `two` (it touches theirs) taken back first, `one`, whose undo cannot be moved, would
    // take back every later step first: `three`, whose undo cannot be moved past `two`'s, so
    // its "before" (with `two`) would be its take-back. Taken back newest first from the
    // start instead: `three`, `two`, `one`, none bringing back what an earlier one took out.
    let store = fresh();
    let base = store.snapshot().seq();
    let one = put(&store, "a", &[(PLACED, 1)]);
    let two = put(&store, "b", &[(2, 2)]);
    let three = put(&store, "c", &[(PLACED + 1, 3)]);
    let received = receive(&store, base, &[(PLACED, 10), (2, 20)]).unwrap();
    let back: Vec<Seq> = received.handed_back.iter().map(|h| h.step.step).collect();
    assert_eq!(back, vec![three, two, one]);
    let after_three = &received.handed_back[0].version;
    assert_eq!(after_three.doc().get(2), 2);
    let two_back = &received.handed_back[1].version;
    assert_eq!(two_back.doc().get(2), 0, "taking back `two` left it out");
    assert_eq!(two_back.doc().get(PLACED + 1), 0, "and `three` stays out");
    let head = store.snapshot();
    assert_eq!(
        (head.doc().get(PLACED), head.doc().get(2), head.doc().get(PLACED + 1)),
        (10, 20, 0)
    );
    stamps_cover_changes(&received, &head);
}

#[test]
fn every_version_a_take_back_made_is_stamped_with_what_changed_since() {
    // as above, `two` taken back for reading what `one` wrote: theirs writes only `one`'s
    // cell, so no later commit stamps cell 2 and the take-backs' own stamps must
    let store = fresh();
    let base = store.snapshot().seq();
    put(&store, "a", &[(PLACED, 1)]);
    let reads_one = Mix {
        reads: vec![PLACED],
        write: 2,
        add: 0,
        dawdle: false,
    };
    store.run(&Caller::named("b"), &reads_one).unwrap();
    put(&store, "c", &[(PLACED + 1, 3)]);
    let received = receive(&store, base, &[(PLACED, 10)]).unwrap();
    assert_eq!(received.handed_back.len(), 3);
    let head = store.snapshot();
    assert_eq!(
        (head.doc().get(PLACED), head.doc().get(2), head.doc().get(PLACED + 1)),
        (10, 0, 0)
    );
    stamps_cover_changes(&received, &head);
}

#[test]
fn an_undo_asked_for_inside_a_receive_is_refused_not_waited_for() {
    let store = fresh();
    put(&store, "a", &[(1, 1)]);
    let base = store.snapshot().seq();
    let asked = Cell::new(None);
    store
        .receive(
            &Caller::foreign("Ada"),
            base,
            &(),
            |_: &StepInfo<u32>, _: &[std::sync::Arc<dyn ooxml_store::ReadPredicate<Cells>>]| false,
            |tx: &mut Txn<'_, Cells>, _base| -> Result<Prepared, Fail> {
                asked.set(Some(matches!(store.undo(), Err(StoreError::InReceive))));
                tx.write(Change::Set(2, Some(20)))?;
                Ok(Prepared::Made)
            },
        )
        .unwrap();
    assert_eq!(asked.get(), Some(true));
    let head = store.snapshot();
    assert_eq!((head.doc().get(1), head.doc().get(2)), (1, 20), "nothing undone");
}

#[test]
fn an_undo_asked_for_during_a_receive_runs_after_it() {
    let store = fresh();
    put(&store, "a", &[(1, 1)]);
    let base = store.snapshot().seq();
    let (undone, theirs) = std::thread::scope(|scope| {
        let undoer = std::cell::RefCell::new(None);
        let received = store
            .receive(
                &Caller::foreign("Ada"),
                base,
                &(),
                |_: &StepInfo<u32>, _: &[std::sync::Arc<dyn ooxml_store::ReadPredicate<Cells>>]| false,
                |tx: &mut Txn<'_, Cells>, _base| -> Result<Prepared, Fail> {
                    let undo = scope.spawn(|| store.undo());
                    // (the undo waits for the receive, however long it takes from here)
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    undoer.replace(Some(undo));
                    tx.write(Change::Set(2, Some(20)))?;
                    Ok(Prepared::Made)
                },
            )
            .unwrap();
        let undone = undoer.into_inner().unwrap().join().unwrap().unwrap();
        (undone, received.committed.version.seq())
    });
    assert!(undone.version.seq() > theirs, "published after the receive");
    assert_eq!(undone.previous.seq(), theirs);
    let head = store.snapshot();
    assert_eq!(
        (head.doc().get(1), head.doc().get(2)),
        (0, 20),
        "theirs stays, ours undone"
    );
}

#[test]
fn a_state_that_moved_under_a_receive_is_refused_as_a_bug() {
    // nothing of the store's commits or undoes during a receive; renumbering the head, which
    // a tool layer does only as it opens a document, stands in for what never should
    let store = fresh();
    let base = store.snapshot().seq();
    let refused = store.receive(
        &Caller::foreign("Ada"),
        base,
        &(),
        |_: &StepInfo<u32>, _: &[std::sync::Arc<dyn ooxml_store::ReadPredicate<Cells>>]| false,
        |tx: &mut Txn<'_, Cells>, _base| -> Result<Prepared, Fail> {
            store.continue_numbers(0, 5).unwrap();
            tx.write(Change::Set(2, Some(20)))?;
            Ok(Prepared::Made)
        },
    );
    assert!(matches!(refused, Err(Fail::Store(StoreError::ReceiveMoved))));
    assert_eq!(store.snapshot().doc().get(2), 0, "nothing taken in");
}

/// One random step of a toy history: cells set, or a cell added to (a merge), some of them
/// cells whose changes cannot be moved.
fn random_step(rng: &mut common::Rng) -> Vec<Change> {
    let cell = |rng: &mut common::Rng| {
        let cell = 1 + u32::try_from(rng.below(6)).unwrap();
        if rng.below(3) == 0 {
            PLACED + cell
        } else {
            cell
        }
    };
    let value = i64::try_from(rng.below(9)).unwrap() + 1;
    (0..1 + rng.below(2))
        .map(|_| {
            let at = cell(rng);
            if rng.below(4) == 0 {
                Change::Add(at, value)
            } else {
                Change::Set(at, Some(value))
            }
        })
        .collect()
}

/// A step that makes `changes` as they are (adds as merges).
struct Steps(Vec<Change>);

impl ooxml_store::Command<Cells> for Steps {
    type Out = ();
    type Error = Fail;

    fn validate(&self, _doc: &Cells) -> Result<(), Fail> {
        Ok(())
    }

    fn prepare(&self, tx: &mut Txn<'_, Cells>) -> Result<(), Fail> {
        for change in &self.0 {
            if let Change::Set(cell, _) = change {
                tx.read(*cell);
            }
            tx.write(change.clone())?;
        }
        Ok(())
    }
}

#[test]
fn take_backs_over_random_histories_are_what_they_change() {
    // every version a receive makes is checked as it is made (the store's own debug check:
    // its change set is what it changed); here, the stamps from each hand-back to the head,
    // and the head: the steps not handed back, in order, then theirs
    for seed in 1..400u64 {
        let mut rng = common::Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let store = fresh();
        let base = store.snapshot().seq();
        let mut made = Vec::new();
        for _ in 0..2 + rng.below(6) {
            let changes = random_step(&mut rng);
            let step = store
                .run(&Caller::named("a"), &Steps(changes.clone()))
                .unwrap()
                .version
                .seq();
            made.push((step, changes));
        }
        let theirs: Vec<(u32, i64)> = (0..1 + rng.below(2))
            .map(|_| match random_step(&mut rng)[0] {
                Change::Set(cell, _) | Change::Add(cell, _) => (cell, 50),
                Change::All(_) => unreachable!(),
            })
            .collect();
        let received = if rng.below(2) == 0 {
            receive(&store, base, &theirs)
        } else {
            let grown = 1 + u32::try_from(rng.below(6)).unwrap();
            receive_widened(
                &store,
                base,
                &theirs,
                if rng.below(2) == 0 { grown } else { PLACED + grown },
            )
        };
        let received = received.unwrap_or_else(|e| panic!("seed {seed}: {e:?}"));
        let head = store.snapshot();
        stamps_cover_changes(&received, &head);
        let back: Vec<Seq> = received.handed_back.iter().map(|h| h.step.step).collect();
        let mut expected = Cells::default();
        for (step, changes) in made.iter().filter(|(step, _)| !back.contains(step)) {
            let _ = step;
            for change in changes {
                expected.apply(change).unwrap();
            }
        }
        for &(cell, value) in &theirs {
            expected.apply(&Change::Set(cell, Some(value))).unwrap();
        }
        assert_eq!(
            Cells::delta(&expected, head.doc()),
            Default::default(),
            "seed {seed}: handed back {back:?}"
        );
    }
}

/// Another editor's version `theirs`, made on `base` (a version this store may never have
/// published), as a commit weighing the steps since `anchor`: what theirs changed from
/// `base` lands, and a step that wrote one of those cells is handed back.
fn receive_against(
    store: &Store<Cells>,
    anchor: Seq,
    base: &[(u32, i64)],
    theirs: &[(u32, i64)],
) -> Result<Received<Cells>, Fail> {
    let base = Cells(std::sync::Arc::new(base.iter().copied().collect()));
    let changed: Vec<(u32, i64)> = theirs
        .iter()
        .copied()
        .filter(|&(cell, value)| base.get(cell) != value)
        .collect();
    let keys = KeySet::of(changed.iter().map(|(cell, _)| *cell));
    store.receive_against(
        &Caller::foreign("Ada"),
        anchor,
        &base,
        &(),
        |step: &StepInfo<u32>, _: &[std::sync::Arc<dyn ooxml_store::ReadPredicate<Cells>>]| {
            step.writes.intersects(&keys)
        },
        |tx: &mut Txn<'_, Cells>, _on: &Cells| {
            for &(cell, value) in &changed {
                tx.read(cell);
                tx.write(Change::Set(cell, Some(value)))?;
            }
            Ok(Prepared::Made)
        },
    )
}

#[test]
fn a_change_on_a_foreign_base_keeps_the_steps_apart_and_hands_back_the_one_that_met_it() {
    let store = fresh();
    put(&store, "agent", &[(2, 2), (3, 3)]);
    put(&store, "a", &[(1, 5)]);
    put(&store, "b", &[(2, 6)]);
    // their base: a server's version of our first one, with a cell of its own (4)
    let base = [(2, 2), (3, 3), (4, 4)];
    let received = receive_against(&store, store.oldest_kept(), &base, &[(1, 10), (3, 3), (4, 4)]).unwrap();
    let head = store.snapshot();
    assert_eq!(head.doc().get(1), 10, "theirs lands");
    assert_eq!(head.doc().get(2), 6, "our step apart from theirs stays");
    assert_eq!(head.doc().get(3), 3, "what they left as the base had it stays");
    assert_eq!(received.handed_back.len(), 1);
    assert_eq!(&*received.handed_back[0].step.caller.clone().unwrap(), "a");
}

#[test]
fn a_change_on_a_kept_version_as_its_own_base_is_what_receive_makes() {
    let (one, two) = (fresh(), fresh());
    for store in [&one, &two] {
        put(store, "agent", &[(1, 1), (2, 2)]);
        put(store, "a", &[(2, 7)]);
    }
    let base = one.snapshot().seq();
    put(&one, "b", &[(1, 8)]);
    put(&two, "b", &[(1, 8)]);
    let by_seq = receive(&one, base, &[(1, 9)]).unwrap();
    let by_doc = receive_against(&two, base, &[(1, 1), (2, 7)], &[(1, 9), (2, 7)]).unwrap();
    assert_eq!(one.snapshot().doc().0, two.snapshot().doc().0);
    assert_eq!(by_seq.handed_back.len(), by_doc.handed_back.len());
    assert_eq!(by_seq.handed_back[0].step.step, by_doc.handed_back[0].step.step);
}

#[test]
fn an_anchor_no_longer_kept_is_refused() {
    let store = Store::new(
        Cells::default(),
        StoreConfig {
            history_depth: 2,
            ..StoreConfig::default()
        },
        still(),
    );
    let first = put(&store, "agent", &[(1, 1)]);
    put(&store, "agent", &[(1, 2)]);
    put(&store, "agent", &[(1, 3)]);
    put(&store, "agent", &[(1, 4)]);
    assert!(store.oldest_kept() > first);
    match receive_against(&store, first, &[], &[(1, 9)]) {
        Err(Fail::Store(StoreError::NotKept { seq })) => assert_eq!(seq, first),
        other => panic!("not refused: {other:?}"),
    }
    // the oldest kept version is the anchor that works, and the kept versions run newest first
    let kept: Vec<Seq> = store.kept_versions().iter().map(|v| v.seq()).collect();
    assert_eq!(kept.first(), Some(&store.snapshot().seq()));
    assert_eq!(kept.last(), Some(&store.oldest_kept()));
    assert!(kept.windows(2).all(|w| w[0] > w[1]));
    assert_eq!(store.receive_anchor(), store.oldest_kept(), "no foreign commit yet");
    let received = receive_against(&store, store.receive_anchor(), &[(1, 1)], &[(1, 9)]).unwrap();
    assert_eq!(store.snapshot().doc().get(1), 9);
    // once another editor's commit came in, the anchor is the version it made: what came
    // before was weighed against theirs then
    let theirs = received.committed.version.seq();
    put(&store, "agent", &[(2, 2)]);
    assert_eq!(store.receive_anchor(), theirs);
}
