//! Another editor's version of a Word document named by the bytes its save was made from
//! (round 68, `Session::refresh` with base data), as a deck's (ooxml-session-slides'
//! `base_data`): a file this session saved comes in on the version it saved (`saved`), one
//! holding a kept version with new `docProps` stamps on that version (`kept`), each as the
//! token would; one of a version this session never had is merged three ways (`foreign`):
//! the other editor's change lands, our step apart from it stays, the one on their paragraph
//! is handed back, and the steps weighed start at the oldest version kept (`history_from`);
//! a document that shares nothing with theirs still brings their version in. A token held
//! wins over bytes; neither, or a token not held alone, is refused naming both ways.
//! Made-up documents only.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::editing::{call, docx, session};
use ooxml_opc::Package;
use ooxml_session::{CallContext, DocId, DocKind, RefreshFrom, Refreshed, RefreshedFrom, Session, SessionError};
use serde_json::json;
use std::sync::Arc;

fn paragraphs(texts: &[(&str, &str)]) -> String {
    texts
        .iter()
        .map(|(id, text)| format!(r#"<w:p w14:paraId="{id}" w14:textId="77777777"><w:r><w:t>{text}</w:t></w:r></w:p>"#))
        .collect()
}

/// Three paragraphs, `p:11111111`, `p:22222222` and `p:33333333`.
fn three() -> Arc<[u8]> {
    docx(&paragraphs(&[
        ("11111111", "one"),
        ("22222222", "two"),
        ("33333333", "three"),
    ]))
}

fn open(s: &Session, bytes: &[u8]) -> DocId {
    s.open(Arc::from(bytes), DocKind::Docx, "shared.docx").unwrap()
}

fn token(s: &Session, d: &DocId) -> String {
    format!("{}-{}", s.nonce(), s.snapshot(d).unwrap().version())
}

fn set_text(s: &Session, d: &DocId, paragraph: &str, text: &str) {
    let done = call(
        s,
        "word_set_text",
        json!({"doc": d.to_string(), "target": format!("p:{paragraph}"), "text": text}),
        &CallContext::default(),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
}

/// Their file: `edit` run in a session of their own on `bytes`, saved.
fn theirs(bytes: &[u8], edit: impl Fn(&Session, &DocId)) -> Vec<u8> {
    let other = session();
    let d = open(&other, bytes);
    edit(&other, &d);
    other.save(&d).unwrap()
}

fn refresh(s: &Session, d: &DocId, from: &RefreshFrom<'_>, file: &[u8]) -> Result<Refreshed, SessionError> {
    s.refresh(d, from, Arc::from(file), "Ada", &CallContext::default())
}

fn data(bytes: &[u8]) -> RefreshFrom<'static> {
    RefreshFrom::data(Arc::from(bytes))
}

/// `bytes` with a server's stamp: `docProps/core.xml` made anew.
fn stamped(bytes: &[u8]) -> Vec<u8> {
    let package = Package::open(Arc::from(bytes), &ooxml_base::Limits::default()).unwrap();
    let core = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:creator>Server</dc:creator></cp:coreProperties>"#;
    package
        .with_bytes("docProps/core.xml", Arc::from(core.as_bytes()))
        .save()
        .unwrap()
}

/// The text of the saved body.
fn body(s: &Session, d: &DocId) -> String {
    let package = Package::open(Arc::from(s.save(d).unwrap()), &ooxml_base::Limits::default()).unwrap();
    String::from_utf8(package.read("word/document.xml").unwrap().unwrap().to_vec()).unwrap()
}

/// The document after our step on `p:22222222` then their file (their step on `p:11111111`,
/// on the bytes saved before ours) came in, the base named as `name` says.
fn after(name: impl for<'a> Fn(&'a str, &'a [u8]) -> RefreshFrom<'a>) -> (Refreshed, Vec<u8>) {
    let s = session();
    let d = open(&s, &three());
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    set_text(&s, &d, "22222222", "our words");
    let file = theirs(&bytes, |o, d| set_text(o, d, "11111111", "their words"));
    let done = refresh(&s, &d, &name(&base, &bytes), &file).unwrap();
    (done, s.save(&d).unwrap())
}

#[test]
fn a_file_this_session_saved_comes_in_on_its_version_as_the_token_would() {
    let (by_token, expected) = after(|base, _| RefreshFrom::token(base));
    let (by_bytes, made) = after(|_, bytes| data(bytes));
    assert_eq!(
        (by_token.base, by_bytes.base),
        (RefreshedFrom::Token, RefreshedFrom::Saved)
    );
    assert_eq!(by_bytes.history_from, None);
    assert!(
        by_bytes.changed && by_bytes.handed_back.is_empty(),
        "{:?}",
        by_bytes.handed_back
    );
    assert_eq!(by_bytes.blocks, by_token.blocks);
    assert_eq!(made, expected, "the token's path");
}

#[test]
fn a_file_holding_a_kept_version_with_a_new_stamp_comes_in_on_it() {
    let (_, expected) = after(|base, _| RefreshFrom::token(base));
    let (by_bytes, made) = after(|_, bytes| RefreshFrom::data(Arc::from(stamped(bytes))));
    assert_eq!(by_bytes.base, RefreshedFrom::Kept);
    assert_eq!(by_bytes.history_from, None);
    assert_eq!(made, expected, "the token's path");
}

#[test]
fn a_version_never_had_is_merged_three_ways_from_the_oldest_kept() {
    let s = session();
    let d = open(&s, &three());
    let oldest = s.snapshot(&d).unwrap().version();
    set_text(&s, &d, "11111111", "our one");
    set_text(&s, &d, "22222222", "our two");
    // the server's version: one this session never had (its third paragraph its own)
    let server = theirs(&three(), |o, d| set_text(o, d, "33333333", "server three"));
    let file = theirs(&server, |o, d| set_text(o, d, "11111111", "their one"));
    let done = refresh(&s, &d, &data(&server), &file).unwrap();
    assert_eq!(done.base, RefreshedFrom::Foreign);
    assert_eq!(done.history_from, Some(oldest));
    assert!(done.changed);
    assert_eq!(done.handed_back.len(), 1, "{:?}", done.handed_back);
    assert_eq!(done.handed_back[0].tool.as_deref(), Some("word_set_text"));
    assert_eq!(done.handed_back[0].blocks, vec!["p:11111111".to_owned()]);
    let text = body(&s, &d);
    assert!(text.contains("their one") && !text.contains("our one"), "{text}");
    assert!(text.contains("our two"), "our step apart from theirs stays: {text}");
    assert!(
        text.contains(">three<") && !text.contains("server three"),
        "what their base had and ours lacks is no change of theirs: {text}"
    );
}

#[test]
fn a_document_that_shares_nothing_with_theirs_still_brings_their_version_in() {
    let s = session();
    let d = open(&s, &three());
    set_text(&s, &d, "22222222", "our words");
    let unrelated = docx(&paragraphs(&[("44444444", "elsewhere")]));
    let file = theirs(&three(), |o, d| set_text(o, d, "11111111", "their words"));
    let done = refresh(&s, &d, &data(&unrelated), &file).unwrap();
    assert_eq!(done.base, RefreshedFrom::Foreign);
    assert!(done.changed);
    let text = body(&s, &d);
    assert!(text.contains("their words"), "{text}");
}

#[test]
fn a_token_held_wins_over_bytes() {
    let s = session();
    let d = open(&s, &three());
    let base = token(&s, &d);
    let file = theirs(&s.save(&d).unwrap(), |o, d| set_text(o, d, "11111111", "their words"));
    let unrelated = docx(&paragraphs(&[("44444444", "elsewhere")]));
    let both = RefreshFrom {
        token: Some(&base),
        data: Some(unrelated),
    };
    assert_eq!(refresh(&s, &d, &both, &file).unwrap().base, RefreshedFrom::Token);
}

#[test]
fn a_refresh_naming_no_base_is_refused_naming_both_ways() {
    let s = session();
    let d = open(&s, &three());
    let file = theirs(&three(), |o, d| set_text(o, d, "11111111", "their words"));
    for (from, code) in [
        (RefreshFrom::default(), "invalid_arguments"),
        (RefreshFrom::token("0000000000000000-1"), "not_found"),
    ] {
        let wire = refresh(&s, &d, &from, &file).unwrap_err().to_tool_error().to_json();
        assert_eq!(wire["code"], json!(code), "{wire}");
        let text = wire.to_string();
        assert!(text.contains("base_data") && text.contains("token"), "{wire}");
    }
}

#[test]
fn after_a_refresh_a_foreign_base_weighs_only_the_steps_since_it() {
    let s = session();
    let d = open(&s, &three());
    set_text(&s, &d, "22222222", "our two");
    let base = token(&s, &d);
    let file = theirs(&s.save(&d).unwrap(), |o, d| set_text(o, d, "11111111", "their one"));
    let came = refresh(&s, &d, &RefreshFrom::token(&base), &file).unwrap();
    set_text(&s, &d, "33333333", "our three");
    // a server's version this session never had: their whole document anew
    let unrelated = docx(&paragraphs(&[("44444444", "elsewhere")]));
    let next = theirs(&unrelated, |o, d| set_text(o, d, "44444444", "server words"));
    let done = refresh(&s, &d, &data(&unrelated), &next).unwrap();
    assert_eq!(done.base, RefreshedFrom::Foreign);
    assert_eq!(
        done.history_from,
        Some(came.version),
        "from the version their refresh made"
    );
    assert!(
        done.handed_back.iter().all(|h| h.step > came.number),
        "no step before theirs is weighed: {:?}",
        done.handed_back
    );
    assert!(body(&s, &d).contains("server words"));
}

#[test]
fn a_foreign_base_after_a_refresh_by_saved_bytes_takes_nothing_back_past_it() {
    let s = session();
    let d = open(&s, &three());
    let saved = s.save(&d).unwrap();
    let file = theirs(&saved, |o, d| set_text(o, d, "11111111", "their one"));
    set_text(&s, &d, "22222222", "ours, apart");
    let came = refresh(&s, &d, &data(&saved), &file).unwrap();
    assert_eq!(came.base, RefreshedFrom::Saved);
    // the server's version: a blank document, and their paragraph added to it
    let other = session();
    let blank = open(&other, &docx(&paragraphs(&[("55555555", "")])));
    let server = other.save(&blank).unwrap();
    let added = call(
        &other,
        "word_insert_markdown",
        json!({"doc": blank.to_string(), "at": "end", "markdown": "Server words."}),
        &CallContext::default(),
    );
    assert_eq!(added["ok"], json!(true), "{added}");
    let next = other.save(&blank).unwrap();
    let done = refresh(&s, &d, &data(&server), &next).unwrap();
    assert_eq!(
        (done.base, done.history_from),
        (RefreshedFrom::Foreign, Some(came.version))
    );
    assert!(body(&s, &d).contains("Server words."));
}

/// A redo with no caller of what they changed since our undo of it: `entangled`, naming the
/// block and what to do next; nothing changed.
#[test]
fn a_refused_redo_with_no_caller_says_entangled_and_what_changed() {
    let s = session();
    let d = open(&s, &three());
    // (a step before it: a refresh's base is one the history still holds)
    set_text(&s, &d, "33333333", "a step before");
    let (base, bytes) = (token(&s, &d), s.save(&d).unwrap());
    set_text(&s, &d, "11111111", "our words");
    let undo = |redo: bool| {
        let arguments = json!({"doc": d.to_string(), "redo": redo});
        call(&s, "undo", arguments, &CallContext::default())
    };
    assert_eq!(undo(false)["ok"], json!(true));
    let file = theirs(&bytes, |o, d| set_text(o, d, "11111111", "their words"));
    refresh(&s, &d, &RefreshFrom::token(&base), &file).unwrap();
    let at = || (s.snapshot(&d).unwrap().version(), s.numbers(&d).unwrap(), body(&s, &d));
    let before = at();
    let refused = undo(true);
    assert_eq!(refused["error"]["code"], json!("entangled"), "{refused}");
    assert_eq!(
        refused["error"]["message"],
        json!(
            "this session's undone change to d1 (version 2) cannot come back: p:11111111 changed since the undo. \
             Make the change again instead"
        )
    );
    assert!(!refused.to_string().contains("our words"), "{refused}");
    assert!(at() == before, "nothing changed");
    assert_eq!(undo(true), refused, "the same answer again");
    set_text(&s, &d, "11111111", "an edit after it");
}
