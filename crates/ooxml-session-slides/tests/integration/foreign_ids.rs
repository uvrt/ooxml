//! An address this session gave, after another editor's version came in with something new of
//! its own under the same id: a call by it reaches what the caller was told of, or is refused;
//! it never changes the other editor's. For a shape of each kind, a table's cell, a slide, a
//! shape on it and a layout; called after the refresh and in flight during it; with ours still
//! there, undone, or handed back. Theirs is made by another session of ours (stamped with the id
//! both drew), by an editor that writes no id of its own, and as PowerPoint writes it (a
//! creation id, no stamp: `powerpoint/observations/inserted-ids.json`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{call, context, new_deck, session, DECK};
use ooxml_base::context::Timestamp;
use ooxml_base::{Clock, Context};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::Package;
use ooxml_session::{CallContext, DocId, DocKind, Format, RefreshFrom, Refreshed, Session, SessionConfig};
use ooxml_session_slides::SlidesFormat;
use ooxml_slides::Deck;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SLIDE: &str = "ppt/slides/slide1.xml";

fn open(s: &Session, bytes: &[u8]) -> DocId {
    s.open(Arc::from(bytes), DocKind::Pptx, "deck.pptx").unwrap()
}

fn token(s: &Session, d: &DocId) -> String {
    format!("{}-{}", s.nonce(), s.snapshot(d).unwrap().version())
}

/// Their file: `edit` run in a session of their own on `bytes`, saved.
fn theirs(bytes: &[u8], edit: impl Fn(&Session, &str)) -> Vec<u8> {
    let other = session();
    let d = open(&other, bytes);
    edit(&other, &d.to_string());
    other.save(&d).unwrap()
}

fn refresh(s: &Session, d: &DocId, (base, bytes): (&str, &[u8]), file: Vec<u8>) -> Refreshed {
    let from = RefreshFrom {
        token: Some(base),
        data: Some(Arc::from(bytes)),
    };
    s.refresh(d, &from, Arc::from(file), "Ada", &CallContext::default())
        .unwrap()
}

/// What `reply` says it created first.
fn created(reply: &Value) -> String {
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply["created"][0].as_str().unwrap().to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Table,
    Picture,
    Connector,
    Group,
}

const KINDS: [Kind; 5] = [Kind::Text, Kind::Table, Kind::Picture, Kind::Connector, Kind::Group];

fn named(s: &Session, d: &str, target: &str, name: &str) -> Value {
    call(
        s,
        "ppt_set_shape",
        json!({"doc": d, "items": [{"targets": [target], "name": name}]}),
    )
}

fn text_box(s: &Session, d: &str, slide: &str, text: &str) -> Value {
    call(
        s,
        "ppt_add_shape",
        json!({"doc": d, "slide": slide, "items": [
            {"preset": "rect", "box": {"x": 10, "y": 10, "w": 80, "h": 40}, "text": text}]}),
    )
}

/// A new shape of `kind` on the first slide, named `who`: its address.
fn add(s: &Session, d: &str, kind: Kind, who: &str) -> String {
    let made = match kind {
        Kind::Text => text_box(s, d, "256", who),
        Kind::Table => call(
            s,
            "ppt_add_table",
            json!({"doc": d, "slide": "256", "box": {"x": 10, "y": 10, "w": 80, "h": 40}, "rows": 2, "columns": 2,
                "data": [[format!("{who} cell"), "b"], ["c", "d"]]}),
        ),
        Kind::Picture => call(
            s,
            "ppt_arrange",
            json!({"doc": d, "targets": ["256.3"], "action": "duplicate", "dx": 5}),
        ),
        Kind::Connector => call(
            s,
            "ppt_add_connector",
            json!({"doc": d, "slide": "256", "items": [
                {"kind": "straight", "from": {"x": 1, "y": 1}, "to": {"x": 50, "y": 50}}]}),
        ),
        Kind::Group => {
            let members = ["a", "b"].map(|m| created(&text_box(s, d, "256", &format!("{who} {m}"))));
            call(
                s,
                "ppt_arrange",
                json!({"doc": d, "targets": members, "action": "group"}),
            )
        }
    };
    let address = created(&made);
    assert_eq!(named(s, d, &address, who)["ok"], json!(true));
    address
}

fn part(s: &Session, d: &DocId, part: &str) -> String {
    let package = s.snapshot(d).unwrap().package().clone();
    String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap()
}

/// Whether `reply`, of a call by an address of ours that wrote over a name or text of ours,
/// left theirs (`text`, in the first slide) as it was.
#[track_caller]
fn theirs_stands(s: &Session, d: &DocId, reply: &Value, text: &str, case: &str) {
    let slide = part(s, d, SLIDE);
    assert!(slide.contains(text), "{case}: the call changed theirs: {reply}");
}

/// Who made their file.
#[derive(Debug, Clone, Copy)]
enum By {
    /// Another session of ours.
    Session,
    /// An editor that writes no id but `cNvPr@id`.
    Plain,
    /// PowerPoint: a creation id on each new shape.
    PowerPoint,
}

/// `file` as `by` writes it: each new shape's stamp gone, or a creation id in its place.
fn written_by(by: By, file: Vec<u8>) -> Vec<u8> {
    if matches!(by, By::Session) {
        return file;
    }
    let package = Package::open(Arc::from(file), &ooxml_base::Limits::default()).unwrap();
    let mut xml = String::from_utf8(package.read(SLIDE).unwrap().unwrap().to_vec()).unwrap();
    let mut n = 0;
    while let Some(at) = xml.find(&format!("<a:ext uri=\"{}\"", ooxml_slides::ids::STAMP_URI)) {
        let end = at + xml[at..].find("</a:ext>").unwrap() + "</a:ext>".len();
        n += 1;
        let made = match by {
            By::PowerPoint => format!(
                r#"<a:ext uri="{}"><a16:creationId xmlns:a16="http://schemas.microsoft.com/office/drawing/2014/main" id="{{33333333-3333-4333-8333-{n:012}}}"/></a:ext>"#,
                ooxml_slides::ids::CREATION_ID_URI
            ),
            _ => String::new(),
        };
        xml.replace_range(at..end, &made);
    }
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    package.with_tree(SLIDE, tree).unwrap().save().unwrap()
}

/// A deck open in `s`, its version's token and its bytes.
fn opened(s: &Session) -> (DocId, String, Vec<u8>) {
    let d = open(s, DECK);
    let (base, bytes) = (token(s, &d), s.save(&d).unwrap());
    (d, base, bytes)
}

fn after_the_refresh(by: By) {
    for kind in KINDS {
        let s = session();
        let (d, base, bytes) = opened(&s);
        let doc = d.to_string();
        let ours = add(&s, &doc, kind, "ours");
        let file = theirs(&bytes, |o, doc| {
            add(o, doc, kind, "theirs");
        });
        refresh(&s, &d, (&base, &bytes), written_by(by, file));
        let case = format!("{kind:?} by {by:?}, {ours}");
        if kind == Kind::Table {
            let cell = json!({"doc": doc, "items": [{"target": format!("{ours}/cell0,0"), "text": "written"}]});
            let reply = call(&s, "ppt_set_text", cell);
            theirs_stands(&s, &d, &reply, "<a:t>theirs cell</a:t>", &case);
        }
        let reply = named(&s, &doc, &ours, "written");
        theirs_stands(&s, &d, &reply, r#"name="theirs""#, &case);
    }
}

#[test]
fn a_call_after_a_refresh_never_changes_a_shape_of_another_session() {
    after_the_refresh(By::Session);
}

#[test]
fn a_call_after_a_refresh_never_changes_a_shape_without_ids() {
    after_the_refresh(By::Plain);
}

#[test]
fn a_call_after_a_refresh_never_changes_a_shape_of_powerpoints() {
    after_the_refresh(By::PowerPoint);
}

/// A clock that runs what it was given once, after `skip` readings: the store reads the time as
/// a call's edit starts, once the call has read the deck and checked its target there.
#[derive(Default)]
struct Meanwhile(Mutex<(usize, Option<Box<dyn FnOnce() + Send>>)>);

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
            run();
        }
        Duration::ZERO
    }
}

/// Their version comes in while a call by our address runs: before its edit is made (0, 1), and
/// after it is made and before it commits (2).
#[test]
fn a_call_in_flight_during_a_refresh_never_changes_theirs() {
    for (kind, skip) in KINDS.into_iter().flat_map(|k| (0..3).map(move |n| (k, n))) {
        let clock = Arc::new(Meanwhile::default());
        let formats: Vec<Arc<dyn Format>> = vec![Arc::new(SlidesFormat::new(repo_office_tables()))];
        let ports = Context {
            clock: Arc::clone(&clock) as Arc<dyn Clock>,
            ..context()
        };
        let s = Arc::new(Session::new(SessionConfig::default(), ports, formats));
        let (d, base, bytes) = opened(&s);
        let ours = add(&s, &d.to_string(), kind, "ours");
        let file = theirs(&bytes, |o, doc| {
            add(o, doc, kind, "theirs");
        });
        let (inside, deck) = (Arc::clone(&s), d.clone());
        let meanwhile = move || {
            refresh(&inside, &deck, (&base, &bytes), file);
        };
        *clock.0.lock().unwrap() = (skip, Some(Box::new(meanwhile)));
        let reply = named(&s, &d.to_string(), &ours, "written");
        assert!(
            clock.0.lock().unwrap().1.is_none(),
            "their version came in during the call"
        );
        theirs_stands(
            &s,
            &d,
            &reply,
            r#"name="theirs""#,
            &format!("{kind:?} at {skip}, {ours}"),
        );
    }
}

/// Our shape undone before theirs comes in: its address is not theirs.
#[test]
fn the_address_of_a_shape_undone_is_never_theirs() {
    let s = session();
    let (d, base, bytes) = opened(&s);
    let ours = add(&s, &d.to_string(), Kind::Text, "ours");
    s.undo(&d, 2, &CallContext::default()).unwrap();
    let file = theirs(&bytes, |o, doc| {
        add(o, doc, Kind::Text, "theirs");
    });
    refresh(&s, &d, (&base, &bytes), file);
    let reply = named(&s, &d.to_string(), &ours, "written");
    theirs_stands(&s, &d, &reply, r#"name="theirs""#, &ours);
    assert_eq!(reply["ok"], json!(false), "nothing answers to it: {reply}");
}

/// The texts of the slide or layout parts `deck` has, joined.
fn texts(deck: &Deck) -> String {
    let package = deck.package();
    let parts = deck.slides().iter().map(|slide| slide.part.as_str());
    parts
        .map(|part| String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap())
        .collect()
}

/// A slide each side added: a call by our slide's address, or by a shape's on it, never
/// changes or deletes theirs.
#[test]
fn a_call_by_the_address_of_our_slide_never_reaches_theirs() {
    let add_slide = |s: &Session, doc: &str, text: &str| {
        let layout = json!({"doc": doc, "layout": "Authoring Contract Layout"});
        let slide = created(&call(s, "ppt_add_slide", layout));
        let shape = created(&text_box(s, doc, &slide, text));
        (slide, shape)
    };
    let text_there = |doc: &str, _: &str, shape: &str| {
        let items = json!([{"target": shape, "text": "written"}]);
        ("ppt_set_text", json!({"doc": doc, "items": items}))
    };
    let delete = |doc: &str, slide: &str, _: &str| {
        let arguments = json!({"doc": doc, "action": "delete", "slide": slide});
        ("ppt_manage_slides", arguments)
    };
    for ask in [
        &text_there as &dyn Fn(&str, &str, &str) -> (&'static str, Value),
        &delete,
    ] {
        let s = session();
        let (d, base, bytes) = opened(&s);
        let doc = d.to_string();
        let (slide, shape) = add_slide(&s, &doc, "our words");
        let file = theirs(&bytes, |o, doc| {
            add_slide(o, doc, "their words");
        });
        refresh(&s, &d, (&base, &bytes), file);
        let (tool, arguments) = ask(&doc, &slide, &shape);
        let reply = call(&s, tool, arguments);
        let deck = Deck::read(s.snapshot(&d).unwrap().package().clone()).unwrap();
        assert!(texts(&deck).contains("their words"), "{tool} {slide}: {reply}");
    }
}

/// A layout each side added: deleting ours by its address never deletes theirs.
#[test]
fn a_call_by_the_address_of_our_layout_never_reaches_theirs() {
    let add_layout = |s: &Session, doc: &str, name: &str| {
        let arguments = json!({"doc": doc, "action": "add_layout", "text": name});
        created(&call(s, "ppt_edit_master", arguments))
    };
    let s = session();
    let d = new_deck(&s);
    let (base, bytes) = (token(&s, &d), s.save(&d).unwrap());
    let ours = add_layout(&s, &d.to_string(), "Our layout");
    let file = theirs(&bytes, |o, doc| {
        add_layout(o, doc, "Their layout");
    });
    refresh(&s, &d, (&base, &bytes), file);
    let delete = json!({"doc": d.to_string(), "action": "delete_layout", "target": ours});
    let reply = call(&s, "ppt_edit_master", delete);
    let layouts = Deck::read(s.snapshot(&d).unwrap().package().clone())
        .unwrap()
        .layouts()
        .unwrap();
    assert!(layouts.iter().any(|l| l.name == "Their layout"), "{ours}: {reply}");
}
