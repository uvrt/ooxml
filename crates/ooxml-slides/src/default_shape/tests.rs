#![allow(clippy::unwrap_used)]

use super::*;
use crate::new_look::NewLook;
use crate::new_parts::A;

fn parsed(xml: &str) -> Element {
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    Element::clone(tree.root())
}

fn text(element: &Element) -> String {
    String::from_utf8(element.write()).unwrap()
}

fn filled(colour: &str) -> String {
    format!(
        r#"<a:spDef><a:spPr><a:solidFill><a:schemeClr val="{colour}"/></a:solidFill></a:spPr><a:bodyPr/><a:lstStyle><a:defPPr algn="l"><a:defRPr sz="1300"/></a:defPPr></a:lstStyle></a:spDef>"#
    )
}

fn theme(defaults: &str) -> Element {
    parsed(&format!(
        r#"<a:theme xmlns:a="{A}" name="T"><a:themeElements/><a:objectDefaults>{defaults}</a:objectDefaults><a:extraClrSchemeLst/></a:theme>"#
    ))
}

fn definition_of(theme: &Element) -> Element {
    definition(theme).unwrap().clone()
}

fn new() -> Element {
    definition_of(&theme(&filled("bg1")))
}

#[test]
fn a_default_written_is_taken_away_again_to_what_was_before() {
    for before in ["", &filled("accent4"), "<a:lnDef/>"] {
        let theme = theme(before);
        let with = with_default(&theme, &new(), "fill bg1", definition(&theme));
        let with = parsed(&text(&with));
        let kept = written(&with).unwrap();
        assert_eq!((kept.stands, kept.words.as_str()), (true, "fill bg1"));
        assert_eq!(kept.before.is_some(), before.contains("spDef"));
        assert_eq!(said(definition(&with).unwrap()), said(&new()));
        assert_eq!(text(&without_default(&with)), text(&theme));
    }
}

#[test]
fn a_default_set_since_is_told_and_stays() {
    let plain = theme(&filled("accent4"));
    let with = text(&with_default(&plain, &new(), "fill bg1", definition(&plain)));
    let (defaults, kept) = with.split_once("</a:objectDefaults>").unwrap();
    // as PowerPoint saves it: a note on the text, another order of attributes
    let saved = defaults.replace(r#"<a:defRPr sz="1300"/>"#, r#"<a:defRPr smtClean="0" sz="1300"/>"#);
    let saved = parsed(&format!("{saved}</a:objectDefaults>{kept}"));
    assert!(written(&saved).unwrap().stands);
    let theirs = defaults.replace("bg1", "accent6");
    let theirs = parsed(&format!("{theirs}</a:objectDefaults>{kept}"));
    assert!(!written(&theirs).unwrap().stands);
    assert_eq!(text(&without_default(&theirs)), text(&theme(&filled("accent6"))));
}

#[test]
fn a_default_shape_set_in_powerpoint_is_not_ours() {
    let seen: serde_json::Value = serde_json::from_str(include_str!(
        "../../../ooxml-oracle/powerpoint/observations/windows/default-shape.json"
    ))
    .unwrap();
    let defined = |definition: &serde_json::Value| definition_of(&theme(definition.as_str().unwrap()));
    let wrote = defined(&seen["wrote"]["template"]);
    for (now, stands) in [
        (&seen["wrote"]["template"], true),
        (&seen["set_since"], false),
        (&seen["set_same"], false),
    ] {
        let with = with_default(&theme(""), &wrote, "fill bg1", None);
        let (_, kept) = text(&with)
            .split_once("</a:objectDefaults>")
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .unwrap();
        let (head, _) = text(&theme(now.as_str().unwrap()))
            .split_once("</a:objectDefaults>")
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .unwrap();
        let after = parsed(&format!("{head}</a:objectDefaults>{kept}"));
        assert_eq!(written(&after).unwrap().stands, stands);
    }
}

#[test]
fn the_templates_own_look_lies_under_the_default_one_while_that_is_in_force() {
    let plain = theme(&filled("accent4"));
    let with = with_default(&plain, &new(), "fill bg1", definition(&plain));
    let shape = parsed(&format!(
        r#"<p:sp xmlns:p="{}" xmlns:a="{A}"><p:spPr/></p:sp>"#,
        crate::new_parts::P
    ));
    let fill = |words: Option<&str>, made| {
        let default = words.map(|words| KeptLook {
            name: "card".to_owned(),
            words: words.to_owned(),
        });
        text(&NewLook::of_template(Some(&with), made, default.as_ref()).given_to(&shape))
    };
    assert!(fill(Some("fill bg1"), Made::Shape).contains("accent4"));
    // no default here, or another: a theme that came with a slide, as it stands
    assert!(fill(None, Made::Shape).contains("bg1"));
    assert!(fill(Some("fill bg2"), Made::Shape).contains("bg1"));
    assert!(!fill(Some("fill bg1"), Made::TextBox).contains("accent4"));
}
