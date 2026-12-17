//! What a deck says about its people, cleared (round 61, made-up names): a new deck's author
//! and a commenter's name gone from the saved package once its comments are deleted and its
//! properties cleared; a comment added afterwards brings its author back; a shape's alt text
//! and click link read and set.

use crate::common::{call, session};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::{Limits, Package};
use ooxml_session::{DocId, DocKind, Format, NewDocument, Session};
use ooxml_session_slides::SlidesFormat;
use ooxml_tools::TryCall;
use serde_json::{json, Value};
use std::sync::Arc;

/// A new deck made with a title and author "Pat Example", opened.
fn new_deck(s: &Session) -> DocId {
    let retry = TryCall {
        tool: "new_document".to_owned(),
        arguments: serde_json::Map::new(),
        fill: Vec::new(),
    };
    let made = NewDocument {
        size: None,
        title: Some("Quarterly Plan"),
        author: Some("Pat Example"),
        template: None,
        created: "2026-01-05T09:00:00Z",
        locale: None,
        retry: &retry,
    };
    let bytes = SlidesFormat::new(repo_office_tables())
        .new_document(&made, &s.open_env())
        .unwrap();
    s.open(Arc::from(bytes), DocKind::Pptx, "new.pptx").unwrap()
}

/// The saved deck's parts, each with its text.
fn saved_parts(s: &Session, d: &DocId) -> Vec<(String, String)> {
    let saved = s.save(d).unwrap();
    let package = Package::open(Arc::from(saved.as_slice()), &Limits::default()).unwrap();
    package
        .part_names()
        .into_iter()
        .map(|part| {
            let bytes = package.read_saved(&part).unwrap().unwrap();
            (part, String::from_utf8_lossy(&bytes).into_owned())
        })
        .collect()
}

fn ok(reply: &Value) -> &Value {
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

#[test]
fn a_deck_keeps_no_name_of_its_author_or_commenters_once_cleared() {
    let s = session();
    let d = new_deck(&s);
    let doc = d.to_string();
    let added = ok(&call(&s, "ppt_add_slide", json!({"doc": doc, "layout": "Title Only"}))).clone();
    let slide = added["created"][0].as_str().unwrap().to_owned();
    let comment = ok(&call(
        &s,
        "ppt_comments",
        json!({"doc": doc, "action": "add", "author": "Sam Commenter", "items": [{"target": slide, "text": "Check this"}]}),
    ))
    .clone();
    let address = comment["created"][0].as_str().unwrap().to_owned();
    assert!(saved_parts(&s, &d).iter().any(|(part, _)| part == "ppt/authors.xml"));
    ok(&call(
        &s,
        "ppt_comments",
        json!({"doc": doc, "action": "delete", "items": [{"comment": address}]}),
    ));
    let parts = saved_parts(&s, &d);
    assert!(
        parts
            .iter()
            .all(|(_, text)| !text.contains("Sam Commenter") && !text.contains("authors")),
        "{parts:?}"
    );
    // the title and author set "" leave the last modifier: clear takes every property out
    ok(&call(
        &s,
        "set_properties",
        json!({"doc": doc, "title": "", "author": ""}),
    ));
    assert!(saved_parts(&s, &d).iter().any(|(_, text)| text.contains("Pat Example")));
    let cleared = ok(&call(&s, "set_properties", json!({"doc": doc, "clear": true}))).clone();
    assert_eq!(cleared["data"]["cleared"], json!(["core"]), "{cleared}");
    assert_eq!(cleared["data"]["author"], Value::Null, "{cleared}");
    let parts = saved_parts(&s, &d);
    assert!(
        parts
            .iter()
            .all(|(_, text)| !text.contains("Pat Example") && !text.contains("Quarterly Plan")),
        "{parts:?}"
    );
    // a no-op says so
    let again = ok(&call(&s, "set_properties", json!({"doc": doc, "clear": true}))).clone();
    assert_eq!(again["data"]["cleared"], json!([]), "{again}");
    assert!(
        again["warnings"][0].as_str().unwrap().contains("nothing was cleared"),
        "{again}"
    );
    // comments added afterwards bring their author back
    ok(&call(
        &s,
        "ppt_comments",
        json!({"doc": doc, "action": "add", "author": "Rae Reviewer", "items": [{"target": slide, "text": "Fine now"}]}),
    ));
    let listed = ok(&call(&s, "ppt_comments", json!({"doc": doc, "action": "list"}))).clone();
    assert_eq!(listed["data"][0]["author"], json!("Rae Reviewer"), "{listed}");
    assert!(saved_parts(&s, &d)
        .iter()
        .any(|(part, text)| part == "ppt/authors.xml" && text.contains("Rae Reviewer")));
}

#[test]
fn deleting_a_commented_slide_takes_its_authors_too() {
    let s = session();
    let d = new_deck(&s);
    let doc = d.to_string();
    let added = ok(&call(&s, "ppt_add_slide", json!({"doc": doc, "layout": "Title Only"}))).clone();
    let slide = added["created"][0].as_str().unwrap().to_owned();
    ok(&call(
        &s,
        "ppt_comments",
        json!({"doc": doc, "action": "add", "author": "Sam Commenter", "items": [{"target": slide, "text": "Check this"}]}),
    ));
    ok(&call(
        &s,
        "ppt_manage_slides",
        json!({"doc": doc, "action": "delete", "slide": slide}),
    ));
    let parts = saved_parts(&s, &d);
    assert!(
        parts.iter().all(|(_, text)| !text.contains("Sam Commenter")),
        "{parts:?}"
    );
}

#[test]
fn a_shapes_alt_text_and_click_link_are_read_and_set() {
    let s = session();
    let d = new_deck(&s);
    let doc = d.to_string();
    ok(&call(
        &s,
        "ppt_add_slide",
        json!({"doc": doc, "layout": "Title Only", "title": "Plan"}),
    ));
    let read = |s: &Session| {
        let reply = ok(&call(s, "ppt_read_slides", json!({"doc": doc, "detail": "geometry"}))).clone();
        reply["data"][0].clone()
    };
    let title = read(&s);
    let target = title["id"].as_str().unwrap().to_owned();
    assert_eq!(title.get("alt_text"), None, "{title}");
    let set = json!({"doc": doc, "items": [{"target": target, "alt_text": "A chart of sales", "alt_title": "Sales",
        "link": "https://example.org/plan"}]});
    ok(&call(&s, "ppt_set_shape", set));
    let title = read(&s);
    assert_eq!(title["alt_text"], json!("A chart of sales"), "{title}");
    assert_eq!(title["alt_title"], json!("Sales"), "{title}");
    assert_eq!(title["link"], json!("https://example.org/plan"), "{title}");
    let cleared = json!({"doc": doc, "items": [{"target": target, "alt_text": "", "alt_title": "", "link": ""}]});
    ok(&call(&s, "ppt_set_shape", cleared));
    let title = read(&s);
    for key in ["alt_text", "alt_title", "link"] {
        assert_eq!(title.get(key), None, "{key}: {title}");
    }
    let parts = saved_parts(&s, &d);
    assert!(
        parts
            .iter()
            .all(|(_, text)| !text.contains("example.org") && !text.contains("sales")),
        "{parts:?}"
    );
}

/// test_chart_cases' smartart.pptx (frozen pptx-agent stream input): a three-node list (256.3:
/// Plan, Build, Ship), a two-level list (257.3).
const SMARTART: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/e1258408478858ac17395b476a206a3b81bc83a2f77531076c4e5cd3a9009fe5.pptx"
);

/// The decks `deck_metadata_probe.py` opens in PowerPoint, written to the folder
/// `OOXML_DECKMETA_DECKS` names: the repro cleared (`cleared`), then commented again
/// (`commented-again`); a title with alt text and a click link (`alt-link`); SmartArt text
/// replaced (`smartart-replaced`).
#[test]
#[ignore = "writes the probe's decks: OOXML_DECKMETA_DECKS=<dir> cargo test -- --ignored deckmeta_decks"]
fn deckmeta_decks_for_the_probe() {
    let dir = std::path::PathBuf::from(std::env::var("OOXML_DECKMETA_DECKS").expect("OOXML_DECKMETA_DECKS"));
    std::fs::create_dir_all(&dir).unwrap();
    let s = session();
    let d = new_deck(&s);
    let doc = d.to_string();
    ok(&call(
        &s,
        "ppt_add_slide",
        json!({"doc": doc, "layout": "Title Only", "title": "Plan"}),
    ));
    let comment = ok(&call(
        &s,
        "ppt_comments",
        json!({"doc": doc, "action": "add", "author": "Sam Commenter", "items": [{"target": "s:256", "text": "Check this"}]}),
    ))
    .clone();
    std::fs::write(dir.join("commented.pptx"), s.save(&d).unwrap()).unwrap();
    let address = comment["created"][0].as_str().unwrap().to_owned();
    ok(&call(
        &s,
        "ppt_comments",
        json!({"doc": doc, "action": "delete", "items": [{"comment": address}]}),
    ));
    ok(&call(&s, "set_properties", json!({"doc": doc, "clear": true})));
    std::fs::write(dir.join("cleared.pptx"), s.save(&d).unwrap()).unwrap();
    // reopened, as an uploaded sample is, and commented on
    let again = s
        .open(Arc::from(s.save(&d).unwrap()), DocKind::Pptx, "cleared.pptx")
        .unwrap();
    ok(&call(
        &s,
        "ppt_comments",
        json!({"doc": again.to_string(), "action": "add", "author": "Rae Reviewer",
            "items": [{"target": "256.2", "text": "Fine now"}]}),
    ));
    std::fs::write(dir.join("commented-again.pptx"), s.save(&again).unwrap()).unwrap();
    let set = json!({"doc": doc, "items": [{"target": "256.2", "alt_text": "A chart of sales", "alt_title": "Sales",
        "link": "https://example.org/plan"}]});
    ok(&call(&s, "ppt_set_shape", set));
    std::fs::write(dir.join("alt-link.pptx"), s.save(&d).unwrap()).unwrap();
    let art = s.open(Arc::from(SMARTART), DocKind::Pptx, "smartart.pptx").unwrap();
    let replaced = json!({"doc": art.to_string(), "find": "e", "replace": "E", "expect": "all", "stories": "all"});
    ok(&call(&s, "replace_text", replaced));
    std::fs::write(dir.join("smartart-replaced.pptx"), s.save(&art).unwrap()).unwrap();
}
