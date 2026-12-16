//! Admission (`crate::admit`): a call on its own, a `batch`'s op and a `read_batch`'s op go
//! through one step, so each refusal is worded once and an op's is the call alone's at its
//! field in the op; the images a batch's ops show are in its reply and counted once, the ops
//! after them seeing what they spent.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::toy::{call, session, session_with};
use ooxml_host::{HostSession, HostSettings};
use ooxml_tools::roles::{Role, RoleSet};
use serde_json::{json, Value};

fn reviewer() -> HostSession {
    session_with(HostSettings {
        roles: RoleSet::of([Role::Review]).unwrap(),
        ..HostSettings::default()
    })
}

/// Op 0's error in a `batch` (or `read_batch`) of `op` alone.
fn op_error(s: &HostSession, batch: &str, op: Value) -> Value {
    let reply = call(s, batch, json!({"ops": [op]}));
    let error = &reply["error"]["details"]["ops"][0]["error"];
    let error = if error.is_null() {
        &reply["data"]["ops"][0]["error"]
    } else {
        error
    };
    assert!(error.is_object(), "{reply}");
    error.clone()
}

#[test]
fn an_ops_refusal_names_the_tool_as_read_in_the_call_that_would_work() {
    let s = reviewer();
    let op = json!({"tool": "deck.toy_set", "arguments": {"doc": "d1", "target": "a", "text": "x"}});
    for batch in ["batch", "read_batch"] {
        let error = op_error(&s, batch, op.clone());
        assert_eq!(error["code"], "refused", "{batch}: {error}");
        assert_eq!(error["field"], "tool", "{batch}");
    }
    // (a batch none of whose ops applied answers with its op's way out)
    let reply = call(&s, "batch", json!({"ops": [op]}));
    assert_eq!(reply["error"]["try_call"]["tool"], "toy_set", "{reply}");
    let alone = call(&s, "deck.toy_set", json!({"doc": "d1", "target": "a", "text": "x"}));
    assert_eq!(alone["error"]["try_call"]["tool"], "toy_set", "{alone}");
}

#[test]
fn an_ops_bad_action_is_worded_as_the_call_alones_at_its_field_in_the_op() {
    let s = session();
    let arguments = json!({"doc": "d1", "action": "erase", "text": "x"});
    let alone = call(&s, "toy_notes", arguments.clone());
    assert_eq!(alone["error"]["field"], "action", "{alone}");
    assert!(
        alone["error"]["message"]
            .as_str()
            .unwrap()
            .ends_with("did you mean 'delete'?"),
        "{alone}"
    );
    let error = op_error(&s, "batch", json!({"tool": "toy_notes", "arguments": arguments}));
    assert_eq!(error["field"], "arguments.action");
    assert_eq!(error["message"], alone["error"]["message"]);
}

#[test]
fn a_read_batch_ops_action_outside_the_roles_is_at_its_arguments_as_a_batchs() {
    let s = reviewer();
    let arguments = json!({"doc": "d1", "action": "add", "text": "x"});
    let alone = call(&s, "toy_notes", arguments.clone());
    let op = json!({"tool": "toy_notes", "arguments": arguments});
    for batch in ["batch", "read_batch"] {
        let error = op_error(&s, batch, op.clone());
        assert_eq!(error["field"], "arguments.action", "{batch}: {error}");
        assert_eq!(error["message"], alone["error"]["message"], "{batch}");
        assert_eq!(error["valid_options"], json!(["list"]), "{batch}");
    }
}

#[test]
fn an_op_its_batch_cannot_run_is_refused_in_the_words_it_always_had() {
    let s = session();
    let error = op_error(&s, "batch", json!({"tool": "read_batch", "arguments": {"ops": []}}));
    assert_eq!(
        error["message"],
        "read_batch cannot run inside a batch; call it on its own"
    );
    assert_eq!(error["field"], "tool");
    let error = op_error(&s, "read_batch", json!({"tool": "batch", "arguments": {"ops": []}}));
    assert_eq!(
        error["message"],
        "batch cannot run inside a read_batch; call it on its own"
    );
    let error = op_error(
        &s,
        "read_batch",
        json!({"tool": "toy_set", "arguments": {"doc": "d1", "target": "a", "text": "x"}}),
    );
    assert_eq!(error["code"], "refused");
    assert_eq!(
        error["message"],
        "toy_set changes the document, and read_batch only reads: send this op in batch (with the other \
         changes), or call it on its own"
    );
    assert_eq!(error["valid_options"], json!(["batch", "toy_set"]));
}

#[test]
fn a_batchs_pictures_are_in_its_reply_and_counted_once() {
    let s = session();
    let before = s.images_remaining().unwrap();
    let reply = call(
        &s,
        "batch",
        json!({"ops": [
            {"tool": "toy_snapshot", "arguments": {"doc": "d1"}},
            {"tool": "toy_set", "arguments": {"doc": "d1", "target": "a", "text": "x"}},
            {"tool": "toy_snapshot", "arguments": {"doc": "d1", "count": 2}},
        ]}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let labels: Vec<&Value> = reply["images"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| &i["label"])
        .collect();
    assert_eq!(labels, ["picture-0", "picture-0", "picture-1"], "in op order: {reply}");
    assert!(reply["summary"]
        .as_str()
        .unwrap()
        .ends_with(". 3 image(s) follow, in op order"));
    assert_eq!(s.images_remaining(), Some(before - 3), "each counted once");
}

#[test]
fn a_batchs_later_op_sees_the_images_its_earlier_ops_showed() {
    let s = session_with(HostSettings {
        image_budget: Some(1),
        ..HostSettings::default()
    });
    let reply = call(
        &s,
        "batch",
        json!({"ops": [
            {"tool": "toy_snapshot", "arguments": {"doc": "d1"}},
            {"tool": "toy_snapshot", "arguments": {"doc": "d1"}},
            {"tool": "toy_set", "arguments": {"doc": "d1", "target": "a", "text": "x"}},
        ]}),
    );
    assert_eq!(reply["data"]["failed"], json!([1]), "{reply}");
    assert_eq!(reply["data"]["ops"][1]["error"]["code"], "limit");
    assert_eq!(reply["images"].as_array().map(Vec::len), Some(1));
    assert_eq!(s.images_remaining(), Some(0));
}

/// The call a refusal names is the call as given, though the host keeps it only as text until
/// a refusal reads it (phase 5, A3): its arguments in the order given, not the schema's, and
/// read once for every refusal that names it.
#[test]
fn a_refusals_call_is_the_call_as_given_member_for_member() {
    let s = reviewer();
    let given = json!({"text": "Kunde \"1\" — ü\n", "target": "a", "doc": "d1"});
    for _ in 0..2 {
        let reply = call(&s, "deck.toy_set", given.clone());
        let named = &reply["error"]["try_call"]["arguments"];
        assert_eq!(named.to_string(), given.to_string(), "{reply}");
    }
}
