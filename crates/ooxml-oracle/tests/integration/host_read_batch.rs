//! `read_batch` through the host, its one implementation, on a document and on a deck: each op
//! answered as the same call alone, naming the document and the version it read; a nested
//! `read_batch`, `undo` and a changing op refused, the changing one pointing at `batch` and
//! changing nothing; and on a deck, every op reads the version the batch's first op read
//! while a writer commits beside it (the batch's own pin). The deck is the frozen pptx-agent streams' own (test_tools_roles'
//! read_batch cases), and its outlines are the answers pptx-agent 0.1.27 gave there.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::{CallAs, HostBuilder, HostSession, HostSettings};
use ooxml_session::{Caller, DocId, DocKind, SessionConfig};
use ooxml_session_slides::{SlidesDoc, SlidesFormat};
use ooxml_tools_slides::{DeckEdit, Working};
use ooxml_xml::{Children, Element, Node};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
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
    let host = Arc::new(
        ooxml_session_word::formats(None)
            .into_iter()
            .fold(HostBuilder::new(HostSettings::default()), HostBuilder::format)
            .deck(SlidesFormat::new(repo_office_tables()))
            .build(),
    );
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

/// A clock that runs its action once, when it is asked the date for the `at`-th time: each
/// call through the session asks it once, as it starts (`Session::date`), so a read_batch's
/// ops ask it in order.
#[derive(Default)]
struct Hooked {
    asked: AtomicUsize,
    at: AtomicUsize,
    action: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Hooked {
    /// Run `action` when asked the date `after` more times.
    fn arm(&self, after: usize, action: Box<dyn FnOnce() + Send>) {
        *self.action.lock().unwrap() = Some(action);
        self.at
            .store(self.asked.load(Ordering::SeqCst) + after, Ordering::SeqCst);
    }
}

impl Clock for Hooked {
    fn now(&self) -> Timestamp {
        let asked = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        if asked == self.at.load(Ordering::SeqCst) {
            let action = self.action.lock().unwrap().take();
            if let Some(action) = action {
                action();
            }
        }
        Timestamp::default()
    }
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}

/// The writer's edit: the title of slide 256 ("Plan", shape 2) says `to`, the shape stamped
/// on this, its first mutation.
struct Retitle(&'static str);

impl DeckEdit for Retitle {
    fn prepare(&self, working: &mut Working) -> Result<Value, ooxml_tools::ToolError> {
        const SLIDE: &str = "ppt/slides/slide1.xml";
        working.mutating(SLIDE, "2")?;
        let tree = working.tree(SLIDE)?;
        let root = retitled(tree.root(), self.0).expect("the deck's title");
        working.put(SLIDE, tree.with_root(Arc::new(root)));
        Ok(Value::Null)
    }
}

/// `element` with its first `a:t` reading "Plan" saying `to`.
fn retitled(element: &Element, to: &str) -> Option<Element> {
    if element.name().local() == "t" && element.text_content() == "Plan" {
        return Some(element.with_children(Children::from_vec(vec![Node::Text(Arc::from(to))])));
    }
    for (at, node) in element.children().iter().enumerate() {
        if let Some(new) = node.as_element().and_then(|e| retitled(e, to)) {
            let children = element
                .children()
                .splice(at..at + 1, vec![Node::Element(Arc::new(new))])?;
            return Some(element.with_children(children));
        }
    }
    None
}

#[test]
fn a_deck_read_batch_reads_the_version_its_first_op_read_while_a_writer_commits() {
    let clock = Arc::new(Hooked::default());
    let host = Arc::new(
        HostBuilder::new(HostSettings::default())
            .deck(SlidesFormat::new(repo_office_tables()))
            .build(),
    );
    let context = Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::clone(&clock) as Arc<dyn Clock>,
        budget: Arc::new(Unlimited),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: Locale::default(),
    };
    let s = host.session(SessionConfig::default(), context);
    let d = s.open(Arc::from(ROLES_DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let doc = d.to_string();
    let outline = json!({"doc": doc, "detail": "outline", "slides": [1]});
    let before = call(&s, "ppt_read_slides", outline.clone());
    assert_eq!(
        before["data"],
        json!("<!-- s:256 layout: Title Only -->\n# Plan <!-- 256.2 -->\n")
    );
    // a writer commits beside the batch as its second op starts: after its first op read
    let deck = s.session().format_doc(&d).unwrap();
    let fired = Arc::new(AtomicUsize::new(0));
    let (writer, done) = (Arc::clone(&deck), Arc::clone(&fired));
    clock.arm(
        2,
        Box::new(move || {
            let slides = writer.as_any().downcast_ref::<SlidesDoc>().unwrap();
            let edited = slides.edit(&Caller::named("writer"), &Retitle("Moved")).unwrap();
            assert!(edited.changed);
            done.store(1, Ordering::SeqCst);
        }),
    );
    let reads = vec![
        ("ppt_read_slides", outline.clone()),
        ("ppt_read_slides", outline.clone()),
        ("describe", json!({"doc": doc})),
        ("ppt_read_slides", outline.clone()),
    ];
    let reply = call(&s, "read_batch", batch_of(&reads));
    assert_eq!(fired.load(Ordering::SeqCst), 1, "the writer committed during the batch");
    assert_eq!(reply["ok"], json!(true), "{reply}");
    let ops = reply["data"]["ops"].as_array().unwrap();
    for (at, op) in ops.iter().enumerate() {
        assert_eq!(
            (&op["doc"], &op["version"]),
            (&json!(doc), &json!(0)),
            "ops[{at}]: {op}"
        );
    }
    for at in [0, 1, 3] {
        assert_eq!(ops[at]["data"], before["data"], "ops[{at}] read version 0");
    }
    // the writer's version is the head: a read after the batch reads it
    assert_eq!(s.session().snapshot(&d).unwrap().number(), 1);
    let after = call(&s, "ppt_read_slides", outline);
    assert_eq!(
        after["data"],
        json!("<!-- s:256 layout: Title Only -->\n# Moved <!-- 256.2 -->\n")
    );
}
