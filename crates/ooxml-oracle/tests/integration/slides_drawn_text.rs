//! Collisions judged where the text is drawn (made-up drawings; decision
//! text-drawn-collisions-2026-12-28): turned texts, chevrons and circles whose boxes overlap, a line
//! past a turned text, and a text that runs past the panel it stands on.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_add_svg::made;
use crate::slides_svg_groups::drawing;
use crate::slides_tiles::ok;
use serde_json::{json, Value};

const LINE: &str = "Second line of words here";

fn text(x: i32, y: i32, words: &str) -> String {
    format!("<text x='{x}' y='{y}' font-size='14' fill='#111827'>{words}</text>")
}

fn turned(degrees: i32, inner: &str) -> String {
    format!("<g transform='rotate({degrees} 480 270)'>{inner}</g>")
}

fn card(fill: &str) -> String {
    format!("<rect id='card' x='100' y='100' width='200' height='80' fill='{fill}'/>")
}

/// The collisions of the drawing's reply, the same in a `check` of the deck.
fn told(inner: &str) -> Vec<Value> {
    let (s, reply) = made(inner);
    let found = reply["checks"]["collisions"].as_array().unwrap().clone();
    let read = ok(&s, "check", json!({"doc": "d1", "include": ["collisions"]}));
    for one in &found {
        assert!(
            read["data"]["collisions"].as_array().unwrap().contains(one),
            "{inner}: {read:#}"
        );
    }
    found
}

/// The one collision, how and how much in `field`.
fn one(inner: &str, detail: &str, field: &str, amount: std::ops::Range<f64>) {
    let found = told(inner);
    assert_eq!(found.len(), 1, "{inner}: {found:?}");
    let much = found[0][field].as_f64().unwrap_or(-1.0);
    assert!(
        found[0]["detail"] == detail && amount.contains(&much),
        "{inner}: {found:?}"
    );
}

#[test]
fn turned_texts_collide_where_their_letters_do() {
    let two = |x, y| text(400, 250, "First line of words here") + &text(x, y, LINE);
    for degrees in [12, -60, 45, 90, 180] {
        assert_eq!(told(&turned(degrees, &two(400, 272))), [] as [Value; 0], "{degrees}");
        one(&turned(degrees, &two(420, 256)), "text", "area", 300.0..2000.0);
    }
    // one turned over an upright one
    let across = text(400, 270, LINE) + &turned(30, &text(420, 270, LINE));
    one(&across, "text", "area", 50.0..1500.0);
}

#[test]
fn chevrons_in_a_row_and_circles_collide_where_a_text_is_covered() {
    let row = |step: i32| {
        let (s, _) = made(&text(10, 20, "."));
        let items: Vec<Value> = ["Plan", "Build", "Run"]
            .iter()
            .zip(0..)
            .map(|(words, n)| {
                json!({"preset": "chevron", "box": {"x": 100 + step * n, "y": 200, "w": 200, "h": 80},
                       "text": words, "fill": "#156082"})
            })
            .collect();
        let read = ok(&s, "check", json!({"doc": "d1", "include": []}));
        let slides = read["data"]["slides"].as_array().unwrap();
        let on = slides.last().unwrap().clone();
        let reply = ok(&s, "ppt_add_shape", json!({"doc": "d1", "slide": on, "items": items}));
        reply["checks"]["collisions"].as_array().unwrap().clone()
    };
    assert_eq!(row(170), [] as [Value; 0]);
    let covered = row(60);
    assert!(covered.iter().any(|c| c["detail"] == "text"), "{covered:?}");
    // upright, so the boxes' area as before
    assert!(
        covered.iter().any(|c| c["area"].as_f64().is_some_and(|a| a > 11_000.0)),
        "{covered:?}"
    );
    let circle = |x: i32, words: &str| {
        format!(
            "<circle cx='{x}' cy='240' r='60' fill='#156082' fill-opacity='0.5'/>\
             <text x='{x}' y='245' font-size='14' text-anchor='middle'>{words}</text>"
        )
    };
    assert_eq!(told(&(circle(200, "Cost") + &circle(300, "Time"))), [] as [Value; 0]);
}

#[test]
fn a_line_past_a_turned_text_is_not_through_it() {
    let words = turned(30, &text(400, 272, "Second line of words here, long"));
    let line = |x1, y1, x2, y2| format!("<line x1='{x1}' y1='{y1}' x2='{x2}' y2='{y2}' stroke='#c00'/>");
    assert_eq!(told(&(line(500, 230, 700, 230) + &words)), [] as [Value; 0]);
    one(&(line(500, 200, 460, 340) + &words), "line", "crossing", 5.0..25.0);
}

#[test]
fn a_text_past_the_pale_panel_it_stands_on_is_told_by_how_far() {
    let long = "A text that runs past the panel it stands on";
    let pale = card("#EEF1F5");
    one(&(pale.clone() + &text(110, 140, long)), "edge", "past", 40.0..80.0);
    // a dark one has its edge in the letters
    one(
        &(card("#156082") + &text(110, 140, long)),
        "edge",
        "crossing",
        5.0..12.0,
    );
    // out at the foot: the last baseline is 14 points under a card on a section
    let spans: String = (0..5)
        .map(|n| format!("<tspan x='110' dy='{}'>Line {n}</tspan>", if n == 0 { 0 } else { 18 }))
        .collect();
    let list = |y: i32| format!("<text x='110' y='{y}' font-size='14'>{spans}</text>");
    let section = "<rect x='60' y='60' width='400' height='300' fill='#C9D3DF'/>";
    one(&(section.to_owned() + &pale + &list(122)), "edge", "past", 13.0..15.0);
    // turned with its card
    let both = turned(12, &(pale.clone() + &text(110, 140, long)));
    one(&both, "edge", "past", 40.0..80.0);
    // up to two points, and its hanging letters, it is not
    assert_eq!(told(&(pale + &list(109))), [] as [Value; 0]);
}

#[test]
fn what_is_meant_to_stand_over_a_panels_edge_is_not_told() {
    let pale = card("#EEF1F5");
    let long = "A bullet that runs over a good part of the slide it is on";
    let cases = [
        (
            "a badge with its own fill on the border",
            pale.clone()
                + "<rect x='260' y='88' width='90' height='24' rx='12' fill='#FFE08A'/>\
               <text x='305' y='105' font-size='12' text-anchor='middle'>New</text>",
        ),
        (
            "a label that begins outside",
            pale.clone() + &text(60, 140, "Outside, then in"),
        ),
        (
            "a caption under a picture on a card",
            format!(
                "{pale}<rect x='110' y='110' width='100' height='40' fill='#DDE3EA'/>{}",
                text(110, 168, "A caption")
            ),
        ),
        (
            "a list on a panel as large as the slide",
            format!(
                "<rect x='0' y='0' width='960' height='540' fill='#F4F1EA'/>{}",
                text(60, 140, long)
            ),
        ),
        (
            "a label over the next panel of a matrix",
            pale.clone()
                + "<rect x='303' y='100' width='200' height='80' fill='#E3F6FA'/>"
                + &text(250, 140, "Steel reinforcement"),
        ),
        ("a panel too pale to see", card("#FCFCFC") + &text(110, 140, long)),
    ];
    for (what, inner) in cases {
        // (a panel as large as the slide lies over its footers)
        let mut found = told(&inner);
        found.retain(|c| c["detail"] != "placeholder");
        assert_eq!(found, [] as [Value; 0], "{what}");
    }
}

/// A card of `ppt_add_svg` too small for its text, and one turned with all it holds.
#[test]
fn a_placed_card_is_told_where_its_text_runs_out_and_a_turned_one_is_not() {
    let small = told(&drawing("too large"));
    let past: Vec<f64> = small.iter().filter_map(|c| c["past"].as_f64()).collect();
    assert_eq!((small.len(), past.len()), (1, 1), "{small:?}");
    assert!((8.0..16.0).contains(&past[0]), "{small:?}");
    assert_eq!(told(&drawing("faces and a turn")), [] as [Value; 0]);
}
