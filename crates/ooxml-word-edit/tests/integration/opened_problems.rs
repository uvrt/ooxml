//! The problems a document opened with, found the first time they are asked for (efficiency
//! audit E11): opening and reading never look for them; every change has them found before
//! its command runs in the store; callers racing to ask first, a writer among them, get the
//! same problems and the same document. Every text here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::editor_with_body;
use ooxml_store::{Caller, Command, Txn};
use ooxml_word_edit::validate::{full_problems, Delta};
use ooxml_word_edit::{EditError, Editor, RevisionPolicy, SetText, WordDoc};
use std::sync::Barrier;

/// Paragraphs, and two made-up problems: a bookmark without its end, a style no part has.
fn body(paragraphs: usize) -> String {
    let rest: String = (0..paragraphs)
        .map(|k| format!("<w:p><w:r><w:t>made up {k}</w:t></w:r></w:p>"))
        .collect();
    format!(r#"<w:p><w:pPr><w:pStyle w:val="NoSuch"/></w:pPr><w:bookmarkStart w:id="900" w:name="open"/></w:p>{rest}"#)
}

fn paragraph(editor: &Editor, n: usize) -> String {
    let docx = editor.opened().doc().docx().unwrap();
    docx.parts[0].ids.paragraphs().get(n).unwrap().id
}

/// A command that only says whether the opened problems were found when it ran.
struct Asks<'e>(&'e Editor);

impl Command<WordDoc> for Asks<'_> {
    type Out = bool;
    type Error = EditError;

    fn validate(&self, _doc: &WordDoc) -> Result<(), EditError> {
        assert!(self.0.baseline_found(), "validated in the store before they were found");
        Ok(())
    }

    fn prepare(&self, _tx: &mut Txn<'_, WordDoc>) -> Result<bool, EditError> {
        Ok(self.0.baseline_found())
    }
}

#[test]
fn opening_and_reading_do_not_look_for_them_and_a_change_finds_them_before_the_store() {
    let editor = editor_with_body(&body(3));
    assert!(!editor.baseline_found());
    let _ = paragraph(&editor, 1);
    assert!(!editor.baseline_found());
    let ran = editor.run(&Caller::anonymous(), &Asks(&editor)).unwrap();
    assert!(ran.out);
    let codes: Vec<&str> = editor.baseline().iter().map(|p| p.code.as_str()).collect();
    assert!(
        codes.contains(&"bookmark-unpaired") && codes.contains(&"style-missing"),
        "{codes:?}"
    );
    assert_eq!(editor.baseline(), full_problems(editor.opened().doc()).unwrap());
}

#[test]
fn racing_first_callers_and_a_writer_find_the_same_problems() {
    let editor = editor_with_body(&body(400));
    let expected = full_problems(editor.opened().doc()).unwrap();
    let target = paragraph(&editor, 5);
    let start = Barrier::new(5);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                start.wait();
                assert_eq!(editor.baseline(), expected);
            });
        }
        scope.spawn(|| {
            start.wait();
            let edit = SetText {
                target: ooxml_word_model::address::Address::from(target.clone()),
                text: "written meanwhile".to_owned(),
                policy: RevisionPolicy::Untracked,
            };
            let done = editor.run(&Caller::named("writer"), &edit).unwrap();
            assert_eq!(done.validation, Delta::of(&expected, &expected));
        });
    });
    let head = editor.store().snapshot();
    assert_eq!(
        head.doc().docx().unwrap().parts[0].texts().get(5),
        Some("written meanwhile")
    );
    // the opened version's problems, though the head has moved on
    assert_eq!(editor.baseline(), full_problems(editor.opened().doc()).unwrap());
}
