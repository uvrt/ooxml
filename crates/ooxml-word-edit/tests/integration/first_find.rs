//! The first find of a document opened (nothing read its texts yet, efficiency audit E11)
//! holds no writer up: it reads outside the store's commit section, and two first finds
//! read the same matches. Every text here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::editor_with_body;
use ooxml_store::Caller;
use ooxml_word_edit::find::{Literal, Pattern};
use ooxml_word_edit::{Editor, Keep, ReplaceText, RevisionPolicy, SetText};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn body(paragraphs: usize) -> String {
    (0..paragraphs)
        .map(|k| format!("<w:p><w:r><w:t>made up {k}</w:t></w:r></w:p>"))
        .collect()
}

fn set_text(editor: &Editor, n: usize, text: &str) -> SetText {
    let docx = editor.opened().doc().docx().unwrap();
    SetText {
        target: ooxml_word_model::address::Address::from(docx.parts[0].ids.paragraphs().get(n).unwrap().id),
        text: text.to_owned(),
        policy: RevisionPolicy::Untracked,
    }
}

/// A literal whose first look says so and waits to be let go on.
#[derive(Debug)]
struct Waits {
    literal: Literal,
    reached: Mutex<Option<Sender<()>>>,
    go: Mutex<Receiver<()>>,
}

impl Pattern for Waits {
    fn matches(&self, text: &str) -> Result<Vec<(usize, usize, String)>, String> {
        if let Some(reached) = self.reached.lock().unwrap().take() {
            reached.send(()).unwrap();
            self.go.lock().unwrap().recv_timeout(Duration::from_secs(60)).unwrap();
        }
        self.literal.matches(text)
    }
}

#[test]
fn a_writer_commits_while_a_first_find_is_still_reading() {
    let editor = editor_with_body(&body(50));
    let (reached, is_reached) = channel();
    let (go, wait) = channel();
    let replace = ReplaceText {
        pattern: Arc::new(Waits {
            literal: Literal::new("made up 7", true, false, "found").unwrap(),
            reached: Mutex::new(Some(reached)),
            go: Mutex::new(wait),
        }),
        across: false,
        within: None,
        count: None,
        keep: Keep::First,
        policy: RevisionPolicy::Untracked,
    };
    std::thread::scope(|scope| {
        let finds = scope.spawn(|| editor.run(&Caller::named("finds"), &replace).unwrap());
        is_reached.recv_timeout(Duration::from_secs(60)).unwrap();
        // the find is under way, and this one's commit does not wait for it
        editor
            .run(&Caller::named("writes"), &set_text(&editor, 3, "written meanwhile"))
            .unwrap();
        go.send(()).unwrap();
        finds.join().unwrap();
    });
    let docx = editor.store().snapshot().doc().docx().unwrap();
    let texts = docx.parts[0].texts();
    assert_eq!(texts.get(3), Some("written meanwhile"));
    assert_eq!(texts.get(7), Some("found"));
}

#[test]
fn two_first_finds_and_a_writer_read_the_same_texts() {
    let editor = editor_with_body(&body(400));
    let start = std::sync::Barrier::new(3);
    let opened = editor.opened().doc().docx().unwrap();
    let read = || {
        start.wait();
        opened.parts[0].texts().iter().map(str::to_owned).collect::<Vec<_>>()
    };
    let (a, b) = std::thread::scope(|scope| {
        let (a, b) = (scope.spawn(read), scope.spawn(read));
        scope.spawn(|| {
            start.wait();
            editor
                .run(&Caller::named("writes"), &set_text(&editor, 3, "written meanwhile"))
                .unwrap();
        });
        (a.join().unwrap(), b.join().unwrap())
    });
    assert_eq!(a, b);
    assert_eq!(a.iter().filter(|t| t.starts_with("made up ")).count(), 400);
    let head = editor.store().snapshot().doc().docx().unwrap();
    assert_eq!(head.parts[0].texts().get(3), Some("written meanwhile"));
    assert_eq!(head.parts[0].texts().get(4), Some("made up 4"));
}
