//! Symbols typed as text (round 66 follow-up, made-up repro; decision latin-symbols-2026-12-16):
//! a new deck, a rectangle "Ticks" whose text is Wingdings as its latin font ("üü", two check
//! marks), a rectangle "Status" with a word and then a Wingdings "J" (a smiley), and a table
//! cell typed Wingdings -- `check` lists each with what the codes stand for and the
//! `ppt_format_text` items that write them as Insert Symbol does (`symbol_font`); applied,
//! check is silent, ppt_read_slides lists them as symbols, and a second pass changes nothing.

use crate::common::{call, new_deck, session};
use ooxml_session::Session;
use serde_json::{json, Value};

fn ok(reply: Value) -> Value {
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

/// What a default check lists as latin_symbols.
fn listed(s: &Session, doc: &str) -> (Value, String) {
    let reply = ok(call(s, "check", json!({"doc": doc})));
    let summary = reply["summary"].as_str().unwrap_or_default().to_owned();
    (reply["data"]["latin_symbols"].clone(), summary)
}

#[test]
fn symbols_typed_as_latin_text_are_checked_and_written_as_symbols() {
    let s = session();
    let id = new_deck(&s);
    let doc = id.to_string();
    let added = ok(call(&s, "ppt_add_slide", json!({"doc": doc, "layout": "Title Slide"})));
    let slide = added["created"][0].as_str().unwrap().to_owned();
    let shapes = ok(call(
        &s,
        "ppt_add_shape",
        json!({"doc": doc, "slide": slide, "items": [
            {"preset": "rect", "name": "Ticks", "box": {"x": 40, "y": 300, "w": 200, "h": 60},
             "paragraphs": [{"runs": [{"text": "\u{fc}\u{fc}", "font": "Wingdings"}]}]},
            {"preset": "rect", "name": "Status", "box": {"x": 300, "y": 300, "w": 200, "h": 60},
             "paragraphs": [{"runs": [{"text": "Mood "}, {"text": "J", "font": "Wingdings"}]}]},
        ]}),
    ));
    let ticks = shapes["created"][0].as_str().unwrap().to_owned();
    let status = shapes["created"][1].as_str().unwrap().to_owned();
    let table = ok(call(
        &s,
        "ppt_add_table",
        json!({"doc": doc, "slide": slide, "box": {"x": 40, "y": 380, "w": 400, "h": 80},
               "rows": 2, "columns": 2, "data": [["Item", "Status"], ["Alpha", "\u{fe}"]]}),
    ));
    let table = table["created"][0].as_str().unwrap().to_owned();
    let cell = format!("{table}/cell1,1");
    ok(call(
        &s,
        "ppt_format_text",
        json!({"doc": doc, "items": [{"target": cell, "font": "Wingdings"}]}),
    ));

    let (found, summary) = listed(&s, &doc);
    let item = |target: String| json!({"target": target, "symbol_font": "Wingdings"});
    assert_eq!(
        found,
        json!([
            {"at": ticks, "face": "Wingdings", "text": "\u{fc}", "as": "\u{2713}", "fix": [item(ticks.clone())]},
            {"at": status, "face": "Wingdings", "text": "J", "as": "\u{263a}",
             "fix": [item(format!("{status}/p0/r1"))]},
            {"at": cell, "face": "Wingdings", "text": "\u{fe}", "as": "\u{2611}", "fix": [item(cell.clone())]},
        ]),
    );
    // PowerPoint draws these right: listed, not counted as a problem
    assert!(!summary.contains("latin"), "{summary}");

    let fixes: Vec<Value> = found
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|f| f["fix"].as_array().unwrap().clone())
        .collect();
    let reply = ok(call(&s, "ppt_format_text", json!({"doc": doc, "items": fixes})));
    assert!(reply.get("warnings").is_none_or(|w| *w == json!([])), "{reply}");
    assert_eq!(listed(&s, &doc).0, Value::Null);

    // stored as Insert Symbol stores a symbol, the latin face kept
    let head = s.snapshot(&id).unwrap();
    let bytes = head.package().read("ppt/slides/slide1.xml").unwrap().unwrap();
    let xml = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(
        xml.contains(
            "<a:latin typeface=\"Wingdings\"/><a:sym typeface=\"Wingdings\" charset=\"2\"/></a:rPr><a:t>\u{f0fc}\u{f0fc}</a:t>"
        ),
        "{xml}"
    );
    assert!(xml.contains("<a:t>Mood </a:t>"), "the word stays text: {xml}");
    let geometry = ok(call(&s, "ppt_read_slides", json!({"doc": doc, "detail": "geometry"})));
    let entries = geometry["data"].as_array().unwrap();
    let of = |id: &str| entries.iter().find(|e| e["id"] == json!(id)).unwrap();
    assert_eq!(
        of(&status)["symbols"],
        json!([{"char": "F04A", "as": "\u{263a}", "font": "Wingdings"}])
    );

    // a second pass changes nothing, and says so
    let again = ok(call(
        &s,
        "ppt_format_text",
        json!({"doc": doc, "items": [item(ticks.clone())]}),
    ));
    assert!(
        again["warnings"]
            .to_string()
            .contains("the text is already Wingdings symbols: nothing changed"),
        "{again}"
    );
}
