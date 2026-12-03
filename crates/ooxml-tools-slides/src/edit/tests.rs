#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use ooxml_opc::{Limits, Package};

const DECK: &[u8] = include_bytes!("../../../ooxml-slides/tests/fixtures/authoring-integration.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";

fn working() -> Working {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    Working::new(deck, SeenIds::opened(package))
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
    let writes = working.finish().unwrap();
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
    let writes = working.finish().unwrap();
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
