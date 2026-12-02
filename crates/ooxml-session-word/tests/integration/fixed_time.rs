//! A session's fixed time (`SessionConfig::fixed_time`): every write of the session is dated
//! by it -- a tracked change's and a comment's date, the day a date field shows -- and no
//! call reads the clock for it, so the same edits in two sessions with the same settings save
//! byte-identical documents. Without it each call is dated by the session's clock.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{Never, NoFonts, NoParts, Unlimited};
use ooxml_base::context::Timestamp;
use ooxml_base::{Clock, Context, Limits};
use ooxml_session::{CallContext, DocKind, Session, SessionConfig};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../crates/ooxml-oracle/fixtures/generated/trial/safety-bulletin.docx"
);

/// A wall clock a day further on each time it is read: a date read from it never repeats.
#[derive(Default)]
struct Days(AtomicI64);

impl Clock for Days {
    fn now(&self) -> Timestamp {
        Timestamp {
            seconds: 1_795_000_000 + 86_400 * self.0.fetch_add(1, Ordering::SeqCst),
            nanos: 0,
        }
    }
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}

fn session(fixed_time: Option<Timestamp>) -> Session {
    let context = Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::new(Days::default()),
        budget: Arc::new(Unlimited),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: ooxml_base::Locale::default(),
    };
    let config = SessionConfig {
        locale: Some(ooxml_numfmt::EN_US.clone()),
        fixed_time,
        ..SessionConfig::default()
    };
    Session::new(config, context, ooxml_session_word::formats(None))
}

fn call(session: &Session, name: &str, arguments: Value) -> Value {
    let reply = Value::Object(session.call(name, arguments, &CallContext::default()).to_json());
    assert_eq!(reply["ok"], json!(true), "{name}: {reply}");
    reply
}

/// The same edits in a new session: tracked text, a comment on it and a date field in it;
/// the saved bytes.
fn edited(fixed_time: Option<Timestamp>) -> Vec<u8> {
    let s = session(fixed_time);
    let d = s
        .open(Arc::from(std::fs::read(FIXTURE).unwrap()), DocKind::Docx, "a.docx")
        .unwrap();
    call(
        &s,
        "word_set_tracking",
        json!({"doc": "d1", "author": "Reviewer", "on": true}),
    );
    let made = call(
        &s,
        "word_insert_markdown",
        json!({"doc": "d1", "at": "end", "markdown": "Checked on "}),
    );
    let block = made["created"][0].as_str().unwrap().to_owned();
    call(
        &s,
        "word_comments",
        json!({"doc": "d1", "action": "add", "items": [{"target": block, "text": "When?"}]}),
    );
    call(
        &s,
        "word_fields",
        json!({"doc": "d1", "action": "insert_date", "find": "Checked on"}),
    );
    s.save(&d).unwrap()
}

#[test]
fn the_same_edits_with_the_same_fixed_time_save_the_same_bytes() {
    let at = Timestamp {
        seconds: 1_800_000_000,
        nanos: 0,
    };
    let first = edited(Some(at));
    assert_eq!(first, edited(Some(at)));
    let package = ooxml_opc::Package::open(Arc::from(first), &Limits::default()).unwrap();
    let read = |part: &str| String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    let (document, comments) = (read("word/document.xml"), read("word/comments.xml"));
    // 1_800_000_000 is 2027-01-15T08:00:00Z
    assert!(document.contains(r#"w:date="2027-01-15T08:00:00Z""#), "{document}");
    assert!(document.contains("15 January 2027"), "{document}");
    assert!(comments.contains(r#"w:date="2027-01-15T08:00:00Z""#), "{comments}");
}

#[test]
fn without_a_fixed_time_each_call_is_dated_by_the_sessions_clock() {
    // the clock moves a day at each read: each call is dated by its own day
    let saved = edited(None);
    let package = ooxml_opc::Package::open(Arc::from(saved), &Limits::default()).unwrap();
    let mut dates = std::collections::BTreeSet::new();
    for part in ["word/document.xml", "word/comments.xml"] {
        let xml = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
        for (at, _) in xml.match_indices(r#"w:date=""#) {
            dates.insert(xml[at + 8..at + 28].to_owned());
        }
    }
    assert!(dates.len() > 1, "{dates:?}");
    assert!(dates.iter().all(|d| d.starts_with("2026-11-")), "{dates:?}");
}
