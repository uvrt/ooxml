//! Decisions that look at a block next to the one an edit writes (lane fix-move-read): the
//! edit prepared on one version, an edit of that neighbour committed before it commits; the
//! result the same, byte for byte, as the two run serially in commit order make it (or the
//! same refusal).
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{editor, fixture, written};
use crate::interleave::Paused;
use ooxml_store::{Caller, Command};
use ooxml_word_edit::{DeleteBlock, EditError, Editor, InsertParagraph, RevisionPolicy, Tracking, WordDoc};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;
use std::sync::Mutex;

const FIXTURE: &str = "generated/ids-and-markup.docx";

fn tracked() -> RevisionPolicy {
    RevisionPolicy::Tracked(Tracking {
        author: "Writer 0".to_owned(),
        date: "2026-11-17T10:00:00Z".to_owned(),
    })
}

fn delete(target: &str, policy: RevisionPolicy) -> DeleteBlock {
    DeleteBlock {
        target: ooxml_word_model::address::Address::from(target.to_owned()),
        policy,
    }
}

fn insert_after(anchor: &str, policy: RevisionPolicy) -> InsertParagraph {
    InsertParagraph {
        anchor: anchor.to_owned(),
        after: true,
        text: "Inserted".to_owned(),
        style: None,
        policy,
    }
}

/// `last` prepared on `shared`'s head, `between` committed before `last` commits; on
/// `serial` (the same document), the two run in that order. The documents are the same,
/// byte for byte, and `last` succeeds or is refused on both alike: whether it succeeded.
fn held_beside<B, L>(shared: &Editor, serial: &Editor, between: &B, last: L) -> bool
where
    B: Command<WordDoc, Error = EditError> + Sync,
    L: Command<WordDoc, Error = EditError> + Send + Sync,
    L::Out: Send,
{
    let (prepared, wait) = channel();
    let (release, go) = channel();
    let paused = Paused {
        command: last,
        prepared,
        go: Mutex::new(go),
        first: AtomicBool::new(true),
    };
    let done = std::thread::scope(|scope| {
        let handle = scope.spawn(|| shared.store().run(&Caller::named("last"), &paused).is_ok());
        wait.recv().unwrap();
        shared.store().run(&Caller::named("between"), between).unwrap();
        release.send(()).unwrap();
        handle.join().unwrap()
    });
    serial.store().run(&Caller::anonymous(), between).unwrap();
    let replayed = serial.store().run(&Caller::anonymous(), &paused.command).is_ok();
    assert_eq!(replayed, done, "refused alike, serial (left) and concurrent (right)");
    let body = |editor: &Editor| {
        String::from_utf8(
            editor
                .store()
                .snapshot()
                .doc()
                .tree("word/document.xml")
                .unwrap()
                .unwrap()
                .write(),
        )
        .unwrap()
    };
    assert_eq!(
        body(serial),
        body(shared),
        "the body, serial (left) and concurrent (right)"
    );
    assert_eq!(
        written(serial.store().snapshot().doc()),
        written(shared.store().snapshot().doc()),
        "the parts"
    );
    done
}

fn editors() -> (Editor, Editor) {
    let bytes = fixture(FIXTURE);
    (editor(&bytes), editor(&bytes))
}

/// A tracked deletion of a paragraph a block follows deletes its own mark; of the last one,
/// it joins into the paragraph before. The paragraph after it deleted meanwhile makes it
/// the last.
#[test]
fn a_tracked_deletion_reads_the_block_after_it() {
    let (shared, serial) = editors();
    let last = delete("p:1A2B3C16", tracked());
    assert!(held_beside(
        &shared,
        &serial,
        &delete("p:1A2B3C17", RevisionPolicy::Untracked),
        last
    ));
}

/// A tracked paragraph inserted after the last block takes the anchor's mark; after one a
/// block follows, it is marked inserted itself. The block after the anchor deleted
/// meanwhile makes the anchor the last.
#[test]
fn a_tracked_insertion_reads_the_block_after_its_anchor() {
    let (shared, serial) = editors();
    let last = insert_after("p:1A2B3C16", tracked());
    assert!(held_beside(
        &shared,
        &serial,
        &delete("p:1A2B3C17", RevisionPolicy::Untracked),
        last
    ));
}

/// A cell of two paragraphs: each deletion alone leaves the other to end on; the two at
/// once would leave the cell empty. The second is refused, as in the serial order.
#[test]
fn a_deletion_reads_the_paragraph_its_container_then_ends_on() {
    let (shared, serial) = editors();
    let mut added = None;
    for editor in [&shared, &serial] {
        let done = editor
            .store()
            .run(
                &Caller::anonymous(),
                &insert_after("p:3C4D5E06", RevisionPolicy::Untracked),
            )
            .unwrap();
        added = Some(done.out.id.to_string());
    }
    let added = added.unwrap();
    let last = delete("p:3C4D5E06", RevisionPolicy::Untracked);
    assert!(!held_beside(
        &shared,
        &serial,
        &delete(&added, RevisionPolicy::Untracked),
        last
    ));
}
