//! A symbol font's character written and read back (production round 66 T2, made-up repro;
//! decision symbol-write-2026-12-15): a new deck, a rectangle whose first run is Wingdings 2's
//! filled circle (98) before " Low risk", a table whose cell gets Wingdings' check mark (FC)
//! before its text -- each stored as Insert Symbol stores it (U+F0xx under `a:sym`
//! charset 2), read back by geometry as {font, char, as}, and drawn as the Unicode it
//! stands for where the viewer has no copy of the face.

use crate::common::{call, new_deck, session};
use ooxml_slides::Deck;
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_render::{render_slide, RenderOptions, SlideFonts};
use serde_json::{json, Value};

fn ok(reply: Value) -> Value {
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply
}

#[test]
fn a_symbol_is_written_read_back_and_drawn() {
    let s = session();
    let id = new_deck(&s);
    let doc = id.to_string();
    let added = ok(call(&s, "ppt_add_slide", json!({"doc": doc, "layout": "Title Slide"})));
    let slide = added["created"][0].as_str().unwrap().to_owned();
    let low = json!({"font": "Wingdings 2", "char": "98"});
    let shapes = ok(call(
        &s,
        "ppt_add_shape",
        json!({"doc": doc, "slide": slide, "items": [
            {"preset": "rect", "name": "Risk", "box": {"x": 40, "y": 300, "w": 240, "h": 60},
             "paragraphs": [{"runs": [{"text": "", "symbol": low}, {"text": " Low risk"}]}]},
        ]}),
    ));
    let shape = shapes["created"][0].as_str().unwrap().to_owned();
    let table = ok(call(
        &s,
        "ppt_add_table",
        json!({"doc": doc, "slide": slide, "box": {"x": 40, "y": 380, "w": 400, "h": 80},
               "rows": 2, "columns": 2, "data": [["Item", "Status"], ["Alpha", "Done"]]}),
    ));
    let table = table["created"][0].as_str().unwrap().to_owned();
    ok(call(
        &s,
        "ppt_edit_table",
        json!({"doc": doc, "target": table, "action": "set_cells",
               "cells": [{"row": 1, "col": 1, "text": " Done", "symbol": {"font": "Wingdings", "char": "F0FC"}}]}),
    ));

    // stored as Insert Symbol stores it
    let head = s.snapshot(&id).unwrap();
    let bytes = head.package().read("ppt/slides/slide1.xml").unwrap().unwrap();
    let xml = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(
        xml.contains("<a:sym typeface=\"Wingdings 2\" charset=\"2\"/></a:rPr><a:t>\u{f098}"),
        "{xml}"
    );
    assert!(
        xml.contains("<a:sym typeface=\"Wingdings\" charset=\"2\"/></a:rPr><a:t>\u{f0fc}"),
        "{xml}"
    );
    let geometry = ok(call(&s, "ppt_read_slides", json!({"doc": doc, "detail": "geometry"})));
    let text = geometry.to_string();
    assert!(text.contains("\u{f098} Low risk"), "{text}");
    let entries = geometry["data"].as_array().unwrap();
    let of = |id: &str| entries.iter().find(|e| e["id"] == json!(id)).unwrap();
    assert_eq!(
        of(&shape)["symbols"],
        json!([{"char": "F098", "as": "\u{25cf}", "font": "Wingdings 2"}])
    );
    assert_eq!(
        of(&table)["symbols"],
        json!([{"cell": "1,1", "char": "F0FC", "as": "\u{2713}", "font": "Wingdings"}])
    );

    // the outline keeps the raw character
    let outline = ok(call(&s, "ppt_read_slides", json!({"doc": doc, "detail": "outline"})));
    assert!(outline.to_string().contains("\u{f0fc} Done"), "{outline}");

    // drawn as the Unicode it stands for, the viewer holding no copy of either face
    let deck = Deck::read(head.package().clone()).unwrap();
    let fonts = SlideFonts::of_deck(&deck);
    let options = RenderOptions::at(Clock::from_unix(1_769_850_000));
    let svg = render_slide(&deck, &deck.slides()[0], &fonts, &options)
        .unwrap()
        .unwrap()
        .svg;
    assert!(svg.contains('\u{25cf}') && svg.contains('\u{2713}'), "{svg}");
    assert!(!svg.contains('\u{f098}') && !svg.contains('\u{f0fc}'), "{svg}");
}

#[test]
fn a_symbol_with_text_is_refused_with_the_two_runs() {
    let s = session();
    let doc = new_deck(&s).to_string();
    let added = ok(call(&s, "ppt_add_slide", json!({"doc": doc, "layout": "Title Slide"})));
    let slide = added["created"][0].as_str().unwrap().to_owned();
    let reply = call(
        &s,
        "ppt_add_shape",
        json!({"doc": doc, "slide": slide, "items": [
            {"preset": "rect", "box": {"x": 40, "y": 300, "w": 240, "h": 60},
             "paragraphs": [{"runs": [{"text": "Low", "symbol": {"font": "Wingdings 2", "char": "98"}}]}]},
        ]}),
    );
    assert_eq!(reply["ok"], json!(false), "{reply}");
    let error = reply["error"].to_string();
    assert!(error.contains("a symbol or text, not both"), "{error}");
    assert!(error.contains(r#""text":"Low""#), "{error}");
}

#[test]
fn a_face_with_no_symbol_map_is_written_with_a_note_and_an_empty_symbol_ignored() {
    let s = session();
    let id = new_deck(&s);
    let doc = id.to_string();
    let added = ok(call(&s, "ppt_add_slide", json!({"doc": doc, "layout": "Title Slide"})));
    let slide = added["created"][0].as_str().unwrap().to_owned();
    let shapes = ok(call(
        &s,
        "ppt_add_shape",
        json!({"doc": doc, "slide": slide, "items": [
            {"preset": "rect", "text": "x", "box": {"x": 40, "y": 300, "w": 240, "h": 60}},
        ]}),
    ));
    let shape = shapes["created"][0].as_str().unwrap().to_owned();
    let reply = ok(call(
        &s,
        "ppt_set_text",
        json!({"doc": doc, "items": [{"target": shape, "paragraphs": [{"runs": [
            {"text": "Plain ", "symbol": {"font": "", "char": ""}},
            {"text": "", "symbol": {"font": "Segoe Fluent Icons", "char": "F098"}},
        ]}]}]}),
    ));
    let warnings = reply["warnings"].to_string();
    assert!(
        warnings.contains("items[0].paragraphs[0].runs[1].symbol: 'Segoe Fluent Icons' is no symbol font known here"),
        "{reply}"
    );
    let head = s.snapshot(&id).unwrap();
    let bytes = head.package().read("ppt/slides/slide1.xml").unwrap().unwrap();
    let xml = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(
        xml.contains("<a:sym typeface=\"Segoe Fluent Icons\"/></a:rPr><a:t>\u{f098}"),
        "{xml}"
    );
    assert!(
        xml.contains("<a:t>Plain </a:t>") && xml.matches("<a:sym").count() == 1,
        "{xml}"
    );
}
