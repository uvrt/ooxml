//! A deck's named looks for shapes (production round 89, request 2): `ppt_add_shape` gives a new
//! shape one, over the template's default for new shapes and under what the call states; its corner
//! in points on any size; its text for whatever text comes later.

use crate::common::{call, session};
use ooxml_opc::{Limits, Package};
use ooxml_session::{DocId, DocKind, Session};
use ooxml_slides::looks::{with_looks, KeptLook, Worn};
use serde_json::{json, Value};
use std::sync::Arc;

/// Three slides, two masters, each with a theme of its own.
const DECK: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/shapes/set_shape/background-two-masters.pptx");
const THEME: &str = "ppt/theme/theme1.xml";
const SLIDE: &str = "ppt/slides/slide1.xml";
const CARD: &str = "fill bg1; line #DDE5DF 0.75; corner 6; shadow #000000 alpha=16% blur 10 distance 3 angle 90";
const LOOKS: [(&str, &str); 5] = [
    ("card", CARD),
    ("banner", "fill accent1 > accent2 90; text bg1 20 bold"),
    ("figure", "text accent2 32; icon bg1 20"),
    ("strange", "sound loud"),
    ("open", "line none"),
];
/// A template's default for new shapes that states a size and bold.
const DEFAULT: &str = r#"<a:objectDefaults><a:spDef><a:spPr><a:ln w="38100"/></a:spPr><a:bodyPr lIns="12700"/><a:lstStyle><a:defPPr><a:defRPr sz="1300" b="1" i="1"/></a:defPPr></a:lstStyle></a:spDef></a:objectDefaults>"#;

fn deck(default: bool) -> Vec<u8> {
    let package = Package::open(Arc::from(DECK), &Limits::default()).unwrap();
    let mut theme = String::from_utf8(package.read(THEME).unwrap().unwrap().to_vec()).unwrap();
    if default {
        let from = theme.find("<a:objectDefaults").unwrap();
        let to = theme.find("<a:extraClrSchemeLst").unwrap();
        theme.replace_range(from..to, DEFAULT);
    }
    let package = package.with_bytes(THEME, Arc::from(theme.into_bytes()));
    let tree = package.tree(THEME).unwrap().unwrap();
    let looks = LOOKS.map(|(name, words)| KeptLook {
        name: name.to_owned(),
        words: words.to_owned(),
    });
    let root = with_looks(tree.root(), &looks, None);
    let package = package.with_tree(THEME, tree.with_root(Arc::new(root))).unwrap();
    package.save().unwrap()
}

fn opened(s: &Session, bytes: &[u8]) -> String {
    let doc = s.open(Arc::from(bytes), DocKind::Pptx, "deck.pptx").unwrap();
    doc.to_string()
}

fn add(s: &Session, doc: &str, mut item: Value) -> Value {
    if item.get("path").is_none() {
        item["box"] = item
            .get("box")
            .cloned()
            .unwrap_or(json!({"x": 40, "y": 300, "w": 300, "h": 60}));
    }
    item["preset"] = item.get("preset").cloned().unwrap_or(json!("rect"));
    call(
        s,
        "ppt_add_shape",
        json!({"doc": doc, "slide": "s:256", "items": [item]}),
    )
}

/// The last shape of the first slide, as the deck saves it, and its look.
fn last(s: &Session, doc: &str) -> (String, Option<Worn>) {
    let id = DocId::parse(doc).unwrap();
    let package = Package::open(Arc::from(s.save(&id).unwrap()), &Limits::default()).unwrap();
    let tree = package.tree(SLIDE).unwrap().unwrap();
    let tree = ooxml_xml::view::child(tree.root(), "cSld").and_then(|c| ooxml_xml::view::child(c, "spTree"));
    let shape = tree.unwrap().child_elements().last().unwrap();
    (String::from_utf8(shape.write()).unwrap(), Worn::of(shape))
}

/// `item` added to a deck of its own: what it is as saved, its look, and the reply.
fn made(default: bool, item: Value) -> (String, Option<Worn>, Value) {
    let s = session();
    let doc = opened(&s, &deck(default));
    let reply = add(&s, &doc, item);
    assert_eq!(reply["ok"], json!(true), "{reply}");
    let (xml, worn) = last(&s, &doc);
    (xml, worn, reply)
}

#[track_caller]
fn has(xml: &str, parts: &[&str]) {
    for part in parts {
        assert!(xml.contains(part), "{part} is not in {xml}");
    }
}

#[test]
fn a_shape_has_the_look_named_and_remembers_it() {
    let (xml, worn, _) = made(false, json!({"look": "Card", "text": "Word"}));
    has(
        &xml,
        &[
            r#"prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 10000"/>"#,
            r#"<a:solidFill><a:schemeClr val="bg1"/></a:solidFill><a:ln w="9525"><a:solidFill><a:srgbClr val="DDE5DF"/>"#,
            r#"<a:outerShdw blurRad="127000" dist="38100" dir="5400000""#,
            r#"<a:alpha val="16000"/>"#,
        ],
    );
    let worn = worn.unwrap();
    assert_eq!((worn.look.as_str(), worn.gave.as_str()), ("card", CARD));
    assert_eq!((worn.own.as_str(), worn.corner), ("", Some(10_000)));
}

#[test]
fn what_the_call_states_goes_over_the_look_piece_by_piece() {
    let item = json!({"look": "card", "fill": "accent3", "line": {"width": 2}, "shadow": {"color": "none"}});
    let (xml, worn, _) = made(false, item);
    has(
        &xml,
        &[r#"<a:schemeClr val="accent3"/></a:solidFill><a:ln w="25400"><a:solidFill><a:srgbClr val="DDE5DF"/>"#],
    );
    assert!(!xml.contains("outerShdw"), "{xml}");
    let worn = worn.unwrap();
    assert_eq!(
        (worn.gave.as_str(), worn.own.as_str()),
        ("corner 6", "fill line shadow")
    );
}

#[test]
fn a_looks_text_wins_over_the_templates_default_and_a_run_over_both() {
    let paragraphs = json!([{"runs": [{"text": "One"}, {"text": "two", "size": 9}]}, {"text": "Three", "level": 1}]);
    let (xml, ..) = made(true, json!({"look": "banner", "paragraphs": paragraphs}));
    // the look's size and bold in the list style; the default's italic, which the look does not say, on the runs
    has(
        &xml,
        &[
            r#"<a:lvl1pPr><a:defRPr sz="2000" b="1"><a:solidFill><a:schemeClr val="bg1"/>"#,
            "<a:lvl2pPr>",
            r#"i="1""#,
            r#"sz="900""#,
            r#"lIns="12700""#,
        ],
    );
    assert!(!xml.contains(r#"sz="1300""#), "{xml}");
    assert_eq!(xml.matches(r#"b="1""#).count(), 9, "{xml}");
    has(
        &xml,
        &["<a:gs pos=\"0\"><a:schemeClr val=\"accent1\"/>", r#"<a:ln w="38100"/>"#],
    );
    // a look that says no bold leaves the default's
    let (xml, worn, _) = made(true, json!({"look": "figure", "text": "7"}));
    has(&xml, &[r#"b="1""#, r#"sz="3200""#]);
    assert!(!xml.contains(r#"sz="1300""#), "{xml}");
    assert_eq!(worn.unwrap().gave, "text accent2 32");
}

#[test]
fn a_corner_stays_as_many_points_where_the_height_follows_the_text() {
    let item =
        json!({"look": "card", "text": "One\nTwo", "fit_height": true, "box": {"x": 40, "y": 60, "w": 300, "h": 10}});
    let (xml, worn, reply) = made(false, item);
    let height = reply["data"]["heights"].as_object().unwrap().values().next().unwrap()["h"]
        .as_f64()
        .unwrap();
    let adj = worn.unwrap().corner.unwrap();
    #[allow(clippy::cast_precision_loss)]
    let points = adj as f64 * height / 100_000.0;
    assert!((points - 6.0).abs() < 0.01, "{points}");
    has(&xml, &[&format!(r#"fmla="val {adj}""#)]);
}

#[test]
fn a_line_takes_a_looks_line_and_shadow_and_an_ellipse_no_corner() {
    let (xml, worn, _) = made(false, json!({"look": "card", "path": "M 60 200 L 400 240"}));
    has(&xml, &["DDE5DF", "outerShdw"]);
    assert!(!xml.contains(r#"<a:solidFill><a:schemeClr val="bg1"/>"#), "{xml}");
    let gave = worn.unwrap().gave;
    assert!(gave.starts_with("line ") && !gave.contains("corner"), "{gave}");
    let (_, _, reply) = made(false, json!({"look": "figure", "preset": "line"}));
    assert!(
        reply["warnings"]
            .to_string()
            .contains("a line takes a look's line and shadow"),
        "{reply}"
    );
    let (xml, worn, reply) = made(false, json!({"look": "card", "preset": "ellipse"}));
    has(&xml, &[r#"prst="ellipse""#]);
    assert!(!worn.unwrap().gave.contains("corner"));
    assert!(
        reply["warnings"]
            .to_string()
            .contains("only a rectangle takes the corner"),
        "{reply}"
    );
}

#[test]
fn an_unknown_look_is_refused_with_those_there_are() {
    let s = session();
    let doc = opened(&s, &deck(false));
    let reply = add(&s, &doc, json!({"look": "cart"}));
    assert_eq!(reply["ok"], json!(false), "{reply}");
    assert!(reply.to_string().contains("banner"), "{reply}");
    let reply = add(&s, &doc, json!({"look": "strange"}));
    assert_eq!(reply["ok"], json!(false), "{reply}");
    let bare = opened(&s, DECK);
    let reply = add(&s, &bare, json!({"look": "card"}));
    assert!(reply.to_string().contains("this deck has no looks"), "{reply}");
    let reply = add(&s, &bare, json!({"look": "none"}));
    assert_eq!(reply["ok"], json!(true), "{reply}");
}

#[test]
fn measuring_measures_in_the_looks_text() {
    let s = session();
    let doc = opened(&s, &deck(false));
    let height = |look: Value| {
        let item = json!({"preset": "rect", "look": look, "text": "Word", "box": {"x": 0, "y": 0, "w": 300, "h": 0}});
        let reply = call(
            &s,
            "ppt_add_shape",
            json!({"doc": doc, "slide": "s:256", "measure": true, "items": [item]}),
        );
        reply["data"]["measured"][0]["box_height"]
            .as_f64()
            .unwrap_or_else(|| panic!("{reply}"))
    };
    assert!(height(json!("figure")) > height(json!("")) + 10.0);
}
