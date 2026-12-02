//! The shared tools' definitions ooxml-tools-word did not hold before (`edit_smartart`,
//! `style_by_value`) against ooxml-edit's shared specs: each export is its golden
//! (`tests/golden/<name>.json`, written from ooxml-edit's definition as the Rust export
//! writes one), byte for byte. The others' goldens are `ooxml-tools-word`'s.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_tools::ToolArgs;
use ooxml_tools_shared::{EditSmartArt, StyleByValue};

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
