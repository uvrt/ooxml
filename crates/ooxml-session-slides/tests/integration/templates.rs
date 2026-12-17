//! Another editor's layouts and masters coming in (co-authoring refresh, phase 4 CF-D3): a
//! layout added or duplicated on both sides is kept on both, theirs first, ours moved to a
//! part of its own and given an id of its own where both drew one (as PowerPoint's repair
//! renumbers the later of two, observation `deck-template-ids-2026-12-10`); a layout they
//! added meets no step of ours elsewhere in the deck, while a change of theirs to a master's
//! shapes still meets a step of ours that read the master.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::{call, session, DECK};
use ooxml_opc::Package;
use ooxml_session::{CallContext, DocId, DocKind, RefreshFrom, Refreshed, Session, SessionError};
use ooxml_slides::Deck;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Arc;

const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";

fn open(s: &Session, bytes: &[u8]) -> DocId {
    s.open(Arc::from(bytes), DocKind::Pptx, "deck.pptx").unwrap()
}

fn token(s: &Session, d: &DocId) -> String {
    format!("{}-{}", s.nonce(), s.snapshot(d).unwrap().version())
}

fn theirs(bytes: &[u8], edit: impl Fn(&Session, &str)) -> Vec<u8> {
    let other = session();
    let d = open(&other, bytes);
    edit(&other, &d.to_string());
    other.save(&d).unwrap()
}

fn refresh(s: &Session, d: &DocId, base: &str, file: Vec<u8>) -> Result<Refreshed, SessionError> {
    s.refresh(
        d,
        &RefreshFrom::token(base),
        Arc::from(file),
        "Ada",
        &CallContext::default(),
    )
}

fn ok(reply: &Value) {
    assert_eq!(reply["ok"], json!(true), "{reply}");
}

fn add_layout(s: &Session, doc: &str, name: &str) {
    ok(&call(
        s,
        "ppt_edit_master",
        json!({"doc": doc, "action": "add_layout", "text": name}),
    ));
}

fn duplicate_layout(s: &Session, doc: &str, name: &str) {
    ok(&call(
        s,
        "ppt_edit_master",
        json!({"doc": doc, "action": "duplicate_layout", "target": "Authoring Contract Layout", "text": name}),
    ));
}

/// The saved deck's package.
fn saved(s: &Session, d: &DocId) -> Package {
    Package::open(Arc::from(s.save(d).unwrap()), &ooxml_base::Limits::default()).unwrap()
}

/// The first master's layouts in list order: (id, part, name).
fn layouts(package: &Package) -> Vec<(u64, String, String)> {
    let deck = Deck::read(package.clone()).unwrap();
    let ids = ooxml_slides::layout_list::template_ids(package, deck.presentation()).unwrap();
    ids.into_iter()
        .filter(|e| e.owner == MASTER)
        .map(|e| {
            let xml = String::from_utf8(package.read(&e.target).unwrap().unwrap().to_vec()).unwrap();
            let name = xml
                .split("<p:cSld name=\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
                .to_owned();
            (e.id, e.target, name)
        })
        .collect()
}

/// Every master and layout id of the deck, each once.
fn ids_unique(package: &Package) {
    let deck = Deck::read(package.clone()).unwrap();
    let ids: Vec<u64> = ooxml_slides::layout_list::template_ids(package, deck.presentation())
        .unwrap()
        .into_iter()
        .map(|e| e.id)
        .collect();
    let unique: BTreeSet<u64> = ids.iter().copied().collect();
    assert_eq!(unique.len(), ids.len(), "{ids:?}");
}

/// Our layout `ours` and theirs (`file` made from the base) taken in.
fn both(ours: impl Fn(&Session, &str), file: impl Fn(&Session, &str)) -> (Refreshed, Package) {
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    ours(&s, &d.to_string());
    let done = refresh(&s, &d, &base, theirs(&bytes, file)).unwrap();
    (done, saved(&s, &d))
}

#[test]
fn layouts_both_added_to_one_master_are_both_kept_ours_renumbered() {
    let (done, package) = both(
        |s, d| add_layout(s, d, "Our layout"),
        |o, d| add_layout(o, d, "Their layout"),
    );
    assert!(done.changed);
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    let listed = layouts(&package);
    let names: Vec<&str> = listed.iter().map(|(_, _, name)| name.as_str()).collect();
    assert_eq!(names, ["Authoring Contract Layout", "Their layout", "Our layout"]);
    // theirs keeps its part and its id; ours moved to a part of its own, given the next id
    assert_eq!(listed[1].0, 2_147_483_650);
    assert_eq!(listed[1].1, "ppt/slideLayouts/slideLayout2.xml");
    assert_eq!(listed[2].0, 2_147_483_651);
    assert_eq!(listed[2].1, "ppt/slideLayouts/slideLayout3.xml");
    ids_unique(&package);
    // named as the feed names layouts: theirs came (L2), ours renumbered (L3)
    assert_eq!(done.blocks, ["L2", "L3"], "{:?}", done.blocks);
    // each layout relates to the master, the master to each
    let related = package.relationships(MASTER).unwrap();
    for (_, part, _) in &listed {
        assert!(related.iter().any(|r| r.target_part.as_deref() == Some(part)), "{part}");
    }
}

#[test]
fn layouts_both_duplicated_are_both_kept() {
    let (done, package) = both(
        |s, d| duplicate_layout(s, d, "Our copy"),
        |o, d| duplicate_layout(o, d, "Their copy"),
    );
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    let names: Vec<String> = layouts(&package).into_iter().map(|(_, _, name)| name).collect();
    assert_eq!(names, ["Authoring Contract Layout", "Their copy", "Our copy"]);
    ids_unique(&package);
}

#[test]
fn a_layout_they_added_meets_no_step_of_ours_on_a_slide() {
    let (done, package) = both(
        |s, d| {
            ok(&call(
                s,
                "ppt_set_text",
                json!({"doc": d, "items": [{"target": "256.2", "text": "our words"}]}),
            ));
            add_layout(s, d, "Our layout");
        },
        |o, d| add_layout(o, d, "Their layout"),
    );
    assert!(done.handed_back.is_empty(), "{:?}", done.handed_back);
    let slide = String::from_utf8(package.read("ppt/slides/slide1.xml").unwrap().unwrap().to_vec()).unwrap();
    assert!(slide.contains("our words"));
    assert_eq!(layouts(&package).len(), 3);
}

#[test]
fn a_master_shape_they_changed_meets_our_layout_added() {
    // their master's title placeholder moved: a change of the master's shapes, which our new
    // layout copies, so ours is handed back; their change stands
    let s = session();
    let d = open(&s, DECK);
    let base = token(&s, &d);
    let bytes = s.save(&d).unwrap();
    add_layout(&s, &d.to_string(), "Our layout");
    let package = Package::open(Arc::from(bytes), &ooxml_base::Limits::default()).unwrap();
    let xml = String::from_utf8(package.read(MASTER).unwrap().unwrap().to_vec()).unwrap();
    let at = xml.find("<a:off ").unwrap();
    let moved = format!(
        "{}<a:off x=\"12345\" y=\"12345\"/>{}",
        &xml[..at],
        &xml[at + xml[at..].find("/>").unwrap() + 2..]
    );
    let tree = ooxml_xml::parse(moved.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    let file = package.with_tree(MASTER, tree).unwrap().save().unwrap();
    let done = refresh(&s, &d, &base, file).unwrap();
    assert_eq!(done.handed_back.len(), 1, "{:?}", done.handed_back);
    let package = saved(&s, &d);
    assert_eq!(layouts(&package).len(), 1);
    let master = String::from_utf8(package.read(MASTER).unwrap().unwrap().to_vec()).unwrap();
    assert!(master.contains(r#"<a:off x="12345" y="12345"/>"#));
}

/// The decks the template ids probe opens in PowerPoint (`template_ids_probe.py --merged
/// <dir>`): layouts both sides added, layouts both sides duplicated, and their layout beside
/// our text on a slide, each merged here and written to the folder `OOXML_MERGED_DECKS` names.
#[test]
#[ignore = "writes the probe's decks: OOXML_MERGED_DECKS=<dir> cargo test -- --ignored merged_layout_decks"]
fn merged_layout_decks_for_the_probe() {
    let dir = std::path::PathBuf::from(std::env::var("OOXML_MERGED_DECKS").expect("OOXML_MERGED_DECKS"));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, (done, package): (Refreshed, Package)| {
        assert!(done.handed_back.is_empty(), "{name}: {:?}", done.handed_back);
        std::fs::write(dir.join(format!("{name}.pptx")), package.save().unwrap()).unwrap();
    };
    write(
        "layouts-both-added",
        both(
            |s, d| add_layout(s, d, "Our layout"),
            |o, d| add_layout(o, d, "Their layout"),
        ),
    );
    write(
        "layouts-both-duplicated",
        both(
            |s, d| duplicate_layout(s, d, "Our copy"),
            |o, d| duplicate_layout(o, d, "Their copy"),
        ),
    );
    write(
        "their-layout-our-text",
        both(
            |s, d| {
                ok(&call(
                    s,
                    "ppt_set_text",
                    json!({"doc": d, "items": [{"target": "256.2", "text": "our words"}]}),
                ));
            },
            |o, d| add_layout(o, d, "Their layout"),
        ),
    );
}
