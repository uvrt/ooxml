//! Text across a drawn form, as a changing call and `check` tell it (made-up drawings; decision
//! form-edge-collisions-2026-12-28): the outline of a form without a fill (`line`), a filled
//! form's edge (`edge`), and what is meant and not told.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_add_svg::made;
use crate::slides_tiles::ok;
use serde_json::{json, Value};

const TEXT: &str = "Collect the forms";
const RING: &str = "<circle id='f' cx='480' cy='270' r='150' fill='none' stroke='#156082' stroke-width='20'/>";
const LINE: &str = "<line id='f' x1='100' y1='194' x2='600' y2='194' stroke='#c00' stroke-width='2'/>";
const CURVE: &str = "<path id='f' d='M100 300 Q300 90 500 300' fill='none' stroke='#c00' stroke-width='3'/>";
const FRAME: &str =
    "<rect id='f' x='200' y='194' width='300' height='100' fill='none' stroke='#c00' stroke-width='2'/>";

fn text(x: i32, y: i32, more: &str) -> String {
    format!("<text x='{x}' y='{y}' font-size='18' fill='#111827' {more}>{TEXT}</text>")
}

/// Each collision of the drawing: how, and its length in points.
fn told(inner: &str) -> Vec<(String, f64)> {
    let found = crate::slides_drawn_text::told(inner);
    let one = |c: &Value| {
        (
            c["detail"].as_str().unwrap().to_owned(),
            c["crossing"].as_f64().unwrap_or(0.0),
        )
    };
    found.iter().map(one).collect()
}

fn check(inner: &str, detail: &str, crossing: std::ops::Range<f64>) {
    let found = told(inner);
    assert_eq!(found.len(), 1, "{inner}: {found:?}");
    assert!(
        found[0].0 == detail && crossing.contains(&found[0].1),
        "{inner}: {found:?}"
    );
}

#[test]
fn text_across_the_outline_of_a_form_without_a_fill_is_told_as_a_line_is() {
    let at = |x, y| text(x, y, "");
    check(&(LINE.to_owned() + &at(200, 200)), "line", 130.0..140.0);
    let polyline = "<polyline points='100,300 250,190 400,300 550,150' fill='none' stroke='#c00' stroke-width='2'/>";
    check(&(polyline.to_owned() + &at(200, 200)), "line", 25.0..45.0);
    check(&(CURVE.to_owned() + &at(230, 200)), "line", 70.0..110.0);
    let cubic = "<path d='M100 300 C200 50 400 350 500 100' fill='none' stroke='#c00' stroke-width='3'/>";
    check(&(cubic.to_owned() + &at(230, 205)), "line", 90.0..130.0);
    check(&(RING.to_owned() + &at(560, 190)), "line", 25.0..50.0);
    check(&(FRAME.to_owned() + &at(260, 200)), "line", 130.0..140.0);
    // however light its colour
    let light = RING.replace("#156082", "#D9D9D9");
    check(&(light + &at(560, 190)), "line", 25.0..50.0);
}

#[test]
fn turned_and_grouped_forms_and_texts_are_told_where_they_are_drawn() {
    let ellipse = "<ellipse cx='400' cy='270' rx='200' ry='60' fill='none' stroke='#c00' stroke-width='3' \
                   transform='rotate(30 400 270)'/>";
    check(&(ellipse.to_owned() + &text(480, 340, "")), "line", 10.0..25.0);
    check(
        &(CURVE.to_owned() + &text(300, 200, "transform='rotate(-90 300 200)'")),
        "line",
        10.0..20.0,
    );
    let frame = "<rect x='300' y='250' width='200' height='60' fill='none' stroke='#c00' stroke-width='2'/>";
    let level = text(420, 256, "transform='rotate(-30 420 256)'");
    let group = format!("<g transform='rotate(30 400 270)'>{frame}{level}</g>");
    check(&group, "line", 10.0..20.0);
}

#[test]
fn text_half_on_a_filled_form_is_told_by_its_edge() {
    let segment =
        "<path d='M565 122.8 A170 170 0 0 1 627.2 355 L566.6 320 A100 100 0 0 0 530 183.4 Z' fill='#156082'/>";
    check(&(segment.to_owned() + &text(590, 250, "")), "edge", 8.0..16.0);
    let circle = "<circle cx='300' cy='270' r='60' fill='#156082'/>";
    check(&(circle.to_owned() + &text(280, 275, "")), "edge", 8.0..16.0);
    let chevron = "<path d='M200 200 L340 200 L380 250 L340 300 L200 300 L240 250 Z' fill='#156082'/>";
    check(&(chevron.to_owned() + &text(300, 255, "")), "edge", 8.0..20.0);
    // a rule drawn as a rectangle, through a text
    let rule = "<rect x='100' y='192' width='300' height='4' fill='#c00'/>";
    check(&(rule.to_owned() + &text(200, 200, "")), "edge", 200.0..300.0);
}

#[test]
fn what_is_meant_is_not_told() {
    let middle = |x, y| text(x, y, "text-anchor='middle'");
    let cases = [
        ("a centre label", RING.to_owned() + &middle(480, 275)),
        ("on a filled circle", "<circle cx='480' cy='270' r='150' fill='#fff' stroke='#156082'/>".to_owned() + &middle(480, 275)),
        ("beside a ring", RING.to_owned() + &text(650, 275, "")),
        (
            "in the hollow of a curve, inside its box",
            "<path d='M100 400 Q100 100 500 100' fill='none' stroke='#c00' stroke-width='3'/>".to_owned() + &text(300, 350, ""),
        ),
        ("near a card's frame", FRAME.to_owned() + &text(206, 214, "")),
        (
            "on a stroke as wide as a band",
            "<path d='M200 400 A200 200 0 0 1 600 400' fill='none' stroke='#156082' stroke-width='80'/>\
             <text x='400' y='206' font-size='18' fill='#fff' text-anchor='middle'>Plan</text>"
                .to_owned(),
        ),
        (
            "a number circle on a ring",
            format!("{RING}<circle cx='480' cy='120' r='22' fill='#fff' stroke='#156082' stroke-width='3'/>\
                     <text x='480' y='126' font-size='18' text-anchor='middle'>1</text>"),
        ),
        (
            "a badge with a fill on a card's border",
            "<rect x='200' y='194' width='300' height='100' fill='#ddd' stroke='#555'/><rect x='220' y='180' width='90' \
             height='28' rx='14' fill='#156082'/><text x='265' y='199' font-size='14' fill='#fff' \
             text-anchor='middle'>New</text>"
                .to_owned(),
        ),
        (
            "over two pale panels",
            "<rect x='100' y='150' width='180' height='100' fill='#EEF1F5'/><rect x='284' y='150' width='180' \
             height='100' fill='#EEF1F5'/>"
                .to_owned()
                + &text(200, 200, ""),
        ),
        ("a line too faint to see", RING.replace("#156082", "#FAFAFA") + &text(560, 190, "")),
    ];
    for (what, inner) in cases {
        assert_eq!(told(&inner), [], "{what}");
    }
    let steps = [(480, 100), (650, 200), (650, 350), (480, 450), (310, 350), (310, 200)];
    let names = steps.iter().enumerate().map(|(n, (x, y))| {
        let side = ["middle", "start", "start", "middle", "end", "end"][n];
        format!("<text x='{x}' y='{y}' font-size='18' text-anchor='{side}'>Step {n}</text>")
    });
    assert_eq!(
        told(&(RING.to_owned() + &names.collect::<String>())),
        [],
        "step names beside a ring"
    );
}

/// A form between a line and a text hides the line only where it is opaque and over the letters.
#[test]
fn a_line_is_hidden_by_an_opaque_form_between_it_and_the_text() {
    let on = |cover: &str| format!("{LINE}{cover}{}", text(200, 200, ""));
    let cover =
        |width: u32, more: &str| format!("<rect x='180' y='175' width='{width}' height='36' fill='#fff' {more}/>");
    assert_eq!(told(&on(&cover(200, ""))), []);
    check(&on(&cover(200, "fill-opacity='0.5'")), "line", 130.0..140.0);
    check(&on(&cover(90, "")), "line", 55.0..75.0);
    // in front of the text it hides the text, and not that the line runs through it
    let found = told(&format!("{LINE}{}{}", text(200, 200, ""), cover(200, "")));
    let how: Vec<&str> = found.iter().map(|(how, _)| how.as_str()).collect();
    assert_eq!(how, ["line", "text"]);
}

/// Up to three texts one form runs through are an entry each; more are one, by `check` too.
#[test]
fn one_form_through_many_texts_is_one_entry() {
    let down = "<path id='f' d='M150 100 C160 200 140 400 150 520' fill='none' stroke='#c00' stroke-width='3'/>";
    let straight = "<line id='f' x1='150' y1='100' x2='150' y2='520' stroke='#c00' stroke-width='3'/>";
    for form in [down, straight] {
        let drawn = |count: i32| {
            made(&(form.to_owned() + &(0..count).map(|n| text(110, 130 + 25 * n, "")).collect::<String>()))
        };
        let (_, few) = drawn(3);
        let few = few["checks"]["collisions"].as_array().unwrap().clone();
        assert!(few.len() == 3 && few.iter().all(|c| c["other"].is_string()), "{few:?}");
        let (s, many) = drawn(14);
        let told = &many["checks"]["collisions"];
        assert_eq!(told.as_array().unwrap().len(), 1, "{told}");
        assert_eq!(
            (&told[0]["detail"], &told[0]["shape"]),
            (&json!("line"), &many["created"][0])
        );
        assert_eq!(told[0]["others"].as_array().unwrap().len(), 12);
        assert_eq!(
            (&told[0]["others"][0], &told[0]["more"]),
            (&many["created"][1], &json!(2))
        );
        assert!(
            told[0]["crossing"].as_f64().unwrap() > 10.0 && told[0].get("other").is_none(),
            "{told}"
        );
        let read = ok(&s, "check", json!({"doc": "d1", "include": ["collisions"]}));
        assert!(
            read["data"]["collisions"].as_array().unwrap().contains(&told[0]),
            "{read:#}"
        );
    }
}
