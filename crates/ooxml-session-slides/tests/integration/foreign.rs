//! Another editor's version of a deck coming in (co-authoring refresh, phase 4 CF-D1): made
//! in a session of its own from a version this one gave, taken in by `Session::refresh`.
//! A step of ours on another slide is kept; one on the slide they changed is handed back,
//! named, and their text stands; slides both added are both kept, theirs with its `sldId`,
//! ours with a new one where theirs took it, each with its own relationship and part; a
//! refresh with nothing of ours since saves their file as it is; plain undo undoes our step,
//! never theirs, and refuses one that theirs merged over; the feed shows their version.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{call, session, DECK};
use ooxml_opc::Package;
use ooxml_session::{CallContext, DocId, DocKind, Refreshed, Session, SessionError};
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
    s.refresh(d, base, Arc::from(file), "Ada", &CallContext::default())
}

/// The saved deck, read.
fn saved(s: &Session, d: &DocId) -> Deck {
    Deck::read(Package::open(Arc::from(s.save(d).unwrap()), &ooxml_base::Limits::default()).unwrap()).unwrap()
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
    assert!(
        back.blocks.contains(&"ppt/slides/slide1.xml".to_owned()),
        "{:?}",
        back.blocks
    );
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
