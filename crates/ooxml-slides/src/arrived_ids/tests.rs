#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use ooxml_xml::{parse, Limits, Tree};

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

/// `here` with `theirs` (shapes) last in its shape tree, as their patches land them.
fn landed(here: &Tree, theirs: &str) -> Element {
    let theirs = slide(theirs);
    let tree = |root: &Element| -> Vec<Node> {
        let common = root.child_elements().next().unwrap();
        common.child_elements().next().unwrap().children().to_vec()
    };
    let root = here.root();
    let common = root.child_elements().next().unwrap();
    let mut nodes = tree(root);
    nodes.extend(tree(theirs.root()).into_iter().skip(2));
    let made = common
        .child_elements()
        .next()
        .unwrap()
        .with_children(Children::from_vec(nodes));
    let common = common.with_children(Children::from_vec(vec![Node::Element(Arc::new(made))]));
    let mut nodes = root.children().to_vec();
    nodes[0] = Node::Element(Arc::new(common));
    root.with_children(Children::from_vec(nodes))
}

/// Theirs (`theirs`, shapes added to a base of one shape, 2) landed on `here`.
fn met(here: &Tree, theirs: &str) -> Option<OneEach> {
    let base = Had::of(&ShapeIndex::of_part(slide(&shape(2, None)).root()));
    let merged = landed(here, theirs);
    let with = slide(&[&shape(2, None), theirs].concat());
    one_each((&merged, here.root(), with.root()), &base, ShapeIndex::numeric_ids)
}

fn text(root: Element) -> String {
    String::from_utf8(Tree::from_root(Arc::new(root)).write()).unwrap()
}

#[test]
fn ours_keeps_its_address_unless_theirs_has_it() {
    let here = slide(&[shape(2, None), shape(5, Some("5")), shape(6, None)].concat());
    // their ids alone: the addresses hold, stamped where they were the id
    let created = |id: u32| shape(id, Some("own")).replace("val=\"own\"", &format!("val=\"own{id}\""));
    let made = met(&here, &[created(5), created(6)].concat()).unwrap();
    let expected = [("2", "2"), ("7", "5"), ("8", "6"), ("5", "own5"), ("6", "own6")];
    assert_eq!(ids(&made.root), pairs(&expected));
    assert_eq!(made.shapes, pairs(&[("5", "5"), ("6", "6")]));
    // their addresses too: ours by its new id
    let made = met(&here, &[shape(5, Some("5")), shape(6, None)].concat()).unwrap();
    assert_eq!(
        ids(&made.root),
        pairs(&[("2", "2"), ("7", "7"), ("8", "8"), ("5", "5"), ("6", "6")])
    );
    assert_eq!(made.shapes, pairs(&[("5", "7"), ("6", "8")]));
    // none meets: nothing to do, nor where the base's shape is what both have
    assert!(met(&here, &shape(9, None)).is_none());
    assert!(met(&slide(&shape(2, None)), &shape(9, None)).is_none());
    // past the highest id there is, the lowest free
    let made = met(&here, &[shape(5, None), shape(u32::MAX, None)].concat()).unwrap();
    assert_eq!(made.ids, BTreeMap::from([("5".to_owned(), 3)]));
}

#[test]
fn every_reference_of_ours_follows_and_theirs_stays() {
    let naming = |id: u32| -> String {
        let named: String = REFERENCES
            .iter()
            .map(|(name, at)| format!(r#"<{name} {at}="{id}"/>"#))
            .collect();
        format!(r#"{named}<playEvt time="5" objId="{id}"/><cTn id="{id}"/>"#)
    };
    let holding = |id: u32| shape(id, None).replace("<p:spPr/>", &format!("<p:spPr>{}</p:spPr>", naming(id)));
    let xml = String::from_utf8(slide(&[shape(2, None), holding(5)].concat()).write()).unwrap();
    let timing = format!("<p:timing>{}{}</p:timing></p:sld>", naming(5), naming(2));
    let here = parse(xml.replace("</p:sld>", &timing).as_bytes(), &Limits::default()).unwrap();
    let made = text(met(&here, &holding(5)).unwrap().root);
    let follows = naming(6).replace(r#"cTn id="6""#, r#"cTn id="5""#);
    assert_eq!(
        made.matches(&follows).count(),
        2,
        "ours, in the shape and the timing: {made}"
    );
    assert_eq!(made.matches(&naming(5)).count(), 1, "theirs: {made}");
    assert_eq!(made.matches(&naming(2)).count(), 1, "the base's: {made}");
}

#[test]
fn an_icon_renumbered_with_its_table_stays_tied_and_keeps_its_stamp() {
    let bond = |icon: u32, table: u32| format!(r#"<a:ext uri="bond"><onCell icon="{icon}" table="{table}"/></a:ext>"#);
    let icon = |id: u32| shape(id, Some("6")).replace("</a:extLst>", &(bond(id, 5) + "</a:extLst>"));
    let here = slide(&[shape(2, None), shape(5, Some("5")), icon(6)].concat());
    let made = met(&here, &[shape(5, Some("5")), icon(6)].concat()).unwrap().root;
    let expected = [("2", "2"), ("7", "7"), ("8", "8"), ("5", "5"), ("6", "6")];
    assert_eq!(ids(&made), pairs(&expected));
    let made = text(made);
    assert!(made.contains(&bond(8, 7)) && made.contains(&bond(6, 5)), "{made}");
}
