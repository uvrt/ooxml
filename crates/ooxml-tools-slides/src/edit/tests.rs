#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_opc::{Limits, Package};

const DECK: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";

fn working() -> Working {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    Working::new(deck, SeenIds::opened(package), repo_office_tables())
}

fn stamp_of(tree: &Tree, local: &str) -> Option<String> {
    ShapeIndex::of_part(tree.root())
        .shapes()
        .iter()
        .find(|s| s.local == local)
        .map(|s| s.local.clone())
        .filter(|_| {
            String::from_utf8(tree.write())
                .unwrap()
                .contains(&format!(r#" val="{local}"/></a:ext>"#))
        })
}

#[test]
fn a_mutated_shape_is_stamped_once_and_its_part_written() {
    let mut working = working();
    working.mutating(SLIDE, "2").unwrap();
    working.mutating(SLIDE, "2").unwrap();
    let writes = working.finish(crate::recorder::still()).unwrap();
    let trees = writes.trees();
    assert_eq!(trees.len(), 1);
    assert_eq!(trees[0].0, SLIDE);
    assert_eq!(stamp_of(&trees[0].1, "2").as_deref(), Some("2"));
    assert!(writes.reads.parts.contains(SLIDE));
    assert!(writes.reads.parts.contains("ppt/presentation.xml"));
    assert!(writes.drawn.is_empty());
}

#[test]
fn draws_avoid_the_part_as_written_and_the_edits_own_earlier_draws() {
    let mut working = working();
    let key = LedgerKey::Slide(256);
    let first = working.new_shape_ids(&key, SLIDE, 2).unwrap();
    let second = working.new_shape_ids(&key, SLIDE, 1).unwrap();
    // the slide has ids 0 to 6: the lowest free from 2 is 7
    assert_eq!(first, [7, 8]);
    assert_eq!(second, [9]);
    let slide = working.new_slide_id().unwrap().unwrap();
    assert!(slide > 256);
    let writes = working.finish(crate::recorder::still()).unwrap();
    assert!(writes.parts.is_empty(), "a draw writes no part");
    assert!(writes.drawn.shapes[&key].is_superset(&[7, 8, 9].into_iter().collect()));
    assert_eq!(writes.drawn.slides.iter().copied().collect::<Vec<_>>(), [slide]);
    assert!(writes.reads.seen.contains(&key) && writes.reads.slide_ids);
}

#[test]
fn a_part_the_deck_lacks_is_refused() {
    let mut working = working();
    assert!(working.tree("ppt/slides/slide9.xml").is_err());
    assert!(working.mutating("ppt/slides/slide9.xml", "2").is_err());
}

/// The shape `local` of the slide as `working` has it, written.
fn shape_xml(working: &mut Working, local: &str) -> String {
    let tree = working.tree(SLIDE).unwrap();
    let index = ShapeIndex::of_part(tree.root());
    let path = index.find(local).unwrap().path.clone();
    let shape = ooxml_slides::reshape::shape_at(tree.root(), &path).unwrap();
    String::from_utf8(shape.write()).unwrap()
}

#[test]
fn a_change_runs_once_on_the_stamped_shape_and_is_written_with_its_stamp() {
    let mut working = working();
    // a one-shot change: it consumes what it is handed, so it can run only once
    let name = String::from("Renamed once");
    let mut runs = 0;
    let answer = crate::shapes::change_shape(&mut working, SLIDE, "2", |shape, _| {
        runs += 1;
        let holder = shape.elements().into_iter().next().map(|(at, _)| at)?;
        let properties = shape.at(holder)?.child("cNvPr")?;
        properties.set_attr("name", &name);
        Some(name)
    })
    .unwrap();
    assert_eq!(runs, 1);
    assert_eq!(answer.as_deref(), Some("Renamed once"));
    let xml = shape_xml(&mut working, "2");
    assert!(xml.contains(r#"name="Renamed once""#), "{xml}");
    let writes = working.finish(crate::recorder::still()).unwrap();
    let trees = writes.trees();
    assert_eq!(trees.len(), 1);
    assert_eq!(
        stamp_of(&trees[0].1, "2").as_deref(),
        Some("2"),
        "stamped with the change"
    );
}

#[test]
fn a_change_that_changes_nothing_writes_nothing_not_even_the_stamp() {
    let mut working = working();
    let mut runs = 0;
    let answer = crate::shapes::change_shape(&mut working, SLIDE, "2", |_, _| {
        runs += 1;
        Some("unchanged")
    })
    .unwrap();
    assert_eq!((runs, answer), (1, Some("unchanged")));
    let refused = crate::shapes::change_shape(&mut working, SLIDE, "2", |_, _| None::<()>).unwrap();
    assert_eq!(refused, None);
    let writes = working.finish(crate::recorder::still()).unwrap();
    assert!(writes.parts.is_empty(), "no stamp without a change");
}

#[test]
fn a_shape_already_stamped_is_changed_without_a_second_stamp() {
    let mut working = working();
    working.mutating(SLIDE, "2").unwrap();
    let stamped = shape_xml(&mut working, "2");
    crate::shapes::change_shape(&mut working, SLIDE, "2", |shape, _| {
        let holder = shape.elements().into_iter().next().map(|(at, _)| at)?;
        shape.at(holder)?.child("cNvPr")?.set_attr("descr", "said");
        Some(())
    })
    .unwrap();
    let changed = shape_xml(&mut working, "2");
    assert_eq!(changed.matches(r#" val="2"/></a:ext>"#).count(), 1, "{changed}");
    assert_eq!(stamped.matches(r#" val="2"/></a:ext>"#).count(), 1);
    assert!(changed.contains(r#"descr="said""#));
}

#[test]
fn a_part_written_as_bytes_is_read_within_the_packages_limits() {
    // a part copied as it was stored is parsed as the package parses it, limits and all
    let mut limits = Limits::default();
    limits.xml.max_depth = 8;
    let package = Package::open(Arc::from(DECK), &limits).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    let mut working = Working::new(deck, SeenIds::opened(package), repo_office_tables());
    let part = "ppt/notesSlides/notesSlide9.xml";
    working.put_bytes(part, Arc::from(b"<a><b><c/></b></a>".as_slice()));
    assert_eq!(working.tree(part).unwrap().root().child_elements().count(), 1);
    // nested past the limit: refused, never parsed whole
    let deep = format!("{}{}", "<a>".repeat(64), "</a>".repeat(64));
    working.put_bytes(part, Arc::from(deep.into_bytes()));
    let refused = working.tree(part).unwrap_err();
    assert_eq!(refused.to_json()["code"], "internal", "{}", refused.to_json());
    // not well-formed: refused too
    working.put_bytes(part, Arc::from(b"<a><b></a>".as_slice()));
    assert!(working.tree(part).is_err());
}

/// `deck` as a fresh read of its package reads it: its slides, parts, links, size, title and
/// properties.
fn assert_reads_as_fresh(deck: &Deck) {
    let fresh = Deck::read(deck.package().clone()).unwrap();
    assert_eq!(deck.slides(), fresh.slides());
    assert_eq!(deck.presentation(), fresh.presentation());
    for kind in [
        PartKind::Presentation,
        PartKind::Slide,
        PartKind::Layout,
        PartKind::Master,
        PartKind::Notes,
        PartKind::NotesMaster,
        PartKind::Theme,
    ] {
        assert_eq!(
            deck.parts(kind).collect::<Vec<_>>(),
            fresh.parts(kind).collect::<Vec<_>>(),
            "{kind:?}"
        );
    }
    for layout in fresh.parts(PartKind::Layout) {
        assert_eq!(deck.master_of(layout), fresh.master_of(layout), "{layout}");
    }
    for master in fresh.parts(PartKind::Master) {
        assert_eq!(deck.theme_of(master), fresh.theme_of(master), "{master}");
    }
    assert_eq!(deck.size(), fresh.size());
    assert_eq!(deck.title(), fresh.title());
    assert_eq!(deck.properties(), fresh.properties());
}

#[test]
fn the_deck_now_is_a_fresh_read_after_every_write_of_an_edit() {
    let mut working = working();
    let layout = working
        .deck_now()
        .unwrap()
        .parts(PartKind::Layout)
        .last()
        .unwrap()
        .to_owned();
    assert_reads_as_fresh(&working.deck_now().unwrap());
    for at in [Some(1), None, Some(0)] {
        // a slide added (its part, the presentation, relationships and content types written),
        // read at once and again after a shape of the first slide is written
        let (_, part) = crate::slides::new_slide_in(&mut working, &layout, at, "en-US").unwrap();
        assert!(working.deck_now().unwrap().slides().iter().any(|s| s.part == part));
        assert_reads_as_fresh(&working.deck_now().unwrap());
        working.mutating(SLIDE, "2").unwrap();
        assert_reads_as_fresh(&working.deck_now().unwrap());
    }
    assert_eq!(working.deck_now().unwrap().slides().len(), 4);
}
