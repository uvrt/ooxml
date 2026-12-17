//! Another editor's version of a deck named by the bytes its save was made from (round 68,
//! `Session::refresh` with base data): a file this session saved comes in on the version it
//! saved (`saved`); one holding what a kept version holds, its `docProps` stamps rewritten,
//! on that version (`kept`) -- each as the token would; one of a version this session never
//! had is merged three ways (`foreign`): the other editor's change lands, our step apart from
//! it stays, the one on what it changed is handed back, and the steps weighed start at the
//! oldest version kept (`history_from`); a deck that shares nothing with it still comes in.
//! A token this session holds wins over the bytes; one it does not hold, with bytes beside
//! it, gives way to them; neither, or a token it does not hold alone, is refused naming both
//! ways to name the base. Made-up decks only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{call, session, DECK};
use ooxml_opc::Package;
use ooxml_session::{CallContext, DocId, DocKind, RefreshFrom, Refreshed, RefreshedFrom, Session, SessionError};
use ooxml_slides::Deck;
use serde_json::{json, Value};
use std::sync::Arc;

/// A deck that shares nothing with [`DECK`].
const UNRELATED: &[u8] = include_bytes!("new-authored.pptx");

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

fn add_text(s: &Session, doc: &str, text: &str) {
    ok(&call(
        s,
        "ppt_add_shape",
        json!({"doc": doc, "slide": "256", "items": [{"preset": "rect", "box": {"x": 10, "y": 10, "w": 50, "h": 40}, "text": text}]}),
    ));
}

fn refresh(s: &Session, d: &DocId, from: &RefreshFrom<'_>, file: &[u8]) -> Result<Refreshed, SessionError> {
    s.refresh(d, from, Arc::from(file), "Ada", &CallContext::default())
}

fn data(bytes: &[u8]) -> RefreshFrom<'static> {
    RefreshFrom::data(Arc::from(bytes))
}

/// `bytes` with the stamps a server's save rewrites made anew: `docProps/core.xml` and
/// `docProps/app.xml`.
fn stamped(bytes: &[u8]) -> Vec<u8> {
    let package = Package::open(Arc::from(bytes), &ooxml_base::Limits::default()).unwrap();
    let core = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:creator>Server</dc:creator></cp:coreProperties>"#;
    let app = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Server</Application></Properties>"#;
    package
        .with_bytes("docProps/core.xml", Arc::from(core.as_bytes()))
        .with_bytes("docProps/app.xml", Arc::from(app.as_bytes()))
        .save()
        .unwrap()
}

/// The text of the deck's slide parts, in order.
fn slide_texts(s: &Session, d: &DocId) -> Vec<String> {
    let deck =
        Deck::read(Package::open(Arc::from(s.save(d).unwrap()), &ooxml_base::Limits::default()).unwrap()).unwrap();
    deck.slides()
        .iter()
        .map(|slide| String::from_utf8(deck.package().read(&slide.part).unwrap().unwrap().to_vec()).unwrap())
        .collect()
}

/// The deck after `ours` then their file (`edit` on the bytes saved before `ours`) came in,
/// named as `name` says (given the token and the bytes saved), and how it was found.
fn after(
    ours: impl Fn(&Session, &str),
    edit: impl Fn(&Session, &str),
    name: impl for<'a> Fn(&'a str, &'a [u8]) -> RefreshFrom<'a>,
) -> (Refreshed, Vec<u8>) {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    ours(&s, &d.to_string());
    let file = theirs(&bytes, edit);
    let done = refresh(&s, &d, &name(&base, &bytes), &file).unwrap();
    (done, s.save(&d).unwrap())
}

#[test]
fn a_file_this_session_saved_comes_in_on_its_version_as_the_token_would() {
    let ours = |s: &Session, doc: &str| add_slide(s, doc);
    let edit = |o: &Session, doc: &str| set_text(o, doc, "256.2", "their words");
    let (by_token, expected) = after(ours, edit, |base, _| RefreshFrom::token(base));
    let (by_bytes, made) = after(ours, edit, |_, bytes| data(bytes));
    assert_eq!(by_token.base, RefreshedFrom::Token);
    assert_eq!(by_bytes.base, RefreshedFrom::Saved);
    assert_eq!(by_bytes.history_from, None);
    assert!(
        by_bytes.changed && by_bytes.handed_back.is_empty(),
        "{:?}",
        by_bytes.handed_back
    );
    assert_eq!(by_bytes.parts, by_token.parts);
    assert_eq!(made, expected, "the token's path");
}

#[test]
fn a_file_holding_a_kept_version_with_new_stamps_comes_in_on_it() {
    let ours = |s: &Session, doc: &str| {
        set_text(s, doc, "256.2", "our words");
        add_slide(s, doc);
    };
    let edit = |o: &Session, doc: &str| add_text(o, doc, "their box");
    let (by_token, expected) = after(ours, edit, |base, _| RefreshFrom::token(base));
    let (by_bytes, made) = after(ours, edit, |_, bytes| data(&stamped(bytes)));
    assert_eq!(by_bytes.base, RefreshedFrom::Kept);
    assert_eq!(by_bytes.history_from, None);
    assert_eq!(by_bytes.handed_back.len(), by_token.handed_back.len());
    assert_eq!(made, expected, "the token's path");
}

#[test]
fn a_version_never_had_is_merged_three_ways_from_the_oldest_kept() {
    let s = session();
    let d = open(&s, DECK);
    let doc = d.to_string();
    let oldest = s.snapshot(&d).unwrap().version();
    set_text(&s, &doc, "256.2", "our words");
    add_slide(&s, &doc);
    // the server's version: one this session never had (a box of the server's on the slide)
    let server = theirs(DECK, |o, doc| add_text(o, doc, "server box"));
    let file = theirs(&server, |o, doc| set_text(o, doc, "256.2", "their words"));
    let done = refresh(&s, &d, &data(&server), &file).unwrap();
    assert_eq!(done.base, RefreshedFrom::Foreign);
    assert_eq!(done.history_from, Some(oldest));
    assert!(done.changed);
    assert_eq!(done.handed_back.len(), 1, "{:?}", done.handed_back);
    assert_eq!(done.handed_back[0].tool.as_deref(), Some("ppt_set_text"));
    let texts = slide_texts(&s, &d);
    assert_eq!(texts.len(), 2, "our slide stays");
    assert!(texts[0].contains("their words") && !texts[0].contains("our words"));
    assert!(
        !texts[0].contains("server box"),
        "what their base had and ours lacks is no change of theirs"
    );
    // the next refresh goes on from the token it gave; its file comes in on our version
    let next = theirs(&s.save(&d).unwrap(), |o, doc| add_text(o, doc, "next box"));
    let again = refresh(&s, &d, &RefreshFrom::token(&done.token), &next).unwrap();
    assert_eq!((again.base, again.history_from), (RefreshedFrom::Token, None));
    assert!(again.handed_back.is_empty());
    assert!(slide_texts(&s, &d)[0].contains("next box"));
}

#[test]
fn a_deck_that_shares_nothing_with_theirs_still_brings_their_version_in() {
    let s = session();
    let d = open(&s, DECK);
    set_text(&s, &d.to_string(), "256.2", "our words");
    let file = theirs(DECK, |o, doc| set_text(o, doc, "256.2", "their words"));
    let done = refresh(&s, &d, &data(UNRELATED), &file).unwrap();
    assert_eq!(done.base, RefreshedFrom::Foreign);
    assert!(done.changed);
    let texts = slide_texts(&s, &d);
    assert!(texts[0].contains("their words") && !texts[0].contains("our words"));
    assert_eq!(done.handed_back.len(), 1, "{:?}", done.handed_back);
}

#[test]
fn a_token_held_wins_over_bytes_and_one_not_held_gives_way_to_them() {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    let file = theirs(&bytes, |o, doc| set_text(o, doc, "256.2", "their words"));
    let both = RefreshFrom {
        token: Some(&base),
        data: Some(Arc::from(UNRELATED)),
    };
    let done = refresh(&s, &d, &both, &file).unwrap();
    assert_eq!(done.base, RefreshedFrom::Token);
    let s = session();
    let d = open(&s, DECK);
    let bytes = s.save(&d).unwrap();
    let stale = RefreshFrom {
        token: Some("0000000000000000-1"),
        data: Some(Arc::from(&bytes[..])),
    };
    let done = refresh(&s, &d, &stale, &file).unwrap();
    assert_eq!(done.base, RefreshedFrom::Saved);
}

#[test]
fn a_refresh_naming_no_base_is_refused_naming_both_ways() {
    let s = session();
    let d = open(&s, DECK);
    let file = theirs(DECK, |o, doc| set_text(o, doc, "256.2", "their words"));
    for (from, code) in [
        (RefreshFrom::default(), "invalid_arguments"),
        (RefreshFrom::token("0000000000000000-1"), "not_found"),
    ] {
        let error = refresh(&s, &d, &from, &file).unwrap_err().to_tool_error();
        let wire = error.to_json();
        assert_eq!(wire["code"], json!(code), "{wire}");
        let text = wire.to_string();
        assert!(text.contains("base_data") && text.contains("token"), "{wire}");
    }
}

/// `cargo test [--release] -p ooxml-session-slides --test integration -- --ignored --nocapture
/// base_data_bench`: what naming the base by bytes costs on a made-up deck of 100 slides with
/// 50 steps kept, the bytes the oldest kept version (new stamps: found last, by content) and
/// a version never had (every kept version weighed first), each beside the token's refresh of
/// the same file on a deck made the same way.
#[test]
#[ignore = "a short benchmark: cargo test -- --ignored --nocapture base_data_bench"]
fn base_data_bench() {
    let made = || {
        let s = session();
        let d = open(&s, DECK);
        let doc = d.to_string();
        for _ in 1..100 {
            add_slide(&s, &doc);
        }
        let oldest = s.save(&d).unwrap();
        let base = token(&s, &d);
        for k in 0..50 {
            add_text(&s, &doc, &format!("ours {k}"));
        }
        (s, d, base, oldest)
    };
    let (_, _, _, oldest) = made();
    let file = theirs(&oldest, |o, doc| set_text(o, doc, "256.2", "their words"));
    let never = theirs(&oldest, |o, doc| set_text(o, doc, "256.2", "the server's words"));
    let timed = |name: &str, from: &dyn for<'a> Fn(&'a str) -> RefreshFrom<'a>| {
        let (s, d, base, _) = made();
        let start = std::time::Instant::now();
        let done = refresh(&s, &d, &from(&base), &file).unwrap();
        println!("{name}: {:?} ({})", start.elapsed(), done.base.as_str());
    };
    timed("token", &|base| RefreshFrom::token(base));
    let kept = stamped(&oldest);
    timed("kept (the oldest of 51)", &|_| data(&kept));
    timed("foreign (51 weighed)", &|_| data(&never));
}
