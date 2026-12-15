//! A background set as PowerPoint writes it (observation slide-background-powerpoint-2026-12-15),
//! on made-up parts.

use super::{with_background, NewBackground, Written};
use ooxml_colour::spec::{parse, DECK_SCHEMES};
use ooxml_drawingml::shape_props::Fill;
use ooxml_xml::Element;

const P: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const TREE: &str =
    "<p:spTree><p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree>";

fn part(tag: &str, background: &str) -> Element {
    let xml = format!("<p:{tag} {P}><p:cSld>{background}{TREE}</p:cSld></p:{tag}>");
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    tree.root().as_ref().clone()
}

fn bg_of(root: &Element) -> String {
    let xml = String::from_utf8(root.write()).unwrap();
    let Some(start) = xml.find("<p:bg>") else {
        return String::new();
    };
    let end = xml.find("</p:bg>").unwrap() + "</p:bg>".len();
    xml[start..end].to_owned()
}

fn solid(colour: &str) -> NewBackground {
    NewBackground::Fill(Fill::Solid(parse(colour, DECK_SCHEMES).unwrap()))
}

#[test]
fn a_colour_on_a_slide_is_bg_pr_with_its_fill_and_an_empty_effect_list() {
    let (root, written) = with_background(&part("sld", ""), &solid("FF0000"), false).unwrap();
    assert_eq!(written, Written::AsAsked);
    assert_eq!(
        bg_of(&root),
        r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#
    );
    // the background comes before the shape tree
    let xml = String::from_utf8(root.write()).unwrap();
    assert!(xml.find("<p:bg>").unwrap() < xml.find("<p:spTree>").unwrap());
}

#[test]
fn a_theme_colour_is_written_as_the_slot_named() {
    for slot in ["accent1", "bg2", "dk2"] {
        let (root, _) = with_background(&part("sld", ""), &solid(slot), false).unwrap();
        assert!(
            bg_of(&root).contains(&format!(r#"<a:schemeClr val="{slot}"/>"#)),
            "{slot}"
        );
    }
}

#[test]
fn a_picture_background_is_replaced_whole() {
    let picture =
        r#"<p:bg><p:bgPr><a:blipFill><a:blip r:embed="rId2"/><a:tile/></a:blipFill><a:effectLst/></p:bgPr></p:bg>"#;
    let (root, _) = with_background(&part("sld", picture), &solid("accent1"), false).unwrap();
    assert_eq!(
        bg_of(&root),
        r#"<p:bg><p:bgPr><a:solidFill><a:schemeClr val="accent1"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#
    );
}

#[test]
fn none_on_a_slide_or_layout_is_no_fill() {
    for tag in ["sld", "sldLayout"] {
        let (root, _) = with_background(&part(tag, ""), &NewBackground::Fill(Fill::None), false).unwrap();
        assert_eq!(bg_of(&root), "<p:bg><p:bgPr><a:noFill/><a:effectLst/></p:bgPr></p:bg>");
    }
}

#[test]
fn follow_takes_a_slides_background_away_and_is_a_no_op_where_it_has_none() {
    let own = r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#;
    let (root, _) = with_background(&part("sld", own), &NewBackground::Follow, false).unwrap();
    assert_eq!(bg_of(&root), "");
    assert!(with_background(&part("sld", ""), &NewBackground::Follow, false).is_none());
}

#[test]
fn the_same_background_again_changes_nothing() {
    let own = r#"<p:bg><p:bgPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#;
    assert!(with_background(&part("sld", own), &solid("FF0000"), false).is_none());
}

#[test]
fn a_masters_none_is_solid_bg1_and_its_follow_the_themes_background_fill() {
    let reference = r#"<p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg>"#;
    let (root, written) =
        with_background(&part("sldMaster", reference), &NewBackground::Fill(Fill::None), true).unwrap();
    assert_eq!(written, Written::MasterNoneAsBg1);
    assert_eq!(
        bg_of(&root),
        r#"<p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#
    );
    let (root, written) = with_background(&root, &NewBackground::Follow, true).unwrap();
    assert_eq!(written, Written::MasterFollowAsTheme);
    assert_eq!(bg_of(&root), reference);
    assert!(with_background(&root, &NewBackground::Follow, true).is_none());
}

#[test]
fn apply_to_all_no_fill_is_a_no_fill_on_a_master_too() {
    let reference = r#"<p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg>"#;
    let (root, written) = with_background(&part("sldMaster", reference), &NewBackground::NoFillAsStated, true).unwrap();
    assert_eq!(written, Written::AsAsked);
    assert_eq!(bg_of(&root), "<p:bg><p:bgPr><a:noFill/><a:effectLst/></p:bgPr></p:bg>");
    assert!(with_background(&root, &NewBackground::NoFillAsStated, true).is_none());
}
