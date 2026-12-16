//! An exact undo timed on a large made-up document (lane p5-rewrite's hand-back): a step keeps
//! its changes pinned to the ids they drew ([`ooxml_store::DocModel::pin`]), worked out when
//! an undo's change set is first asked for. Run with `cargo test --release -p ooxml-word-edit
//! --test integration -- --ignored --nocapture undo_cost::`. Each round: an edit committed,
//! another writer's edit prepared, the edit undone exactly (timed), then the other writer's
//! edit committed past the undo, which works out the undo's change set (timed).
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::editor_with_body;
use crate::interleave::Paused;
use ooxml_store::Caller;
use ooxml_word_edit::{RevisionPolicy, SetText};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const PARAGRAPHS: u32 = 5_000;
const ROUNDS: usize = 15;

fn set_text(id: u32, text: &str) -> SetText {
    SetText {
        target: ooxml_word_model::address::Address::from(format!("p:{:08X}", id)),
        text: text.to_owned(),
        policy: RevisionPolicy::Untracked,
    }
}

fn median(mut times: Vec<Duration>) -> f64 {
    times.sort();
    times[times.len() / 2].as_secs_f64() * 1000.0
}

#[test]
#[ignore = "a timing on a large document: cargo test --release -- --ignored --nocapture undo_cost::"]
fn an_exact_undo_on_a_large_document() {
    let id = |n: u32| 0x1000_0000 + n * 7;
    let body: String = (0..PARAGRAPHS)
        .map(|n| {
            format!(
                r#"<w:p w14:paraId="{:08X}" w14:textId="{:08X}"><w:r><w:t>Made-up paragraph {n} of the timing document, with some words in it.</w:t></w:r></w:p>"#,
                id(n),
                0x2000_0000 + n * 7
            )
        })
        .collect();
    let (mut undos, mut rebased) = (Vec::new(), Vec::new());
    for round in 0..ROUNDS {
        let shared = editor_with_body(&body);
        let mine = u32::try_from(round).unwrap() * 37 + 100;
        shared
            .run(&Caller::named("mine"), &set_text(id(mine), "one\ntwo\nthree"))
            .unwrap();
        let (prepared, wait) = channel();
        let (release, go) = channel();
        let paused = Paused {
            command: set_text(id(PARAGRAPHS - 10 - mine), "theirs"),
            prepared,
            go: Mutex::new(go),
            first: AtomicBool::new(true),
        };
        std::thread::scope(|scope| {
            let handle = scope.spawn(|| shared.run(&Caller::named("theirs"), &paused).unwrap());
            wait.recv().unwrap();
            let started = Instant::now();
            shared.store().undo().unwrap();
            undos.push(started.elapsed());
            let started = Instant::now();
            release.send(()).unwrap();
            handle.join().unwrap();
            rebased.push(started.elapsed());
        });
    }
    println!(
        "{PARAGRAPHS} paragraphs, median of {ROUNDS}: exact undo {:.2} ms, the next commit past it {:.2} ms",
        median(undos),
        median(rebased)
    );
}
