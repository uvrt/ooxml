#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use ooxml_xml::{parse, Limits, Tree};
use std::sync::Arc;

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

fn slide(shapes: &str) -> Tree {
    let xml = format!(
        r#"<p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    parse(xml.as_bytes(), &Limits::default()).unwrap()
}

/// A text box, stamped with `stamp` where given.
fn shape(id: u32, stamp: Option<&str>) -> String {
    let ext = stamp.map_or_else(String::new, |v| {
        format!(r#"<a:extLst><a:ext uri="{STAMP_URI}"><pa:id xmlns:pa="https://github.com/uvrt/pptx-agent/2026/ids" val="{v}"/></a:ext></a:extLst>"#)
    });
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="s{id}">{ext}</p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#
    )
}

/// Each shape's (`cNvPr@id`, local id).
fn ids(root: &Element) -> Vec<(String, String)> {
    ShapeIndex::of_part(root)
        .shapes()
        .iter()
        .map(|s| (s.cnv_id.clone().unwrap(), s.local.clone()))
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
}

#[test]
fn a_copy_powerpoint_made_loses_the_stamp_and_the_original_keeps_it() {
    // as the probe saw: the copy (id 9) carries the original's stamp "2"
    let base = slide(&[shape(2, Some("2")), shape(3, None)].concat());
    let theirs = slide(&[shape(9, Some("2")), shape(2, Some("2")), shape(3, None)].concat());
    let made = copies_unstamped(Some(base.root()), theirs.root()).unwrap();
    assert_eq!(ids(&made), pairs(&[("9", "9"), ("2", "2"), ("3", "3")]));
    // nothing repeated: nothing to do
    assert!(copies_unstamped(Some(base.root()), base.root()).is_none());
}

#[test]
fn a_stamp_repeated_without_a_base_shape_stays_on_the_first() {
    let theirs = slide(&[shape(4, Some("4")), shape(5, Some("4"))].concat());
    let made = copies_unstamped(None, theirs.root()).unwrap();
    assert_eq!(ids(&made), pairs(&[("4", "4"), ("5", "5")]));
}

#[test]
fn ours_renumbered_keeps_its_stamp_or_takes_the_new_one_and_its_connector_follows() {
    let connector = String::from(
        r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="6" name="c"/><p:cNvCxnSpPr><a:stCxn id="5" idx="0"/><a:endCxn id="2" idx="0"/></p:cNvCxnSpPr><p:nvPr/></p:nvCxnSpPr><p:spPr/></p:cxnSp>"#,
    );
    let tree = slide(&[shape(2, None), shape(5, Some("5")), connector].concat());
    let root = tree.root();
    let members: Vec<&Element> = root
        .child_elements()
        .next()
        .unwrap()
        .child_elements()
        .next()
        .unwrap()
        .child_elements()
        .map(|e| &**e)
        .collect();
    let (plain, stamped, glued) = (members[2], members[3], members[4]);
    let ids_of = |members: [&Element; 3]| {
        let shapes: String = members
            .iter()
            .map(|m| String::from_utf8(Tree::from_root(Arc::new((*m).clone())).write()).unwrap())
            .map(|xml| {
                xml.split_once("?>")
                    .map_or(xml.clone(), |(_, rest)| rest.trim().to_owned())
            })
            .collect();
        ids(slide(&shapes).root())
    };
    // its stamp kept: the address holds
    let kept = renumbered(root, stamped, 8, "5").unwrap();
    let moved_glue = reglued(glued, "5", 8).unwrap();
    assert_eq!(
        ids_of([plain, &kept, &moved_glue]),
        pairs(&[("2", "2"), ("8", "5"), ("6", "6")])
    );
    let text = String::from_utf8(Tree::from_root(Arc::new(moved_glue)).write()).unwrap();
    assert!(
        text.contains(r#"<a:stCxn id="8" idx="0"/><a:endCxn id="2" idx="0"/>"#),
        "{text}"
    );
    // its stamp theirs too: stamped with the new id
    let restamped = renumbered(root, stamped, 8, "8").unwrap();
    assert_eq!(
        ids_of([plain, &restamped, glued]),
        pairs(&[("2", "2"), ("8", "8"), ("6", "6")])
    );
    // an unstamped shape is stamped with what it was
    let first = renumbered(root, plain, 9, "2").unwrap();
    assert_eq!(ids_of([&first, stamped, glued])[0], ("9".to_owned(), "2".to_owned()));
    // a connector glued elsewhere is left as it is
    assert!(reglued(glued, "7", 9).is_none());
}
