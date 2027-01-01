//! A look's text on a fill a call gives beside it, where the application has a minimum contrast
//! (decision look-text-unread-2027-01-01): a shape is told once in a reply, by the check after the call
//! where that names it, else by the tool's warning, with the application's minimum.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, session_with};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::HostSession;
use ooxml_session_slides::SlidesFormat;
use ooxml_tools_slides::MinContrast;
use serde_json::{json, Value};

/// test_slide_numbers' deck: four slides, s:256 to s:259.
const DECK: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/1de2f0dba5bf8e0c8e82e4b03c7f46c06e0714f48ec6e6112a95f15f24ccfcb9.pptx"
);

/// The deck with the look `band`, white text on dark, where the application holds text to `minimum`:1.
fn held(minimum: f64) -> HostSession {
    let format = SlidesFormat {
        min_contrast: Some(MinContrast::of(minimum)),
        ..SlidesFormat::new(repo_office_tables())
    };
    let s = session_with(DECK, format);
    let looks = json!([{"name": "band", "look": "fill #14323C; text #FFFFFF 14"}]);
    ok(&s, "ppt_set_theme", json!({"looks": looks}));
    s
}

#[track_caller]
fn ok(s: &HostSession, tool: &str, mut arguments: Value) -> Value {
    arguments["doc"] = json!("d1");
    let reply = call(s, tool, arguments);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    reply
}

/// `count` shapes in the look, each with `more`.
fn add(s: &HostSession, count: usize, more: &Value) -> Value {
    let item = |at: usize| {
        let mut item = json!({"preset": "rect", "look": "band", "text": "Berths let",
            "box": {"x": at % 5 * 130 + 10, "y": at / 5 * 60 + 10, "w": 120, "h": 50}});
        item.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        item
    };
    let items: Vec<Value> = (0..count).map(item).collect();
    ok(s, "ppt_add_shape", json!({"slide": "s:257", "items": items}))
}

/// `count` cards in the look drawn with `fill` of their own, each with a text.
fn draw(s: &HostSession, count: usize, fill: &str) -> Value {
    let card = |at: usize| {
        let (x, y) = (at % 5 * 130 + 10, at / 5 * 60 + 10);
        let text = format!("<text x='{}' y='{}'>Berths</text>", x + 10, y + 30);
        format!("<rect look='band' x='{x}' y='{y}' width='120' height='50' fill='{fill}'/>{text}")
    };
    let cards: String = (0..count).map(card).collect();
    let svg = format!("<svg viewBox='0 0 960 540'>{cards}</svg>");
    ok(s, "ppt_add_svg", json!({"slide": "s:257", "svg": svg}))
}

/// The shapes the check after the call names, and the warnings about a look's text.
fn told(reply: &Value) -> (Vec<String>, Vec<String>) {
    let listed = reply["checks"]["contrast"].as_array().into_iter().flatten();
    let listed = listed.map(|e| e["shape"].as_str().unwrap().to_owned());
    let warnings = reply["warnings"].as_array().into_iter().flatten();
    let warnings = warnings.map(|w| w.as_str().unwrap().to_owned());
    (
        listed.collect(),
        warnings.filter(|w| w.contains("the look's text")).collect(),
    )
}

const PALE: &str = "#F4F4F4";

#[test]
fn the_check_alone_tells_what_it_names() {
    let s = held(4.5);
    let added = add(&s, 1, &json!({"fill": PALE}));
    let shape = added["created"][0].as_str().unwrap().to_owned();
    assert_eq!(told(&added), (vec![shape], vec![]), "{added:#}");
    let plain = add(&s, 1, &json!({}));
    assert_eq!(told(&plain), (vec![], vec![]), "{plain:#}");
    let shape = plain["created"][0].as_str().unwrap().to_owned();
    let set = ok(&s, "ppt_set_shape", json!({"items": [{"target": shape, "fill": PALE}]}));
    assert_eq!(told(&set), (vec![shape], vec![]), "{set:#}");
    let (listed, warned) = told(&draw(&s, 1, PALE));
    assert_eq!((listed.len(), warned.len()), (1, 0));
}

#[test]
fn what_was_so_before_the_call_the_tool_tells() {
    let s = held(4.5);
    let shape = add(&s, 1, &json!({"fill": PALE}))["created"][0].clone();
    let again = ok(&s, "ppt_set_shape", json!({"items": [{"target": shape, "fill": PALE}]}));
    let (listed, warned) = told(&again);
    assert_eq!((listed.len(), warned.len()), (0, 1), "{again:#}");
    assert!(warned[0].starts_with(shape.as_str().unwrap()), "{warned:?}");
}

#[test]
fn what_the_check_leaves_out_the_tool_tells_with_the_applications_minimum() {
    let s = held(7.0);
    let added = add(&s, 14, &json!({"fill": "#6A6A6A"}));
    let drawn = draw(&held(7.0), 14, "#6A6A6A");
    let plain = held(7.0);
    let shapes = add(&plain, 14, &json!({}))["created"].clone();
    let set = json!({"items": [{"targets": shapes, "fill": "#6A6A6A"}]});
    let set = ok(&plain, "ppt_set_shape", set);
    for reply in [added, drawn, set] {
        let (listed, warned) = told(&reply);
        assert_eq!((listed.len(), warned.len()), (12, 1), "{reply:#}");
        assert!(warned[0].contains(" and 1 more: "), "{warned:?}");
        assert!(
            warned[0].contains("5.4:1") && warned[0].contains("under 7;"),
            "{warned:?}"
        );
        assert!(
            listed.iter().all(|shape| !warned[0].contains(shape.as_str())),
            "{reply:#}"
        );
    }
}
