use crate::common::{call, minimal, session, DECK};
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_session::DocKind;
use ooxml_session_slides::exports;
use serde_json::{json, Value};
use std::sync::Arc;

#[test]
fn opens_and_saves_a_deck_byte_for_byte_and_closes_it() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let opened = s.snapshot(&d).unwrap();
    let summary = s.format_doc(&d).unwrap().summary(opened.any()).unwrap();
    assert_eq!(
        Value::Object(summary),
        json!({"slides": 1, "title": null, "size": {"w": 720.0, "h": 405.0}, "next": "call describe"})
    );
    let saved = s.save(&d).unwrap();
    let given = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let again = Package::open(Arc::from(saved.as_slice()), &Limits::default()).unwrap();
    assert_eq!(again.part_names(), given.part_names());
    for part in given.part_names() {
        assert_eq!(
            again.read_saved(&part).unwrap(),
            given.read_saved(&part).unwrap(),
            "{part}"
        );
    }
    s.close(&d).unwrap();
    assert!(s.snapshot(&d).is_err());
}

#[test]
fn every_tool_not_served_is_refused_not_supported_and_changes_nothing() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let mut asked = 0;
    for export in exports(false) {
        let name = export["name"].as_str().unwrap();
        if matches!(
            name,
            "undo" | "read_batch" | "describe" | "ppt_read_slides" | "find_text" | "ppt_design_facts" | "ppt_set_text"
        ) {
            continue;
        }
        let reply = call(&s, name, minimal(&export, &d.to_string()));
        assert_eq!(reply["ok"], json!(false), "{name}: {reply}");
        let form = reply["error"]["details"]["not_supported"].as_str().unwrap_or_default();
        assert!(
            form.starts_with(name) && form.ends_with(" on a deck"),
            "{name}: {reply}"
        );
        asked += 1;
    }
    assert_eq!(asked, 24);
    assert_eq!(s.snapshot(&d).unwrap().number(), 0);
    let undone = call(&s, "undo", json!({"doc": d.to_string()}));
    assert_eq!(undone["ok"], json!(false), "{undone}");
}

#[test]
fn describe_reads_the_deck_at_a_glance() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let reply = call(&s, "describe", json!({"doc": d.to_string()}));
    assert_eq!(reply["ok"], json!(true), "{reply}");
    assert_eq!(reply["summary"], json!("1 slide(s), 1 layout(s)"));
    assert_eq!(reply["data"]["slides"][0]["id"], json!("s:256"));
    assert_eq!(reply["data"]["baseline_problems"], json!([]));
    assert_eq!(s.snapshot(&d).unwrap().number(), 0);
}

#[test]
fn ppt_read_slides_reads_the_outline_and_compact_and_refuses_svg() {
    let s = session();
    let d = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap();
    let reply = call(
        &s,
        "ppt_read_slides",
        json!({"doc": d.to_string(), "detail": "outline"}),
    );
    assert_eq!(reply["ok"], json!(true), "{reply}");
    assert_eq!(reply["summary"], json!("Outline of slide(s) 1"));
    assert!(reply["data"].as_str().unwrap().starts_with("<!-- s:256 "), "{reply}");
    let compact = call(
        &s,
        "ppt_read_slides",
        json!({"doc": d.to_string(), "detail": "compact"}),
    );
    assert_eq!(compact["total"], json!(6), "{compact}");
    let svg = call(&s, "ppt_read_slides", json!({"doc": d.to_string(), "detail": "svg"}));
    assert_eq!(
        svg["error"]["details"]["not_supported"],
        json!("ppt_read_slides svg on a deck"),
        "{svg}"
    );
}
