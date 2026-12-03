//! `read_batch` through the host, its one implementation, on a document and on a deck: each op
//! answered as the same call alone, naming the document and the version it read; a nested
//! `read_batch`, `undo` and a changing op refused, the changing one pointing at `batch` and
//! changing nothing. The deck is the frozen pptx-agent streams' own (test_tools_roles'
//! read_batch cases), and its outlines are the answers pptx-agent 0.1.27 gave there.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_host::{CallAs, Host, HostSession, HostSettings, HostTools};
use ooxml_session::{DocId, DocKind, Format, SessionConfig};
use ooxml_session_slides::SlidesFormat;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

struct NoFonts;
impl FontSource for NoFonts {
    fn face(&self, _: &FaceRequest) -> Result<Option<FaceData>, BaseError> {
        Ok(None)
    }
}
struct NoParts;
impl PartStore for NoParts {
    fn load(&self, _: &str) -> Result<Option<Arc<[u8]>>, BaseError> {
        Ok(None)
    }
    fn store(&self, _: &str, _: Arc<[u8]>) -> Result<(), BaseError> {
        Ok(())
    }
}
struct Still;
impl Clock for Still {
    fn now(&self) -> Timestamp {
        Timestamp::default()
    }
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}
struct Unlimited;
impl CacheBudget for Unlimited {
    fn reserve(&self, _: usize) -> bool {
        true
    }
    fn release(&self, _: usize) {}
    fn used(&self) -> usize {
        0
    }
}
struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// A host of Word's documents and decks.
fn session() -> HostSession {
    let mut formats = ooxml_session_word::formats(None);
    formats.push(Arc::new(SlidesFormat::default()) as Arc<dyn Format>);
    let host = Arc::new(Host::new(formats, HostSettings::default(), Arc::new(HostTools)));
    let context = Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::new(Still),
        budget: Arc::new(Unlimited),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: Locale::default(),
    };
    host.session(SessionConfig::default(), context)
}

fn call(s: &HostSession, name: &str, arguments: Value) -> Value {
    Value::Object(s.call(name, arguments, &CallAs::default()).unwrap().to_json())
}

fn batch_of(reads: &[(&str, Value)]) -> Value {
    let ops: Vec<Value> = reads
        .iter()
        .map(|(tool, arguments)| json!({"tool": tool, "arguments": arguments}))
        .collect();
    json!({"ops": ops})
}

#[test]
fn a_word_read_batch_answers_each_op_as_alone_and_refuses_what_changes() {
    let s = session();
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR")));
    let bytes = std::fs::read(root.join("fixtures/samplelib/sample-simple.docx")).unwrap();
    let d = s.open(Arc::from(bytes), DocKind::Docx, "a.docx").unwrap();
    let alone = call(&s, "describe", json!({"doc": "d1"}));
    let reply = call(
        &s,
        "read_batch",
        json!({"ops": [
            {"tool": "describe", "arguments": {"doc": "d1"}},
            {"tool": "word_read", "arguments": {"doc": "d1", "range": "p:0BADF00D"}},
            {"tool": "read_batch", "arguments": {"ops": []}},
            {"tool": "undo", "arguments": {"doc": "d1"}},
            {"tool": "set_properties", "arguments": {"doc": "d1", "title": "T"}}
        ]}),
    );
    assert_eq!(reply["ok"], json!(true), "{reply}");
    let ops = reply["data"]["ops"].as_array().unwrap();
    assert_eq!(ops.len(), 5);
    assert_eq!(ops[0]["data"], alone["data"]);
    assert_eq!((&ops[0]["doc"], &ops[0]["version"]), (&json!("d1"), &json!(0)));
    assert!(ops[0].get("ok").is_none() && ops[0].get("changed").is_none());
    assert_eq!(ops[1]["error"]["code"], json!("not_found"), "{}", ops[1]);
    for (k, tool) in [(2, "read_batch"), (3, "undo")] {
        assert_eq!(ops[k]["error"]["field"], json!("tool"), "{}", ops[k]);
        assert_eq!(
            ops[k]["error"]["message"],
            json!(format!("{tool} cannot run inside a read_batch; call it on its own"))
        );
    }
    assert_eq!(ops[4]["error"]["code"], json!("refused"), "{}", ops[4]);
    assert_eq!(ops[4]["error"]["valid_options"], json!(["batch", "set_properties"]));
    assert!(ops[4]["error"]["message"]
        .as_str()
        .unwrap()
        .starts_with("set_properties changes the document, and read_batch only reads"));
    assert_eq!(s.session().snapshot(&d).unwrap().number(), 0, "nothing changed");
    assert!(reply["summary"]
        .as_str()
        .unwrap()
        .starts_with("Read 1 of 5 op(s). 4 failed: ops[1] (word_read): "));
    // a batch with nothing in it is refused with the way out
    assert_eq!(call(&s, "read_batch", json!({"ops": []}))["ok"], json!(false));
}

/// The deck test_tools_roles' read_batch cases open: "Plan" (Title Only) and "Detail"
/// (Title and Content, its content placeholder empty).
const ROLES_DECK: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/3676f2c8a42d12d8adf456ec9173a9b58e941c5b94831a9916fae35d2bf58edd.pptx"
);

#[test]
fn a_deck_read_batch_answers_each_read_as_alone() {
    let s = session();
    let d = s.open(Arc::from(ROLES_DECK), DocKind::Pptx, "deck.pptx").unwrap();
    assert_eq!(d, DocId::nth(1));
    let doc = d.to_string();
    let reads = vec![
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
    ];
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
