//! What a call's handler reads and defines of the session's datasets while it runs
//! (`CallDatasetAccess`, `ooxml_tools`' `DatasetAccess`): a definition kept only when the
//! host finishes the call, read back by the same call (a later op of its batch) before
//! that; one a failed call made dropped; a kept dataset stale when its source's version
//! moves on and current again when an undo brings it back. Every name and figure is made
//! up.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_session::datasets::{CallDatasetAccess, CallDatasets, DatasetLimits, DatasetStore, DocMeta, OpenSource};
use ooxml_session::DocKind;
use ooxml_tools::datasets::{Dataset, DatasetAccess, DefinedFrom, Definition};
use ooxml_tools::sources::Cell;
use ooxml_tools::{ErrorCode, Failure, Refusal, TryCall};
use serde_json::Map;
use std::sync::Arc;

const NOW: &str = "2026-12-04T09:00:00Z";

fn retry() -> TryCall {
    TryCall {
        tool: "toy_derive".into(),
        arguments: Map::new(),
        fill: Vec::new(),
    }
}

fn book(head: u64) -> OpenSource {
    OpenSource {
        meta: DocMeta {
            doc: "d1".into(),
            kind: DocKind::Xlsx,
            name: "stock.xlsx".into(),
        },
        head,
    }
}

fn rows(n: usize) -> Arc<Dataset> {
    let rows = (0..n).map(|k| vec![Cell::Int(k.to_string())]).collect();
    Arc::new(Dataset::new(vec!["n".into()], rows).unwrap())
}

/// A call on `d1` at `head` with `call` so far, against `store`.
fn access(call: CallDatasets, store: &DatasetStore, head: u64) -> Arc<CallDatasetAccess> {
    Arc::new(CallDatasetAccess::new(
        call,
        store.clone(),
        vec![book(head)],
        Some("d1"),
        NOW,
        Arc::new(retry()),
    ))
}

/// The call ended well: what it defined kept, the stale warnings.
fn finish(access: Arc<CallDatasetAccess>, store: &mut DatasetStore, head: u64) -> Vec<String> {
    let heads = |doc: &str| (doc == "d1").then_some(head);
    CallDatasetAccess::into_call(access).finish(store, &heads).unwrap()
}

#[test]
fn a_definition_is_kept_with_its_source_and_version_when_the_call_ends() {
    let mut store = DatasetStore::new(DatasetLimits::default());
    let call = access(CallDatasets::new(), &store, 3);
    let address = call.define(Definition::new("stock", rows(2)), "id").unwrap();
    assert_eq!(address, "d:stock");
    assert!(store.find("stock").is_none(), "nothing kept before the call ends");
    assert!(finish(call, &mut store, 3).is_empty());
    let kept = store.find("stock").unwrap();
    assert_eq!((kept.doc(), kept.version()), (Some("d1"), Some(3)));
    assert_eq!(kept.defined_at.as_deref(), Some(NOW));
    assert_eq!(kept.source.name.as_deref(), Some("stock.xlsx"));
}

#[test]
fn a_call_reads_what_it_defined_and_the_sessions_own() {
    let mut store = DatasetStore::new(DatasetLimits::default());
    let first = access(CallDatasets::new(), &store, 0);
    first.define(Definition::new("kept", rows(1)), "id").unwrap();
    finish(first, &mut store, 0);
    let call = access(CallDatasets::new(), &store, 0);
    call.define(Definition::new("fresh", rows(4)), "id").unwrap();
    let fresh = call.dataset("d:fresh", Some("from")).unwrap();
    assert_eq!(
        (fresh.dataset.rows().len(), fresh.version, fresh.stale),
        (4, None, false)
    );
    let kept = call.dataset("d:kept", Some("from")).unwrap();
    assert_eq!(
        (kept.doc.as_deref(), kept.version, kept.stale),
        (Some("d1"), Some(0), false)
    );
    // one derived from a dataset inherits its source and has it as its origin
    let mut derived = Definition::new("derived", rows(1));
    derived.from = DefinedFrom::Dataset("d:kept".into());
    call.define(derived, "id").unwrap();
    let derived = call.dataset("d:derived", None).unwrap();
    assert_eq!(derived.origin.as_deref(), Some("d:kept"));
    // an unknown one: the ids there are, the call's own among them
    let missing = call.dataset("d:nope", Some("from")).unwrap_err();
    assert_eq!(missing.code(), ErrorCode::Refusal(Refusal::NotFound));
    assert_eq!(missing.field(), Some("from"));
}

#[test]
fn a_failed_call_keeps_nothing_and_a_refused_definition_is_said_as_it_is_made() {
    let store = DatasetStore::new(DatasetLimits {
        max_datasets: 1,
        max_cells: 3,
    });
    let call = access(CallDatasets::new(), &store, 0);
    call.define(Definition::new("one", rows(1)), "id").unwrap();
    // the call fails: the host drops what it defined, never finishing it
    drop(CallDatasetAccess::into_call(call));
    assert!(store.ids().is_empty());
    let call = access(CallDatasets::new(), &store, 0);
    let big = call.define(Definition::new("big", rows(4)), "id").unwrap_err();
    assert_eq!(big.code(), ErrorCode::Failure(Failure::Limit));
    let bad = call.define(Definition::new("9 lives", rows(1)), "id").unwrap_err();
    assert_eq!(
        (bad.code(), bad.field()),
        (ErrorCode::Refusal(Refusal::InvalidArguments), Some("id"))
    );
    let mut elsewhere = Definition::new("other", rows(1));
    elsewhere.from = DefinedFrom::Doc("d9".into());
    let closed = call.define(elsewhere, "id").unwrap_err();
    assert_eq!(closed.code(), ErrorCode::Refusal(Refusal::InvalidArguments));
    call.define(Definition::new("one", rows(1)), "id").unwrap();
    let full = call.define(Definition::new("two", rows(1)), "id").unwrap_err();
    assert_eq!(
        full.code(),
        ErrorCode::Failure(Failure::Limit),
        "over the session's limit"
    );
}

#[test]
fn a_kept_dataset_is_stale_when_its_source_moves_on_and_current_again_after_an_undo() {
    let mut store = DatasetStore::new(DatasetLimits::default());
    let call = access(CallDatasets::new(), &store, 5);
    call.define(Definition::new("stock", rows(2)), "id").unwrap();
    finish(call, &mut store, 5);
    // a change: the next call sees it stale, and is told so as it ends
    let call = access(CallDatasets::new(), &store, 6);
    assert!(call.dataset("d:stock", None).unwrap().stale);
    let warnings = finish(call, &mut store, 6);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    // that change undone: the same version, current again; the dataset was never undone
    let call = access(CallDatasets::new(), &store, 5);
    assert!(!call.dataset("d:stock", None).unwrap().stale);
    assert!(finish(call, &mut store, 5).is_empty());
    assert_eq!(store.find("stock").unwrap().version(), Some(5));
}
