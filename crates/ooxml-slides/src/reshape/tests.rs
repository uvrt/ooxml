#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::Deck;
use ooxml_opc::{Limits, Package};
use ooxml_xml::view::{attr, local};

const DECK: &[u8] = include_bytes!("../../tests/fixtures/authoring-integration.pptx");

fn slide_root() -> Arc<Element> {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let deck = Deck::read(package.clone()).unwrap();
    let part = deck.slides()[0].part.clone();
    Arc::clone(package.tree(&part).unwrap().unwrap().root())
}

#[test]
fn one_shape_is_replaced_and_every_other_node_shared() {
    let root = slide_root();
    let renamed = with_shape(&root, "2", |shape| {
        assert_eq!(local(shape), "sp");
        Some(Element::new(
            shape.name().clone(),
            shape.namespaces().to_vec(),
            Vec::new(),
            shape.children().to_vec(),
        ))
    })
    .unwrap();
    let index = ShapeIndex::of_part(&renamed);
    let path = index.find("2").unwrap().path.clone();
    assert!(shape_at(&renamed, &path).is_some());
    let old_tree = child(child(&root, "cSld").unwrap(), "spTree").unwrap();
    let new_tree = child(child(&renamed, "cSld").unwrap(), "spTree").unwrap();
    let shared = old_tree
        .child_elements()
        .zip(new_tree.child_elements())
        .filter(|(a, b)| Arc::ptr_eq(a, b))
        .count();
    assert_eq!(shared, old_tree.child_elements().count() - 1);
    assert!(attr(child(&root, "cSld").unwrap(), "name") == attr(child(&renamed, "cSld").unwrap(), "name"));
}

#[test]
fn a_shape_the_part_lacks_or_a_change_that_makes_nothing_is_none() {
    let root = slide_root();
    assert!(with_shape(&root, "999", |s| Some(s.clone())).is_none());
    assert!(with_shape(&root, "2", |_| None).is_none());
}

#[test]
fn the_element_holding_a_shape_is_changed_with_its_place() {
    let root = slide_root();
    let tree = child(child(&root, "cSld").unwrap(), "spTree").unwrap();
    let before = tree.child_elements().count();
    let changed = with_parent(&root, "2", |parent, place| {
        assert_eq!(local(parent), "spTree");
        let held = parent.children().get(place).unwrap().as_element().unwrap();
        assert_eq!(
            attr(child(child(held, "nvSpPr").unwrap(), "cNvPr").unwrap(), "id"),
            Some("2")
        );
        let mut nodes = parent.children().to_vec();
        nodes.remove(place);
        Some(parent.with_children(ooxml_xml::Children::from_vec(nodes)))
    })
    .unwrap();
    let tree = child(child(&changed, "cSld").unwrap(), "spTree").unwrap();
    assert_eq!(tree.child_elements().count(), before - 1);
    assert!(ShapeIndex::of_part(&changed).find("2").is_none());
    assert!(with_parent(&root, "999", |_, _| None).is_none());
}
