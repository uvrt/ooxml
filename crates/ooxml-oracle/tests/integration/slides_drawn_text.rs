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

/// The collisions a `check` of the drawing's slide tells; its reply those that nothing else in it
/// says (`slides_svg_once`).
pub fn told(inner: &str) -> Vec<Value> {
    let (s, reply) = made(inner);
    let read = ok(
        &s,
        "check",
        json!({"doc": "d1", "slides": ["$s"], "include": ["collisions"]}),
    );
    let mut found = read["data"]["collisions"].as_array().unwrap().clone();
    found.retain(|c| c["detail"] != "box");
    for one in reply["checks"]["collisions"].as_array().unwrap() {
        assert!(found.contains(one), "{inner}: {read:#}");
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

/// How far (`past`) each text of `inner` is told to run out of its card; nothing else may be told.
fn out(inner: &str) -> Vec<f64> {
    let found = told(inner);
    let past: Vec<f64> = found.iter().filter_map(|c| c["past"].as_f64()).collect();
    assert_eq!(past.len(), found.len(), "{inner}: {found:?}");
    past
}

/// The palest cards models draw, and a dark theme's.
#[test]
fn a_pale_or_a_dark_card_is_a_panel() {
    let long = "A text that runs past the panel it stands on";
    for fill in ["#F8FAFC", "#F4F6F8", "#F5F5F5", "#FAFAFA", "#FFFBEB"] {
        one(&(card(fill) + &text(110, 140, long)), "edge", "past", 40.0..80.0);
    }
    let dark = |ground: &str, fill: &str| {
        let words = text(110, 140, long).replace("#111827", "#FFFFFF");
        let page = format!("<rect x='40' y='40' width='600' height='400' fill='{ground}'/>");
        out(&(page + &card(fill) + &words)).len()
    };
    assert_eq!(dark("#121212", "#1E1E1E"), 1);
    assert_eq!(dark("#121212", "#161616"), 1);
    assert_eq!(dark("#0F172A", "#1E293B"), 1);
    assert_eq!(dark("#121212", "#131313"), 0);
}

/// Cards as `ppt_add_svg` places them: `count` in a grid of three columns, each `tall`, the first
/// with a long text.
fn cards(count: usize, gap: u32, tall: u32, long: &str) -> String {
    let one = |n: usize| {
        let words = if n == 0 { long } else { "Short." };
        format!(
            "<g style='display:flex; flex-direction:column; gap:6px; padding:12px; height:{tall}px; \
             background:#F8FAFC'><text font-size='14'>Card {n}</text><text font-size='12'>{words}</text></g>"
        )
    };
    format!(
        "<g transform='translate(60 60)' style='display:grid; grid-template-columns:repeat(3,1fr); gap:{gap}px; \
         width:600px'>{}</g>",
        (0..count).map(one).collect::<String>()
    )
}

#[test]
fn a_placed_cards_text_is_told_in_a_row_and_in_a_grid() {
    let words = |n: usize| "Every room is open and clean. ".repeat(n);
    for gap in [8, 24] {
        assert_eq!(out(&cards(6, gap, 90, "Short.")), [] as [f64; 0], "{gap}");
        // a row: out at the foot, over the slide
        let row = out(&cards(3, gap, 60, &words(5)));
        assert!(row.len() == 1 && row[0] > 10.0, "{gap}: {row:?}");
        // a grid: down under the card of the next row, drawn after it, and its texts
        let found = told(&cards(6, gap, 60, &words(7)));
        let grid: Vec<f64> = found.iter().filter_map(|c| c["past"].as_f64()).collect();
        assert!(
            found.iter().all(|c| c["detail"] == "text" || c["past"].is_f64()),
            "{found:?}"
        );
        assert!(grid.len() == 1 && grid[0] > f64::from(gap), "{gap}: {grid:?}");
    }
}

#[test]
fn a_text_that_runs_onto_the_next_card_is_told_and_a_matrix_label_is_not() {
    let two = |gap: i32| {
        format!(
            "<rect x='100' y='100' width='200' height='80' fill='#EEF1F5'/>\
             <rect x='{}' y='100' width='200' height='80' fill='#E3F6FA'/>",
            300 + gap
        )
    };
    let long = "A sentence that runs out of its own card and on";
    let set = |x: i32, anchor: &str, words: &str| {
        text(x, 140, words).replace("<text", &format!("<text text-anchor='{anchor}'"))
    };
    for gap in [8, 24] {
        let own = [
            set(112, "start", long),
            // from the right end of the second card back onto the first
            set(490 + gap, "end", long),
            // about its middle, wider than its card and the gaps. 410 pt of text about the card's own
            // middle, 200, ran as far past its left edge (-4.8, off the slide) as past its right
            // (404.9, on the next card), and rounding said which of the two was told: a point aside
            // it is the right one
            set(201, "middle", &format!("{long}, over both of its ends")),
        ];
        for words in &own {
            assert_eq!(out(&(two(gap) + words)).len(), 1, "{gap}: {words}");
        }
        let labels = [
            set(250, "start", "Steel reinforcement"),
            set(270, "middle", "Steel reinforcement"),
            set(330 + gap, "end", "Steel reinforcement"),
        ];
        for label in &labels {
            assert_eq!(out(&(two(gap) + label)), [] as [f64; 0], "{gap}: {label}");
        }
    }
    // panels that touch are a matrix's, whatever begins on them
    assert_eq!(out(&(two(0) + &set(112, "start", long))), [] as [f64; 0]);
    // onto a badge on the next card
    let badge = "<rect x='330' y='120' width='100' height='30' fill='#FFE08A'/>";
    assert_eq!(out(&(two(16) + badge + &set(112, "start", long))).len(), 1);
}
