//! The datasets a call reads and defines while it runs (`CallContext::datasets`, the
//! dispatcher's `Call.dataset` and `Call.define_dataset`), through the host on the toy
//! format (`toy_dataset_access`): kept when the call succeeds, never when it fails; a later op of a
//! batch reading what an earlier one defined; stale when its source changes and current
//! again when that change is undone, the dataset itself never undone.
//!
//! Every name and figure here is made up.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::toy::{call, session};
use ooxml_session::DocId;
use serde_json::{json, Value};

fn read(s: &ooxml_host::HostSession, from: &str) -> Value {
    call(s, "toy_dataset_access", json!({"doc": "d1", "from": from}))
}

#[test]
fn a_dataset_a_call_defines_is_kept_and_read_by_a_later_call() {
    let s = session();
    let defined = call(&s, "toy_dataset_access", json!({"doc": "d1", "id": "notes"}));
    assert_eq!(defined["ok"], true, "{defined}");
    assert_eq!(defined["data"]["defined"], "d:notes");
    let reply = read(&s, "d:notes");
    assert_eq!(
        reply["data"]["read"],
        json!({"id": "notes", "doc": "d1", "version": 0, "stale": false, "rows": 1, "origin": null}),
        "{reply}"
    );
    // one derived from it inherits its source, and has it as its origin
    let derived = call(
        &s,
        "toy_dataset_access",
        json!({"doc": "d1", "from": "d:notes", "id": "first"}),
    );
    assert_eq!(derived["ok"], true, "{derived}");
    let reply = read(&s, "d:first");
    assert_eq!(reply["data"]["read"]["origin"], "d:notes", "{reply}");
    assert_eq!(reply["data"]["read"]["doc"], "d1", "{reply}");
}

#[test]
fn a_failed_call_defines_nothing() {
    let s = session();
    let failed = call(
        &s,
        "toy_dataset_access",
        json!({"doc": "d1", "id": "notes", "fail": true}),
    );
    assert_eq!(failed["ok"], false, "{failed}");
    let reply = read(&s, "d:notes");
    assert_eq!(reply["error"]["code"], "not_found", "{reply}");
    // an id of the wrong shape is refused as it is defined, at its field
    let refused = call(&s, "toy_dataset_access", json!({"doc": "d1", "id": "9 lives"}));
    assert_eq!(refused["error"]["field"], "id", "{refused}");
}

#[test]
fn a_later_op_of_a_batch_reads_what_an_earlier_op_defined_and_a_failed_op_defines_nothing() {
    let s = session();
    let reply = call(
        &s,
        "batch",
        json!({"ops": [
            {"tool": "toy_dataset_access", "arguments": {"doc": "d1", "id": "notes"}},
            {"tool": "toy_dataset_access", "arguments": {"doc": "d1", "from": "d:notes"}},
            {"tool": "toy_dataset_access", "arguments": {"doc": "d1", "id": "dropped", "fail": true}},
        ]}),
    );
    assert_eq!(reply["data"]["ops"][1]["data"]["read"]["rows"], 1, "{reply}");
    assert_eq!(reply["data"]["ops"][1]["data"]["read"]["stale"], false, "{reply}");
    assert_eq!(read(&s, "d:notes")["ok"], true);
    assert_eq!(read(&s, "d:dropped")["error"]["code"], "not_found");
}

#[test]
fn a_dataset_goes_stale_when_its_source_changes_and_is_current_again_when_that_is_undone() {
    let s = session();
    call(&s, "toy_dataset_access", json!({"doc": "d1", "id": "notes"}));
    let set = call(&s, "toy_set", json!({"doc": "d1", "target": "a", "text": "later"}));
    assert_eq!(set["ok"], true, "{set}");
    let reply = read(&s, "d:notes");
    assert_eq!(reply["data"]["read"]["stale"], true, "{reply}");
    assert!(
        reply["warnings"].as_array().is_some_and(|w| !w.is_empty()),
        "said stale: {reply}"
    );
    // undo takes the change back, never the dataset
    assert_eq!(
        s.history(&DocId::parse("d1").unwrap(), 1, false, None, None).unwrap(),
        1
    );
    let reply = read(&s, "d:notes");
    assert_eq!(reply["data"]["read"]["stale"], false, "{reply}");
    assert_eq!(reply["data"]["read"]["version"], 0, "{reply}");
}
