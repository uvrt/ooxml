//! A look's text on a fill a call gives beside it (production round 89): one warning for the shapes of the
//! call where it reads poorly. Beside the application's own contrast check: ooxml-oracle's slides_look_readable.

use crate::common::{call, session};
use ooxml_session::{DocKind, Session};
use serde_json::{json, Value};
use std::sync::Arc;

const DECK: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/shapes/set_shape/background-two-masters.pptx");
const PALE: &str = "F4F4F4";
const SAID: &str = "the look's text on the fill you gave has contrast";

struct Open {
    s: Session,
    doc: String,
}

impl Open {
    /// The deck with the looks `band` (white text on dark) and `head` (the same, large).
    fn new() -> Open {
        let s = session();
        let doc = s.open(Arc::from(DECK), DocKind::Pptx, "deck.pptx").unwrap().to_string();
        let open = Open { s, doc };
        let looks = json!([{"name": "band", "look": "fill #14323C; text #FFFFFF 14"}, {"name": "head", "look": "fill #14323C; text #FFFFFF 28"}]);
        open.call("ppt_set_theme", json!({"looks": looks}));
        open
    }

    #[track_caller]
    fn call(&self, tool: &str, mut arguments: Value) -> Value {
        arguments["doc"] = json!(self.doc);
        let reply = call(&self.s, tool, arguments);
        assert_eq!(reply["ok"], json!(true), "{reply}");
        reply
    }

    #[track_caller]
    fn add(&self, items: &[Value]) -> Value {
        self.call("ppt_add_shape", json!({"slide": "s:256", "items": items}))
    }

    #[track_caller]
    fn set(&self, items: Value) -> Value {
        self.call("ppt_set_shape", json!({"items": items}))
    }

    #[track_caller]
    fn draw(&self, inner: &str) -> Value {
        let svg = format!("<svg viewBox='0 0 960 540'>{inner}</svg>");
        self.call("ppt_add_svg", json!({"slide": "s:256", "svg": svg}))
    }
}

/// The item of `ppt_add_shape` number `at`, with `more`.
fn item(at: usize, more: &Value) -> Value {
    #[allow(clippy::cast_precision_loss)]
    let (x, y) = ((at % 5) as f64 * 130.0 + 10.0, (at / 5) as f64 * 60.0 + 10.0);
    let mut item =
        json!({"preset": "rect", "box": {"x": x, "y": y, "w": 120, "h": 50}, "look": "band", "text": "Berths let"});
    let more = more.as_object().unwrap().clone();
    item.as_object_mut().unwrap().extend(more);
    item
}

/// The warnings of `reply` about a look's text.
fn said(reply: &Value) -> Vec<&str> {
    let warnings = reply["warnings"].as_array().into_iter().flatten();
    let warnings = warnings.filter_map(Value::as_str);
    warnings.filter(|warning| warning.contains(SAID)).collect()
}

fn made(reply: &Value, at: usize) -> String {
    reply["created"][at].as_str().unwrap().to_owned()
}

#[track_caller]
fn one(reply: &Value, parts: &[&str]) {
    let said = said(reply);
    assert_eq!(said.len(), 1, "{reply}");
    for part in parts {
        assert!(said[0].contains(part), "{part} is not in {}", said[0]);
    }
}

#[test]
fn new_shapes_are_told_in_one_line_and_what_reads_or_has_a_colour_of_its_own_is_not() {
    let open = Open::new();
    let fill = json!({"fill": PALE});
    let silent = [
        item(0, &json!({})),
        item(1, &json!({"fill": "1F4E79"})),
        item(2, &json!({"fill": PALE, "text": ""})),
        item(
            3,
            &json!({"fill": PALE, "text": null, "paragraphs": [{"runs": [{"text": "Berths", "color": "202020"}]}]}),
        ),
        item(4, &json!({"fill": PALE, "look": "none"})),
    ];
    let reply = open.add(&silent);
    assert_eq!(said(&reply), Vec::<&str>::new(), "{reply}");
    let reply = open.add(&[item(5, &fill)]);
    one(&reply, &[&format!("{}: {SAID} 1.1:1, under 4.5;", made(&reply, 0))]);
    let gradient =
        json!({"gradient": {"stops": [{"position": 0, "color": "14323C"}, {"position": 100, "color": "FFFFFF"}]}});
    let reply = open.add(&[item(6, &json!({"fill": "9A9A9A"})), item(7, &gradient), item(8, &fill)]);
    let worst = made(&reply, 1);
    one(
        &reply,
        &[&format!("{worst} and 2 more: {SAID} 1.0:1 ({worst}), under 4.5;")],
    );
}

#[test]
fn a_run_with_its_own_poor_colour_does_not_hide_the_looks() {
    let open = Open::new();
    let runs = json!([{"text": "Berths let "}, {"text": "twelve", "color": PALE}]);
    let reply = open.add(&[item(
        0,
        &json!({"fill": "9A9A9A", "text": null, "paragraphs": [{"runs": runs}]}),
    )]);
    one(&reply, &["2.8:1, under 4.5;"]);
}

#[test]
fn large_text_is_held_to_what_the_check_holds_it_to() {
    let open = Open::new();
    let reply = open.add(&[item(0, &json!({"look": "head", "fill": "808080"}))]);
    assert_eq!(said(&reply), Vec::<&str>::new(), "{reply}");
    let reply = open.add(&[item(1, &json!({"look": "head", "fill": "B0B0B0"}))]);
    one(&reply, &["under 3;"]);
}

#[test]
fn a_shape_that_is_there_is_told_when_it_gets_the_fill_or_the_look_with_one() {
    let open = Open::new();
    let reply = open.add(&[
        item(0, &json!({})),
        item(1, &json!({"look": "none"})),
        item(2, &json!({})),
    ]);
    let [a, b, c] = [0, 1, 2].map(|at| made(&reply, at));
    let reply = open.set(json!([{"targets": [a, c], "fill": PALE}, {"target": b, "look": "band", "fill": PALE}]));
    one(&reply, &[" and 2 more: "]);
    // mostly see-through over a white slide
    let reply = open.set(json!([{"target": a, "fill": "14323C alpha=10%"}]));
    one(&reply, &[&a]);
    for quiet in [
        json!({"target": a, "fill": "14323C"}),
        json!({"target": c, "line": {"width": 2}}),
    ] {
        let reply = open.set(json!([quiet]));
        assert_eq!(said(&reply), Vec::<&str>::new(), "{reply}");
    }
}

/// A drawn card in the look `band` with `fill` of its own and a text on it, number `at`.
fn card(at: usize, fill: &str) -> String {
    let (x, y) = (at % 5 * 130 + 10, at / 5 * 60 + 10);
    format!(
        "<rect look='band' x='{x}' y='{y}' width='120' height='50' {fill}/><text x='{}' y='{}'>Berths</text>",
        x + 10,
        y + 30
    )
}

#[test]
fn a_drawings_card_with_a_fill_of_its_own_is_told() {
    let open = Open::new();
    let reply = open.draw(&card(0, ""));
    assert_eq!(said(&reply), Vec::<&str>::new(), "{reply}");
    one(&open.draw(&card(1, "fill='#F4F4F4'")), &["1.1:1, under 4.5;"]);
    // a text that stays a shape of its own
    let svg = format!("<svg viewBox='0 0 960 540'>{}</svg>", card(2, "fill='#F4F4F4'"));
    let reply = open.call("ppt_add_svg", json!({"slide": "s:256", "svg": svg, "text": "separate"}));
    one(&reply, &[&made(&reply, 1)]);
}
