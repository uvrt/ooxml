use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_opc::Package;
use ooxml_session::{CallContext, DocKind, Format, Session, SessionConfig};
use ooxml_session_slides::{exports, SlidesFormat};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

const DECK: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");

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

fn session() -> Session {
    let context = Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::new(Still),
        budget: Arc::new(Unlimited),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: Locale::default(),
    };
    let formats: Vec<Arc<dyn Format>> = vec![Arc::new(SlidesFormat::default())];
    Session::new(SessionConfig::default(), context, formats)
}

fn call(session: &Session, name: &str, arguments: Value) -> Value {
    Value::Object(session.call(name, arguments, &CallContext::default()).to_json())
}

#[test]
fn opens_and_saves_a_deck_byte_for_byte_and_closes_it() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let opened = s.snapshot(&d).unwrap();
    let summary = s.format_doc(&d).unwrap().summary(opened.any()).unwrap();
    assert_eq!(
        Value::Object(summary),
        json!({"slides": 1, "title": null, "size": {"w": 720.0, "h": 405.0}, "next": "call describe"})
    );
    let saved = s.save(&d).unwrap();
    let given = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let again = Package::open(Arc::from(saved.as_slice()), &Limits::default()).unwrap();
    assert_eq!(again.part_names(), given.part_names());
    for part in given.part_names() {
        assert_eq!(
            again.read_saved(&part).unwrap(),
            given.read_saved(&part).unwrap(),
            "{part}"
        );
    }
    s.close(&d).unwrap();
    assert!(s.snapshot(&d).is_err());
}

#[test]
fn every_tool_is_refused_not_supported_and_changes_nothing() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let mut asked = 0;
    for export in exports(false) {
        let name = export["name"].as_str().unwrap();
        if matches!(name, "undo" | "read_batch") {
            continue;
        }
        let reply = call(&s, name, minimal(&export, &d.to_string()));
        assert_eq!(reply["ok"], json!(false), "{name}: {reply}");
        let form = reply["error"]["details"]["not_supported"].as_str().unwrap_or_default();
        assert!(
            form.starts_with(name) && form.ends_with(" on a deck"),
            "{name}: {reply}"
        );
        asked += 1;
    }
    assert_eq!(asked, 29);
    assert_eq!(s.snapshot(&d).unwrap().number(), 0);
    let undone = call(&s, "undo", json!({"doc": d.to_string()}));
    assert_eq!(undone["ok"], json!(false), "{undone}");
}

/// The smallest arguments `export`'s schema takes: each required property given a value of
/// its type (an enum's first value, an array of one such item, an object of its required
/// properties), and the first of each group of which exactly one is given.
fn minimal(export: &Value, doc: &str) -> Value {
    let schema = &export["schema"];
    let mut out = value_of(schema);
    for group in export["exactly_one"].as_array().into_iter().flatten() {
        let first = group[0].as_str().unwrap();
        out[first] = value_of(&schema["properties"][first]);
    }
    out["doc"] = json!(doc);
    out
}

fn value_of(schema: &Value) -> Value {
    if let Some(first) = schema["enum"].as_array().and_then(|e| e.first()) {
        return first.clone();
    }
    match schema["type"].as_str() {
        Some("object") => {
            let mut out = serde_json::Map::new();
            for name in schema["required"].as_array().into_iter().flatten() {
                let name = name.as_str().unwrap();
                out.insert(name.to_owned(), value_of(&schema["properties"][name]));
            }
            Value::Object(out)
        }
        Some("array") => json!([value_of(&schema["items"])]),
        Some("integer") => json!(schema["minimum"].as_i64().unwrap_or(1).max(1)),
        Some("number") => json!(schema["minimum"].as_f64().unwrap_or(1.0).max(1.0)),
        Some("boolean") => json!(false),
        _ => json!("s:256"),
    }
}
