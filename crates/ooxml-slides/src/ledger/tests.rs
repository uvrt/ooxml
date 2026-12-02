#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use ooxml_opc::Limits;
use ooxml_xml::parse;

const DECK: &[u8] = include_bytes!("../../tests/fixtures/authoring-integration.pptx");

fn package() -> Package {
    Package::open(Arc::from(DECK), &Limits::default()).unwrap()
}

/// Slide 256's index as the opened deck has it.
fn slide_index() -> Arc<ShapeIndex> {
    let deck = Deck::read(package()).unwrap();
    deck.shape_index("ppt/slides/slide1.xml").unwrap()
}

#[test]
fn a_new_shape_id_is_the_lowest_free_from_2_over_everything_seen() {
    let ledger = SeenIds::opened(package());
    let key = LedgerKey::Slide(256);
    let current = slide_index();
    let taken = ledger.shape_ids_taken(&key, &current).unwrap();
    let next = (2..).find(|id| !taken.contains(id)).unwrap();
    let (fresh, seen) = ledger.next_shape_ids(&key, &current, 2).unwrap();
    assert_eq!(fresh, [next, next + 1]);
    assert!(seen.shapes[&key].is_superset(&current.numeric_ids()));

    // handed out, then gone from the part (undone, deleted): still taken
    let mut later = ledger.clone();
    later.add(&seen);
    let (again, _) = later.next_shape_ids(&key, &current, 1).unwrap();
    assert_eq!(again, [next + 2]);

    // the part emptied: its ids when opened are still taken
    let (empty, _) = later.next_shape_ids(&key, &ShapeIndex::default(), 1).unwrap();
    assert_eq!(empty, [next + 2]);
    // another part's ids are its own
    let other = LedgerKey::Part("ppt/slideLayouts/slideLayout1.xml".into());
    let on_layout_taken = later.shape_ids_taken(&other, &ShapeIndex::default()).unwrap();
    let (on_layout, _) = later.next_shape_ids(&other, &ShapeIndex::default(), 1).unwrap();
    assert_eq!(Some(on_layout[0]), (2..).find(|id| !on_layout_taken.contains(id)));
    assert!(!on_layout_taken.is_empty());
}

#[test]
fn carrying_takes_in_everything_the_other_has_seen() {
    let opened = SeenIds::opened(package());
    let key = LedgerKey::Slide(256);
    let (_, seen) = opened.next_shape_ids(&key, &slide_index(), 3).unwrap();
    let mut head = opened.clone();
    head.add(&seen);
    let mut undone = opened.clone();
    undone.carry(&head);
    assert_eq!(undone, head);
    // carrying is idempotent and never forgets
    undone.carry(&opened);
    assert_eq!(undone, head);
}

#[test]
fn a_new_slide_id_is_above_every_one_seen_and_never_reused() {
    let ledger = SeenIds::opened(package());
    let (first, seen) = ledger.next_slide_id(&[256]).unwrap().unwrap();
    assert_eq!(first, 257);
    let mut later = ledger.clone();
    later.add(&seen);
    // slide 257 deleted again: its id stays taken
    let (second, _) = later.next_slide_id(&[256]).unwrap().unwrap();
    assert_eq!(second, 258);
    // every slide deleted: the opened deck's 256 is still seen
    let (third, _) = ledger.next_slide_id(&[]).unwrap().unwrap();
    assert_eq!(third, 257);
}

#[test]
fn past_the_top_a_slide_id_is_the_lowest_free_from_256() {
    let ledger = SeenIds::opened(package());
    let (id, seen) = ledger.next_slide_id(&[MAX_SLIDE_ID]).unwrap().unwrap();
    // 256 is the opened deck's
    assert_eq!(id, 257);
    let mut later = ledger.clone();
    later.add(&seen);
    let (next, _) = later.next_slide_id(&[MAX_SLIDE_ID]).unwrap().unwrap();
    assert_eq!(next, 258);
}

#[test]
fn the_slide_ids_named_are_the_list_and_the_sections() {
    let xml = r#"<p:presentation xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main">
      <p:sldIdLst><p:sldId id="256"/><p:sldId id="x"/><p:sldId id="300"/></p:sldIdLst>
      <p:extLst><p:ext uri="{521415D9-36F7-43E2-AB2F-B90AF26B5E84}"><p14:sectionLst>
        <p14:section name="A"><p14:sldIdLst><p14:sldId id="256"/><p14:sldId id="410"/></p14:sldIdLst></p14:section>
      </p14:sectionLst></p:ext></p:extLst></p:presentation>"#;
    let tree = parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    assert_eq!(slide_ids_in(tree.root()), [256, 300, 256, 410]);
}
