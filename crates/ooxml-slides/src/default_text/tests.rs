#![allow(clippy::unwrap_used)]

use super::*;

const NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// A theme with `defaults` between its elements and its extra colour schemes.
fn theme(defaults: &str) -> Element {
    let xml =
        format!(r#"<a:theme xmlns:a="{NS}" name="T"><a:themeElements/>{defaults}<a:extraClrSchemeLst/></a:theme>"#);
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    Element::clone(tree.root())
}

fn written(root: &Element) -> String {
    let text = String::from_utf8(root.write()).unwrap();
    let from = text.find("<a:themeElements/>").unwrap() + "<a:themeElements/>".len();
    text[from..text.find("<a:extraClrSchemeLst").unwrap()].to_owned()
}

fn set(size: Option<i32>, face: Option<&str>) -> DefaultTextChange {
    DefaultTextChange {
        size: size.map(|s| (s != 0).then_some(s)),
        face: face.map(|f| (f != "none").then(|| f.to_owned())),
    }
}

/// What PowerPoint for Mac's "Set as Default" writes (a text box, a rectangle), without the
/// legacy `smtClean`.
const WHOLE: &str = concat!(
    r#"<a:objectDefaults><a:spDef><a:spPr/><a:bodyPr rtlCol="0" anchor="ctr"/><a:lstStyle><a:defPPr algn="ctr">"#,
    r#"<a:defRPr sz="1200"><a:latin typeface="+mn-lt"/></a:defRPr></a:defPPr></a:lstStyle><a:style>"#,
    r#"<a:lnRef idx="2"><a:schemeClr val="accent1"><a:shade val="15000"/></a:schemeClr></a:lnRef>"#,
    r#"<a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="0"><a:schemeClr val="accent1"/>"#,
    r#"</a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></a:style></a:spDef>"#,
    r#"<a:txDef><a:spPr><a:noFill/></a:spPr><a:bodyPr vert="horz" rtlCol="0"><a:spAutoFit/></a:bodyPr><a:lstStyle>"#,
    r#"<a:defPPr algn="l"><a:defRPr sz="1200"><a:latin typeface="+mn-lt"/></a:defRPr></a:defPPr></a:lstStyle></a:txDef>"#,
    r#"</a:objectDefaults>"#
);

#[test]
fn a_theme_without_defaults_gets_powerpoints_own_whole_and_loses_them_again() {
    for bare in ["<a:objectDefaults/>", ""] {
        let with = with_default_text(&theme(bare), &set(Some(1200), Some(THEME_BODY)));
        assert_eq!(written(&with), WHOLE);
        // one of the two leaves the other; both leave the theme as it was
        let sized = with_default_text(&with, &set(None, Some("none")));
        for made in Made::ALL {
            let left = DefaultText {
                size: Some(1200),
                face: None,
            };
            assert_eq!(DefaultText::of(&sized, made), left);
        }
        let gone = with_default_text(&sized, &set(Some(0), None));
        assert_eq!(written(&gone), "<a:objectDefaults/>");
    }
    // nothing there to take away: nothing made
    assert_eq!(written(&with_default_text(&theme(""), &set(Some(0), Some("none")))), "");
}

/// A template's own definitions: a line's, a bold text box's with a face described, and a
/// shape's without text settings.
const OWN: &str = concat!(
    r#"<a:objectDefaults><a:spDef><a:spPr><a:noFill/></a:spPr><a:bodyPr/><a:lstStyle/></a:spDef>"#,
    r#"<a:lnDef><a:spPr/><a:bodyPr/><a:lstStyle/></a:lnDef><a:txDef><a:spPr/><a:bodyPr wrap="none"/><a:lstStyle>"#,
    r#"<a:defPPr algn="r"><a:defRPr sz="900" b="1"><a:solidFill><a:schemeClr val="accent2"/></a:solidFill>"#,
    r#"<a:latin typeface="Arial" panose="020B0604020202020204"/><a:cs typeface="Arial"/></a:defRPr></a:defPPr>"#,
    r#"<a:lvl1pPr><a:defRPr sz="4000"/></a:lvl1pPr></a:lstStyle></a:txDef></a:objectDefaults>"#
);

#[test]
fn a_templates_own_definitions_keep_all_but_the_size_and_face() {
    let own = theme(OWN);
    let stated = DefaultText {
        size: Some(900),
        face: Some("Arial".to_owned()),
    };
    assert_eq!(DefaultText::of(&own, Made::TextBox), stated, "only defPPr counts");
    assert!(DefaultText::of(&own, Made::Shape).is_empty());
    let with = written(&with_default_text(&own, &set(Some(1050), Some("Georgia"))));
    let expected = OWN
        .replace(r#"sz="900""#, r#"sz="1050""#)
        .replace(r#"<a:latin typeface="Arial" panose="020B0604020202020204"/>"#, r#"<a:latin typeface="Georgia"/>"#)
        .replace(
            "<a:bodyPr/><a:lstStyle/></a:spDef>",
            r#"<a:bodyPr/><a:lstStyle><a:defPPr><a:defRPr sz="1050"><a:latin typeface="Georgia"/></a:defRPr></a:defPPr></a:lstStyle></a:spDef>"#,
        );
    assert_eq!(with, expected);
    let without = written(&with_default_text(&own, &set(Some(0), Some("none"))));
    let expected = OWN
        .replace(r#" sz="900""#, "")
        .replace(r#"<a:latin typeface="Arial" panose="020B0604020202020204"/>"#, "");
    assert_eq!(without, expected);
}
