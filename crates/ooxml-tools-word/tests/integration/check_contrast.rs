//! `check`'s `contrast` on a document (W-facts WF1): text drawn in low contrast with the
//! topmost fill behind it, automatic text as Word draws it (white on a dark shading, a
//! highlight never changing it: probe C1), one entry per paragraph, lowest first; made-up
//! paragraphs.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::check::{checked, versions};
use crate::common::engine;
use ooxml_tools_word::{EnginePages, LastCheck};
use serde_json::{json, Value};
use std::sync::Arc;

/// The fixture with made-up paragraphs first: pale text on the page, automatic text on a
/// dark paragraph shading (white: fine), the same highlighted yellow (white on yellow).
fn with_colours() -> ooxml_opc::Package {
    let (first, _) = versions();
    let xml = String::from_utf8(first.read("word/document.xml").unwrap().unwrap().to_vec()).unwrap();
    let body = xml.find("<w:body>").unwrap() + "<w:body>".len();
    let paragraphs = concat!(
        r#"<w:p><w:r><w:rPr><w:color w:val="DDDDDD"/></w:rPr><w:t>Pale grey words on the page</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:shd w:val="clear" w:color="auto" w:fill="1F1F1F"/></w:pPr>"#,
        r#"<w:r><w:t>White on a dark shading</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:shd w:val="clear" w:color="auto" w:fill="1F1F1F"/></w:pPr>"#,
        r#"<w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>White on a yellow highlight</w:t></w:r></w:p>"#,
    );
    let edited = format!("{}{paragraphs}{}", &xml[..body], &xml[body..]);
    first.with_bytes("word/document.xml", Arc::from(edited.into_bytes()))
}

fn contrast(minimum: f64) -> Value {
    let layout = EnginePages::of(engine());
    let reply = checked(
        &with_colours(),
        1,
        json!({"doc": "d1", "contrast": minimum, "pages": [1]}),
        &LastCheck::default(),
        Some(&layout),
    );
    reply["data"]["layout"].clone()
}

#[test]
fn low_contrast_text_is_listed_lowest_first_with_what_is_behind_it() {
    let layout = contrast(4.5);
    let found = layout["contrast"].as_array().unwrap();
    let texts: Vec<&str> = found.iter().map(|e| e["text"].as_str().unwrap()).collect();
    // white on yellow (1.07), pale grey on white (1.36), then the fixture's grey caption
    // (4.0); white on the dark shading not
    assert_eq!(
        texts[..2],
        ["White on a yellow highlight", "Pale grey words on the page"],
        "{layout}"
    );
    assert_eq!(found.len(), 3, "{layout}");
    assert!(texts[2].starts_with("Figure:"), "{layout}");
    let highlight = &found[0];
    assert_eq!(highlight["color"], "#FFFFFF");
    assert_eq!(highlight["behind"], "#FFFF00");
    assert_eq!(highlight["over"], "highlight");
    assert_eq!(highlight["source"], "automatic");
    assert_eq!(highlight["pages"], json!([1]));
    let pale = &found[1];
    assert_eq!(
        (&pale["color"], &pale["behind"]),
        (&json!("#DDDDDD"), &json!("#FFFFFF"))
    );
    assert_eq!((&pale["over"], &pale["source"]), (&json!("page"), &json!("run")));
    assert!(pale["ratio"].as_f64().unwrap() < 1.5, "{pale}");
    assert!(pale["para"].as_str().is_some_and(|p| !p.is_empty()), "{pale}");
    assert!(layout["contrast_note"]
        .as_str()
        .unwrap()
        .starts_with("contrast: measured"));
    // the keys come after the layout's own, in the reply's order
    let keys: Vec<&String> = layout.as_object().unwrap().keys().collect();
    assert_eq!(keys[keys.len() - 2..], ["contrast", "contrast_note"]);
}

#[test]
fn a_low_threshold_lists_nothing_and_says_no_note() {
    let layout = contrast(1.0);
    assert_eq!(layout["contrast"], json!([]), "{layout}");
    assert!(layout.get("contrast_note").is_none());
}
