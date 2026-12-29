//! What is centred on another is no near miss, through a host (made-up data; decision
//! `centred-no-near-miss-2026-12-29`): `check`'s `misaligned` says nothing of an icon and its title or
//! of dots and their labels, tells what only looks like it as before, and tells the one title of
//! three that left its icon's middle by that, with the fix.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_follow::{ok, DECK};
use crate::slides_host::session;
use crate::slides_same::slide;
use crate::slides_shared_offsets::misaligned;
use serde_json::{json, Value};

type Frame = [f64; 4];

/// A filled shape.
fn filled(preset: &str, [x, y, w, h]: Frame) -> Value {
    json!({"preset": preset, "box": {"x": x, "y": y, "w": w, "h": h}, "fill": "#156082"})
}

/// A text of `size` with neither fill nor outline, at the top of its frame.
fn text([x, y, w, h]: Frame, size: f64, align: &str, text: &str) -> Value {
    let insets = json!({"left": 0, "top": 0, "right": 0, "bottom": 0});
    json!({"preset": "textbox", "box": {"x": x, "y": y, "w": w, "h": h}, "frame": {"insets": insets, "wrap": false},
        "paragraphs": [{"runs": [{"text": text, "size": size}], "align": align}]})
}

/// At each of `places` an icon of 24 pt and a title of 16.8 pt beside it, so far `off` its middle; `held`
/// by a card of their own, which comes first.
fn cards(places: &[(f64, f64, f64)], held: bool) -> Vec<Value> {
    let card = |&(x, y, off): &(f64, f64, f64)| {
        let title = [x + 32.0, y + 3.6 + off, 60.0, 16.8];
        let ground =
            json!({"preset": "rect", "box": {"x": x - 10.0, "y": y - 10.0, "w": 180, "h": 90}, "fill": "#DDE6F0"});
        let shapes = [
            ground,
            filled("ellipse", [x, y, 24.0, 24.0]),
            text(title, 14.0, "left", "Access"),
        ];
        shapes.into_iter().skip(usize::from(!held))
    };
    places.iter().flat_map(card).collect()
}

/// A dot over each label: its middle, its top, the label and how wide that is.
fn dots(places: &[(f64, f64, &str, f64)]) -> Vec<Value> {
    let dot = |&(x, y, label, w): &(f64, f64, &str, f64)| {
        let under = [x - w / 2.0, y + 16.0, w, 14.4];
        [
            filled("ellipse", [x - 6.0, y, 12.0, 12.0]),
            text(under, 12.0, "center", label),
        ]
    };
    places.iter().flat_map(dot).collect()
}

/// What `check` says of `shapes` on a slide of their own: (shape, edge, line, off), the shapes by their place.
fn told(shapes: &[Value]) -> Vec<(usize, String, usize, f64)> {
    let s = session(DECK);
    let (one, ids) = slide(&s, "one", &json!(shapes));
    let place = |id: &Value| ids.iter().position(|i| id == &json!(i)).unwrap();
    let entry = |e: Value| {
        let edge = e["edge"].as_str().unwrap().to_owned();
        (place(&e["shape"]), edge, place(&e["line"]), e["off"].as_f64().unwrap())
    };
    misaligned(&s, &one, &ids).into_iter().map(entry).collect()
}

fn off(shape: usize, edge: &str, line: usize, by: f64) -> (usize, String, usize, f64) {
    (shape, edge.to_owned(), line, by)
}

#[test]
fn an_icon_and_the_text_a_drawing_centres_on_it_are_not_told() {
    let s = session(DECK);
    ok(&s, "ppt_add_slide", json!({"layout": "Blank", "ref": "one"}));
    let svg = "<svg viewBox='0 0 960 540'><g transform='translate(40 60)' style='display:flex; gap:8px; \
               align-items:center'><circle r='12' fill='#156082'/><text font-size='14'>Access</text></g></svg>";
    ok(&s, "ppt_add_svg", json!({"slide": "$one", "svg": svg}));
    let found = ok(&s, "check", json!({"slides": ["$one"]}));
    assert_eq!(found["data"].get("misaligned"), None, "{found:#}");
    assert!(!found["summary"].as_str().unwrap().contains("nearly aligned"));
}

#[test]
fn shapes_centred_on_each_other_are_not_told() {
    // an icon, a title and a number: three heights on one middle
    let mut card = cards(&[(40.0, 60.0, 0.0)], false);
    card.push(text([140.0, 57.0, 40.0, 30.0], 25.0, "left", "42"));
    // labels of two widths, each under its dot and under the label above
    let sites = dots(&[
        (206.0, 60.0, "Site 2", 28.6),
        (206.0, 120.0, "Site 6", 28.6),
        (206.0, 180.0, "Site 10", 35.2),
    ]);
    // a row's filled label and its lower bar
    let label = filled("rect", [40.0, 100.0, 120.0, 44.0]);
    let row = vec![label, filled("roundRect", [180.0, 107.0, 300.0, 30.0])];
    for shapes in [card, sites, row] {
        let found = told(&shapes);
        assert!(found.is_empty(), "{found:?}");
    }
}

#[test]
fn what_only_shares_a_middle_is_told_as_before() {
    let left = |frame: Frame, words: &str| text(frame, 14.0, "left", words);
    let icon = |y: f64| filled("ellipse", [40.0, y, 24.0, 24.0]);
    // boxes nearly as large
    let boxes = [[40.0, 100.0, 160.0, 100.0], [220.0, 103.0, 160.0, 94.0]].map(|b| filled("rect", b));
    assert_eq!(told(&boxes), [off(1, "top", 0, 3.0), off(0, "bottom", 1, 3.0)]);
    // left-aligned in wide frames: the letters of one are not under the middle of the other's
    let revenue = left([100.0, 100.0, 200.0, 17.0], "Revenue of the year");
    let texts = [revenue, left([95.0, 124.0, 210.0, 17.0], "Orders")];
    assert_eq!(told(&texts), [off(0, "left", 1, 5.0), off(1, "right", 0, 5.0)]);
    // at the top of a frame that is centred on the icon
    let high = [icon(60.0), left([72.0, 55.0, 90.0, 34.0], "Access")];
    assert_eq!(told(&high), [off(0, "top", 1, 5.0), off(1, "bottom", 0, 5.0)]);
    // captions of one size, half a point apart
    let before = left([100.0, 100.0, 60.0, 17.0], "Before");
    let captions = [before, left([300.0, 100.5, 60.0, 17.0], "After")];
    assert_eq!(told(&captions), [off(1, "top", 0, 0.5)]);
    // an icon at the top of three lines
    let lines = left([72.0, 100.0, 200.0, 50.4], "One line\u{b}and a second\u{b}and a third");
    assert_eq!(told(&[icon(102.0), lines]), [off(0, "top", 1, 2.0)]);
}

#[test]
fn the_one_title_off_its_icons_middle_is_told_by_it_and_the_fix_puts_it_back() {
    let row = |i: i32, off: f64| (40.0 + 200.0 * f64::from(i), 60.0, off);
    let list = |i: i32, off: f64| (40.0, 60.0 + 100.0 * f64::from(i), off);
    let low = [row(0, 0.0), row(1, 0.0), row(2, 2.0)];
    let high = [row(0, 0.0), row(1, 0.0), row(2, -2.0)];
    let four = [row(0, 0.0), row(1, 2.0), row(2, 0.0), row(3, 0.0)];
    let below = [list(0, 0.0), list(1, 0.0), list(2, 2.0)];
    let above = [list(0, 0.0), list(1, -2.0), list(2, 0.0)];
    for places in [&low[..], &high, &four, &below, &above] {
        for held in [false, true] {
            let s = session(DECK);
            let (one, ids) = slide(&s, "one", &json!(cards(places, held)));
            let card = places.iter().position(|place| place.2 != 0.0).unwrap();
            let each = ids.len() / places.len();
            let (icon, title) = (&ids[card * each + each - 2], &ids[card * each + each - 1]);
            let (y, off) = (places[card].1 + 3.6, places[card].2);
            let stray = json!({"shape": title, "edge": "middle", "line": icon, "off": off, "others_off": 0.0,
                "fix": format!("ppt_set_shape {title} y={y}")});
            assert_eq!(misaligned(&s, &one, &ids), [stray], "{places:?}, held: {held}");
            ok(&s, "ppt_set_shape", json!({"items": [{"targets": [title], "y": y}]}));
            assert!(misaligned(&s, &one, &ids).is_empty());
        }
    }
}

#[test]
fn a_whole_card_off_its_row_is_no_longer_hidden_by_what_is_centred() {
    let shapes = cards(&[(40.0, 60.0, 0.0), (240.0, 60.0, 0.0), (440.0, 62.0, 0.0)], false);
    assert_eq!(told(&shapes), [off(4, "top", 0, 2.0), off(5, "top", 1, 2.0)]);
}

#[test]
fn a_text_in_line_with_dots_is_not_sent_to_their_middle() {
    let mut shapes = dots(&[206.0, 296.0, 386.0].map(|x| (x, 60.0, "Site 2", 28.6)));
    // as high as the labels and 4 pt off the first dot's middle, but far above the dots
    let long = "Where the sites are, and which of them are open today";
    shapes.push(text([40.0, 20.0, 340.0, 14.4], 12.0, "left", long));
    assert_eq!(told(&shapes), [off(6, "center", 0, 4.0)]);
}
