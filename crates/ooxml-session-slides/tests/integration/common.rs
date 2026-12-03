//! What the test modules share: a session of decks (and a host over one) with no fonts, stored parts, budget limit
//! or cancelling; a deck; a call's reply as JSON; the smallest arguments a tool's schema takes.

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_host::{CallAs, Host, HostSession, HostSettings, HostTools};
use ooxml_session::{CallContext, Format, Session, SessionConfig};
use ooxml_session_slides::SlidesFormat;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

/// A made-up deck of one slide.
pub const DECK: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");

pub struct NoFonts;
impl FontSource for NoFonts {
    fn face(&self, _: &FaceRequest) -> Result<Option<FaceData>, BaseError> {
        Ok(None)
    }
}
pub struct NoParts;
impl PartStore for NoParts {
    fn load(&self, _: &str) -> Result<Option<Arc<[u8]>>, BaseError> {
        Ok(None)
    }
    fn store(&self, _: &str, _: Arc<[u8]>) -> Result<(), BaseError> {
        Ok(())
    }
}
pub struct Still;
impl Clock for Still {
    fn now(&self) -> Timestamp {
        Timestamp::default()
    }
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}
pub struct Unlimited;
impl CacheBudget for Unlimited {
    fn reserve(&self, _: usize) -> bool {
        true
    }
    fn release(&self, _: usize) {}
    fn used(&self) -> usize {
        0
    }
}
pub struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn context() -> Context {
    Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::new(Still),
        budget: Arc::new(Unlimited),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: Locale::default(),
    }
}

fn formats() -> Vec<Arc<dyn Format>> {
    vec![Arc::new(SlidesFormat::default())]
}

pub fn session() -> Session {
    Session::new(SessionConfig::default(), context(), formats())
}

/// A host of decks over a session with [`session`]'s ports (`read_batch` is the host's).
pub fn host_session() -> HostSession {
    let host = Arc::new(Host::new(formats(), HostSettings::default(), Arc::new(HostTools)));
    host.session(SessionConfig::default(), context())
}

/// `name` called through the host with `arguments`, its reply as JSON.
pub fn host_call(session: &HostSession, name: &str, arguments: Value) -> Value {
    Value::Object(session.call(name, arguments, &CallAs::default()).unwrap().to_json())
}

/// `name` called with `arguments` in `context`, its reply as JSON.
pub fn call_as(session: &Session, name: &str, arguments: Value, context: &CallContext) -> Value {
    Value::Object(session.call(name, arguments, context).to_json())
}

/// `name` called with `arguments`, its reply as JSON.
pub fn call(session: &Session, name: &str, arguments: Value) -> Value {
    call_as(session, name, arguments, &CallContext::default())
}

/// The smallest arguments `export`'s schema takes: each required property given a value of
/// its type (an enum's first value, an array of one such item, an object of its required
/// properties), and the first of each group of which exactly one is given.
pub fn minimal(export: &Value, doc: &str) -> Value {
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
