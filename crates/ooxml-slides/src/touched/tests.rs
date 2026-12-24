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

/// test_chart_cases' smartart.pptx: a list on slide 256 (frame 256.3) with its cached drawing.
const SMARTART: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/e1258408478858ac17395b476a206a3b81bc83a2f77531076c4e5cd3a9009fe5.pptx"
);

#[test]
fn a_smartart_drawing_changed_alone_is_a_change_to_its_frame() {
    let before = Package::open(Arc::from(SMARTART), &Limits::default()).unwrap();
    let after = changed(&before, "ppt/diagrams/drawing1.xml", |root| {
        let mut nodes = root.children().to_vec();
        nodes.push(Node::Text(ooxml_xml::Atom::from(" ")));
        root.with_children(ooxml_xml::Children::from_vec(nodes))
    });
    let found = touched(&Deck::read(before).unwrap(), &Deck::read(after).unwrap());
    let [Entry::Sheet { address, shapes, .. }] = found.as_slice() else {
        panic!("{found:?}");
    };
    assert_eq!(
        (address.as_str(), shapes.as_slice()),
        ("s:256", &["256.3".to_owned()][..])
    );
}

/// Two shapes of the same XML (one node under ooxml-xml's `share-all`) that both refer to
/// a relationship are both its users.
#[test]
fn equal_shapes_are_each_a_user_of_their_relationship() {
    use crate::identity_tests::{members, slide, sp};
    let link = r#"<a:hlinkClick r:id="rId7"/>"#;
    let root = slide(&format!("{}{}", sp(link, ""), sp(link, "")));
    assert!(Arc::ptr_eq(&members(&root)[2], &members(&root)[3]));
    let index = ShapeIndex::of_part(&root);
    let locals: Vec<Option<String>> = index.shapes().iter().map(|s| Some(s.local.clone())).collect();
    let users = users_of(&root);
    assert_eq!((users.len(), users.get("rId7")), (1, Some(&locals)));
}

#[test]
fn a_slide_s_record_of_its_sample_is_no_change_and_another_s_tag_is() {
    use crate::provenance::tags::slide_stored;
    use crate::sample_colours::SAMPLE_TAG;
    let tagged = |package: &Package, name: &str| {
        let stored = slide_stored(package, SLIDE, name, Some("x")).unwrap();
        stored.package.unwrap()
    };
    let recorded = tagged(&package(), SAMPLE_TAG);
    assert!(touched_by(&recorded).is_empty());
    let both = tagged(&recorded, "THEIRS");
    let found = touched_by(&both);
    assert!(
        matches!(found.as_slice(), [Entry::Sheet { address, whole: true, .. }] if address == "s:256"),
        "{found:?}"
    );
    // the record renewed beside another's tag, and taken off again
    let decks = [
        &both,
        &slide_stored(&both, SLIDE, SAMPLE_TAG, Some("y"))
            .unwrap()
            .package
            .unwrap(),
    ];
    let decks = decks.map(|p| Deck::read(p.clone()).unwrap());
    assert!(touched(&decks[0], &decks[1]).is_empty());
    let off = slide_stored(&recorded, SLIDE, SAMPLE_TAG, None)
        .unwrap()
        .package
        .unwrap();
    assert!(touched(&Deck::read(recorded).unwrap(), &Deck::read(off).unwrap()).is_empty());
}
