//! Shapes of the same XML (duplicate ids, as copy-paste leaves them) are still two shapes:
//! the parser shares equal small subtrees, so they may be one node, and every edit here
//! finds a shape by its place, never by node identity. The tests parse under ooxml-xml's
//! `share-all` (this crate's dev-dependency), so the two are one node on every run.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::arrived_ids::copies_unstamped;
use crate::ids::{stamp, ShapeIndex, STAMP_URI};
use crate::new_shapes::with_shape_beside;
use crate::pictures::{filling, picture, NewPicture};
use crate::reshape::{node_path, with_parent, with_shape};
use crate::stamp::{properties_at, stamped};
use ooxml_xml::view::{child, local};
use ooxml_xml::{Element, Limits, Tree};
use std::sync::Arc;

pub(crate) const NS: &str = concat!(
    r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
    r#"xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" "#,
    r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" "#,
    r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" "#,
    r#"xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" "#,
    r#"xmlns:pa="https://github.com/uvrt/pptx-agent/2026/ids""#,
);

/// A made-up shape; `extra` goes into its `p:cNvPr`.
pub(crate) fn sp(extra: &str, ph: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Box">{extra}</p:cNvPr><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="10" cy="10"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:t>Same</a:t></a:r></a:p></p:txBody></p:sp>"#
    )
}

/// A slide whose shape tree holds `shapes`.
pub(crate) fn slide(shapes: &str) -> Arc<Element> {
    let xml = format!(
        r#"<p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    Arc::clone(ooxml_xml::parse(xml.as_bytes(), &Limits::default()).unwrap().root())
}

/// The shape tree's child elements.
pub(crate) fn members(root: &Element) -> Vec<Arc<Element>> {
    child(child(root, "cSld").unwrap(), "spTree")
        .unwrap()
        .child_elements()
        .cloned()
        .collect()
}

/// A slide with two shapes of the same XML, which the parser made one node, and their locals.
fn twins(extra: &str) -> (Arc<Element>, [String; 2]) {
    let root = slide(&format!("{}{}", sp(extra, ""), sp(extra, "")));
    let kids = members(&root);
    assert!(Arc::ptr_eq(&kids[2], &kids[3]), "one node (share-all)");
    let index = ShapeIndex::of_part(&root);
    let locals = [index.shapes()[0].local.clone(), index.shapes()[1].local.clone()];
    (root, locals)
}

fn text(e: &Element) -> String {
    String::from_utf8(Tree::from_root(Arc::new(e.clone())).write()).unwrap()
}

/// The shape tree's child `k` with its name (the `p:cNvPr@name`).
fn name_of(root: &Element, k: usize) -> String {
    let kids = members(root);
    let nv = child(&kids[k], "nvSpPr")
        .or_else(|| child(&kids[k], "nvPicPr"))
        .unwrap();
    child(nv, "cNvPr").unwrap().attribute(None, "name").unwrap().to_owned()
}

fn renamed(shape: &Element) -> Option<Element> {
    let mut owned = ooxml_xml::owned::Owned::open(shape);
    owned.child("nvSpPr")?.child("cNvPr")?.set_attr("name", "Changed");
    Some(owned.close())
}

#[test]
fn the_second_of_two_equal_shapes_is_the_one_changed() {
    let (root, [_, second]) = twins("");
    let changed = with_shape(&root, &second, renamed).unwrap();
    assert_eq!(
        (name_of(&changed, 2), name_of(&changed, 3)),
        ("Box".into(), "Changed".into())
    );
}

#[test]
fn the_place_handed_with_the_parent_is_the_second_shapes() {
    let (root, [_, second]) = twins("");
    let changed = with_parent(&root, &second, |parent, place| {
        assert_eq!(place, 3);
        let mut owned = ooxml_xml::owned::Owned::open(parent);
        owned.remove(place)?;
        Some(owned.close())
    })
    .unwrap();
    assert_eq!(members(&changed).len(), 3);
    assert_eq!(node_path(&changed, &[0]).unwrap(), vec![0, 0, 2]);
}

#[test]
fn the_second_of_two_equal_shapes_is_the_one_stamped() {
    let (root, [first, second]) = twins("");
    let changed = stamped(&root, &second).unwrap();
    let path = |n: usize| ShapeIndex::of_part(&changed).shapes()[n].path.clone();
    assert_eq!(
        properties_at(&changed, &path(0)).and_then(stamp),
        None,
        "{first} unstamped"
    );
    assert_eq!(properties_at(&changed, &path(1)).and_then(stamp), Some(second.as_str()));
}

#[test]
fn a_copy_loses_the_stamp_and_the_shape_it_copies_keeps_it() {
    let extra = format!(r#"<a:extLst><a:ext uri="{STAMP_URI}"><pa:id val="9"/></a:ext></a:extLst>"#);
    let (root, _) = twins(&extra);
    let changed = copies_unstamped(None, &root).unwrap();
    let kids = members(&changed);
    let stamp_of = |k: usize| stamp(child(child(&kids[k], "nvSpPr").unwrap(), "cNvPr").unwrap()).map(str::to_owned);
    assert_eq!((stamp_of(2), stamp_of(3)), (Some("9".into()), None));
}

#[test]
fn the_second_of_two_equal_placeholders_is_the_one_filled() {
    let ph = r#"<p:ph type="pic" idx="1"/>"#;
    let root = slide(&format!("{}{}", sp("", ph), sp("", ph)));
    assert!(
        Arc::ptr_eq(&members(&root)[2], &members(&root)[3]),
        "one node (share-all)"
    );
    let pic = picture(&NewPicture {
        id: 9,
        name: "Picture 8",
        description: None,
        frame: ooxml_drawingml::shape_props::Transform::default(),
        embed: "rId9",
        svg: None,
    });
    let filled = filling(&root, &[1], &pic, None).unwrap();
    let kids = members(&filled);
    assert_eq!((local(&kids[2]), local(&kids[3])), ("sp", "pic"));
}

#[test]
fn a_copy_goes_into_the_group_of_the_shape_it_is_beside() {
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="5" name="Group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}</p:grpSp>"#,
        sp("", "")
    );
    let root = slide(&format!("{group}{group}"));
    assert!(
        Arc::ptr_eq(&members(&root)[2], &members(&root)[3]),
        "one node (share-all)"
    );
    let index = ShapeIndex::of_part(&root);
    let member = index.shapes().iter().find(|s| s.path == [1, 0]).unwrap().local.clone();
    let copy = members(&slide(&sp("", "")))[2].as_ref().clone();
    let changed = with_shape_beside(&root, &member, copy).unwrap();
    let count = |k: usize| members(&changed)[k].child_elements().count();
    assert_eq!((count(2), count(3)), (3, 4));
    assert_eq!(text(&members(&changed)[2]), text(&members(&root)[2]));
}

#[test]
fn a_notes_body_is_found_at_its_own_place() {
    let body = sp("", r#"<p:ph type="body" idx="1"/>"#);
    let xml = format!(
        r#"<p:notes {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><mc:AlternateContent><mc:Choice Requires="p14">{body}</mc:Choice><mc:Fallback/></mc:AlternateContent>{body}</p:spTree></p:cSld></p:notes>"#
    );
    let tree = ooxml_xml::parse(xml.as_bytes(), &Limits::default()).unwrap();
    let kids = members(tree.root());
    let drawn = child(&kids[2], "Choice").unwrap().child_elements().next().unwrap();
    assert!(Arc::ptr_eq(drawn, &kids[3]), "one node (share-all)");
    assert_eq!(crate::new_parts::notes::body_path(tree.root()), Some(vec![0]));
}
