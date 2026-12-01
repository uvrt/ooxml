//! Decisions that look at a block next to the one an edit writes (lane fix-move-read): the
//! edit prepared on one version, an edit of that neighbour committed before it commits; the
//! result the same, byte for byte, as the two run serially in commit order make it (or the
//! same refusal).
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{editor, editor_with_body, fixture, written};
use crate::interleave::Paused;
use ooxml_store::{Caller, Command, Txn};
use ooxml_word_edit::{
    last_block_in, AddHyperlink, ControlKind, DeleteBlock, DeleteText, EditError, Editor, FillControl, Filling,
    InsertControl, InsertParagraph, InsertText, RemoveControl, RevisionPolicy, SetText, Tracking, WordDoc,
};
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

fn paragraph(id: &str, text: &str) -> String {
    format!(r#"<w:p w14:paraId="{id}" w14:textId="77777777"><w:r><w:t>{text}</w:t></w:r></w:p>"#)
}

/// Three paragraphs, then two block controls without ids (`cc@body/0`, `cc@body/1`, named
/// by their place among the part's controls), then a paragraph: on two editors.
fn two_unnamed_controls() -> (Editor, Editor) {
    let body = format!(
        "{}{}{}<w:sdt><w:sdtPr/><w:sdtContent>{}</w:sdtContent></w:sdt><w:sdt><w:sdtPr/><w:sdtContent>{}</w:sdtContent></w:sdt>{}",
        paragraph("1A2B5001", "First"),
        paragraph("1A2B5002", "Second"),
        paragraph("1A2B5003", "Third"),
        paragraph("1A2B5004", "In the first control"),
        paragraph("1A2B5005", "In the second control"),
        paragraph("1A2B5006", "After"),
    );
    (editor_with_body(&body), editor_with_body(&body))
}

/// A control put in the first paragraph meanwhile: `cc@body/1` then names the first block
/// control, which the serial order deletes.
fn a_control_put_first() -> InsertControl {
    InsertControl {
        at: ooxml_word_model::address::Address::from("p:1A2B5001@0".to_owned()),
        kind: ControlKind::Text,
        items: Vec::new(),
        tag: None,
        alias: None,
        policy: RevisionPolicy::Untracked,
    }
}

/// A control named by condition reads everything ((`names_by_id`)): which control
/// `cc@body/1` is rests on every control before it.
#[test]
fn a_control_deleted_by_its_place_reads_everything() {
    let (shared, serial) = two_unnamed_controls();
    let last = delete("cc@body/1", RevisionPolicy::Untracked);
    assert!(held_beside(&shared, &serial, &a_control_put_first(), last));
}

#[test]
fn a_control_taken_out_by_its_place_reads_everything() {
    let (shared, serial) = two_unnamed_controls();
    let last = RemoveControl {
        control: "cc@body/1".to_owned(),
        policy: RevisionPolicy::Untracked,
    };
    assert!(held_beside(&shared, &serial, &a_control_put_first(), last));
}

#[test]
fn a_control_filled_by_its_place_reads_everything() {
    let (shared, serial) = two_unnamed_controls();
    let last = FillControl {
        control: "cc@body/1".to_owned(),
        value: Filling::Text("Filled".to_owned()),
        policy: RevisionPolicy::Untracked,
    };
    assert!(held_beside(&shared, &serial, &a_control_put_first(), last));
}

/// What a tool's `end` is after, written into the first paragraph: the body's last block
/// as the edit's transaction finds it.
struct AtTheEnd;

impl Command<WordDoc> for AtTheEnd {
    type Out = Option<String>;
    type Error = EditError;

    fn validate(&self, _: &WordDoc) -> Result<(), EditError> {
        Ok(())
    }

    fn prepare(&self, tx: &mut Txn<'_, WordDoc>) -> Result<Option<String>, EditError> {
        let last = last_block_in(tx)?;
        SetText {
            target: ooxml_word_model::address::Address::from("p:1A2B5101".to_owned()),
            text: format!("The end is after {last:?}"),
            policy: RevisionPolicy::Untracked,
        }
        .prepare(tx)?;
        Ok(last)
    }
}

/// The body ending in a block control (`cc:9`, named by condition, no block key of its
/// own): what `end` is after reads everything, so the control taken out meanwhile (its
/// paragraph then the last block) is a conflict.
#[test]
fn the_end_after_a_control_reads_everything() {
    let body = format!(
        r#"{}{}{}{}<w:sdt><w:sdtPr><w:id w:val="9"/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>"#,
        paragraph("1A2B5101", "First"),
        paragraph("1A2B5102", "Second"),
        paragraph("1A2B5104", "Third"),
        paragraph("1A2B5105", "Fourth"),
        paragraph("1A2B5103", "In the control"),
    );
    let (shared, serial) = (editor_with_body(&body), editor_with_body(&body));
    let between = RemoveControl {
        control: "cc:9".to_owned(),
        policy: RevisionPolicy::Untracked,
    };
    assert!(held_beside(&shared, &serial, &between, AtTheEnd));
}

/// A batch's untracked deletion of a hyperlink's text, which lets its relationship go (the
/// main part's relationships put whole), then a tracked insertion (its author listed in the
/// people part, a merge where it lands).
struct LinkGoneThenTracked;

impl Command<WordDoc> for LinkGoneThenTracked {
    type Out = ();
    type Error = EditError;

    fn validate(&self, _: &WordDoc) -> Result<(), EditError> {
        Ok(())
    }

    fn prepare(&self, tx: &mut Txn<'_, WordDoc>) -> Result<(), EditError> {
        DeleteText {
            range: ooxml_word_model::address::Address::from("p:1A2B3C12@0:1".to_owned()),
            policy: RevisionPolicy::Untracked,
        }
        .prepare(tx)?;
        InsertText {
            at: ooxml_word_model::address::Address::from("p:1A2B3C09@1".to_owned()),
            text: "beta ".to_owned(),
            policy: tracked(),
        }
        .prepare(tx)?;
        Ok(())
    }
}

/// Seed 209 of the batch oracle (lane fix-merge-only): the relationships put whole beside
/// the people merge were no merge-only write. Another writer's tracked edit meanwhile makes
/// the people part and its relationship; the batch is prepared again, so that relationship
/// stays and both authors are listed in the one part.
#[test]
fn a_whole_relationships_part_beside_a_people_merge_reads_as_a_write() {
    // a root declaring what a dated tracked edit uses, as after a first tracked edit: no
    // tracked edit then writes the root's head, which would make the two a conflict anyway
    let (shared, serial) = (declared(), declared());
    let link = AddHyperlink {
        range: ooxml_word_model::address::Address::from("p:1A2B3C12@0:1".to_owned()),
        url: Some("https://example.com/link".to_owned()),
        anchor: None,
        policy: RevisionPolicy::Untracked,
    };
    for editor in [&shared, &serial] {
        editor.store().run(&Caller::anonymous(), &link).unwrap();
    }
    let between = SetText {
        target: ooxml_word_model::address::Address::from("p:1A2B3C0D".to_owned()),
        text: "Theirs".to_owned(),
        policy: RevisionPolicy::Tracked(Tracking {
            author: "Writer 7".to_owned(),
            date: "2026-11-17T10:00:00Z".to_owned(),
        }),
    };
    assert!(held_beside(&shared, &serial, &between, LinkGoneThenTracked));
    let parts: Vec<String> = written(shared.store().snapshot().doc())
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert!(!parts.iter().any(|n| n == "word/people1.xml"), "{parts:?}");
}

/// The fixture with its root declaring `w16du` (listed as ignorable) beside `w14`.
fn declared() -> Editor {
    use ooxml_base::Limits;
    use ooxml_opc::Package;
    let package = Package::open(fixture(FIXTURE), &Limits::default()).unwrap();
    let document = String::from_utf8(package.read("word/document.xml").unwrap().unwrap().to_vec()).unwrap();
    let document = document.replacen(
        r#"mc:Ignorable="w14""#,
        r#"xmlns:w16du="http://schemas.microsoft.com/office/word/2023/wordml/word16du" mc:Ignorable="w14 w16du""#,
        1,
    );
    let package = package.with_bytes("word/document.xml", std::sync::Arc::from(document.into_bytes()));
    ooxml_word_edit::Editor::open(
        package,
        ooxml_store::StoreConfig::default(),
        std::sync::Arc::new(crate::common::Monotonic(std::time::Instant::now())),
        std::sync::Arc::new(crate::common::Unlimited),
    )
    .unwrap()
}
