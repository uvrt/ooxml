#![allow(clippy::unwrap_used)]

use super::*;
use crate::reshape::shape_at;
use ooxml_opc::{Limits, Package};

/// test_touched's plan.pptx (three slides).
const PLAN: &[u8] = include_bytes!(
    "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/aa8aa647de22876e9fe30eb3a01e1f8aec11d3d0c8fd84ee63904fed85b1fa04.pptx"
);

fn slide() -> Element {
    let package = Package::open(Arc::from(PLAN), &Limits::default()).unwrap();
    let tree = package.tree("ppt/slides/slide1.xml").unwrap().unwrap();
    Element::clone(tree.root())
}

fn added(shape: Element) -> String {
    let root = with_shape_added(&slide(), shape).unwrap();
    let text = String::from_utf8(root.write()).unwrap();
    let start = text.rfind("<p:sp>").unwrap();
    let end = text.find("</p:spTree>").unwrap();
    text[start..end].to_owned()
}

fn new_shape(name: &str) -> NewShape<'_> {
    NewShape {
        id: 3,
        name,
        frame: Transform {
            x: 508_000,
            y: 2_032_000,
            cx: 2_540_000,
            cy: 762_000,
            ..Transform::default()
        },
        language: "en-US",
    }
}

/// 0.1.27's `ppt_add_shape` on plan.pptx, recorded by ph4-t2/t3/ref/ref_add_shape.py (`rect_bare`,
/// `textbox_bare`).
#[test]
fn new_shapes_are_written_as_0_1_writes_them() {
    assert_eq!(
        added(autoshape(&new_shape("Rectangle 2"), "rect", &[])),
        concat!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="Rectangle 2"><a:extLst><a:ext uri="{4D9F3A21-7C6B-4E52-9E1A-PPTXAGENTID01}"><pa:id xmlns:pa="https://github.com/uvrt/pptx-agent/2026/ids" val="3"/></a:ext></a:extLst></p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr>"#,
            r#"<p:spPr><a:xfrm><a:off x="508000" y="2032000"/><a:ext cx="2540000" cy="762000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>"#,
            r#"<p:style><a:lnRef idx="2"><a:schemeClr val="accent1"><a:shade val="15000"/></a:schemeClr></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>"#,
            r#"<p:txBody><a:bodyPr rtlCol="0" anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp>"#
        )
    );
    assert_eq!(
        added(text_box(&new_shape("TextBox 2"), Autofit::None)),
        concat!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="TextBox 2"><a:extLst><a:ext uri="{4D9F3A21-7C6B-4E52-9E1A-PPTXAGENTID01}"><pa:id xmlns:pa="https://github.com/uvrt/pptx-agent/2026/ids" val="3"/></a:ext></a:extLst></p:cNvPr><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>"#,
            r#"<p:spPr><a:xfrm><a:off x="508000" y="2032000"/><a:ext cx="2540000" cy="762000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr>"#,
            r#"<p:txBody><a:bodyPr vert="horz" wrap="square" rtlCol="0"><a:noAutofit/></a:bodyPr><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></p:txBody></p:sp>"#
        )
    );
}

#[test]
fn names_are_powerpoints() {
    assert_eq!(default_name(shape_name("ellipse"), 3), "Oval 2");
    assert_eq!(default_name(shape_name("homePlate"), 4), "Pentagon 3");
    assert_eq!(default_name(shape_name("gear6"), 9), "Shape 8");
    assert_eq!(default_name(TEXT_BOX_NAME, 7), "TextBox 6");
}

#[test]
fn a_new_shape_goes_before_the_trees_extensions() {
    let tree = r#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr/><p:grpSpPr/><p:extLst/></p:spTree></p:cSld></p:sld>"#;
    let root = ooxml_xml::parse(tree.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    let out = with_shape_added(root.root(), text_box(&new_shape("TextBox 2"), Autofit::Shape)).unwrap();
    let text = String::from_utf8(out.write()).unwrap();
    assert!(text.contains("</p:sp><p:extLst/></p:spTree>"), "{text}");
    assert!(text.contains("<a:spAutoFit/>"));
}

const GROUPED: &str = concat!(
    r#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" "#,
    r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><p:cSld><p:spTree>"#,
    r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#,
    r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="2" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#,
    r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="A"><a:extLst>"#,
    r#"<a:ext uri="{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}"><a16:creationId xmlns:a16="x" id="{1}"/></a:ext>"#,
    r#"</a:extLst></p:cNvPr><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#,
    r#"</p:grpSp><p:sp><p:nvSpPr><p:cNvPr id="4" name="B"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/></p:sp>"#,
    r#"</p:spTree></p:cSld></p:sld>"#
);

#[test]
fn a_copy_goes_beside_its_shape_under_an_id_of_its_own() {
    let root = ooxml_xml::parse(GROUPED.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    let root = root.root();
    let index = ShapeIndex::of_part(root);
    let source = shape_at(root, &index.find("c1").unwrap().path).unwrap();
    let copy = copy_as(source, 9).unwrap();
    let text = String::from_utf8(copy.write()).unwrap();
    assert!(text.contains(r#"<p:cNvPr id="9" name="A"/>"#), "{text}");
    let beside = String::from_utf8(with_shape_beside(root, "c1", copy).unwrap().write()).unwrap();
    // inside the group, after the original
    let group_end = beside.find("</p:grpSp>").unwrap();
    assert!(beside.find(r#"id="9""#).unwrap() < group_end, "{beside}");
    let top = with_shape_beside(root, "4", copy_as(source, 10).unwrap()).unwrap();
    let top = String::from_utf8(top.write()).unwrap();
    assert!(
        top.find(r#"id="10""#).unwrap() > top.find("</p:grpSp>").unwrap(),
        "{top}"
    );
}

/// 0.1.27's `authoring.table` (2 rows, 3 columns, 3000001 x 1000000 EMU), recorded by
/// ph4-t2/t4/ref/authoring_table.py: the columns' and rows' even shares, each numbered from
/// 10001, a header row and banded rows.
#[test]
fn a_new_table_is_written_as_0_1_writes_one() {
    let shape = NewShape {
        id: 5,
        name: "Table 4",
        frame: Transform {
            x: 100,
            y: 200,
            cx: 3_000_001,
            cy: 1_000_000,
            ..Transform::default()
        },
        language: "en-US",
    };
    let root = with_shape_added(&slide(), table(&shape, 2, 3, DEFAULT_TABLE_STYLE)).unwrap();
    let text = String::from_utf8(root.write()).unwrap();
    let start = text.rfind("<p:graphicFrame>").unwrap();
    let end = text.find("</p:spTree>").unwrap();
    let column = |w: &str, id: &str| {
        format!(
            r#"<a:gridCol w="{w}"><a:extLst><a:ext uri="{{9D8B030D-6E8A-4147-A177-3AD203B41FA5}}"><a16:colId xmlns:a16="http://schemas.microsoft.com/office/drawing/2014/main" val="{id}"/></a:ext></a:extLst></a:gridCol>"#
        )
    };
    let cell =
        r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></a:txBody><a:tcPr/></a:tc>"#;
    let row = |id: &str| {
        format!(
            r#"<a:tr h="500000">{cell}{cell}{cell}<a:extLst><a:ext uri="{{0D108BD9-81ED-4DB2-BD59-A6C34878D82A}}"><a16:rowId xmlns:a16="http://schemas.microsoft.com/office/drawing/2014/main" val="{id}"/></a:ext></a:extLst></a:tr>"#
        )
    };
    let expected = [
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="5" name="Table 4"><a:extLst><a:ext uri="{4D9F3A21-7C6B-4E52-9E1A-PPTXAGENTID01}"><pa:id xmlns:pa="https://github.com/uvrt/pptx-agent/2026/ids" val="5"/></a:ext></a:extLst></p:cNvPr>"#.to_owned(),
        r#"<p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>"#.to_owned(),
        r#"<p:xfrm><a:off x="100" y="200"/><a:ext cx="3000001" cy="1000000"/></p:xfrm>"#.to_owned(),
        r#"<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl>"#.to_owned(),
        r#"<a:tblPr firstRow="1" bandRow="1"><a:tableStyleId>{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}</a:tableStyleId></a:tblPr>"#.to_owned(),
        format!("<a:tblGrid>{}{}{}</a:tblGrid>", column("1000000", "10001"), column("1000001", "10002"), column("1000000", "10003")),
        row("10001"),
        row("10002"),
        "</a:tbl></a:graphicData></a:graphic></p:graphicFrame>".to_owned(),
    ]
    .concat();
    assert_eq!(&text[start..end], expected);
}

#[test]
fn even_shares_round_each_boundary_half_to_even_as_0_1() {
    assert_eq!(even(3_000_001, 3), [1_000_000, 1_000_001, 1_000_000]);
    assert_eq!(even(7, 4), [2, 2, 1, 2]);
}
