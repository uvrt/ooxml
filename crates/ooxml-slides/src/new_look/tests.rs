#![allow(clippy::unwrap_used)]

use super::*;
use crate::new_shapes::{autoshape, connector, drawn_by, text_box, Autofit, Look, NewShape};
use ooxml_drawingml::connectors::straight_frame;
use ooxml_drawingml::shape_props::{preset_geometry, Transform};
use serde_json::Value;

const SEEN: &str = include_str!("../../../ooxml-oracle/powerpoint/observations/windows/new-looks.json");

fn parsed(inner: &str) -> Element {
    let xml = format!(r#"<w xmlns:a="{A}" xmlns:p="urn:p" xmlns:r="{R}">{inner}</w>"#);
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    Element::clone(tree.root())
}

fn look(definitions: &str, made: Made) -> NewLook {
    NewLook::of(
        Some(&parsed(&format!("<a:objectDefaults>{definitions}</a:objectDefaults>"))),
        made,
    )
}

/// One of each kind, as the tools make it.
fn new(kind: &str) -> (Element, Made) {
    let shape = NewShape {
        id: 2,
        name: "New",
        frame: Transform::default(),
        language: "en-US",
    };
    match kind {
        "shape" => (autoshape(&shape, "rect", &[]), Made::Shape),
        "textBox" => (text_box(&shape, Autofit::None), Made::TextBox),
        "arc" => (
            drawn_by(&shape, |a| preset_geometry(a, "arc", &[]), Look::Line),
            Made::Line,
        ),
        _ => (
            connector(2, "New", &straight_frame((0.0, 0.0), (9.0, 9.0)), None, None),
            Made::Line,
        ),
    }
}

/// `element` in a form two writers of the same thing share: no prefixes, its attributes sorted;
/// nothing named `not`.
fn said(element: &Element, not: &[&str]) -> String {
    let attributes = element.attributes().iter().filter(|a| !not.contains(&a.name.local()));
    let mut attributes: Vec<String> = attributes
        .map(|a| format!(" {}={}", a.name.local(), &*a.value))
        .collect();
    attributes.sort();
    format!("({}{}{})", local(element), attributes.concat(), inside(element, not))
}

fn inside(element: &Element, not: &[&str]) -> String {
    let children = element.child_elements().filter(|c| !not.contains(&local(c)));
    children.map(|c| said(c, not)).collect()
}

/// What `shape` has, by the observations' names.
fn has(shape: &Element) -> [(&'static str, String); 5] {
    let body = child(shape, "txBody");
    let paragraph = body.and_then(|b| child(b, "p"));
    let children = |name: &str| child(shape, name).map_or_else(String::new, |e| inside(e, &OWN_PLACE));
    let one = |of: Option<&Element>, name: &str, not: &[&str]| {
        of.and_then(|of| child(of, name))
            .map_or_else(String::new, |e| said(e, not))
    };
    [
        ("spPr", children("spPr")),
        ("style", children("style")),
        ("bodyPr", one(body, "bodyPr", &FIT)),
        ("pPr", one(paragraph, "pPr", &[])),
        (
            "run",
            one(paragraph, "endParaRPr", &["lang"]).replacen("endParaRPr", "rPr", 1),
        ),
    ]
}

#[test]
fn a_new_shape_gets_what_powerpoint_for_windows_gives_it() {
    let seen: Value = serde_json::from_str(SEEN).unwrap();
    let mut compared = 0;
    for case in seen["cases"].as_array().unwrap() {
        let definitions = case["objectDefaults"].as_str().unwrap();
        for kind in ["shape", "textBox", "arc", "connector"] {
            let (shape, made) = new(kind);
            if kind == "connector" && !definitions.contains("<a:lnDef>") {
                continue;
            }
            for (part, ours) in has(&look(definitions, made).given_to(&shape)) {
                let of = |from: &Value| from[kind][part].as_str().map(str::to_owned);
                let theirs = of(&case["made"]).or_else(|| of(&seen["none"])).unwrap_or_default();
                let not = if part == "bodyPr" { &FIT[..] } else { &[] };
                let mut theirs = inside(&parsed(&theirs), not);
                if kind == "textBox" && theirs == "(pPr algn=l)" {
                    // (said by its own definition, and what a text box has anyway)
                    theirs.clear();
                }
                assert_eq!(ours, theirs, "{}: {kind} {part}", case["name"]);
                compared += 1;
            }
        }
    }
    assert!(compared > 500, "{compared}");
}

#[test]
fn powerpoints_own_definition_changes_nothing() {
    for kind in ["shape", "textBox", "arc"] {
        let (shape, made) = new(kind);
        let definition = String::from_utf8(made.definition().close().write()).unwrap();
        assert_eq!(look(&definition, made).given_to(&shape), shape, "{kind}");
        assert_eq!(NewLook::of(None, made).given_to(&shape), shape, "{kind}");
        assert_eq!(look("<a:extLst/>", made).given_to(&shape), shape, "{kind}");
    }
}

#[test]
fn text_written_since_keeps_what_it_states() {
    let definition = r#"<a:txDef><a:spPr/><a:bodyPr/><a:lstStyle><a:defPPr algn="r" marL="9"><a:buChar char="-"/><a:defRPr lang="nl-NL" sz="1300" b="1"><a:solidFill><a:schemeClr val="accent3"/></a:solidFill></a:defRPr></a:defPPr></a:lstStyle></a:txDef>"#;
    let shape = parsed(
        r#"<p:txBody><a:bodyPr/><a:p><a:pPr algn="ctr"><a:buNone/></a:pPr><a:r><a:rPr lang="en-US" b="0"><a:gradFill/></a:rPr><a:t>One</a:t></a:r></a:p><a:p><a:r><a:t>Two</a:t></a:r></a:p></p:txBody>"#,
    );
    let written = look(definition, Made::TextBox).under_text(&shape);
    let paragraphs = inside(child(&written, "txBody").unwrap(), &["bodyPr"]);
    assert_eq!(
        paragraphs,
        "(p(pPr algn=ctr marL=9(buNone))(r(rPr b=0 lang=en-US sz=1300(gradFill))(t)))\
         (p(pPr algn=r marL=9(buChar char=-))(r(rPr b=1 sz=1300(solidFill(schemeClr val=accent3)))(t)))"
    );
}

#[test]
fn extensions_and_half_a_style_stay_behind() {
    let definition = r#"<a:spDef><a:spPr><a:ln w="9"><a:extLst><a:ext uri="{1}"/></a:extLst></a:ln><a:extLst/></a:spPr><a:bodyPr/><a:lstStyle/><a:style><a:lnRef idx="0"/></a:style></a:spDef>"#;
    let (shape, made) = new("shape");
    let [(_, properties), (_, style), ..] = has(&look(definition, made).given_to(&shape));
    assert_eq!(properties, "(ln w=9)");
    assert_eq!(style, has(&shape)[1].1);
}
