//! Another editor's version of a deck coming in (co-authoring refresh, phase 4 CF-D1): made
//! in a session of its own from a version this one gave, taken in by `Session::refresh`.
//! A step of ours on another slide is kept; one on the slide they changed is handed back,
//! named, and their text stands; slides both added are both kept, theirs with its `sldId`,
//! ours with a new one where theirs took it, each with its own relationship and part; a
//! refresh with nothing of ours since saves their file as it is; plain undo undoes our step,
//! never theirs, and refuses one that theirs merged over; the feed shows their version.
//! Since CF-D2 a slide is taken by shape: two shapes of one slide changed on the two sides
//! both stand; shapes both added are both kept, ours after theirs' base place and renumbered
//! where they meet (its stamp given anew where theirs has the same, kept where only the id
//! met, as PowerPoint's new shapes meet ours); a stamp PowerPoint copied with a shape comes
//! in dropped on the copy.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{call, session, DECK};
use ooxml_opc::Package;
use ooxml_session::{CallContext, DocId, DocKind, RefreshFrom, Refreshed, Session, SessionError};
use ooxml_slides::Deck;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Arc;

fn open(s: &Session, bytes: &[u8]) -> DocId {
    s.open(Arc::from(bytes), DocKind::Pptx, "deck.pptx").unwrap()
}

/// This session's token for its head: the base of their next save.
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

fn ok(reply: &Value) {
    assert_eq!(reply["ok"], json!(true), "{reply}");
}

fn set_text(s: &Session, doc: &str, target: &str, text: &str) {
    ok(&call(
        s,
        "ppt_set_text",
        json!({"doc": doc, "items": [{"target": target, "text": text}]}),
    ));
}

fn add_slide(s: &Session, doc: &str) {
    ok(&call(
        s,
        "ppt_add_slide",
        json!({"doc": doc, "layout": "Authoring Contract Layout"}),
    ));
}

/// A shape with `text` on the slide `slide`.
fn add_text(s: &Session, doc: &str, slide: u32, text: &str) {
    ok(&call(
        s,
        "ppt_add_shape",
        json!({"doc": doc, "slide": slide.to_string(), "items": [{"preset": "rect", "box": {"x": 10, "y": 10, "w": 50, "h": 40}, "text": text}]}),
    ));
}

fn refresh(s: &Session, d: &DocId, base: &str, file: Vec<u8>) -> Result<Refreshed, SessionError> {
    s.refresh(
        d,
        &RefreshFrom::token(base),
        Arc::from(file),
        "Ada",
        &CallContext::default(),
    )
}

/// The saved deck, read.
fn saved(s: &Session, d: &DocId) -> Deck {
    Deck::read(Package::open(Arc::from(s.save(d).unwrap()), &ooxml_base::Limits::default()).unwrap()).unwrap()
}

/// A shape with `text` on the slide `slide`, its address.
fn add_box(s: &Session, doc: &str, slide: u32, text: &str) -> String {
    let reply = call(
        s,
        "ppt_add_shape",
        json!({"doc": doc, "slide": slide.to_string(), "items": [{"preset": "rect", "box": {"x": 10, "y": 10, "w": 50, "h": 40}, "text": text}]}),
    );
    ok(&reply);
    reply["created"][0].as_str().unwrap().to_owned()
}

/// `bytes` with the first slide's XML as `edit` makes it, saved.
fn slide_edited(bytes: &[u8], edit: impl Fn(String) -> String) -> Vec<u8> {
    let package = Package::open(Arc::from(bytes), &ooxml_base::Limits::default()).unwrap();
    let xml = String::from_utf8(package.read(SLIDE).unwrap().unwrap().to_vec()).unwrap();
    let tree = ooxml_xml::parse(edit(xml).as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    package.with_tree(SLIDE, tree).unwrap().save().unwrap()
}

const SLIDE: &str = "ppt/slides/slide1.xml";

/// Each shape of the first slide: its `cNvPr@id`, its name and its local id (its address's).
fn shapes(deck: &Deck) -> Vec<(String, String, String)> {
    let tree = deck.package().tree(SLIDE).unwrap().unwrap();
    let index = ooxml_slides::ShapeIndex::of_part(tree.root());
    let names: Vec<String> = part_text(deck, SLIDE)
        .split("<p:cNvPr ")
        // (before the first, and the shape tree's own)
        .skip(2)
        .map(|rest| {
            rest.split("name=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .to_owned()
        })
        .collect();
    index
        .shapes()
        .iter()
        .zip(names)
        .map(|(s, name)| (s.cnv_id.clone().unwrap(), name, s.local.clone()))
        .collect()
}

/// The text of the slide part `part` of `deck`.
fn part_text(deck: &Deck, part: &str) -> String {
    String::from_utf8(deck.package().read(part).unwrap().unwrap().to_vec()).unwrap()
}

#[test]
fn a_step_on_another_slide_is_kept_and_their_text_lands() {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    add_slide(&s, &d.to_string());
    let file = theirs(&bytes, |o, doc| set_text(o, doc, "256.2", "their words"));
    let done = refresh(&s, &d, &base, file).unwrap();
    assert!(done.changed);
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    assert!(
        done.parts.contains(&"ppt/slides/slide1.xml".to_owned()),
        "{:?}",
        done.parts
    );
    let deck = saved(&s, &d);
    assert_eq!(deck.slides().len(), 2);
    assert!(part_text(&deck, &deck.slides()[0].part).contains("their words"));
}

#[test]
fn a_step_on_the_slide_they_changed_is_handed_back_named() {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    set_text(&s, &d.to_string(), "256.2", "our words");
    let file = theirs(&bytes, |o, doc| set_text(o, doc, "256.2", "their words"));
    let done = refresh(&s, &d, &base, file).unwrap();
    assert_eq!(done.handed_back.len(), 1, "{:?}", done.handed_back);
    let back = &done.handed_back[0];
    assert_eq!(back.tool.as_deref(), Some("ppt_set_text"));
    assert_eq!(back.blocks, vec!["256.2".to_owned()], "named by its address");
    let text = part_text(&saved(&s, &d), "ppt/slides/slide1.xml");
    assert!(text.contains("their words") && !text.contains("our words"));
}

#[test]
fn slides_both_added_are_both_kept_theirs_with_its_id() {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    add_slide(&s, &d.to_string());
    add_text(&s, &d.to_string(), 257, "our slide");
    let file = theirs(&bytes, |o, doc| {
        add_slide(o, doc);
        add_text(o, doc, 257, "their slide");
    });
    let done = refresh(&s, &d, &base, file).unwrap();
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    let deck = saved(&s, &d);
    let ids: Vec<u32> = deck.slides().iter().map(|s| s.id).collect();
    assert_eq!(ids.len(), 3, "{ids:?}");
    assert_eq!(ids[..2], [256, 257], "theirs keeps its sldId: {ids:?}");
    let parts: BTreeSet<&str> = deck.slides().iter().map(|s| s.part.as_str()).collect();
    assert_eq!(parts.len(), 3, "each slide its own part: {parts:?}");
    assert!(part_text(&deck, &deck.slides()[1].part).contains("their slide"));
    assert!(part_text(&deck, &deck.slides()[2].part).contains("our slide"));
    // a reopened deck is the same, our slide answering to its new id
    let again = session();
    let reopened = open(&again, &s.save(&d).unwrap());
    assert_eq!(saved(&again, &reopened).slides().len(), 3);
    add_text(&again, &reopened.to_string(), ids[2], "more of ours");
}

#[test]
fn a_refresh_with_nothing_of_ours_saves_their_file() {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    let file = theirs(&bytes, |o, doc| {
        set_text(o, doc, "256.2", "their words");
        add_slide(o, doc);
    });
    let done = refresh(&s, &d, &base, file.clone()).unwrap();
    assert!(done.changed);
    assert_eq!(s.save(&d).unwrap(), file, "no echo: their bytes");
    // the same version again changes nothing
    let again = refresh(&s, &d, &done.token, file).unwrap();
    assert!(!again.changed);
}

#[test]
fn plain_undo_takes_back_ours_never_theirs() {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    set_text(&s, &d.to_string(), "256.2", "our words");
    let file = theirs(&bytes, add_slide);
    let done = refresh(&s, &d, &base, file).unwrap();
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    s.undo(&d, 1, &CallContext::default()).unwrap();
    let deck = saved(&s, &d);
    assert_eq!(deck.slides().len(), 2, "their slide stays");
    assert!(!part_text(&deck, "ppt/slides/slide1.xml").contains("our words"));
    // nothing of ours is left to undo: their step is not undone
    let _ = s.undo(&d, 1, &CallContext::default());
    assert_eq!(saved(&s, &d).slides().len(), 2);
}

#[test]
fn an_undo_of_ours_that_theirs_merged_over_is_refused() {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    add_slide(&s, &d.to_string());
    let file = theirs(&bytes, add_slide);
    let done = refresh(&s, &d, &base, file).unwrap();
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    // our slide's step wrote the slide list theirs was merged into: taking it back alone
    // would take theirs with it
    assert!(s.undo(&d, 1, &CallContext::default()).is_err());
    assert_eq!(saved(&s, &d).slides().len(), 3);
}

/// Formatting a shape the way it is formatted already is no step: after a shape they added to
/// that slide, our undo takes back the format itself, and their shape stands.
#[test]
fn a_format_set_again_is_no_step_and_undo_keeps_their_shape() {
    let s = session();
    let d = open(&s, DECK);
    let format = || {
        ok(&call(
            &s,
            "ppt_format_text",
            json!({"doc": d.to_string(), "items": [{"target": "256.2", "bold": true, "size": 20}]}),
        ));
    };
    format();
    format();
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    let file = theirs(&bytes, |o, doc| add_text(o, doc, 256, "their shape"));
    let done = refresh(&s, &d, &base, file).unwrap();
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    let undone = s.undo(&d, 1, &CallContext::default());
    assert!(undone.is_ok(), "{undone:?}");
    let slide = part_text(&saved(&s, &d), SLIDE);
    assert!(
        slide.contains("their shape") && !slide.contains(r#"sz="2000""#),
        "{slide}"
    );
}

/// `ask`'s reply, refused as `entangled`: its message. The deck stays as it was (its version,
/// its history, its file: the same call gets the same answer) and takes the next edit; no key
/// of the store's is in the reply, nor the name or words of the agent that made our change.
fn entangled(s: &Session, d: &DocId, ask: impl Fn() -> Value) -> String {
    let at = || {
        (
            s.snapshot(d).unwrap().version(),
            s.numbers(d).unwrap(),
            s.save(d).unwrap(),
        )
    };
    let (before, reply) = (at(), ask());
    assert_eq!(reply["error"]["code"], json!("entangled"), "{reply}");
    let text = reply.to_string();
    for hidden in ["Part(", "Content(", "Keys(", "Everything", "agent-a", "our words"] {
        assert!(!text.contains(hidden), "{hidden}: {text}");
    }
    assert!(at() == before, "nothing changed");
    assert_eq!(ask(), reply, "the same answer again");
    add_text(s, &d.to_string(), 256, "an edit after it");
    reply["error"]["message"].as_str().unwrap().to_owned()
}

/// `name` called by the agent `agent-a`, where the undo after it names no caller.
fn as_a(s: &Session, name: &str, arguments: Value) {
    let a = CallContext {
        caller: ooxml_session::Caller::named("agent-a"),
        ..CallContext::default()
    };
    ok(&Value::Object(s.call(name, arguments, &a).to_json()));
}

/// The deck, 1100 shapes on its first slide: a change of their order is more than is told shape
/// by shape, so the slide is written whole.
fn crowded() -> Vec<u8> {
    let package = ooxml_opc::Package::open(Arc::from(DECK), &ooxml_opc::Limits::default()).unwrap();
    let xml = String::from_utf8(package.read(SLIDE).unwrap().unwrap().to_vec()).unwrap();
    let mut shapes = String::new();
    for id in 1000..2100 {
        shapes.push_str(&format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Dot"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#
        ));
    }
    let xml = xml.replace("</p:spTree>", &format!("{shapes}</p:spTree>"));
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    package.with_tree(SLIDE, tree).unwrap().save().unwrap()
}

/// A session whose latest step, `agent-a`'s, wrote the first slide whole, then their shape on
/// that slide come in; the session's token for the version before that step, and its file.
fn written_whole_then_theirs() -> (Session, DocId, String, Vec<u8>) {
    let s = session();
    let d = open(&s, &crowded());
    let order = |action: &str| {
        let arguments = json!({"doc": d.to_string(), "targets": ["256.1"], "action": action});
        as_a(&s, "ppt_arrange", arguments);
    };
    order("front");
    let (before, file) = (token(&s, &d), s.save(&d).unwrap());
    order("back");
    let base = token(&s, &d);
    let theirs = theirs(&s.save(&d).unwrap(), |o, doc| add_text(o, doc, 256, "their shape"));
    let done = refresh(&s, &d, &base, theirs).unwrap();
    assert!(done.changed && done.handed_back.is_empty(), "{:?}", done.handed_back);
    (s, d, before, file)
}

#[test]
fn a_refused_undo_with_no_caller_says_entangled_and_what_to_do() {
    let (s, d, ..) = written_whole_then_theirs();
    assert_eq!(
        entangled(&s, &d, || call(&s, "undo", json!({"doc": d.to_string()}))),
        "this session's latest change to d1 (ppt_arrange, version 2) is not the latest: refresh by editor=Ada \
         changed d1 after it (version 3), and undoing it would take back what came after. Change it back with an \
         edit, or ask whoever made the later change to undo it first"
    );
}

#[test]
fn a_refused_redo_with_no_caller_says_entangled_and_what_changed() {
    let s = session();
    let d = open(&s, DECK);
    // (a step before it: a refresh's base is one the history still holds)
    set_text(&s, &d.to_string(), "256.1", "a step before");
    let (base, bytes) = (token(&s, &d), s.save(&d).unwrap());
    let items = json!([{"target": "256.2", "text": "our words"}]);
    as_a(&s, "ppt_set_text", json!({"doc": d.to_string(), "items": items}));
    ok(&call(&s, "undo", json!({"doc": d.to_string()})));
    let file = theirs(&bytes, |o, doc| set_text(o, doc, "256.2", "their words"));
    refresh(&s, &d, &base, file).unwrap();
    assert_eq!(
        entangled(&s, &d, || call(&s, "undo", json!({"doc": d.to_string(), "redo": true}))),
        "this session's undone change to d1 (version 2) cannot come back: ppt/slides/slide1.xml changed since the \
         undo. Make the change again instead"
    );
}

/// A version of theirs made before our step, touching what it wrote: our step would be taken
/// back first, which an earlier version of theirs is in the way of.
#[test]
fn a_refresh_that_cannot_take_our_step_back_says_entangled_and_what_to_do() {
    let (s, d, before, bytes) = written_whole_then_theirs();
    let file = theirs(&bytes, |o, doc| set_text(o, doc, "256.2", "their words"));
    let message = entangled(&s, &d, || {
        let error = refresh(&s, &d, &before, file.clone()).unwrap_err();
        json!({"error": error.to_tool_error().to_json()})
    });
    assert!(message.starts_with("their version cannot come in"), "{message}");
    assert!(
        message.contains("Open their file as a document of its own"),
        "{message}"
    );
}

/// An undo while a batch over several documents holds the deck: refused, to call again.
#[test]
fn a_refused_undo_beside_a_batch_over_several_documents_says_to_call_again() {
    let s = session();
    let d = open(&s, DECK);
    set_text(&s, &d.to_string(), "256.2", "our words");
    let format = s.format_doc(&d).unwrap();
    let owner = ooxml_store::TxnOwner::new(7);
    format.stored().open_group(owner).unwrap();
    let undo = || call(&s, "undo", json!({"doc": d.to_string()}));
    let refused = undo();
    assert_eq!(refused["error"]["code"], json!("refused"), "{refused}");
    let message = refused["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("a batch over several documents is still running"),
        "{message}"
    );
    let again = json!({"tool": "undo", "arguments": {"doc": "d1", "steps": 1}});
    assert_eq!(refused["error"]["try_call"], again, "{refused}");
    assert_eq!(undo(), refused, "the same answer again");
    assert!(format.stored().drop_group(owner));
    ok(&undo());
}

#[test]
fn the_feed_shows_their_version() {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    let file = theirs(&bytes, |o, doc| set_text(o, doc, "256.2", "their words"));
    let done = refresh(&s, &d, &base, file).unwrap();
    let changes = s.feed(&d, Some(&base), true, &CallContext::default()).unwrap().changes;
    assert_eq!(changes["version"], json!(done.version), "{changes:?}");
    let changed = changes["pages"]["changed"].as_array().unwrap();
    assert!(changed.iter().any(|p| p["slide"] == json!(256)), "{changes:?}");
}

#[test]
fn the_feeds_token_with_its_field_key_is_a_base() {
    let s = session();
    let d = open(&s, DECK);
    let changes = s.feed(&d, None, true, &CallContext::default()).unwrap().changes;
    let base = changes["token"].as_str().unwrap().to_owned();
    assert!(base.contains('~'), "a deck's token names its field key: {base}");
    let bytes = s.save(&d).unwrap();
    let file = theirs(&bytes, |o, doc| set_text(o, doc, "256.2", "their words"));
    let done = refresh(&s, &d, &base, file.clone()).unwrap();
    assert!(done.changed);
    // another session's token, field key and all, is no base here
    let stranger = format!("0000000000000000-1~{}", base.rsplit_once('~').unwrap().1);
    assert!(matches!(
        refresh(&s, &d, &stranger, file),
        Err(SessionError::RefreshBase(_))
    ));
}

/// A comment added (a new authors part, related from the presentation part) on one side and
/// a slide added on the other (a duplicate there, a new slide here, which reads no slide their
/// comment changed), since one base: both relationships come in, each id naming its own part,
/// whichever side made which.
#[test]
fn a_comment_on_one_side_and_a_new_slide_on_the_other_keep_their_own_relationships() {
    let comment = |s: &Session, doc: &str, author: &str| {
        ok(&call(
            s,
            "ppt_comments",
            json!({"doc": doc, "action": "add", "author": author, "items": [{"target": "256.2", "text": author}]}),
        ));
    };
    for ours_comments in [true, false] {
        let s = session();
        let d = open(&s, DECK);
        let base = token(&s, &d);
        let bytes = s.save(&d).unwrap();
        if ours_comments {
            comment(&s, &d.to_string(), "us");
        } else {
            add_slide(&s, &d.to_string());
        }
        let file = theirs(&bytes, |o, doc| {
            if ours_comments {
                ok(&call(
                    o,
                    "ppt_manage_slides",
                    json!({"doc": doc, "action": "duplicate", "slide": "s:256"}),
                ));
            } else {
                comment(o, doc, "them");
            }
        });
        let done = refresh(&s, &d, &base, file).unwrap();
        assert!(
            done.handed_back.is_empty(),
            "ours comments: {ours_comments}: {:?}",
            done.handed_back
        );
        let deck = saved(&s, &d);
        assert_eq!(deck.slides().len(), 2, "ours comments: {ours_comments}");
        for slide in deck.slides() {
            assert!(
                slide.part.starts_with("ppt/slides/slide"),
                "ours comments: {ours_comments}: s:{} is {}",
                slide.id,
                slide.part
            );
        }
        assert!(
            deck.package().has_part("ppt/authors.xml"),
            "ours comments: {ours_comments}"
        );
        // a new shape on the second slide lands on its slide
        add_text(&s, &d.to_string(), deck.slides()[1].id, "on the new slide");
    }
}

/// A thread by `author` saying `text` on `target`: its address.
fn comment_on(s: &Session, doc: &str, author: &str, target: &str, text: &str) -> String {
    let reply = call(
        s,
        "ppt_comments",
        json!({"doc": doc, "action": "add", "author": author, "items": [{"target": target, "text": text}]}),
    );
    ok(&reply);
    reply["created"][0].as_str().unwrap().to_owned()
}

fn comment(s: &Session, doc: &str, action: &str, author: &str, comment: &str, text: &str) {
    ok(&call(
        s,
        "ppt_comments",
        json!({"doc": doc, "action": action, "author": author, "items": [{"comment": comment, "text": text}]}),
    ));
}

/// A thread as `(author, text, [(reply author, reply text)])`.
type Listed = (String, String, Vec<(String, String)>);

/// Each thread of the deck, in order.
fn threads_of(deck: &Deck) -> Vec<Listed> {
    ooxml_slides::comments::threads(deck.package(), deck.presentation(), deck.slides())
        .unwrap()
        .into_iter()
        .map(|t| {
            let replies = t.replies.into_iter().map(|r| (r.author, r.text)).collect();
            (t.author, t.text, replies)
        })
        .collect()
}

/// How many times the first slide's part names its comments part.
fn comment_rels(deck: &Deck) -> usize {
    part_text(deck, SLIDE).matches("commentRel").count()
}

/// Threads added to one slide on both sides (each side's first: both make the slide's
/// comments part, its relationship and its extension) are both kept, in one part named once
/// by the slide, by both authors (the #741 (f) authors defect: their authors part taken whole
/// lost ours); nothing is handed back. At one moment, theirs first.
#[test]
fn threads_both_sides_added_to_one_slide_are_both_kept_with_both_authors() {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    comment_on(&s, &d.to_string(), "Our Reviewer", "s:256", "ours");
    let file = theirs(&bytes, |o, doc| {
        comment_on(o, doc, "Their Reviewer", "256.2", "theirs");
    });
    let done = refresh(&s, &d, &base, file).unwrap();
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    let deck = saved(&s, &d);
    assert_eq!(
        threads_of(&deck),
        [("Their Reviewer", "theirs"), ("Our Reviewer", "ours")].map(|(a, t)| (a.to_owned(), t.to_owned(), Vec::new()))
    );
    assert_eq!(comment_rels(&deck), 1);
    let parts: Vec<String> = deck
        .package()
        .part_names()
        .into_iter()
        .filter(|p| p.starts_with("ppt/comments/"))
        .collect();
    assert_eq!(parts, ["ppt/comments/modernComment_100_0.xml"]);
    // a new thread still goes in the one part
    comment_on(&s, &d.to_string(), "Our Reviewer", "s:256", "after");
    assert_eq!(threads_of(&saved(&s, &d)).len(), 3);
}

/// Their thread on a slide, and our new shape and our thread on it (each reading the slide by
/// its extensions and the shape it names): all stand; their `commentRel` extension is not a
/// change of the slide that meets ours.
#[test]
fn their_thread_and_our_shapes_and_threads_on_one_slide_all_stand() {
    let s = session();
    let d = open(&s, DECK);
    comment_on(&s, &d.to_string(), "Base", "s:256", "base");
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    add_box(&s, &d.to_string(), 256, "our box");
    comment_on(&s, &d.to_string(), "Our Reviewer", "256.2", "ours");
    let file = theirs(&bytes, |o, doc| {
        set_text(o, doc, "256.1", "their title");
        comment_on(o, doc, "Their Reviewer", "s:256", "theirs");
    });
    let done = refresh(&s, &d, &base, file).unwrap();
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    let deck = saved(&s, &d);
    let texts: Vec<String> = threads_of(&deck).into_iter().map(|t| t.1).collect();
    assert_eq!(texts, ["base", "theirs", "ours"]);
    let slide = part_text(&deck, SLIDE);
    assert!(slide.contains("our box") && slide.contains("their title"), "{slide}");
    assert_eq!(comment_rels(&deck), 1);
}

/// One thread replied on both sides keeps both replies, in time order (theirs first at one
/// moment); a reply of ours to a thread they deleted is handed back, and the thread is gone.
#[test]
fn replies_on_both_sides_are_kept_and_one_to_a_thread_they_deleted_is_handed_back() {
    for deleted in [false, true] {
        let s = session();
        let d = open(&s, DECK);
        let thread = comment_on(&s, &d.to_string(), "Base", "s:256", "question");
        let other = comment_on(&s, &d.to_string(), "Base", "256.2", "another");
        let base = token(&s, &d);
        let bytes = s.save(&d).unwrap();
        comment(&s, &d.to_string(), "reply", "Our Reviewer", &thread, "our answer");
        let file = theirs(&bytes, |o, doc| {
            if deleted {
                ok(&call(
                    o,
                    "ppt_comments",
                    json!({"doc": doc, "action": "delete", "items": [{"comment": thread}]}),
                ));
            } else {
                comment(o, doc, "reply", "Their Reviewer", &thread, "their answer");
            }
        });
        let done = refresh(&s, &d, &base, file).unwrap();
        let deck = saved(&s, &d);
        if deleted {
            assert_eq!(done.handed_back.len(), 1, "{:?}", done.handed_back);
            assert_eq!(
                threads_of(&deck),
                [("Base".to_owned(), "another".to_owned(), Vec::new())]
            );
            continue;
        }
        assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
        let replies = [("Their Reviewer", "their answer"), ("Our Reviewer", "our answer")]
            .map(|(a, t)| (a.to_owned(), t.to_owned()))
            .to_vec();
        assert_eq!(
            threads_of(&deck),
            [
                ("Base".to_owned(), "question".to_owned(), replies),
                ("Base".to_owned(), "another".to_owned(), Vec::new())
            ]
        );
        let _ = other;
    }
}

/// Their last thread on a slide deleted while ours added one there: ours stays, its part
/// still related, declared and named by the slide; with nothing of ours, the slide's comments
/// go with theirs.
#[test]
fn a_slide_whose_threads_they_deleted_keeps_ours_wired() {
    for ours in [true, false] {
        let s = session();
        let d = open(&s, DECK);
        let thread = comment_on(&s, &d.to_string(), "Base", "s:256", "base");
        let base = token(&s, &d);
        let bytes = s.save(&d).unwrap();
        if ours {
            comment_on(&s, &d.to_string(), "Our Reviewer", "s:256", "ours");
        } else {
            add_box(&s, &d.to_string(), 256, "our box");
        }
        let file = theirs(&bytes, |o, doc| {
            ok(&call(
                o,
                "ppt_comments",
                json!({"doc": doc, "action": "delete", "items": [{"comment": thread}]}),
            ));
        });
        let done = refresh(&s, &d, &base, file).unwrap();
        assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
        let deck = saved(&s, &d);
        let texts: Vec<String> = threads_of(&deck).into_iter().map(|t| t.1).collect();
        let types = part_text(&deck, "[Content_Types].xml");
        if ours {
            assert_eq!(texts, ["ours"]);
            assert_eq!(comment_rels(&deck), 1);
            assert!(types.contains("modernComment_100_0.xml"), "{types}");
        } else {
            assert!(texts.is_empty());
            assert_eq!(comment_rels(&deck), 0);
            assert!(!types.contains("modernComment"), "{types}");
            assert!(part_text(&deck, SLIDE).contains("our box"));
        }
    }
}

#[test]
fn two_shapes_of_one_slide_changed_on_the_two_sides_both_stand() {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    set_text(&s, &d.to_string(), "256.2", "our words");
    let file = theirs(&bytes, |o, doc| set_text(o, doc, "256.1", "their words"));
    let done = refresh(&s, &d, &base, file).unwrap();
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    assert_eq!(done.blocks, vec!["256.1".to_owned()], "by address");
    assert_eq!(done.parts, vec![SLIDE.to_owned()]);
    let text = part_text(&saved(&s, &d), SLIDE);
    assert!(text.contains("their words") && text.contains("our words"), "{text}");
    // plain undo takes ours out from under theirs
    s.undo(&d, 1, &CallContext::default()).unwrap();
    let text = part_text(&saved(&s, &d), SLIDE);
    assert!(text.contains("their words") && !text.contains("our words"), "{text}");
}

#[test]
fn shapes_both_added_to_one_slide_are_both_kept_ours_renumbered() {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    let ours = add_box(&s, &d.to_string(), 256, "our box");
    let file = theirs(&bytes, |o, doc| {
        add_box(o, doc, 256, "their box");
    });
    // the same lowest free id, the same stamp, the same name on both sides
    assert_eq!(ours, "256.7");
    let done = refresh(&s, &d, &base, file).unwrap();
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    let deck = saved(&s, &d);
    let listed = shapes(&deck);
    let n = listed.len();
    // ours first (published first), theirs after it, as their id and address are; ours the
    // highest id plus one, stamped with it; both names as each side chose them
    assert_eq!(
        listed[n - 2..],
        [
            ("8".to_owned(), "Rectangle 6".to_owned(), "8".to_owned()),
            ("7".to_owned(), "Rectangle 6".to_owned(), "7".to_owned()),
        ],
        "{listed:?}"
    );
    let text = part_text(&deck, SLIDE);
    assert!(
        text.find("our box").unwrap() < text.find("their box").unwrap(),
        "{text}"
    );
    assert!(
        done.blocks.contains(&"256.7".to_owned()) && done.blocks.contains(&"256.8".to_owned()),
        "{:?}",
        done.blocks
    );
    // each answers to its address
    set_text(&s, &d.to_string(), "256.8", "ours again");
    set_text(&s, &d.to_string(), "256.7!", "theirs again");
    assert_eq!(done.renumbered, [("256.7".to_owned(), Some("256.8".to_owned()))]);
    let text = part_text(&saved(&s, &d), SLIDE);
    assert!(
        text.find("ours again").unwrap() < text.find("theirs again").unwrap(),
        "{text}"
    );
}

#[test]
fn a_shape_powerpoint_added_under_our_id_keeps_it_and_ours_keeps_its_address() {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    let ours = add_box(&s, &d.to_string(), 256, "our box");
    // PowerPoint's new shape: the next id, its creation id, no stamp
    let file = slide_edited(&bytes, |xml| {
        xml.replace(
            "</p:spTree>",
            r#"<p:sp><p:nvSpPr><p:cNvPr id="7" name="TextBox 6"><a:extLst><a:ext uri="{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}"><a16:creationId xmlns:a16="http://schemas.microsoft.com/office/drawing/2014/main" id="{33333333-3333-4333-8333-333333333333}"/></a:ext></a:extLst></p:cNvPr><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>their box</a:t></a:r></a:p></p:txBody></p:sp></p:spTree>"#,
        )
    });
    let done = refresh(&s, &d, &base, file).unwrap();
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    assert!(done.renumbered.is_empty(), "{:?}", done.renumbered);
    let listed = shapes(&saved(&s, &d));
    let n = listed.len();
    assert_eq!(
        listed[n - 2..],
        [
            ("8".to_owned(), "Rectangle 6".to_owned(), "7".to_owned()),
            (
                "7".to_owned(),
                "TextBox 6".to_owned(),
                "c33333333-3333-4333-8333-333333333333".to_owned()
            ),
        ],
        "{listed:?}"
    );
    // ours answers to the address it was given
    set_text(&s, &d.to_string(), &ours, "ours again");
    assert!(part_text(&saved(&s, &d), SLIDE).contains("ours again"));
}

#[test]
fn a_stamp_powerpoint_copied_with_a_shape_is_dropped_on_the_copy() {
    let s = session();
    let d = open(&s, DECK);
    // the contract shape stamped (changed once) before their copy was made
    set_text(&s, &d.to_string(), "256.2", "stamped");
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    set_text(&s, &d.to_string(), "256.1", "our title");
    // PowerPoint's duplicate: a copy under a new id carrying the stamp (probe shape-ids.json)
    let file = slide_edited(&bytes, |xml| {
        let start = xml.find(r#"<p:sp><p:nvSpPr><p:cNvPr id="2""#).unwrap();
        let end = start + xml[start..].find("</p:sp>").unwrap() + "</p:sp>".len();
        let copy = xml[start..end].replacen(r#"id="2""#, r#"id="9""#, 1);
        xml.replace("</p:spTree>", &format!("{copy}</p:spTree>"))
    });
    let done = refresh(&s, &d, &base, file).unwrap();
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    assert_eq!(done.blocks, vec!["256.9".to_owned()]);
    let deck = saved(&s, &d);
    let locals: Vec<(String, String)> = shapes(&deck).into_iter().map(|(id, _, local)| (id, local)).collect();
    assert!(locals.contains(&("2".to_owned(), "2".to_owned())), "{locals:?}");
    assert!(locals.contains(&("9".to_owned(), "9".to_owned())), "{locals:?}");
    assert!(part_text(&deck, SLIDE).contains("our title"));
}

/// The decks the shape-ids probe opens in PowerPoint (`shape_ids_probe.py --merged <dir>`):
/// each merged by shape here, written to the folder `OOXML_MERGED_DECKS` names -- two shapes
/// changed on the two sides, two shapes added (ours renumbered and stamped anew), PowerPoint's
/// shape under our id (ours renumbered, its stamp kept), PowerPoint's copy (its stamp dropped).
#[test]
#[ignore = "writes the probe's decks: OOXML_MERGED_DECKS=<dir> cargo test -- --ignored merged_decks"]
fn merged_decks_for_the_probe() {
    let dir = std::path::PathBuf::from(std::env::var("OOXML_MERGED_DECKS").expect("OOXML_MERGED_DECKS"));
    std::fs::create_dir_all(&dir).unwrap();
    let merged = |name: &str, ours: &dyn Fn(&Session, &str), file: &dyn Fn(&[u8]) -> Vec<u8>| {
        let s = session();
        let d = open(&s, DECK);
        set_text(&s, &d.to_string(), "256.2", "stamped");
        let base = token(&s, &d);
        let bytes = s.save(&d).unwrap();
        ours(&s, &d.to_string());
        let done = refresh(&s, &d, &base, file(&bytes)).unwrap();
        assert!(done.handed_back.is_empty(), "{name}: {:?}", done.handed_back);
        std::fs::write(dir.join(format!("{name}.pptx")), s.save(&d).unwrap()).unwrap();
    };
    merged("two-shapes", &|s, d| set_text(s, d, "256.2", "our words"), &|bytes| {
        theirs(bytes, |o, doc| set_text(o, doc, "256.1", "their words"))
    });
    merged(
        "both-added",
        &|s, d| {
            add_box(s, d, 256, "our box");
        },
        &|bytes| {
            theirs(bytes, |o, doc| {
                add_box(o, doc, 256, "their box");
            })
        },
    );
    merged(
        "powerpoint-added",
        &|s, d| {
            add_box(s, d, 256, "our box");
        },
        &|bytes| {
            slide_edited(bytes, |xml| {
                xml.replace(
                    "</p:spTree>",
                    r#"<p:sp><p:nvSpPr><p:cNvPr id="7" name="TextBox 6"><a:extLst><a:ext uri="{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}"><a16:creationId xmlns:a16="http://schemas.microsoft.com/office/drawing/2014/main" id="{33333333-3333-4333-8333-333333333333}"/></a:ext></a:extLst></p:cNvPr><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>their box</a:t></a:r></a:p></p:txBody></p:sp></p:spTree>"#,
                )
            })
        },
    );
    merged(
        "copy-unstamped",
        &|s, d| set_text(s, d, "256.1", "our title"),
        &|bytes| {
            slide_edited(bytes, |xml| {
                let start = xml.find(r#"<p:sp><p:nvSpPr><p:cNvPr id="2""#).unwrap();
                let end = start + xml[start..].find("</p:sp>").unwrap() + "</p:sp>".len();
                let copy = xml[start..end].replacen(r#"id="2""#, r#"id="9""#, 1);
                xml.replace("</p:spTree>", &format!("{copy}</p:spTree>"))
            })
        },
    );
}

/// `bytes` with the part `part`'s text as `edit` makes it, saved.
fn part_edited(bytes: &[u8], part: &str, edit: impl Fn(String) -> String) -> Vec<u8> {
    let package = Package::open(Arc::from(bytes), &ooxml_base::Limits::default()).unwrap();
    let xml = String::from_utf8(package.read(part).unwrap().unwrap().to_vec()).unwrap();
    let tree = ooxml_xml::parse(edit(xml).as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    package.with_tree(part, tree).unwrap().save().unwrap()
}

/// What a merged deck's base holds (a thread's address, or nothing), what ours does on it, and
/// their file made from it.
type Before<'a> = dyn Fn(&Session, &str) -> String + 'a;
type Ours<'a> = dyn Fn(&Session, &str, &str) + 'a;
type Their<'a> = dyn Fn(&[u8], &str) -> Vec<u8> + 'a;

/// The deck `before` makes, `ours` done on it and `file` (theirs, made from it) taken in with
/// nothing handed back, saved in `dir` as `<name>.pptx`.
fn merged_deck(dir: &std::path::Path, name: &str, before: &Before<'_>, ours: &Ours<'_>, file: &Their<'_>) {
    let s = session();
    let d = open(&s, DECK);
    let thread = before(&s, &d.to_string());
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    ours(&s, &d.to_string(), &thread);
    let done = refresh(&s, &d, &base, file(&bytes, &thread)).unwrap();
    assert!(done.handed_back.is_empty(), "{name}: {:?}", done.handed_back);
    std::fs::write(dir.join(format!("{name}.pptx")), s.save(&d).unwrap()).unwrap();
}

/// The decks the comments probe opens in PowerPoint (`comments_probe.py merged <dir>`): each
/// merged by comment here, written to the folder `OOXML_MERGED_DECKS` names -- threads both
/// sides added to one slide (theirs created later, earlier, and at our moment), one thread
/// replied on both sides, their last thread deleted beside ours, their thread beside our
/// shape and thread.
#[test]
#[ignore = "writes the probe's decks: OOXML_MERGED_DECKS=<dir> cargo test -- --ignored merged_comment_decks"]
fn merged_comment_decks_for_the_probe() {
    const COMMENTS: &str = "ppt/comments/modernComment_100_0.xml";
    let dir = std::path::PathBuf::from(std::env::var("OOXML_MERGED_DECKS").expect("OOXML_MERGED_DECKS"));
    std::fs::create_dir_all(&dir).unwrap();
    let merged = |name: &str, before: &Before<'_>, ours: &Ours<'_>, file: &Their<'_>| {
        merged_deck(&dir, name, before, ours, file)
    };
    let nothing = |_: &Session, _: &str| String::new();
    let base_thread = |s: &Session, d: &str| comment_on(s, d, "Base Reviewer", "s:256", "A thread both reply to");
    for (name, created) in [
        ("both-added-theirs-later", Some("2030-06-01T09:00:00.000")),
        ("both-added-theirs-earlier", Some("1960-06-01T09:00:00.000")),
        ("both-added-one-moment", None),
    ] {
        merged(
            name,
            &nothing,
            &|s, d, _| {
                comment_on(s, d, "Our Reviewer", "s:256", "Our thread on the slide");
                comment_on(s, d, "Our Reviewer", "256.3", "Our thread on a shape");
            },
            &|bytes, _| {
                let made = theirs(bytes, |o, doc| {
                    comment_on(o, doc, "Their Reviewer", "256.2", "Their thread on the title");
                });
                match created {
                    Some(at) => part_edited(&made, COMMENTS, |xml| {
                        let start = xml.find("created=\"").unwrap() + "created=\"".len();
                        let end = start + xml[start..].find('"').unwrap();
                        format!("{}{at}{}", &xml[..start], &xml[end..])
                    }),
                    None => made,
                }
            },
        );
    }
    merged(
        "both-replied",
        &base_thread,
        &|s, d, thread| comment(s, d, "reply", "Our Reviewer", thread, "Our answer"),
        &|bytes, thread| {
            theirs(bytes, |o, doc| {
                comment(o, doc, "reply", "Their Reviewer", thread, "Their answer")
            })
        },
    );
    merged(
        "theirs-deleted-ours-added",
        &base_thread,
        &|s, d, _| {
            comment_on(s, d, "Our Reviewer", "s:256", "Our thread after theirs went");
        },
        &|bytes, thread| {
            theirs(bytes, |o, doc| {
                ok(&call(
                    o,
                    "ppt_comments",
                    json!({"doc": doc, "action": "delete", "items": [{"comment": thread}]}),
                ));
            })
        },
    );
    merged(
        "thread-and-shapes",
        &base_thread,
        &|s, d, _| {
            add_box(s, d, 256, "our box");
            comment_on(s, d, "Our Reviewer", "256.2", "Our thread on the title");
        },
        &|bytes, _| {
            theirs(bytes, |o, doc| {
                set_text(o, doc, "256.1", "Their title");
                comment_on(o, doc, "Their Reviewer", "s:256", "Their thread on the slide");
            })
        },
    );
}
