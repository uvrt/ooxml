//! A relationship an edit makes to a file the document has already (a picture copied from another
//! document, found by its bytes): the edit depends on that file staying. Each edit prepared on one
//! version, the other committed before it, without threads.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{fixture, Monotonic, Unlimited};
use crate::foreign::png;
use ooxml_base::Limits;
use ooxml_opc::name::{normalize, rels_owner};
use ooxml_opc::Package;
use ooxml_store::{Caller, Command, StoreConfig, Txn};
use ooxml_word_edit::{
    BookmarkPolicy, CopyBlocks, CopyRange, CopySource, DeleteText, EditError, Editor, InsertPicture, Key, ListPolicy,
    RevisionPolicy, SetText, StylePolicy, UnmappedPolicy, WordDoc,
};
use std::sync::Arc;
use std::time::Instant;

const FILE: &str = "word/media/image1.png";
const HEADER: &str = "header1/p:4D5E6F03";

fn shown() -> Arc<[u8]> {
    png([200, 10, 10])
}

fn open(package: Package) -> Editor {
    let clock = Arc::new(Monotonic(Instant::now()));
    Editor::open(package, StoreConfig::default(), clock, Arc::new(Unlimited)).unwrap()
}

fn run<C: Command<WordDoc, Error = EditError>>(editor: &Editor, command: &C) {
    editor.store().run(&Caller::anonymous(), command).unwrap();
}

/// `command` prepared on the head, not committed.
fn prepared<C: Command<WordDoc, Error = EditError>>(editor: &Editor, command: &C) -> Txn<'static, WordDoc> {
    let mut tx = editor.store().begin(&Default::default());
    assert!(command.prepare(&mut tx).is_ok());
    tx
}

fn commits(editor: &Editor, tx: Txn<'static, WordDoc>) -> bool {
    editor.store().commit(&Caller::anonymous(), tx).is_some()
}

fn picture(target: &str, image: Arc<[u8]>) -> InsertPicture {
    InsertPicture {
        at: ooxml_word_model::address::Address::from(format!("{target}@0")),
        image,
        width: Some(20.0),
        alt_text: None,
        policy: RevisionPolicy::Untracked,
        svg: None,
    }
}

/// The whole text of `target`, its pictures with it, deleted.
fn delete(target: &str) -> DeleteText {
    DeleteText {
        range: ooxml_word_model::address::Address::from(target.to_owned()),
        policy: RevisionPolicy::Untracked,
    }
}

fn plain() -> Package {
    Package::open(fixture("generated/ids-and-markup.docx"), &Limits::default()).unwrap()
}

/// A document whose header alone shows [`shown`], in a paragraph of its own; the body shows another PNG, so the
/// content types keep their `Default` when the header's goes.
fn destination() -> Editor {
    let package = plain();
    let header = String::from_utf8(package.read("word/header1.xml").unwrap().unwrap().to_vec()).unwrap();
    let more = r#"<w:p w14:paraId="4D5E6F03" w14:textId="77777777"><w:r><w:t>Logo</w:t></w:r></w:p></w:hdr>"#;
    let header = header.replace("</w:hdr>", more);
    let editor = open(package.with_bytes("word/header1.xml", Arc::from(header.into_bytes())));
    run(&editor, &picture(HEADER, shown()));
    run(&editor, &picture("p:1A2B3C02", png([10, 10, 200])));
    assert!(editor.store().snapshot().doc().package().has_part(FILE));
    editor
}

/// A copy to `at` of a paragraph of another document that shows [`shown`].
fn copy(at: &str) -> CopyBlocks {
    let source = open(plain());
    run(&source, &picture("p:1A2B3C02", shown()));
    CopyBlocks {
        source: CopySource::Other(Box::new(source.store().snapshot().doc().clone())),
        range: CopyRange::Blocks("p:1A2B3C02".to_owned()),
        at: at.into(),
        policy: RevisionPolicy::Untracked,
        styles: StylePolicy::UseDestination,
        style_map: Vec::new(),
        unmapped: UnmappedPolicy::Body,
        lists: ListPolicy::Separate,
        bookmarks: BookmarkPolicy::Rename,
    }
}

/// What the document, saved and opened again, points at and has not: each relationship to a missing part, each
/// reference to a missing relationship.
fn dangling(editor: &Editor) -> Vec<String> {
    let bytes = editor.store().snapshot().doc().package().save().unwrap();
    let saved = Package::open(Arc::from(bytes), &Limits::default()).unwrap();
    let mut out = Vec::new();
    for source in saved.part_names().into_iter().filter_map(|name| rels_owner(&name)) {
        for rel in saved.relationships(&source).unwrap().iter().filter(|r| !r.external) {
            let target = rel.target_part.as_deref().map(normalize).unwrap_or_default();
            if !saved.has_part(&target) {
                out.push(format!("{source} -> {target}"));
            }
        }
    }
    for part in ["word/document.xml", "word/header1.xml", "word/footer1.xml"] {
        let rels = saved.relationships(part).unwrap();
        let used = ooxml_opc::release::references(saved.tree(part).unwrap().unwrap().root());
        out.extend(
            used.iter()
                .filter(|id| rels.get(id).is_none())
                .map(|id| format!("{part}#{id}")),
        );
    }
    out
}

/// A picture copied from another document, its file found among this one's, prepared before that file's only other
/// picture goes beside it, is prepared again, and the saved document points at no part that is gone.
#[test]
fn a_copied_picture_whose_file_goes_beside_the_copy_is_prepared_again() {
    let editor = destination();
    let copy = copy("end");
    let tx = prepared(&editor, &copy);
    run(&editor, &delete(HEADER));
    assert!(
        !editor.store().snapshot().doc().package().has_part(FILE),
        "the file went"
    );
    let committed = commits(&editor, tx);
    assert_eq!((committed, dangling(&editor)), (false, Vec::new()), "prepared again");
    run(&editor, &copy);
    assert_eq!(dangling(&editor), Vec::<String>::new());
}

/// Two copies of one picture at once, each prepared before the other commits, both commit in the end, and what makes
/// the second prepare again is only the numbers both draw, never the file both show; an edit of the text beside the
/// file's other picture is no conflict at all.
#[test]
fn two_copies_of_one_picture_do_not_meet_in_its_file() {
    let footer = "after:footer1/p:4D5E6F02";
    for (first, second) in [("end", footer), (footer, "end")] {
        let editor = destination();
        let (one, two) = (prepared(&editor, &copy(first)), prepared(&editor, &copy(second)));
        assert!(two.reads().contains(&Key::part(FILE)), "the copy depends on the file");
        let meets = one.writes().intersection(two.reads());
        let meets = meets.keys().expect("no copy writes everything");
        assert!(meets.iter().all(|key| matches!(key, Key::Seq(_))), "{meets:?}");
        assert!(commits(&editor, one));
        if !commits(&editor, two) {
            run(&editor, &copy(second));
        }
        let head = editor.store().snapshot();
        let showing = ooxml_opc::release::relationship_sources(head.doc().package(), FILE);
        assert_eq!(showing.len(), 3, "the header's picture and both copies: {showing:?}");
        assert_eq!(dangling(&editor), Vec::<String>::new());
    }
    let editor = destination();
    let tx = prepared(&editor, &copy("end"));
    let set = SetText {
        target: ooxml_word_model::address::Address::from("header1/p:4D5E6F01".to_owned()),
        text: "Another header".to_owned(),
        policy: RevisionPolicy::Untracked,
    };
    run(&editor, &set);
    assert!(commits(&editor, tx), "the file is still there");
}
