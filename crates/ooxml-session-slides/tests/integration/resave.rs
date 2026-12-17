//! A deck's refresh names what a person changed, not the package (round 65, P1): our own save
//! of a version coming back unchanged is no change, though the save brought `app.xml` up to
//! date and the version kept it as opened; a save that rewrote `app.xml` alone (as
//! PowerPoint's does) lists it in `parts`, never in `blocks`, hands back no step, and the
//! changes feed shows the part alone; a real
//! edit names its shape or slide by the feed's addresses only (`<sldId>.<local>`, `s:<id>`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{call, session, DECK};
use ooxml_opc::Package;
use ooxml_session::{CallContext, DocId, DocKind, RefreshFrom, Refreshed, Session};
use serde_json::json;
use std::sync::Arc;

const APP: &str = "docProps/app.xml";

fn open(s: &Session, bytes: &[u8]) -> DocId {
    s.open(Arc::from(bytes), DocKind::Pptx, "deck.pptx").unwrap()
}

fn token(s: &Session, d: &DocId) -> String {
    format!("{}-{}", s.nonce(), s.snapshot(d).unwrap().version())
}

fn tool(s: &Session, name: &str, args: serde_json::Value) {
    let reply = call(s, name, args);
    assert_eq!(reply["ok"], json!(true), "{reply}");
}

fn refresh(s: &Session, d: &DocId, base: &str, file: Vec<u8>) -> Refreshed {
    s.refresh(
        d,
        &RefreshFrom::token(base),
        Arc::from(file),
        "Ada",
        &CallContext::default(),
    )
    .unwrap()
}

/// `bytes` with `app.xml` given a total editing time, as a save in PowerPoint rewrites it.
fn app_rewritten(bytes: &[u8]) -> Vec<u8> {
    let package = Package::open(Arc::from(bytes), &ooxml_base::Limits::default()).unwrap();
    let xml = String::from_utf8(package.read(APP).unwrap().unwrap().to_vec()).unwrap();
    let xml = xml.replace("</Properties>", "<TotalTime>3</TotalTime></Properties>");
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    package.with_tree(APP, tree).unwrap().save().unwrap()
}

/// A session whose agent added a slide (so our save moves `app.xml`'s slide count), with the
/// token of that version and our save of it.
fn edited() -> (Session, DocId, String, Vec<u8>) {
    let s = session();
    let d = open(&s, DECK);
    tool(
        &s,
        "ppt_add_slide",
        json!({"doc": d.to_string(), "layout": "Authoring Contract Layout"}),
    );
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    (s, d, base, bytes)
}

#[test]
fn our_own_save_coming_back_unedited_changes_nothing() {
    let (s, d, base, bytes) = edited();
    let package = Package::open(Arc::from(bytes.as_slice()), &ooxml_base::Limits::default()).unwrap();
    let app = String::from_utf8(package.read(APP).unwrap().unwrap().to_vec()).unwrap();
    assert!(
        app.contains("<Slides>2</Slides>"),
        "our save brought app.xml up to date: {app}"
    );
    let done = refresh(&s, &d, &base, bytes.clone());
    assert!(!done.changed, "{done:?}");
    assert!(done.blocks.is_empty() && done.parts.is_empty(), "{done:?}");
    assert_eq!(s.save(&d).unwrap(), bytes, "the save is as before");
}

#[test]
fn a_save_that_rewrote_app_xml_alone_lists_the_part_not_a_block() {
    let (s, d, base, bytes) = edited();
    // an agent's step since, on the slide: not handed back by a part-only change
    tool(
        &s,
        "ppt_set_text",
        json!({"doc": d.to_string(), "items": [{"target": "256.2", "text": "our words"}]}),
    );
    // the feed's token for this version, its records made
    let first = s.feed(&d, None, true, &CallContext::default()).unwrap().changes;
    let ours = first["token"].as_str().unwrap().to_owned();
    let done = refresh(&s, &d, &base, app_rewritten(&bytes));
    assert!(done.changed);
    assert_eq!(done.blocks, Vec::<String>::new());
    assert_eq!(done.parts, vec![APP.to_owned()]);
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    // the feed: the part, no block, no slide painted again
    let feed = s.feed(&d, Some(&ours), true, &CallContext::default()).unwrap().changes;
    assert_eq!(feed["full"], json!(false));
    assert_eq!(feed["parts"], json!([APP]));
    assert_eq!(feed["blocks"], json!({"changed": [], "came": [], "gone": []}));
    assert_eq!(feed["pages"]["changed"], json!([]));
}

#[test]
fn a_real_edit_names_its_shape_only() {
    let (s, d, base, bytes) = edited();
    let other = session();
    let o = open(&other, &bytes);
    tool(
        &other,
        "ppt_set_text",
        json!({"doc": o.to_string(), "items": [{"target": "256.2", "text": "their words"}]}),
    );
    let file = app_rewritten(&other.save(&o).unwrap());
    let done = refresh(&s, &d, &base, file);
    assert_eq!(done.blocks, vec!["256.2".to_owned()]);
    assert!(done.parts.contains(&APP.to_owned()), "{:?}", done.parts);
}

#[test]
fn a_slide_they_added_or_removed_is_named_as_a_slide() {
    let (s, d, base, bytes) = edited();
    let other = session();
    let o = open(&other, &bytes);
    tool(
        &other,
        "ppt_add_slide",
        json!({"doc": o.to_string(), "layout": "Authoring Contract Layout"}),
    );
    let done = refresh(&s, &d, &base, other.save(&o).unwrap());
    assert_eq!(done.blocks, vec!["s:258".to_owned()], "parts: {:?}", done.parts);

    let base = done.token.clone();
    let bytes = s.save(&d).unwrap();
    let other = session();
    let o = open(&other, &bytes);
    tool(
        &other,
        "ppt_manage_slides",
        json!({"doc": o.to_string(), "action": "delete", "slide": "s:257"}),
    );
    let done = refresh(&s, &d, &base, other.save(&o).unwrap());
    assert_eq!(done.blocks, vec!["s:257".to_owned()], "parts: {:?}", done.parts);
}
