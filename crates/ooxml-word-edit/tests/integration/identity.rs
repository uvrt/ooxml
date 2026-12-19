//! Blocks of the same XML are still two blocks: the parser shares equal small subtrees, so
//! two equal content controls may be one node, and what an edit reports tells them apart by
//! their place, never by node identity. These tests run under ooxml-xml's `share-all` (this
//! crate's dev-dependency), so the two are one node on every run.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::editor_with_body;
use ooxml_store::Caller;
use ooxml_word_edit::touched::touched;
use ooxml_word_edit::{RevisionPolicy, SetText};
use std::sync::Arc;

/// Two content controls of the same XML (one node), a paragraph between: the section an
/// edit of the paragraph touches runs from the first control to the second, each named as
/// itself.
#[test]
fn equal_content_controls_are_each_named_as_themselves() {
    let control = r#"<w:sdt><w:sdtPr><w:id w:val="7"/></w:sdtPr><w:sdtContent/></w:sdt>"#;
    let editor = editor_with_body(&format!(
        r#"{control}<w:p w14:paraId="1A000001"><w:r><w:t>Edit me</w:t></w:r></w:p>{control}"#
    ));
    let before = editor.store().snapshot().doc().clone();
    let command = SetText {
        target: ooxml_word_model::address::Address::from("p:1A000001".to_owned()),
        text: "Edited".to_owned(),
        policy: RevisionPolicy::Untracked,
    };
    editor.run(&Caller::anonymous(), &command).unwrap();
    let after = editor.store().snapshot().doc().clone();
    let docx = after.docx().unwrap();
    let body = docx
        .body()
        .unwrap()
        .root()
        .find(Some(ooxml_word_model::ids::W), "body")
        .unwrap();
    let blocks: Vec<_> = body.child_elements().cloned().collect();
    assert!(Arc::ptr_eq(&blocks[0], &blocks[2]), "one node (share-all)");
    let sections: Vec<_> = touched(&before, &after)
        .unwrap()
        .into_iter()
        .filter_map(|t| t.section)
        .collect();
    assert_eq!(sections.len(), 1, "{sections:?}");
    assert_eq!(sections[0].blocks, ["cc:7".to_owned(), "cc:7#1".to_owned()]);
}
