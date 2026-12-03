//! `read_batch` on a deck, as Word's is: the host's one implementation (`ooxml-host`),
//! every op of the ported reads answered as the same call alone, each naming the document and
//! the version it read. The deck is the frozen pptx-agent streams' own (test_tools_roles'
//! read_batch cases), and the outlines are the answers pptx-agent 0.1.27 gave there.

use crate::common::{host_call as call, host_session as session};
use ooxml_session::DocKind;
use serde_json::{json, Value};
use std::sync::Arc;

/// The deck test_tools_roles' read_batch cases open: "Plan" (Title Only) and "Detail"
/// (Title and Content, its content placeholder empty).
const ROLES_DECK: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/3676f2c8a42d12d8adf456ec9173a9b58e941c5b94831a9916fae35d2bf58edd.pptx"
);

/// The reading calls of the ports so far, each on `doc`.
fn reads(doc: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("describe", json!({"doc": doc})),
        (
            "ppt_read_slides",
            json!({"doc": doc, "detail": "outline", "slides": [1]}),
        ),
        (
            "ppt_read_slides",
            json!({"doc": doc, "detail": "outline", "slides": [2]}),
        ),
        ("ppt_read_slides", json!({"doc": doc, "detail": "compact"})),
        ("ppt_design_facts", json!({"doc": doc, "slide": "s:257"})),
        ("find_text", json!({"doc": doc, "text": "Plan"})),
    ]
}

fn batch_of(reads: &[(&str, Value)]) -> Value {
    let ops: Vec<Value> = reads
        .iter()
        .map(|(tool, arguments)| json!({"tool": tool, "arguments": arguments}))
        .collect();
    json!({"ops": ops})
}

#[test]
fn read_batch_answers_each_deck_read_as_alone() {
    let s = session();
    let d = s.open(Arc::from(ROLES_DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let doc = d.to_string();
    let reads = reads(&doc);
    let reply = call(&s, "read_batch", batch_of(&reads));
    assert_eq!(reply["ok"], json!(true), "{reply}");
    assert_eq!(reply["summary"], json!("Read 6 of 6 op(s)"), "{reply}");
    let ops = reply["data"]["ops"].as_array().unwrap();
    assert_eq!(ops.len(), reads.len());
    for (at, ((tool, arguments), op)) in reads.iter().zip(ops).enumerate() {
        let alone = call(&s, tool, arguments.clone());
        assert_eq!(alone["ok"], json!(true), "{tool}: {alone}");
        assert_eq!((&op["op"], &op["tool"]), (&json!(at), &json!(tool)), "{op}");
        assert_eq!((&op["doc"], &op["version"]), (&json!(doc), &json!(0)), "{op}");
        assert_eq!(op["data"], alone["data"], "ops[{at}] ({tool})");
        assert_eq!(op["summary"], alone["summary"], "ops[{at}] ({tool})");
        assert!(op.get("ok").is_none() && op.get("changed").is_none(), "{op}");
    }
    // pptx-agent 0.1.27's answers in the frozen stream
    assert_eq!(
        ops[1]["data"],
        json!("<!-- s:256 layout: Title Only -->\n# Plan <!-- 256.2 -->\n")
    );
    assert_eq!(
        ops[2]["data"],
        json!("<!-- s:257 layout: Title and Content -->\n# Detail <!-- 257.2 -->\n\n<!-- 257.3 ph: obj 1 empty -->\n")
    );
    assert_eq!(s.session().snapshot(&d).unwrap().number(), 0, "a read changes nothing");
}
