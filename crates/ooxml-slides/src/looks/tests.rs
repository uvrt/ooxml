#![allow(clippy::unwrap_used)]

use super::*;
use crate::new_parts::A;

fn parsed(xml: &str) -> Element {
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    Element::clone(tree.root())
}

fn text(element: &Element) -> String {
    String::from_utf8(element.write()).unwrap()
}

fn look(name: &str, words: &str) -> KeptLook {
    KeptLook {
        name: name.to_owned(),
        words: words.to_owned(),
    }
}

#[test]
fn a_theme_keeps_looks_beside_the_extensions_of_others_and_is_as_it_was_without() {
    let others = format!(r#"<a:theme xmlns:a="{A}" name="T"><a:extLst><a:ext uri="{{1}}"/></a:extLst></a:theme>"#);
    for before in [
        parsed(&format!(r#"<a:theme xmlns:a="{A}" name="T"/>"#)),
        parsed(&others),
    ] {
        assert_eq!(looks_in(&before), []);
        assert_eq!(text(&with_looks(&before, &[], None)), text(&before));
        let looks = [look("card", "fill bg1"), look("Quiet \"tile\"", "corner 4")];
        let with = with_looks(&before, &looks, None);
        // read again from what is written, and written over
        let with = parsed(&text(&with));
        assert_eq!(looks_in(&with), looks);
        assert_eq!(looks_in(&with_looks(&with, &looks[1..], None)), looks[1..]);
        assert_eq!(text(&with_looks(&with, &[], None)), text(&before));
    }
}

#[test]
fn looks_are_read_as_powerpoint_keeps_them() {
    // (the default namespace emptied, as it saves an extension of ours; what is not known passed over)
    let theme = parsed(&format!(
        r#"<a:theme xmlns:a="{A}"><a:extLst><a:ext uri="{LOOKS_URI}"><q:looks xmlns:q="{LOOKS_URI}" xmlns=""><q:look name="card" is="fill bg1" more="1"/><q:look name="card" is="fill bg2"/><q:look is="fill bg2"/><q:other name="x" is="y"/></q:looks></a:ext></a:extLst></a:theme>"#
    ));
    assert_eq!(looks_in(&theme), [look("card", "fill bg1")]);
}
