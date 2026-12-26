//! `ppt_add_svg`'s text through a host (made-up drawings): text that wraps at the width it is
//! given and says its height, the theme's font by its name, alternative text.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_add_svg::{add, lines, made, named, row, slide, slides, svg};
use crate::slides_host::session;
use crate::slides_tiles::{ok, DECK};
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use ooxml_session::DocId;
use serde_json::{json, Value};
use std::sync::Arc;

const LONG: &str = "Rain that falls on the upper meadow reaches the mill pond two days later, and the river below \
                    it a week after that.";

/// `deck` with what each of `changes` says of a part replaced.
fn changed(deck: &[u8], changes: &[(&str, &str, &str)]) -> Vec<u8> {
    let mut deck = Package::open(Arc::from(deck), &Limits::default()).unwrap();
    for (part, from, to) in changes {
        let name = deck.part_names().into_iter().find(|n| n.ends_with(part)).unwrap();
        let text = String::from_utf8(deck.read(&name).unwrap().unwrap().to_vec()).unwrap();
        let changed = text.replace(from, to);
        assert_ne!(text, changed, "{part}");
        deck = deck.with_bytes(&name, Arc::from(changed.as_bytes()));
    }
    deck.save().unwrap()
}

/// The value of the attribute `name` first in `xml`.
fn number(xml: &str, name: &str) -> f64 {
    let from = xml.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
    xml[from..].split('"').next().unwrap().parse().unwrap()
}

/// The box the reply gives the wrapped text `id`.
fn boxed(reply: &Value, id: &str) -> Vec<f64> {
    let said = row(reply, &format!("${id}"))[3].as_array().unwrap();
    said.iter().map(|n| n.as_f64().unwrap()).collect()
}

/// Nothing `check` lays out runs out of its box.
fn fits(s: &HostSession) {
    let checked = ok(s, "check", json!({"doc": "d1", "slides": [4]}));
    assert_eq!(checked["data"]["overflows"], json!([]), "{checked:#}");
}

/// Text with a width wraps in a box of it, and the reply says how tall it is: the height of its
/// box, which its text just fills.
#[test]
fn text_wraps_at_its_width_and_says_its_height() {
    let text = |more: &str| format!("<text id='body' x='60' y='80' font-size='14' {more}>{LONG}</text>");
    let (s, reply) = made(&text("style='inline-size:300px'"));
    let xml = slide(&s);
    let own = named(&xml, "body");
    assert!(own.contains("wrap=\"square\""), "{own}");
    assert_eq!((number(own, "x"), number(own, "cx")), (762_000.0, 3_810_000.0));
    let said = boxed(&reply, "body");
    assert!(lines(&reply, "$body") > 1, "{reply:#}");
    assert_eq!((said[0], said[2]), (60.0, 300.0));
    assert!((said[3] - number(own, "cy") / 12_700.0).abs() <= 0.05, "{reply:#}");
    fits(&s);
    // one without a width runs on, and says nothing of lines
    let (_, reply) = made(&text(""));
    assert_eq!(row(&reply, "$body")[4], "14", "{reply:#}");
}

/// The first baseline is where the SVG has it, and the box stands on `x` by its anchor.
#[test]
fn a_wrapped_text_stands_where_the_svg_has_it() {
    let at = |inner: &str| boxed(&made(inner).1, "t");
    let text = |more: &str| format!("<text id='t' x='400' y='200' font-size='16' {more}>{LONG}</text>");
    let start = at(&text("inline-size='240'"));
    let middle = at(&text("inline-size='15em' text-anchor='middle'"));
    let end = at(&text("style='inline-size:240px;text-anchor:end'"));
    assert_eq!((start[0], middle[0], end[0]), (400.0, 280.0, 160.0));
    assert!(
        start[1] < 190.0 && start[1] > 180.0 && start[1] == end[1],
        "{start:?} {end:?}"
    );
    // in a group twice as large: twice as wide, in letters twice as large
    let large = "<g transform='translate(100 50) scale(2)'><text id='t' x='10' y='20' font-size='8' \
                 style='inline-size:120px'>Made up words that go on and on past the end of the line</text></g>";
    let large = at(large);
    assert_eq!((large[0], large[2]), (120.0, 240.0));
}

/// Lines set by hand break where the SVG breaks them and wrap between, `line-height` apart.
#[test]
fn lines_set_by_hand_wrap_too() {
    let text = |height: &str| {
        format!(
            "<text id='t' x='60' y='80' font-size='14' style='inline-size:300px;{height}'>{LONG}<tspan x='60' \
             dy='1.5em' font-weight='bold'>{LONG}</tspan></text>"
        )
    };
    let (s, reply) = made(&text(""));
    let own = slide(&s);
    assert_eq!(named(&own, "t").matches("<a:br>").count(), 1, "{own}");
    assert_eq!(reply["created"].as_array().unwrap().len(), 1);
    fits(&s);
    let one = |height: &str| {
        let inner =
            format!("<text id='t' x='60' y='80' font-size='20' style='inline-size:300px;{height}'>{LONG}</text>");
        let (_, reply) = made(&inner);
        (boxed(&reply, "t")[3], lines(&reply, "$t") as f64)
    };
    let ((single, n), (double, m)) = (one("line-height:1.2"), one("line-height:2.4"));
    assert_eq!(n, m);
    // twelve tenths of 20 points a line more, but for the first
    assert!((double - single - 24.0 * n).abs() < 3.0, "{single} {double} {n}");
}

/// A wrapped text centred over a shape is the shape's, at the same width, and the reply says so;
/// one the shape has no room for stays, and that is said.
#[test]
fn a_wrapped_text_goes_into_its_shape() {
    let text = |y: f64| {
        format!(
            "<text id='t' x='300' y='{y}' font-size='16' text-anchor='middle' style='inline-size:240px'>{LONG}</text>"
        )
    };
    // (where its first baseline stands for its middle to be at 200)
    let (_, alone) = made(&text(200.0));
    let own = boxed(&alone, "t");
    let y = (400.0 - own[1] - own[3] / 2.0).round();
    let over = |height: u32| {
        let top = 200 - height / 2;
        let card = format!("<rect id='card' x='100' y='{top}' width='400' height='{height}' fill='#eee'/>");
        made(&(card + &text(y)))
    };
    let (_, small) = over(40);
    let own = lines(&alone, "$t");
    assert_eq!(row(&small, "$t")[4], format!("16, {own} lines, does not fit"));
    // and by how much it runs out below
    let past = &small["data"]["edges"][0];
    assert_eq!(
        (&past["side"], &past["of"]),
        (&json!("bottom"), &row(&small, "$card")[1])
    );
    assert!(past["past"].as_f64().unwrap() > 1.0, "{small:#}");
    assert_eq!(small["created"].as_array().unwrap().len(), 2);
    let (s, reply) = over(200);
    assert_eq!(row(&alone, "$t")[4], format!("16, {own} lines"));
    assert_eq!(reply["created"].as_array().unwrap().len(), 1, "{reply:#}");
    // (the shape's row, with the text's look)
    let said = row(&reply, "$card");
    assert_eq!(
        (&said[2], &said[4]),
        (&json!("rect"), &row(&alone, "$t")[4]),
        "{reply:#}"
    );
    assert_eq!(said[3], json!([100, 100, 400, 200]));
    assert!(reply["data"].get("edges").is_none(), "{reply:#}");
    fits(&s);
}

/// The theme's body font asked for by its name is that font, though the deck's text boxes are
/// in another by default, and follows the theme when it gets another; text that names none is in
/// the default, and one the deck has not keeps its name.
#[test]
fn the_themes_font_by_its_name_is_the_themes_font() {
    let deck = changed(
        DECK,
        &[
            ("theme/theme1.xml", "typeface=\"Aptos\"", "typeface=\"Open Sans\""),
            (
                "ppt/presentation.xml",
                "typeface=\"+mn-lt\"",
                "typeface=\"Open Sans Light\"",
            ),
        ],
    );
    let s = session(&deck);
    ok(&s, "ppt_add_slide", json!({"doc": "d1", "layout": "Blank", "ref": "s"}));
    let inner = "<text id='said' x='20' y='40' font-family='Open Sans'>Words</text><text id='plain' x='20' \
                 y='90' font-family='sans-serif'>Words</text><text id='far' x='20' y='140' font-family='Nosuchface, \
                 sans-serif'>Words</text>";
    let reply = add(&s, &svg(inner), json!({}));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    let xml = slide(&s);
    assert!(named(&xml, "said").contains("<a:latin typeface=\"+mn-lt\"/>"), "{xml}");
    assert!(!named(&xml, "plain").contains("<a:latin"), "{xml}");
    assert!(
        named(&xml, "far").contains("<a:latin typeface=\"Nosuchface\"/>"),
        "{xml}"
    );
    assert!(reply["data"]["fonts"]["Nosuchface"].is_string(), "{reply:#}");
    assert!(reply["data"]["fonts"].get("Open Sans").is_none(), "{reply:#}");

    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap().data;
    let other = changed(
        &saved,
        &[("theme/theme1.xml", "typeface=\"Open Sans\"", "typeface=\"Georgia\"")],
    );
    let drawn = slides(&session(&other)).pop().unwrap();
    let of = |name: &str| {
        let own = &drawn[drawn.find(&format!("aria-label=\"{name}\"")).unwrap()..];
        own[..own.find("</text>").unwrap()].to_owned()
    };
    assert!(
        of("said").contains("Georgia") && !of("plain").contains("Georgia"),
        "{drawn}"
    );
}

/// A title or a description is the alternative text of what it is in; both given are both kept.
#[test]
fn a_title_is_alternative_text() {
    let inner = "<rect id='back' width='200' height='90' fill='#eee'/><g><title>Three drops</title><circle id='one' \
                 cx='50' cy='50' r='9'/><circle cx='90' cy='50' r='9'/></g><rect id='both' width='20' height='20' \
                 y='200'><title>Mill</title><desc>A mill by a pond</desc></rect>";
    let (s, reply) = made(inner);
    let xml = slide(&s);
    let head = |from: usize| &xml[from..from + xml[from..].find('>').unwrap()];
    let group = xml.find("<p:grpSp>").unwrap();
    assert!(head(xml[group..].find("<p:cNvPr").unwrap() + group).contains("descr=\"Three drops\""));
    let both = head(xml.find("name=\"both\"").unwrap());
    assert!(
        both.contains("descr=\"A mill by a pond\"") && both.contains("title=\"Mill\""),
        "{both}"
    );
    // a group made for its title stands where it stood, and its members go by their ids
    let order: Vec<usize> = ["back", "one", "both"]
        .iter()
        .map(|n| xml.find(&format!("name=\"{n}\"")).unwrap())
        .collect();
    assert!(order[0] < group && group < order[1] && order[1] < order[2]);
    assert_eq!(reply["created"].as_array().unwrap().len(), 5);
    ok(
        &s,
        "ppt_set_shape",
        json!({"doc": "d1", "items": [{"targets": ["$one"], "fill": "accent2"}]}),
    );
    assert!(named(&slide(&s), "one").contains("accent2"));
}

/// What is left out is said once, with the elements that take most of the slide and how many more.
#[test]
fn a_note_names_the_largest_and_counts_the_rest() {
    let rect = |n: u32| {
        let (y, side) = (n * 50, 10 + n * 5);
        format!("<rect id='r{n}' y='{y}' width='{side}' height='{side}' style='box-shadow:0 1px red'/>")
    };
    let (_, reply) = made(&(0..8).map(rect).collect::<String>());
    assert_eq!(
        reply["data"]["approximated"]["box-shadow is left out"],
        json!("r7, r6, r5, r4, r3 and 3 more"),
        "{reply:#}"
    );
}
