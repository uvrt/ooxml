//! A deck's named looks in a drawing (production round 89, request 2, part 3a):
//! `ppt_add_svg` takes `look` on an element or a group; what the SVG states goes over it, text is measured in it, and a changed look changes what was made.

use crate::common::{call, session};
use ooxml_opc::{Limits, Package};
use ooxml_session::{DocId, DocKind, Session};
use ooxml_slides::looks::Worn;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::ShapeIndex;
use serde_json::{json, Value};
use std::sync::Arc;

/// Three slides, two masters, each with a theme of its own.
const DECK: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/shapes/set_shape/background-two-masters.pptx");
const SLIDE: &str = "ppt/slides/slide1.xml";
const CARD: &str = "fill accent2; line #DDE5DF 0.75; corner 6; shadow #000000 alpha=16% blur 10 distance 3 angle 90; \
                    text accent3 20";

struct Open {
    s: Session,
    doc: String,
}

impl Open {
    fn new() -> Open {
        let s = session();
        let doc = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap().to_string();
        let open = Open { s, doc };
        open.look("card", CARD);
        open.look("banner", "fill accent1 > accent4; text bg1 28 bold");
        open.look("figure", "text accent5 32 bold");
        open.look("rule", "line accent6 2 dash");
        open
    }

    fn reply(&self, tool: &str, mut arguments: Value) -> Value {
        arguments["doc"] = json!(self.doc);
        call(&self.s, tool, arguments)
    }

    #[track_caller]
    fn call(&self, tool: &str, arguments: Value) -> Value {
        let reply = self.reply(tool, arguments);
        assert_eq!(reply["ok"], json!(true), "{reply}");
        reply
    }

    #[track_caller]
    fn look(&self, name: &str, look: &str) -> Value {
        self.call("ppt_set_theme", json!({"looks": [{"name": name, "look": look}]}))
    }

    fn svg(inner: &str) -> Value {
        json!({"slide": "s:256", "svg": format!("<svg viewBox='0 0 960 540'>{inner}</svg>")})
    }

    /// `inner` drawn on the first slide: the reply, and the addresses made, in order.
    #[track_caller]
    fn draw(&self, inner: &str) -> (Value, Vec<String>) {
        let reply = self.call("ppt_add_svg", Open::svg(inner));
        let made = reply["created"].as_array().unwrap().iter();
        let made = made.map(|id| id.as_str().unwrap().to_owned()).collect();
        (reply, made)
    }

    fn saved(&self) -> Vec<u8> {
        self.s.save(&DocId::parse(&self.doc).unwrap()).unwrap()
    }

    /// The shape `address` as saved, and its record.
    fn shape(&self, address: &str) -> (String, Option<Worn>) {
        let package = Package::open(Arc::from(self.saved()), &Limits::default()).unwrap();
        let tree = package.tree(SLIDE).unwrap().unwrap();
        let index = ShapeIndex::of_part(tree.root());
        let found = index.find(address.split_once('.').unwrap().1).unwrap();
        let shape = shape_at(tree.root(), &found.path).unwrap();
        (String::from_utf8(shape.write()).unwrap(), Worn::of(shape))
    }

    fn xml(&self, address: &str) -> String {
        self.shape(address).0
    }

    /// The height of the shape `address`, points.
    fn height(&self, address: &str) -> f64 {
        let xml = self.xml(address);
        let (_, after) = xml.split_once("<a:ext cx=").unwrap();
        let (_, after) = after.split_once("cy=\"").unwrap();
        after.split_once('"').unwrap().0.parse::<f64>().unwrap() / 12_700.0
    }
}

#[track_caller]
fn has(xml: &str, parts: &[&str]) {
    for part in parts {
        assert!(xml.contains(part), "{part} is not in {xml}");
    }
}

#[track_caller]
fn lacks(xml: &str, parts: &[&str]) {
    for part in parts {
        assert!(!xml.contains(part), "{part} is in {xml}");
    }
}

/// The runs of `xml`, without what comes before its text.
fn runs(xml: &str) -> &str {
    xml.split_once("<a:p>").map_or("", |(_, runs)| runs)
}

fn colour(name: &str) -> String {
    format!(r#"<a:schemeClr val="{name}"/>"#)
}

/// A card as a group: a title of the look's, a text with a size of its own.
fn card(style: &str) -> String {
    format!(
        "<g look='card' style='display:flex; flex-direction:column; gap:6px; padding:14px; width:260px{style}'>\
         <text>A made-up title</text><text font-size='12'>One line under it</text></g>"
    )
}

#[test]
fn a_group_is_a_card_in_its_look_and_all_of_it_follows() {
    let d = Open::new();
    let (reply, made) = d.draw(&card(""));
    assert_eq!(made.len(), 3, "{reply}");
    assert!(reply["warnings"].as_array().is_none_or(Vec::is_empty), "{reply}");
    let (panel, worn) = d.shape(&made[0]);
    has(&panel, &[&colour("accent2"), "DDE5DF", "roundRect", "outerShdw"]);
    let worn = worn.unwrap();
    assert_eq!(
        (worn.of.as_str(), worn.own.as_str(), worn.gave.as_str()),
        ("svg", "", CARD)
    );
    let (title, worn) = d.shape(&made[1]);
    let worn = worn.unwrap();
    assert_eq!((worn.of.as_str(), worn.own.as_str()), ("text", ""));
    assert_eq!(worn.gave, "text accent3 20");
    has(&title, &[r#"sz="2000""#, "<a:noFill/>"]);
    lacks(runs(&title), &["sz=", "solidFill"]);
    // (what a text says itself is on its run)
    let text = d.xml(&made[2]);
    has(runs(&text), &[r#"sz="1200""#]);
    lacks(runs(&text), &["solidFill"]);
    // as tall as the title at 20 and the text at 12, not at SVG's 16
    let plain = Open::new();
    let (_, same) = plain.draw(
        "<g style='display:flex; flex-direction:column; gap:6px; padding:14px; width:260px; background:#123456; \
         border:0.75px solid red'><text font-size='20'>A made-up title</text><text font-size='12'>One line under \
         it</text></g>",
    );
    assert!((d.height(&made[0]) - plain.height(&same[0])).abs() < 0.1);
    let before = d.saved();
    let reply = d.look("card", "fill accent6; corner 12; text accent4 24 bold; shadow none");
    let said = reply["warnings"].to_string();
    assert!(!said.contains("their own") && !said.contains("keep"), "{said}");
    let panel = d.xml(&made[0]);
    has(&panel, &[&colour("accent6")]);
    lacks(&panel, &["outerShdw"]);
    has(&d.xml(&made[1]), &[r#"sz="2400""#, r#"b="1""#, &colour("accent4")]);
    let text = d.xml(&made[2]);
    has(&text, &[&colour("accent4")]);
    has(runs(&text), &[r#"sz="1200""#]);
    d.call("undo", json!({}));
    assert_eq!(d.saved(), before);
}

#[test]
fn a_box_of_its_own_colour_keeps_it_and_its_texts_colour() {
    let d = Open::new();
    let (_, made) = d.draw(&card("; background:var(--accent5)"));
    let (panel, worn) = d.shape(&made[0]);
    has(&panel, &[&colour("accent5")]);
    assert_eq!(worn.unwrap().own, "fill");
    has(&d.xml(&made[1]), &[&colour("accent3")]);
    d.look("card", "fill accent6; text accent4 24");
    has(&d.xml(&made[0]), &[&colour("accent5")]);
    let title = d.xml(&made[1]);
    has(&title, &[&colour("accent3"), r#"sz="2400""#]);
}

#[test]
fn single_elements_have_their_looks_and_follow() {
    let d = Open::new();
    let (reply, made) = d.draw(
        "<rect look='card' x='40' y='40' width='200' height='80'/>\
         <circle look='card' cx='400' cy='80' r='40' fill='var(--accent1)'/>\
         <line look='rule' x1='40' y1='200' x2='400' y2='200'/>\
         <text look='figure' x='40' y='300'>42</text>\
         <rect look='none' x='600' y='40' width='20' height='20' fill='red'/>\
         <rect look='' x='640' y='40' width='20' height='20' fill='red'/>",
    );
    has(&d.xml(&made[0]), &[&colour("accent2"), "roundRect", r#"w="9525""#]);
    let (circle, worn) = d.shape(&made[1]);
    has(&circle, &[&colour("accent1"), "DDE5DF", "outerShdw"]);
    assert_eq!(worn.unwrap().own, "fill");
    let said = reply["warnings"].to_string();
    assert!(said.contains("only a rectangle takes the corner"), "{said}");
    let line = d.xml(&made[2]);
    has(&line, &[&colour("accent6"), r#"w="25400""#, r#"prstDash val="dash""#]);
    let figure = d.xml(&made[3]);
    has(&figure, &[r#"sz="3200""#, r#"b="1""#, &colour("accent5")]);
    lacks(runs(&figure), &["sz=", "b=", "solidFill"]);
    assert_eq!((d.shape(&made[4]).1, d.shape(&made[5]).1), (None, None));
    d.look("card", "line accent4 3");
    d.look("rule", "line accent1 dot");
    d.look("figure", "text 40 not bold");
    for card in &made[..2] {
        has(&d.xml(card), &[&colour("accent4"), r#"w="38100""#]);
    }
    has(&d.xml(&made[2]), &[&colour("accent1"), r#"prstDash val="dot""#]);
    has(&d.xml(&made[3]), &[r#"sz="4000""#, r#"b="0""#]);
    // a piece the look says for the first time
    d.look("rule", "shadow #000000 blur 4 distance 2 angle 90");
    has(&d.xml(&made[2]), &["outerShdw"]);
    let (_, bare) = d.draw("<rect look='figure' x='40' y='400' width='90' height='40'/>");
    d.look("figure", "fill accent2; line accent3 2");
    has(&d.xml(&bare[0]), &[&colour("accent2"), &colour("accent3")]);
}

#[test]
fn a_text_on_a_shape_has_that_shapes_look_where_it_says_nothing() {
    let d = Open::new();
    let banner = "<rect look='banner' x='0' y='0' width='960' height='90'/>";
    // in the middle of it: it goes into the shape, whose look it has
    let (_, made) = d.draw(&format!(
        "{banner}<text x='480' y='45' text-anchor='middle' dominant-baseline='central'>A page</text>"
    ));
    assert_eq!(made.len(), 1);
    let xml = d.xml(&made[0]);
    has(&xml, &["gradFill", r#"sz="2800""#, &colour("bg1"), "A page"]);
    lacks(runs(&xml), &["sz=", "solidFill"]);
    d.look("banner", "text accent3 30");
    has(&d.xml(&made[0]), &[r#"sz="3000""#, &colour("accent3")]);
    d.call("undo", json!({}));
    // beside its middle: a text box of its own, which follows too
    let (_, made) = d.draw(&format!("{banner}<text x='40' y='50'>A page</text>"));
    let (title, worn) = d.shape(&made[1]);
    has(&title, &[r#"sz="2800""#, &colour("bg1")]);
    assert_eq!(worn.unwrap().of, "text");
    d.look("banner", "text accent3 30");
    has(&d.xml(&made[1]), &[r#"sz="3000""#, &colour("accent3")]);
    // on a white card on it, or half over its edge: nothing of the banner's
    let white = "<rect x='20' y='10' width='300' height='70' fill='#FFFFFF'/>";
    let (_, made) = d.draw(&format!(
        "{banner}{white}<text x='40' y='50'>A page</text><text x='500' y='98'>Half over</text>"
    ));
    for text in &made[2..] {
        let (xml, worn) = d.shape(text);
        assert_eq!(worn, None, "{xml}");
        has(&xml, &[r#"sz="1600""#]);
    }
    // what it says itself stays
    let (_, made) = d.draw(&format!(
        "{banner}<text x='40' y='50' font-size='14' fill='var(--accent2)'>A page</text>"
    ));
    has(runs(&d.xml(&made[1])), &[r#"sz="1400""#, &colour("accent2")]);
}

#[test]
fn a_plain_group_has_it_on_its_rearmost_shape_and_its_texts() {
    let d = Open::new();
    let (_, made) = d.draw(
        "<g look='card'><rect x='40' y='40' width='300' height='120'/><text x='60' y='80'>A title</text>\
         <text x='60' y='120' font-size='12'>A text</text></g>",
    );
    has(&d.xml(&made[0]), &[&colour("accent2"), "roundRect"]);
    has(&d.xml(&made[1]), &[r#"sz="2000""#, &colour("accent3")]);
    d.look("card", "fill accent6; text accent4");
    has(&d.xml(&made[0]), &[&colour("accent6")]);
    has(&d.xml(&made[2]), &[&colour("accent4")]);
}

#[test]
fn a_size_of_a_class_or_a_parent_goes_before_the_look() {
    let d = Open::new();
    let (_, made) = d.draw(
        "<style>.small{font-size:11px}</style><g look='card' style='display:flex; flex-direction:column; \
         width:260px'><text class='small'>By a class</text><g style='font-size:13px; \
         flex-direction:column'><text>By a parent</text></g></g>",
    );
    has(runs(&d.xml(&made[1])), &[r#"sz="1100""#]);
    has(runs(&d.xml(&made[2])), &[r#"sz="1300""#]);
}

#[test]
fn a_look_there_is_none_of_is_refused_by_the_element_and_nothing_made() {
    let d = Open::new();
    let before = d.saved();
    let rect = "x='40' y='40' width='90' height='40'";
    for (inner, element) in [
        (format!("<rect {rect}/><rect {rect} look='crad'/>"), "rect 2"),
        (
            format!("<g id='kpi' look='crad' style='display:flex'><text>a</text></g><rect {rect}/>"),
            "kpi",
        ),
    ] {
        let reply = d.reply("ppt_add_svg", Open::svg(&inner));
        assert_eq!(reply["ok"], json!(false), "{reply}");
        let message = reply["error"]["message"].as_str().unwrap();
        assert_eq!(message, format!("{element}: no look 'crad' in this deck"));
        let names = reply["error"]["valid_options"].as_array().unwrap();
        assert!(
            names.contains(&json!("card")) && names.contains(&json!("banner")),
            "{reply}"
        );
    }
    assert_eq!(d.saved(), before);
}

/// How the text of the shape stands in it: its side, its anchor and its insets in points, left, top, right, bottom.
fn stands(xml: &str) -> (String, String, [f64; 4]) {
    let value = |name: &str| {
        let after = xml
            .split_once(&format!(" {name}=\""))
            .unwrap_or_else(|| panic!("{name}: {xml}"));
        after.1.split_once('"').unwrap().0.to_owned()
    };
    let inset = |name: &str| (value(name).parse::<f64>().unwrap() / 1270.0).round() / 10.0;
    let insets = ["lIns", "tIns", "rIns", "bIns"].map(inset);
    (value("algn"), value("anchor"), insets)
}

#[test]
fn the_one_text_of_a_card_stands_in_it_where_it_was_drawn() {
    let open = Open::new();
    open.look("quiet", "fill accent2; text tx1 14");
    let long =
        "Vans that come back after six are washed by the night team and stand in the north yard until morning; the \
                keys stay with the porter, who writes down who took which van";
    for look in ["look='quiet'", ""] {
        let card = |style: &str, text: &str, words: &str| {
            let background = if look.is_empty() { "background:#DDDDDD;" } else { "" };
            format!(
                "<g transform='translate(40 100)' {look} style='display:flex; padding:8px; width:600px; {background}{style}'>\
                 <text font-size='14' {text}>{words}</text></g>"
            )
        };
        for (style, text, side, anchor) in [
            ("", "", "l", "ctr"),
            ("", "text-anchor='start'", "l", "ctr"),
            ("justify-content:flex-start", "", "l", "ctr"),
            ("text-align:left", "", "l", "ctr"),
            ("", "style='flex:1'", "l", "ctr"),
            ("flex-direction:column", "", "l", "ctr"),
            ("height:90px", "", "l", "t"),
            ("height:90px; align-items:flex-end", "", "l", "b"),
            (
                "height:90px; align-items:center; justify-content:center",
                "",
                "ctr",
                "ctr",
            ),
            ("justify-content:flex-end", "", "r", "ctr"),
            ("text-align:center", "", "ctr", "ctr"),
            ("", "text-anchor='end'", "r", "ctr"),
            ("flex-direction:column; text-align:right", "", "r", "ctr"),
            ("flex-direction:column; align-items:center", "", "ctr", "ctr"),
        ] {
            for words in ["Yard open", long] {
                let (reply, made) = open.draw(&card(style, text, words));
                assert_eq!(made.len(), 1, "{style} {text} {words}: {reply}");
                assert!(reply["data"].get("text_apart").is_none(), "{reply}");
                let (is, stood, insets) = stands(&open.xml(&made[0]));
                // (a text as wide as its card has no side but its own)
                let own = words == long && text.is_empty() && !style.contains("text-align");
                let side = if own { "l" } else { side };
                assert_eq!((is.as_str(), stood.as_str()), (side, anchor), "{style} {text} {words}");
                match side {
                    "l" => assert_eq!(insets[0], 8.0, "{style} {text}"),
                    "r" => assert_eq!(insets[2], 8.0, "{style} {text}"),
                    _ => {}
                }
            }
        }
    }
}

#[test]
fn a_looks_corner_does_not_move_the_text_of_its_card() {
    let open = Open::new();
    open.look("round", "fill accent2; corner 8; text tx1 14");
    let card = "<g transform='translate(60 100)' look='round' style='display:flex; padding:10px; width:600px'>\
                <text font-size='14'>Two quays</text></g>";
    let (reply, made) = open.draw(card);
    assert_eq!(made.len(), 1, "{reply}");
    let (side, _, insets) = stands(&open.xml(&made[0]));
    // (the text area of a rounded rectangle begins 0.29 of its corner in)
    assert_eq!((side.as_str(), insets[0]), ("l", 7.7));
}

#[test]
fn a_close_card_keeps_its_text_on_one_line_and_a_wrapped_text_its_side() {
    let open = Open::new();
    let close =
        "<g style='display:flex; padding:0 0 0 20px; background:#DDDDDD'><text font-size='14'>Yard open</text></g>";
    let (reply, made) = open.draw(close);
    assert_eq!(made.len(), 1, "{reply}");
    // nearer the right, where no one put it; at the right once its group does
    let far = |more: &str| {
        format!("<g style='display:flex; width:300px; padding:8px 8px 8px 200px; background:#DDDDDD; {more}'><text font-size='14'>Yard</text></g>")
    };
    let (_, made) = open.draw(&far(""));
    let (side, _, insets) = stands(&open.xml(&made[0]));
    assert_eq!((side.as_str(), insets[0]), ("l", 200.0));
    let (_, made) = open.draw(&far("justify-content:flex-end"));
    let (side, _, insets) = stands(&open.xml(&made[0]));
    assert_eq!((side.as_str(), insets[2]), ("r", 8.0));
    // over a rect with a width of its own
    let over = |more: &str, x: u32| {
        format!(
            "<rect x='40' y='100' width='200' height='56' fill='#DDDDDD'/><text x='{x}' y='124' {more} font-size='14' \
             inline-size='180'>Yard open until the last van is back</text>"
        )
    };
    for (more, x, side) in [
        ("", 50, "l"),
        ("text-anchor='middle'", 140, "ctr"),
        ("text-anchor='end'", 230, "r"),
    ] {
        let (reply, made) = open.draw(&over(more, x));
        assert_eq!(made.len(), 1, "{reply}");
        assert_eq!(stands(&open.xml(&made[0])).0, side);
    }
    // by hand at the left of a rect: apart, and told
    let (reply, made) =
        open.draw("<rect x='40' y='100' width='200' height='40' fill='#DDDDDD'/><text x='48' y='124'>Yard</text>");
    assert_eq!(made.len(), 2);
    assert!(reply["data"].get("text_apart").is_some(), "{reply}");
}
