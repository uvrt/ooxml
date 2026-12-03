#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::reshape::with_shape;
use crate::stamp::stamped;
use ooxml_opc::Limits;
use std::sync::Arc;

/// pptx2svg's frozen sample: six slides on one master's layouts.
const SAMPLE: &[u8] = include_bytes!("../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";
const LAYOUT: &str = "ppt/slideLayouts/slideLayout1.xml";

fn package() -> Package {
    Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap()
}

/// `package` with `part`'s root made by `change`.
fn changed(package: &Package, part: &str, change: impl FnOnce(&Element) -> Element) -> Package {
    let tree = package.tree(part).unwrap().unwrap();
    let root = change(tree.root());
    package.with_tree(part, tree.with_root(Arc::new(root))).unwrap()
}

/// A shape with an element added: a change of the shape's own XML.
fn renamed(root: &Element, local: &str) -> Element {
    with_shape(root, local, |shape| {
        let mut nodes = shape.children().to_vec();
        let added = Element::new(
            Arc::new(ooxml_xml::QName::new(None, "x", None)),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        nodes.push(Node::Element(Arc::new(added)));
        Some(shape.with_children(ooxml_xml::Children::from_vec(nodes)))
    })
    .unwrap()
}

fn touched_by(after: &Package) -> Vec<Entry> {
    touched(&Deck::read(package()).unwrap(), &Deck::read(after.clone()).unwrap())
}

#[test]
fn a_shape_changed_on_a_slide_names_the_slide_and_the_shape() {
    let after = changed(&package(), SLIDE, |root| renamed(root, "2"));
    let found = touched_by(&after);
    assert_eq!(found.len(), 1, "{found:?}");
    let Entry::Sheet {
        kind,
        address,
        shapes,
        whole,
        affects,
        ..
    } = &found[0]
    else {
        panic!("{found:?}");
    };
    assert_eq!((*kind, address.as_str()), (SheetKind::Slide, "s:256"));
    assert_eq!(shapes, &["256.2"]);
    assert!(!whole && affects.is_none());
}

#[test]
fn a_stamp_alone_changes_no_shape() {
    let after = changed(&package(), SLIDE, |root| stamped(root, "2").unwrap());
    assert!(touched_by(&after).is_empty());
}

#[test]
fn a_layout_changed_affects_the_slides_built_on_it() {
    let after = changed(&package(), LAYOUT, |root| renamed(root, "2"));
    let found = touched_by(&after);
    let Entry::Sheet {
        kind,
        address,
        shapes,
        affects,
        ..
    } = &found[0]
    else {
        panic!("{found:?}");
    };
    assert_eq!((*kind, address.as_str()), (SheetKind::Layout, "L1"));
    assert_eq!(shapes, &["L1.2"]);
    assert!(affects.as_ref().is_some_and(|a| a.contains(&"s:256".to_owned())));
}

#[test]
fn the_fewest_shapes_explain_a_new_order() {
    let names = |s: &[&str]| s.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
    assert_eq!(moved(&names(&["2", "3", "4"]), &names(&["2", "4", "3"])), ["4"]);
    assert_eq!(moved(&names(&["2", "3", "4"]), &names(&["4", "2", "3"])), ["4"]);
    assert!(moved(&names(&["2", "3"]), &names(&["2", "3"])).is_empty());
}

#[test]
fn a_relationships_part_belongs_to_its_part() {
    assert_eq!(
        owner_of_rels("ppt/slides/_rels/slide1.xml.rels").as_deref(),
        Some("ppt/slides/slide1.xml")
    );
    assert_eq!(owner_of_rels("_rels/.rels").as_deref(), Some(""));
    assert_eq!(owner_of_rels("ppt/slides/slide1.xml"), None);
    assert_eq!(kind_of("ppt/notesMasters/notesMaster1.xml"), "notesMaster");
}
