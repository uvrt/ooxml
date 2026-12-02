#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use super::*;
use ooxml_xml::{parse, Limits, Tree};

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a16="http://schemas.microsoft.com/office/drawing/2014/main" xmlns:pa="https://github.com/uvrt/pptx-agent/2026/ids""#;

fn slide(shapes: &str) -> Tree {
    let xml = format!(
        r#"<p:sld {NS}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree></p:cSld></p:sld>"#
    );
    parse(xml.as_bytes(), &Limits::default()).unwrap()
}

fn sp(id: &str, ext: &str) -> String {
    let id = if id.is_empty() {
        String::new()
    } else {
        format!(r#" id="{id}""#)
    };
    format!(r#"<p:sp><p:nvSpPr><p:cNvPr{id} name="s">{ext}</p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#)
}

fn locals(index: &ShapeIndex) -> Vec<(Vec<usize>, String)> {
    index
        .shapes()
        .iter()
        .map(|s| (s.path.clone(), s.local.clone()))
        .collect()
}

#[test]
fn a_shape_is_its_cnvpr_id_and_a_repeated_one_takes_its_path() {
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="4" name="g"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}{}</p:grpSp>"#,
        sp("3", ""),
        sp("", "")
    );
    let tree = slide(&format!("{}{}{group}", sp("2", ""), sp("3", "")));
    let index = ShapeIndex::of_part(tree.root());
    assert_eq!(
        locals(&index),
        [
            (vec![0], "2".to_owned()),
            (vec![1], "3#1".to_owned()),
            (vec![2], "4".to_owned()),
            (vec![2, 0], "3#2-0".to_owned()),
            (vec![2, 1], "#2-1".to_owned()),
        ]
    );
    assert_eq!(index.local_at(&[2, 0]), Some("3#2-0"));
    assert_eq!(index.find("4").map(|s| s.path.clone()), Some(vec![2]));
    assert_eq!(index.numeric_ids(), [2, 3, 4].into());
}

#[test]
fn a_stamp_comes_before_a_creation_id_and_both_before_the_cnvpr_id() {
    let creation = r#"<a:extLst><a:ext uri="{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}"><a16:creationId id="{AB-CD}"/></a:ext></a:extLst>"#;
    let both = r#"<a:extLst><a:ext uri="{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}"><a16:creationId id="{AB-CD}"/></a:ext><a:ext uri="{4D9F3A21-7C6B-4E52-9E1A-PPTXAGENTID01}"><pa:id val="7"/></a:ext></a:extLst>"#;
    // a stamp equal to another shape's local id: the later one takes its path
    let tree = slide(&format!("{}{}{}", sp("2", creation), sp("3", both), sp("7", "")));
    let index = ShapeIndex::of_part(tree.root());
    assert_eq!(
        locals(&index),
        [
            (vec![0], "cAB-CD".to_owned()),
            (vec![1], "7".to_owned()),
            (vec![2], "7#2".to_owned()),
        ]
    );
    // the numbers a new id avoids: every cNvPr@id and every whole-number local
    assert_eq!(index.numeric_ids(), [2, 3, 7].into());
}

#[test]
fn addresses_read_and_print_as_pptx_agent_writes_them() {
    let id = ShapeId::parse("257.3#5").unwrap();
    assert_eq!((id.sheet.clone(), id.local.as_str()), (Sheet::Slide(257), "3#5"));
    assert_eq!(id.to_string(), "257.3#5");
    assert_eq!(ShapeId::parse("L2.5").unwrap().sheet, Sheet::Layout(2));
    assert_eq!(ShapeId::parse("M0.c1-2").unwrap().to_string(), "M0.c1-2");
    assert_eq!(
        ShapeId::parse("256").unwrap_err(),
        "malformed shape id '256'; expected '<sldId>.<shape>'"
    );
    assert_eq!(
        ShapeId::parse("x.3").unwrap_err(),
        "malformed shape id 'x.3'; slide part must be an integer"
    );
}

#[test]
fn a_template_key_counts_from_the_schema_minimum() {
    assert_eq!(template_number(Some("2147483649"), 1 << 21), 1);
    assert_eq!(template_number(Some("2147483648"), 1 << 20), 0);
    assert_eq!(template_number(Some("5"), 1 << 20), 5 + (1 << 20));
    assert_eq!(template_number(None, 1 << 21), 1 << 21);
    assert_eq!(template_number(Some("x"), 7), 7);
}
