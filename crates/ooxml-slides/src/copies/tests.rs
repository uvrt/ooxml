#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use ooxml_opc::Limits;

const DECK: &[u8] = include_bytes!("../../tests/fixtures/authoring-integration.pptx");
const P: &str = r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

fn element(xml: &str) -> Element {
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    (**tree.root()).clone()
}

fn written(element: &Element) -> String {
    String::from_utf8(element.write()).unwrap()
}

#[test]
fn a_copy_of_a_group_has_fresh_ids_its_own_glue_and_no_identity() {
    let group = element(&format!(
        r#"<p:grpSp {P}><p:nvGrpSpPr><p:cNvPr id="4" name="G"/></p:nvGrpSpPr><p:sp><p:nvSpPr><p:cNvPr id="5" name="A"><a:extLst><a:ext uri="{CREATION_ID_URI}"><x/></a:ext></a:extLst></p:cNvPr></p:nvSpPr></p:sp><p:cxnSp><p:nvCxnSpPr><p:cNvPr id="6" name="C"><a:extLst><a:ext uri="{STAMP_URI}"><y/></a:ext><a:ext uri="keep"/></a:extLst></p:cNvPr><p:cNvCxnSpPr><a:stCxn id="5" idx="1"/><a:endCxn id="9" idx="3"/></p:cNvCxnSpPr></p:nvCxnSpPr></p:cxnSp></p:grpSp>"#
    ));
    assert_eq!(shape_count(&group), 3);
    let copy = renumbered(&group, &[11, 12, 13]);
    let text = written(&copy);
    assert!(text.contains(r#"<p:cNvPr id="11" name="G"/>"#), "{text}");
    // the identity gone, an empty list with it; another extension kept
    assert!(text.contains(r#"<p:cNvPr id="12" name="A"/>"#), "{text}");
    assert!(
        text.contains(r#"<p:cNvPr id="13" name="C"><a:extLst><a:ext uri="keep"/></a:extLst></p:cNvPr>"#),
        "{text}"
    );
    // glued inside to the copy, outside as it was
    assert!(
        text.contains(r#"<a:stCxn id="12" idx="1"/><a:endCxn id="9" idx="3"/>"#),
        "{text}"
    );
}

#[test]
fn a_copy_shares_its_picture_and_link_and_has_its_own_chart() {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let part = "ppt/slides/slide1.xml";
    let package = package
        .with_bytes("ppt/media/image9.png", Arc::from(b"png".as_slice()))
        .with_bytes(
            "ppt/charts/chart1.xml",
            Arc::from(br#"<c:chartSpace xmlns:c="urn:c"/>"#.as_slice()),
        );
    let (package, image) = with_relationship(&package, part, &format!("{REL}image"), "ppt/media/image9.png").unwrap();
    let (package, chart) = with_relationship(&package, part, &format!("{REL}chart"), "ppt/charts/chart1.xml").unwrap();
    let (package, link) =
        with_external_relationship(&package, part, &format!("{REL}hyperlink"), "https://example.com/").unwrap();
    let shape = element(&format!(
        r#"<p:grpSp {P}><p:pic><a:blip r:embed="{image}"/><a:hlinkClick r:id="{link}"/></p:pic><p:graphicFrame><c:chart xmlns:c="urn:c" r:id="{chart}"/><a:blip r:embed="{image}"/></p:graphicFrame></p:grpSp>"#
    ));
    let carried = with_relationships_carried(&package, part, &shape).unwrap();
    let (after, copy) = (carried.package, carried.shape);
    assert!(after.has_part("ppt/charts/chart2.xml"));
    // made from the slide's relationships and the chart it copied, with the chart's workbook
    // (the picture shared: not read)
    assert_eq!(
        carried.read.iter().map(String::as_str).collect::<Vec<_>>(),
        [
            "ppt/charts/_rels/chart1.xml.rels",
            "ppt/charts/chart1.xml",
            "ppt/embeddings/Microsoft_Excel_Worksheet1.xlsx",
            "ppt/slides/_rels/slide1.xml.rels"
        ]
    );
    let held = after.relationships(part).unwrap();
    let new = held
        .iter()
        .find(|r| r.target_part.as_deref() == Some("ppt/charts/chart2.xml"))
        .unwrap();
    let text = written(&copy);
    assert!(text.contains(&format!(r#"r:embed="{image}""#)), "{text}");
    assert!(text.contains(&format!(r#"r:id="{link}""#)), "{text}");
    assert!(
        text.contains(&format!(r#"r:id="{}""#, new.id)) && new.id != chart,
        "{text}"
    );
    // a theme is not a shape's to carry
    let theme = held.iter().find(|r| r.rel_type.ends_with("/slideLayout")).unwrap();
    let layout = element(&format!(r#"<p:sp {P}><a:blip r:embed="{}"/></p:sp>"#, theme.id));
    assert!(matches!(
        with_relationships_carried(&after, part, &layout),
        Err(SlidesError::Unwritable(m)) if m == "a shape cannot carry a slideLayout relationship"
    ));
}
