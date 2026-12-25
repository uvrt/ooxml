//! A host's ref (`$card`) made before another editor's version came in with a shape and a slide
//! of its own under the ids ours have: a call by it reaches ours, never theirs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, session as host_with, session_at as host_at};
use ooxml_base::context::Timestamp;
use ooxml_base::Clock;
use ooxml_host::HostSession;
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const DECK: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");

/// A box `$card` with `text` on the first slide, and a slide `$page` with `text` on it.
fn added(host: &HostSession, text: &str) {
    let on = |slide: &str, name: &str| {
        json!({"doc": "d1", "slide": slide, "items": [{"preset": "rect", "ref": name, "text": text,
            "box": {"x": 1, "y": 1, "w": 50, "h": 50}}]})
    };
    for (tool, arguments) in [
        ("ppt_add_shape", on("s:256", "card")),
        (
            "ppt_add_slide",
            json!({"doc": "d1", "layout": "Authoring Contract Layout", "ref": "page"}),
        ),
        ("ppt_add_shape", on("$page", "box")),
    ] {
        let reply = call(host, tool, arguments);
        assert_eq!(reply["ok"], json!(true), "{tool}: {reply:#}");
    }
}

/// How many texts of `host`'s deck are theirs.
fn their_words(host: &HostSession) -> usize {
    let id = ooxml_session::DocId::parse("d1").unwrap();
    let package = host.session().snapshot(&id).unwrap().package().clone();
    let slides = package
        .part_names()
        .into_iter()
        .filter(|p| p.starts_with("ppt/slides/slide"));
    slides
        .map(|p| String::from_utf8(package.read(&p).unwrap().unwrap().to_vec()).unwrap())
        .map(|xml| xml.matches("<a:t>their words</a:t>").count())
        .sum()
}

#[test]
fn a_ref_of_ours_never_reaches_what_theirs_brought_under_its_id() {
    let (ours, theirs) = (host_with(DECK), host_with(DECK));
    added(&ours, "our words");
    added(&theirs, "their words");
    let id = ooxml_session::DocId::parse("d1").unwrap();
    let file = theirs.save(&id).unwrap().data;
    let from = ooxml_session::RefreshFrom::data(Arc::from(DECK));
    let done = ours.refresh("d1", &from, Arc::from(file), "Ada").unwrap();
    let pairs = json!([{"was": "256.7", "now": "256.8"}, {"was": "s:257", "now": "s:258"}]);
    assert_eq!(done["renumbered"], pairs, "{done:#}");
    let count = || their_words(&ours);
    assert_eq!(count(), 2);
    // a ref made on theirs after it came in is theirs
    let on_theirs = json!({"doc": "d1", "slide": "s:257!", "items": [{"preset": "rect", "ref": "mine",
        "text": "mine", "box": {"x": 1, "y": 60, "w": 50, "h": 50}}]});
    assert_eq!(call(&ours, "ppt_add_shape", on_theirs)["ok"], json!(true));
    for (target, text) in [
        ("$card", "written"),
        ("$box", "{{slide:$page}}"),
        ("$mine", "still mine"),
    ] {
        let text = json!({"doc": "d1", "items": [{"target": target, "text": text}]});
        let reply = call(&ours, "ppt_set_text", text);
        assert_eq!(reply["ok"], json!(true), "{target}: {reply:#}");
        assert_eq!(count(), 2, "{target}: {reply:#}");
    }
    // the slide a text names by an address given before
    let numbered = json!({"doc": "d1", "items": [{"target": "$card", "text": "{{slide:s:257}}"}]});
    let reply = call(&ours, "ppt_set_text", numbered);
    assert_eq!(reply["error"]["code"], json!("ambiguous"), "{reply:#}");
    let delete = json!({"doc": "d1", "action": "delete", "slide": "$page"});
    let reply = call(&ours, "ppt_manage_slides", delete);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert_eq!(count(), 2, "$page: {reply:#}");
}

/// A clock that starts what it was given once, after `skip` readings, in a thread of its own,
/// and waits for it a while (what waits for the batch lands after it).
#[derive(Default)]
struct Meanwhile(Mutex<(usize, Option<Run>)>);

type Run = Box<dyn FnOnce() + Send>;

impl Clock for Meanwhile {
    fn now(&self) -> Timestamp {
        Timestamp::default()
    }
    fn monotonic(&self) -> Duration {
        let run = {
            let mut held = self.0.lock().unwrap();
            if held.0 > 0 {
                held.0 -= 1;
                None
            } else {
                held.1.take()
            }
        };
        if let Some(run) = run {
            let (done, wait) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                run();
                let _ = done.send(());
            });
            let _ = wait.recv_timeout(Duration::from_millis(500));
        }
        Duration::ZERO
    }
}

/// Their version comes in while a batch by our addresses runs: whatever the batch does, theirs stands.
#[test]
fn a_batch_in_flight_during_a_refresh_never_changes_theirs() {
    let theirs = host_with(DECK);
    added(&theirs, "their words");
    let id = ooxml_session::DocId::parse("d1").unwrap();
    let file: Arc<[u8]> = theirs.save(&id).unwrap().data.into();
    for skip in 0..8 {
        let clock = Arc::new(Meanwhile::default());
        let ours = Arc::new(host_at(DECK, Arc::clone(&clock) as Arc<dyn Clock>));
        added(&ours, "our words");
        let (inside, file) = (Arc::clone(&ours), Arc::clone(&file));
        let (landed, lands) = std::sync::mpsc::channel();
        *clock.0.lock().unwrap() = (
            skip,
            Some(Box::new(move || {
                let id = ooxml_session::DocId::parse("d1").unwrap();
                let from = ooxml_session::RefreshFrom::data(Arc::from(DECK));
                let context = ooxml_session::CallContext::default();
                inside.session().refresh(&id, &from, file, "Ada", &context).unwrap();
                landed.send(()).unwrap();
            })),
        );
        let text = |target: &str| json!({"tool": "ppt_set_text", "arguments": {"items": [{"target": target, "text": "written"}]}});
        let delete = json!({"tool": "ppt_manage_slides", "arguments": {"action": "delete", "slide": "s:257"}});
        let batch = json!({"doc": "d1", "ops": [text("256.2"), text("256.7"), delete]});
        let reply = call(&ours, "batch", batch);
        if clock.0.lock().unwrap().1.is_some() {
            assert!(skip > 0, "their version came in during the batch");
            break;
        }
        lands.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(their_words(&ours), 2, "at {skip}: {reply:#}");
    }
}
