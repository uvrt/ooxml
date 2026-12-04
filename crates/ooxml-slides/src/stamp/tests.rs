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

fn written(root: Element) -> String {
    String::from_utf8(Tree::from_root(Arc::new(root)).write()).unwrap()
}

const TITLE: &str =
    r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#;

#[test]
fn a_first_mutation_stamps_the_id_as_pptx_agent_wrote_it() {
    let tree = slide(TITLE);
    let out = written(stamped(tree.root(), "2").unwrap());
    // 0.1.27's bytes for a stamped title, but for the prefix (0.1's lxml made up `ns0`)
    assert!(
        out.contains(r#"<p:cNvPr id="2" name="Title 1"><a:extLst><a:ext uri="{4D9F3A21-7C6B-4E52-9E1A-PPTXAGENTID01}"><pa:id xmlns:pa="https://github.com/uvrt/pptx-agent/2026/ids" val="2"/></a:ext></a:extLst></p:cNvPr>"#),
        "{out}"
    );
    // stamped once: a second mutation keeps it as it is
    let again = parse(out.as_bytes(), &Limits::default()).unwrap();
    assert!(stamped(again.root(), "2").is_none());
    assert_eq!(ShapeIndex::of_part(again.root()).shapes()[0].local, "2");
}

#[test]
fn a_repeated_id_is_frozen_with_its_path_and_other_extensions_are_kept() {
    let creation = r#"<a:extLst><a:ext uri="{X}"><a:keep/></a:ext></a:extLst>"#;
    let shapes = format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="a">{creation}</p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>{}"#,
        r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="b"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#
    );
    let tree = slide(&shapes);
    let out = written(stamped(tree.root(), "3#0").unwrap());
    assert!(
        out.contains(r#"<a:ext uri="{X}"><a:keep/></a:ext><a:ext uri="{4D9F3A21-7C6B-4E52-9E1A-PPTXAGENTID01}"><pa:id xmlns:pa="https://github.com/uvrt/pptx-agent/2026/ids" val="3#0"/></a:ext>"#),
        "{out}"
    );
    // the other shape is untouched, and both keep their addresses
    assert!(out.contains(r#"<p:cNvPr id="3" name="b"/>"#));
    let again = parse(out.as_bytes(), &Limits::default()).unwrap();
    let locals: Vec<_> = ShapeIndex::of_part(again.root())
        .shapes()
        .iter()
        .map(|s| s.local.clone())
        .collect();
    assert_eq!(locals, ["3#0", "3#1"]);
}

#[test]
fn a_shape_in_a_group_is_found_by_its_path_and_an_unknown_one_is_not_stamped() {
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="4" name="g"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{TITLE}</p:grpSp>"#
    );
    let tree = slide(&group);
    let out = written(stamped(tree.root(), "2").unwrap());
    assert!(out.contains(r#"<p:cNvPr id="4" name="g"/>"#), "{out}");
    assert!(out.contains(r#"val="2"/></a:ext></a:extLst></p:cNvPr>"#), "{out}");
    assert!(stamped(tree.root(), "9").is_none());
}
