//! The shared tools' definitions ooxml-tools-word did not hold before (`edit_smartart`,
//! `style_by_value`) against ooxml-edit's shared specs: each export is its golden
//! (`tests/golden/<name>.json`, written from ooxml-edit's definition as the Rust export
//! writes one), byte for byte. The others' goldens are `ooxml-tools-word`'s.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_tools::ToolArgs;
use ooxml_tools_shared::{EditSmartArt, SetProperties, StyleByValue};
use serde_json::Value;

fn golden(name: &str) -> String {
    let path = format!("{}/tests/golden/{name}.json", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

#[test]
fn edit_smartart_is_ooxml_edits() {
    assert_eq!(
        format!("{}\n", EditSmartArt::spec().export(None)),
        golden("edit_smartart")
    );
}

#[test]
fn style_by_value_is_ooxml_edits() {
    assert_eq!(
        format!("{}\n", StyleByValue::spec().export(None)),
        golden("style_by_value")
    );
}

/// Round 61: `set_properties` took workbook-only arguments (`custom`, `refresh_pivots`,
/// `pivots`); what a document's and a deck's model is sent stays byte for byte as before:
/// Word's golden canonical (round 54) and pptx-agent's committed spec (round 61's #769).
#[test]
fn set_properties_is_unchanged_for_documents_and_decks() {
    let root = format!("{}/../..", env!("CARGO_MANIFEST_DIR"));
    let read = |path: &str| -> Value {
        serde_json::from_str(&std::fs::read_to_string(format!("{root}/{path}")).unwrap()).unwrap()
    };
    let spec = SetProperties::spec();
    let docx = spec.export(Some(&["docx"]));
    let word = read("crates/ooxml-tools-word/tests/golden/set_properties.json");
    assert_eq!(docx["canonical"].to_string(), word["canonical"].to_string());
    let pptx = spec.export(Some(&["pptx"]));
    let deck = read("python/pptx-agent/tests/specs/set_properties.json");
    assert_eq!(pptx["canonical"], deck["input_schema"]);
    assert_eq!(pptx["description"], deck["description"]);
    let xlsx = spec.export(Some(&["xlsx"]));
    let names: Vec<&String> = xlsx["canonical"]["properties"].as_object().unwrap().keys().collect();
    assert_eq!(
        names,
        [
            "doc",
            "title",
            "author",
            "language",
            "subject",
            "custom",
            "refresh_pivots",
            "pivots"
        ]
    );
}
