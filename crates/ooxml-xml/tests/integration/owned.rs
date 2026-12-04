//! `Owned`'s placing and removing of children around text.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::string_slice)]

use ooxml_xml::owned::Owned;
use ooxml_xml::{parse, Element, Limits};

/// `xml`'s root element.
fn root(xml: &str) -> Element {
    Element::clone(parse(xml.as_bytes(), &Limits::default()).unwrap().root())
}

/// `element` written, without a declaration.
fn written(element: Element) -> String {
    let tree = parse(b"<x/>", &Limits::default())
        .unwrap()
        .with_root(std::sync::Arc::new(element));
    let xml = String::from_utf8(tree.write()).unwrap();
    xml[xml.find("<r").unwrap()..].trim_end().to_owned()
}

#[test]
fn a_first_child_goes_after_the_leading_text() {
    let mut owned = Owned::open(&root("<r>\n  <a/>\n</r>"));
    assert_eq!(owned.first_after_text(), 1);
    let at = owned.first_after_text();
    owned.insert(at, Owned::like(owned.name(), "b"));
    assert_eq!(written(owned.close()), "<r>\n  <b/><a/>\n</r>");

    let text_only = Owned::open(&root("<r>text</r>"));
    assert_eq!(text_only.first_after_text(), 1);
    assert_eq!(Owned::open(&root("<r><a/></r>")).first_after_text(), 0);
}

#[test]
fn a_child_is_removed_with_the_white_space_after_it() {
    let mut owned = Owned::open(&root("<r>\n  <a/>\n  <b/>\n</r>"));
    owned.remove_with_space(1);
    assert_eq!(written(owned.close()), "<r>\n  <b/>\n</r>");

    // text that holds more than white space stays
    let mut owned = Owned::open(&root("<r><a/>kept<b/></r>"));
    owned.remove_with_space(0);
    assert_eq!(written(owned.close()), "<r>kept<b/></r>");

    // a place that holds text is left alone
    let mut owned = Owned::open(&root("<r> <a/></r>"));
    owned.remove_with_space(0);
    assert_eq!(written(owned.close()), "<r> <a/></r>");
}
