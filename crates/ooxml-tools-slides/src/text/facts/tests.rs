#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::super::spec::Spec;
use super::super::{Item, SetTextEdit};
use super::replaced_at;
use crate::edit::{Content, DeckEdit, Working};
use ooxml_fonts::testing::{repo_office, repo_office_tables};
use ooxml_opc::{Limits, Package};
use ooxml_slides::provenance::tags::{stored, PROVENANCE_TAG};
use ooxml_slides::{Deck, SeenIds};
use ooxml_tools::written::Written;
use serde_json::{json, Map};
use std::sync::Arc;

/// test_touched's plan.pptx: three slides, the title 256.2 "Plan".
const PLAN: &[u8] = include_bytes!(
    "../../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/aa8aa647de22876e9fe30eb3a01e1f8aec11d3d0c8fd84ee63904fed85b1fa04.pptx"
);
/// pptx2svg's frozen table deck: slide 257, a 5 x 5 table.
const TABLE: &[u8] = include_bytes!("../../../../ooxml-oracle/frozen/pptx2svg/decks/vrt/table test.pptx");
const FRAME: &str = "257.c8060F849-39B1-F422-EA22-77B9CEA0B107";
const TAGS: &str = "ppt/tags/tag1.xml";
const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
/// What pptx-agent 0.1 writes as a value's record (scripts/ref_tags.py, the frozen reference).
const RECORD: &str = r#"{&quot;source&quot;:&quot;d:sales/north/total&quot;,&quot;text&quot;:&quot;42&quot;,&quot;document&quot;:&quot;d2&quot;,&quot;version&quot;:3"#;

fn value(at: usize) -> Written {
    let record = json!({"source": "d:sales/north/total", "text": "42", "document": "d2", "version": 3});
    Written {
        field: "items[0].text".into(),
        start: at,
        end: at + 2,
        text: "42".into(),
        record: record.as_object().cloned().unwrap_or_default(),
        brief: Map::new(),
        markdown: None,
        note: None,
    }
}

/// `package` after `ppt_set_text` of `text` into `shape` (or its `cell`), with `placed`; the
/// parts it changed or removed.
fn set(
    package: &Package,
    shape: &str,
    cell: Option<(usize, usize)>,
    text: &str,
    placed: Vec<(usize, Written)>,
) -> (Package, Vec<String>) {
    let item = Item {
        field: "items[0]".into(),
        target: shape.into(),
        shape: shape.into(),
        cell,
        notes: None,
        text: text.into(),
        spec: Spec::of(None, None).unwrap(),
        placed,
    };
    let edit = SetTextEdit {
        items: std::slice::from_ref(&item),
        fits: false,
        measuring: crate::checks::Measuring::at(ooxml_slides_layout::fields::Clock::from_unix(0), repo_office()),
        language: "en-US",
        judged: std::sync::Mutex::default(),
    };
    let mut working = Working::new(
        Deck::read(package.clone()).unwrap(),
        SeenIds::opened(package.clone()),
        repo_office_tables(),
    );
    edit.prepare(&mut working).unwrap();
    let writes = working.finish(crate::recorder::still()).unwrap();
    let mut out = package.clone();
    let mut names = Vec::new();
    for (part, content) in writes.parts {
        out = match content {
            Content::Tree(tree) if out.has_part(&part) => out.with_tree(&part, tree).unwrap(),
            Content::Tree(tree) => out.with_new_tree(&part, tree),
            Content::Bytes(bytes) => out.with_bytes(&part, bytes),
            Content::Removed => out.without(&part).unwrap(),
        };
        names.push(part);
    }
    names.sort();
    (out, names)
}

fn xml(package: &Package, part: &str) -> String {
    String::from_utf8(package.tree(part).unwrap().unwrap().write()).unwrap()
}

#[test]
fn a_value_by_reference_is_kept_on_its_shape_as_0_1_keeps_it() {
    let plan = Package::open(Arc::from(PLAN), &Limits::default()).unwrap();
    let (one, parts) = set(&plan, "256.2", None, "Revenue 42 units", vec![(8, value(8))]);
    assert_eq!(
        parts,
        [
            "[Content_Types].xml",
            "ppt/slides/_rels/slide1.xml.rels",
            "ppt/slides/slide1.xml",
            TAGS
        ]
    );
    assert!(xml(&one, TAGS).ends_with(&format!(
        r#"<p:tagLst {NS}><p:tag name="UVRT_TEXT_FACTS" val="{{&quot;v&quot;:1,&quot;facts&quot;:[{RECORD},&quot;p&quot;:0,&quot;at&quot;:8}}]}}"/></p:tagLst>"#
    )));
    assert!(xml(&one, "ppt/slides/_rels/slide1.xml.rels").ends_with(r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/tags" Target="../tags/tag1.xml"/></Relationships>"#));
    assert!(xml(&one, "[Content_Types].xml").ends_with(r#"<Override PartName="/ppt/tags/tag1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.tags+xml"/></Types>"#));
    assert!(xml(&one, "ppt/slides/slide1.xml")
        .contains(r#"<p:nvPr><p:ph type="title"/><p:custDataLst><p:tags r:id="rId2"/></p:custDataLst></p:nvPr>"#));

    // an edit away from it moves it
    let (two, parts) = set(&one, "256.2", None, "Q3 Revenue 42 units", Vec::new());
    assert_eq!(parts, ["ppt/slides/slide1.xml", TAGS]);
    assert!(xml(&two, TAGS).contains(r#"&quot;p&quot;:0,&quot;at&quot;:11}]}"/>"#));

    // an edit of it drops it: the tag, the shape's p:tags, the relationship and the part go
    let (three, parts) = set(&two, "256.2", None, "Q3 Revenue 43 units", Vec::new());
    assert_eq!(
        parts,
        [
            "[Content_Types].xml",
            "ppt/slides/_rels/slide1.xml.rels",
            "ppt/slides/slide1.xml",
            TAGS
        ]
    );
    assert!(!three.has_part(TAGS));
    assert!(!xml(&three, "ppt/slides/slide1.xml").contains("custDataLst"));
    assert_eq!(
        xml(&three, "ppt/slides/_rels/slide1.xml.rels"),
        xml(&plan, "ppt/slides/_rels/slide1.xml.rels")
    );
    assert_eq!(xml(&three, "[Content_Types].xml"), xml(&plan, "[Content_Types].xml"));
}

#[test]
fn a_cell_by_reference_is_kept_on_its_table_whose_record_drops_the_column() {
    let table = Package::open(Arc::from(TABLE), &Limits::default()).unwrap();
    let record = r#"{"v":1,"source":"t:x","header_row":0,"first_row":1,"columns":[{"col":0,"rows":"1-4"},{"col":1,"rows":"1-4"}]}"#;
    let local = FRAME.split_once('.').unwrap().1;
    let table = stored(&table, "ppt/slides/slide1.xml", local, PROVENANCE_TAG, Some(record))
        .unwrap()
        .package
        .unwrap();
    let (one, _) = set(&table, FRAME, Some((1, 0)), "Got 42", vec![(4, value(4))]);
    assert!(xml(&one, TAGS).ends_with(&format!(
        r#"<p:tagLst {NS}><p:tag name="UVRT_PROVENANCE" val="{{&quot;v&quot;:1,&quot;source&quot;:&quot;t:x&quot;,&quot;header_row&quot;:0,&quot;first_row&quot;:1,&quot;columns&quot;:[{{&quot;col&quot;:1,&quot;rows&quot;:&quot;1-4&quot;}}]}}"/><p:tag name="UVRT_TEXT_FACTS" val="{{&quot;v&quot;:1,&quot;facts&quot;:[{RECORD},&quot;p&quot;:0,&quot;at&quot;:4,&quot;cell&quot;:[1,0]}}]}}"/></p:tagLst>"#
    )));
}

#[test]
fn a_replacement_starts_where_the_new_text_has_it() {
    // "a-b-c" with "-" replaced by "+++": starts 1 and 5 in "a+++b+++c"
    assert_eq!(replaced_at(&[(1, 2), (3, 4)], "+++", false), [1, 5]);
    // a regular expression's empty match counts; a template with groups places nothing
    assert_eq!(replaced_at(&[(0, 0), (2, 3)], "x", true), [0, 3]);
    assert!(replaced_at(&[(0, 1)], "\\1", true).is_empty());
}
