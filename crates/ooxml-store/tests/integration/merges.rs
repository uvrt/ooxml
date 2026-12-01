//! Keys written only as merges (`DocModel::merged`): two writers merging into one key do not
//! conflict, but a transaction that also writes that key some other way -- a whole value
//! worked out on its snapshot -- depends on it as any writer does (lane fix-merge-only: a
//! whole relationships part put beside a person listed lost another writer's relationship).
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common;

use common::{still, Cells, Change, Fail};
use ooxml_store::{Caller, Command, Store, StoreConfig, Txn};
use std::sync::Arc;

fn store() -> Store<Cells> {
    Store::new(
        Cells(Arc::new([(5, 0)].into_iter().collect())),
        StoreConfig::default(),
        still(),
    )
}

/// Add `value` to `cell`: a merge where it lands.
struct Adding(u32, i64);

impl Command<Cells> for Adding {
    type Out = ();
    type Error = Fail;

    fn validate(&self, _doc: &Cells) -> Result<(), Fail> {
        Ok(())
    }

    fn prepare(&self, tx: &mut Txn<'_, Cells>) -> Result<(), Fail> {
        tx.write(Change::Add(self.0, self.1))?;
        Ok(())
    }
}

/// Cell 5 set whole to ten more than it holds on the transaction's version (worked out
/// there, not read by key, as a part put whole is), then one added to it as a merge.
fn whole_then_merge(tx: &mut Txn<'_, Cells>) {
    let now = tx.doc().get(5);
    tx.write(Change::Set(5, Some(now + 10))).unwrap();
    tx.write(Change::Add(5, 1)).unwrap();
}

#[test]
fn a_key_written_whole_beside_a_merge_conflicts_with_another_merge_of_it() {
    let store = store();
    let mut tx = store.begin(&());
    whole_then_merge(&mut tx);
    store.run(&Caller::named("other"), &Adding(5, 2)).unwrap();
    assert!(
        store.commit(&Caller::named("whole"), tx).is_none(),
        "its whole value was worked out before the other's merge"
    );
    // prepared again on the head, as the serial order gives: 2, then 12, then 13
    let mut tx = store.begin(&());
    whole_then_merge(&mut tx);
    let done = store.commit(&Caller::named("whole"), tx).unwrap();
    assert_eq!(done.version.doc().get(5), 13);
}

#[test]
fn two_merges_of_a_key_do_not_conflict() {
    let store = store();
    let mut tx = store.begin(&());
    tx.write(Change::Add(5, 1)).unwrap();
    store.run(&Caller::named("other"), &Adding(5, 2)).unwrap();
    let done = store.commit(&Caller::named("merge"), tx).unwrap();
    assert_eq!(done.version.doc().get(5), 3);
}

#[test]
fn a_whole_write_taken_back_leaves_the_key_merged_only() {
    let store = store();
    let mut tx = store.begin(&());
    let point = tx.savepoint();
    tx.write(Change::Set(5, Some(10))).unwrap();
    tx.rollback(point);
    tx.write(Change::Add(5, 1)).unwrap();
    store.run(&Caller::named("other"), &Adding(5, 2)).unwrap();
    let done = store.commit(&Caller::named("merge"), tx).unwrap();
    assert_eq!(done.version.doc().get(5), 3);
}
