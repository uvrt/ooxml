//! A relationship an edit makes to a file the document has already (a picture copied from another
//! document, found by its bytes): the edit depends on that file staying. And one it finds and names
//! (a picture or an address its part has already): on that one staying. Each edit prepared on one
//! version, the other committed before it, without threads.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{editor_with_body, fixture, Monotonic, Unlimited};
use crate::foreign::png;
use ooxml_base::Limits;
use ooxml_opc::name::{normalize, rels_owner};
use ooxml_opc::Package;
use ooxml_store::{Caller, Command, KeySet, StoreConfig, Txn};
use ooxml_word_edit::{
    AddHyperlink, BookmarkPolicy, CopyBlocks, CopyRange, CopySource, DeleteText, EditError, Editor, InsertMarkdown,
    InsertPicture, Key, ListPolicy, RevisionPolicy, SetText, StylePolicy, UnmappedPolicy, WordDoc,
};
use std::sync::Arc;
use std::time::Instant;

pub const FILE: &str = "word/media/image1.png";
pub const HEADER: &str = "header1/p:4D5E6F03";

pub fn shown() -> Arc<[u8]> {
    png([200, 10, 10])
}

pub fn open(package: Package) -> Editor {
    let clock = Arc::new(Monotonic(Instant::now()));
    Editor::open(package, StoreConfig::default(), clock, Arc::new(Unlimited)).unwrap()
}

pub fn run<C: Command<WordDoc, Error = EditError>>(editor: &Editor, command: &C) {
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

pub fn picture(target: &str, image: Arc<[u8]>) -> InsertPicture {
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
pub fn delete(target: &str) -> DeleteText {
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
pub fn destination() -> Editor {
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
pub fn copy(at: &str) -> CopyBlocks {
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
pub fn dangling(editor: &Editor) -> Vec<String> {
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

pub fn link(target: &str, url: &str) -> AddHyperlink {
    AddHyperlink {
        range: ooxml_word_model::address::Address::from(target.to_owned()),
        url: Some(url.to_owned()),
        anchor: None,
        policy: RevisionPolicy::Untracked,
    }
}

fn markdown(text: &str) -> InsertMarkdown {
    InsertMarkdown {
        markdown: text.to_owned(),
        at: ooxml_word_model::address::Place::parse("end"),
        style_map: Default::default(),
        options: Default::default(),
        policy: RevisionPolicy::Untracked,
    }
}

/// `edit`, prepared before the paragraph `last`, the only other user of the relationship it reuses, loses its
/// text beside it, is prepared again, and names a relationship that is there.
fn is_prepared_again<C: Command<WordDoc, Error = EditError>>(editor: &Editor, edit: &C, last: &str) {
    let tx = prepared(editor, edit);
    run(editor, &delete(last));
    let committed = commits(editor, tx);
    assert_eq!((committed, dangling(editor)), (false, Vec::new()), "prepared again");
    run(editor, edit);
    assert_eq!(dangling(editor), Vec::<String>::new());
}

/// A picture or link that reuses its part's relationship to the same file or address: the edit depends on that
/// relationship staying.
#[test]
fn a_picture_whose_reused_relationship_goes_beside_it_is_prepared_again() {
    let editor = destination();
    run(&editor, &picture("p:1A2B3C08", shown()));
    is_prepared_again(&editor, &picture("p:1A2B3C09", shown()), "p:1A2B3C08");
}

#[test]
fn a_link_whose_reused_relationship_goes_beside_it_is_prepared_again() {
    is_prepared_again(
        &destination(),
        &link("p:1A2B3C08", "https://example.com/"),
        "p:1A2B3C09",
    );
}

#[test]
fn a_markdown_link_whose_reused_relationship_goes_beside_it_is_prepared_again() {
    is_prepared_again(&destination(), &markdown("[site](https://example.com/)"), "p:1A2B3C09");
}

/// Ten writers at once, each linking a paragraph of its own to an address the part has a relationship to already,
/// each another one, beside a writer that adds a relationship and one that takes one away: none is prepared again.
#[test]
fn ten_writers_reusing_ten_relationships_of_one_part_do_not_meet() {
    let at = |n: usize| format!("5C0000{n:02}");
    let url = |n: usize| format!("https://example.com/{n}");
    let paragraphs = (0..24).map(|n| {
        format!(
            r#"<w:p w14:paraId="{}" w14:textId="77777777"><w:r><w:t>Words</w:t></w:r></w:p>"#,
            at(n)
        )
    });
    let editor = editor_with_body(&paragraphs.collect::<String>());
    for n in 0..11 {
        run(&editor, &link(&format!("p:{}", at(n)), &url(n)));
    }
    let waiting: Vec<_> = (0..10)
        .map(|n| prepared(&editor, &link(&format!("p:{}", at(n + 11)), &url(n))))
        .collect();
    run(&editor, &link(&format!("p:{}", at(22)), "https://example.com/new"));
    run(&editor, &delete(&format!("p:{}", at(10))));
    let again = waiting
        .into_iter()
        .map(|tx| commits(&editor, tx))
        .filter(|done| !done)
        .count();
    assert_eq!(again, 0, "edits prepared again");
    assert_eq!(dangling(&editor), Vec::<String>::new());
}

/// A step that added a relationship is undone past later steps that reuse another one of the part, and is not where a
/// later step reuses the one it added.
#[test]
fn undoing_a_relationship_ties_only_to_the_edits_that_reuse_it() {
    let new = "https://example.com/new";
    for (reused, undone) in [("https://example.com/", true), (new, false)] {
        let editor = destination();
        run(&editor, &link("p:1A2B3C08", new));
        let step = editor.store().steps().last().unwrap().step;
        run(&editor, &link("p:1A2B3C01", reused));
        assert_eq!(
            editor.store().undo_step(step, &KeySet::new()).is_ok(),
            undone,
            "{reused}"
        );
        assert_eq!(dangling(&editor), Vec::<String>::new());
    }
}

/// Another editor's version with a link of its own hands back no edit of ours that added a relationship to the part
/// or reused one, old or new.
#[test]
fn their_link_hands_back_no_edit_that_reuses_a_relationship() {
    let ours = destination();
    let base = ours.store().snapshot();
    let bytes: Arc<[u8]> = base.doc().package().save().unwrap().into();
    let other = open(Package::open(bytes, &Limits::default()).unwrap());
    run(&other, &link("p:1A2B3C01", "https://example.com/theirs"));
    let theirs: Arc<[u8]> = other.store().snapshot().doc().package().save().unwrap().into();
    run(&ours, &link("p:1A2B3C08", "https://example.com/new"));
    run(
        &ours,
        &markdown("[new](https://example.com/new) and [old](https://example.com/)"),
    );
    let theirs = Package::open(theirs, &Limits::default()).unwrap();
    let arrived = ours.receive("Ada", base.seq(), theirs).unwrap();
    assert_eq!(arrived.handed_back.len(), 0);
    assert_eq!(dangling(&ours), Vec::<String>::new());
}
