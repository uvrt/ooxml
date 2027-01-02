//! The application's minimum contrast (`deck_format(min_contrast=...)`, decision
//! contrast-told-2026-12-26): a changing call tells the text it left hard to read, its own or text
//! whose background it changed, once; `check`, `render`'s facts and a save hold text to it; without
//! it nothing is said. And a table's cells, which `check`'s `contrast` weighs as they are drawn
//! (decision contrast-table-cells-2026-12-26).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::slides_host::{call, session, session_with};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::HostSession;
use ooxml_session_slides::SlidesFormat;
use ooxml_tools_slides::MinContrast;
use serde_json::{json, Value};
use std::sync::Arc;

/// test_slide_numbers' deck: four slides, s:256 to s:259.
const DECK: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/1de2f0dba5bf8e0c8e82e4b03c7f46c06e0714f48ec6e6112a95f15f24ccfcb9.pptx"
);

/// The deck open as `d1` where the application holds text to 4.5:1, large text to 3:1.
fn held() -> HostSession {
    let format = SlidesFormat {
        min_contrast: MinContrast::given(&json!(4.5), &Value::Null).unwrap(),
        ..SlidesFormat::new(repo_office_tables())
    };
    session_with(DECK, format)
}

fn ok(s: &HostSession, tool: &str, arguments: Value) -> Value {
    let reply = call(s, tool, arguments);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    reply
}

/// A rectangle on `slide` filled `fill` (none: no fill) at `x`, with `text` in `colour` at 14 pt.
fn shape(slide: &str, x: i32, fill: Option<&str>, text: &str, colour: &str) -> Value {
    let mut item = json!({"preset": "rect", "box": {"x": x, "y": 300, "w": 200, "h": 80}});
    item["fill"] = json!(fill.unwrap_or("none"));
    if !text.is_empty() {
        item["paragraphs"] = json!([{"runs": [{"text": text, "color": colour, "size": 14}]}]);
    }
    json!({"doc": "d1", "slide": slide, "items": [item]})
}

fn made(reply: &Value) -> String {
    reply["created"][0].as_str().unwrap().to_owned()
}

/// Each text a reply's checks tell, with its ratio.
fn told(reply: &Value) -> Vec<(String, f64)> {
    let listed = reply["checks"]["contrast"].as_array().into_iter().flatten();
    listed
        .map(|e| (e["shape"].as_str().unwrap().to_owned(), e["ratio"].as_f64().unwrap()))
        .collect()
}

const GREEN: &str = "#8BC34A";
const SVG: &str = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 300 100'><rect width='300' height='100' fill='#8BC34A'/><text x='20' y='50' font-size='14' fill='#FFFFFF'>Harbour plan</text></svg>";

#[test]
fn a_drawing_with_text_nobody_can_read_says_so_and_later_calls_do_not() {
    let svg = json!({"doc": "d1", "slide": "s:257", "svg": SVG, "box": {"x": 40, "y": 300, "w": 300, "h": 100}});
    let s = held();
    let added = ok(&s, "ppt_add_svg", svg.clone());
    let entry = &added["checks"]["contrast"][0];
    assert_eq!(
        *entry,
        json!({"shape": "257.3", "text": "Harbour plan", "color": "#FFFFFF", "behind": GREEN, "ratio": 2.1,
               "source": "run", "over": "257.2"})
    );
    let note = added["checks"]["contrast_note"].as_str().unwrap();
    assert!(note.contains("4.5:1 (3:1 for 18 pt"), "{note}");
    // another shape written, and the text moved on its ground: nothing it did not cause
    let other = ok(
        &s,
        "ppt_add_shape",
        shape("s:257", 500, Some("#FFFFFF"), "Map", "#000000"),
    );
    assert_eq!(told(&other), []);
    let moved = json!({"doc": "d1", "items": [{"targets": ["257.3"], "y": 330}]});
    assert_eq!(told(&ok(&s, "ppt_set_shape", moved)), []);
    // no setting: not a word
    let plain = session(DECK);
    let checks = ok(&plain, "ppt_add_svg", svg)["checks"].to_string();
    assert!(!checks.contains("contrast"), "{checks}");
}

#[test]
fn text_whose_background_a_call_changed_is_told() {
    let s = held();
    // white text over a dark panel reads
    let panel = ok(&s, "ppt_add_shape", shape("s:257", 40, Some("#1B3A2A"), "", ""));
    let text = ok(&s, "ppt_add_shape", shape("s:257", 40, None, "Harbour plan", "#FFFFFF"));
    assert_eq!(told(&text), []);
    let (panel, text) = (made(&panel), made(&text));
    // the panel filled pale; moved away; over the text (not beneath it any more)
    let set = |item: Value| ok(&s, "ppt_set_shape", json!({"doc": "d1", "items": [item]}));
    assert_eq!(
        told(&set(json!({"targets": [panel], "fill": GREEN}))),
        [(text.clone(), 2.1)]
    );
    assert_eq!(told(&set(json!({"targets": [panel], "fill": "#1B3A2A"}))), []);
    assert_eq!(told(&set(json!({"targets": [panel], "x": 600}))), [(text.clone(), 1.0)]);
    assert_eq!(told(&set(json!({"targets": [panel], "x": 40}))), []);
    let front = json!({"doc": "d1", "action": "front", "targets": [panel]});
    assert_eq!(told(&ok(&s, "ppt_arrange", front)), [(text.clone(), 1.0)]);
    // the words changed: they are new, and as hard to read
    let words = json!({"doc": "d1", "items": [{"target": text, "text": "Quay plan"}]});
    assert_eq!(told(&ok(&s, "ppt_set_text", words)), [(text, 1.0)]);
}

#[test]
fn a_background_changed_on_a_slide_or_its_master_is_told_and_a_picture_behind_text() {
    let s = held();
    for slide in ["s:257", "s:258"] {
        assert_eq!(
            told(&ok(
                &s,
                "ppt_add_shape",
                shape(slide, 40, None, "Harbour plan", "#1B3A2A")
            )),
            []
        );
    }
    let fill = |target: &str, fill: &str| {
        ok(
            &s,
            "ppt_set_shape",
            json!({"doc": "d1", "items": [{"targets": [target], "fill": fill}]}),
        )
    };
    let own = fill("257", "#20403A");
    assert_eq!(told(&own).len(), 1, "{own:#}");
    assert_eq!(own["checks"]["contrast"][0]["over"], "background");
    assert_eq!(told(&fill("257", "#FFFFFF")), []);
    // the master's: the slides that show it, one entry for them all
    let below = fill("M0", "#20403A");
    assert_eq!(told(&below).len(), 1, "{below:#}");
    assert_eq!(told(&fill("M0", "#FFFFFF")), []);
    // a dark picture put behind the text: an estimate
    let mut dark = tiny_skia::Pixmap::new(8, 8).unwrap();
    dark.fill(tiny_skia::Color::from_rgba8(20, 40, 30, 255));
    let blob = s
        .add_blob(Arc::from(dark.encode_png().unwrap()), "dark.png", None)
        .unwrap();
    let placed = json!({"doc": "d1", "slide": "s:258", "image": blob, "box": {"x": 0, "y": 250, "w": 400, "h": 200}});
    let picture = made(&ok(&s, "ppt_add_picture", placed));
    let back = json!({"doc": "d1", "action": "back", "targets": [picture]});
    let behind = ok(&s, "ppt_arrange", back);
    assert_eq!(told(&behind).len(), 1, "{behind:#}");
    assert_eq!(behind["checks"]["contrast"][0]["over"], json!(picture));
    assert!(behind["checks"]["contrast"][0]["sampled"].is_string(), "{behind:#}");
}

#[test]
fn large_text_is_held_to_its_own_ratio() {
    let s = held();
    // 3.45:1: below 4.5, not below 3
    let grey = |size: f64| {
        let mut item = shape("s:257", 40, Some("#FFFFFF"), "Harbour plan", "#8A8A8A");
        item["items"][0]["paragraphs"][0]["runs"][0]["size"] = json!(size);
        ok(&s, "ppt_add_shape", item)
    };
    assert_eq!(told(&grey(17.0)).len(), 1);
    assert_eq!(told(&grey(18.0)), []);
}

/// Orange squares before black words (2.53:1): one entry for those a call wrote, none again for
/// the ones before it, and none of a colour a graphic may have.
#[test]
fn squares_a_call_wrote_are_one_entry_and_told_once() {
    let s = held();
    let legend = |x: i32, colour: &str, count: i32| {
        let one = |i: i32| {
            json!({"preset": "rect", "box": {"x": x, "y": 200 + 30 * i, "w": 200, "h": 28}, "fill": "#FFFFFF",
                   "paragraphs": [{"runs": [{"text": "", "symbol": "Wingdings F06E", "color": colour, "size": 12},
                                            {"text": " North depot", "color": "#000000", "size": 12}]}]})
        };
        let items: Vec<Value> = (0..count).map(one).collect();
        ok(
            &s,
            "ppt_add_shape",
            json!({"doc": "d1", "slide": "s:257", "items": items}),
        )
    };
    let first = legend(40, "#ED8B00", 4);
    assert_eq!(told(&first).len(), 1, "{first:#}");
    let entry = &first["checks"]["contrast"][0];
    assert_eq!(
        (&entry["symbol"], &entry["as"], &entry["beside"], &entry["more"]),
        (&json!("Wingdings F06E"), &json!("■"), &json!("North depot"), &json!(3))
    );
    let note = first["checks"]["contrast_note"].as_str().unwrap();
    assert!(note.contains("a graphic, no text, held to 3:1"), "{note}");
    let more = legend(300, "#ED8B00", 1);
    assert_eq!(more["checks"]["contrast"][0].get("more"), None, "{more:#}");
    assert_eq!(told(&legend(560, "#8A8A8A", 2)), []);
}

#[test]
fn a_batch_tells_what_it_left_and_a_copied_slide_its_text() {
    let s = held();
    let op = |tool: &str, arguments: Value| json!({"tool": tool, "arguments": arguments});
    let pale = shape("s:257", 40, Some(GREEN), "Harbour plan", "#FFFFFF");
    let added = ok(&s, "batch", json!({"ops": [op("ppt_add_shape", pale)]}));
    assert_eq!(told(&added), [("257.2".to_owned(), 2.1)]);
    let copy = json!({"doc": "d1", "action": "duplicate", "slide": "s:257"});
    // two copies: one entry, the other counted
    let ops = json!({"ops": [op("ppt_manage_slides", copy.clone()), op("ppt_manage_slides", copy.clone())]});
    let copied = ok(&s, "batch", ops);
    assert_eq!(told(&copied).len(), 1, "{copied:#}");
    assert_eq!(copied["checks"]["contrast"][0]["more"], 1);
    assert_eq!(told(&ok(&s, "ppt_manage_slides", copy)).len(), 1);
}

#[test]
fn a_themes_change_is_told_once_for_all_its_slides_alone_or_in_a_batch() {
    for batch in [false, true] {
        let s = held();
        for slide in ["s:257", "s:258", "s:259"] {
            let mut item = shape(slide, 40, Some("#FFFFFF"), "Harbour plan", "accent1");
            item["items"][0]["paragraphs"][0]["runs"][0]["size"] = json!(12);
            ok(&s, "ppt_add_shape", item);
        }
        let theme = json!({"doc": "d1", "colors": [{"slot": "accent1", "hex": "#F2F2F2"}]});
        let reply = if batch {
            ok(
                &s,
                "batch",
                json!({"ops": [{"tool": "ppt_set_theme", "arguments": theme}]}),
            )
        } else {
            ok(&s, "ppt_set_theme", theme)
        };
        assert_eq!(told(&reply).len(), 1, "{batch} {reply:#}");
        assert_eq!(reply["checks"]["contrast"][0]["more"], 2, "{batch} {reply:#}");
    }
}

#[test]
fn a_check_a_render_and_a_save_hold_text_to_the_setting_and_a_checks_own_wins() {
    let s = held();
    ok(
        &s,
        "ppt_add_shape",
        shape("s:257", 40, Some(GREEN), "Harbour plan", "#FFFFFF"),
    );
    let data = |arguments: Value| ok(&s, "check", arguments)["data"].clone();
    assert_eq!(data(json!({"doc": "d1"}))["contrast"][0]["ratio"], 2.1);
    assert_eq!(data(json!({"doc": "d1", "contrast": 2}))["contrast"], json!([]));
    assert_eq!(data(json!({"doc": "d1", "include": ["layout"]})).get("contrast"), None);
    let saved = ok(
        &s,
        "save_document",
        json!({"doc": "d1", "name": "deck.pptx", "format": "pptx"}),
    );
    assert!(saved["summary"].as_str().unwrap().contains("1 contrast"), "{saved:#}");
    assert_eq!(saved["data"]["unresolved"]["contrast"][0]["shape"], "257.2");
}

/// A table of two rows and two columns on s:258, in the deck's default style.
fn table(s: &HostSession) -> (String, Value) {
    let reply = ok(
        s,
        "ppt_add_table",
        json!({"doc": "d1", "slide": "s:258", "box": {"x": 40, "y": 300, "w": 300, "h": 60}, "rows": 2, "columns": 2,
               "data": [["Quay", "Berths"], ["North", "12"]]}),
    );
    (made(&reply), reply)
}

#[test]
fn a_tables_cells_are_weighed_as_drawn_and_alike_ones_told_as_one() {
    let s = held();
    let (table, added) = table(&s);
    assert_eq!(told(&added), []);
    let text = |targets: &[&str], colour: &str| {
        let items: Vec<Value> = targets
            .iter()
            .map(|t| json!({"target": format!("{table}/{t}"), "color": colour, "size": 12}))
            .collect();
        ok(&s, "ppt_format_text", json!({"doc": "d1", "items": items}))
    };
    let body = text(&["cell1,0", "cell1,1"], "#FFFFFF");
    assert_eq!(told(&body).len(), 1, "{body:#}");
    let entry = &body["checks"]["contrast"][0];
    assert_eq!(
        (&entry["shape"], &entry["more"]),
        (&json!(format!("{table}/cell1,0")), &json!(1))
    );
    // the check lists each, and says nothing of the header, white on its style's dark fill
    let checked = ok(&s, "check", json!({"doc": "d1", "contrast": 4.5}));
    let cells: Vec<&str> = checked["data"]["contrast"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["shape"].as_str().unwrap())
        .collect();
    assert_eq!(cells, [format!("{table}/cell1,0"), format!("{table}/cell1,1")]);
    // a cell's own fill counts
    let fill =
        json!({"doc": "d1", "target": table, "action": "format_cells", "rows": [1], "columns": [0], "fill": "#1B3A2A"});
    assert_eq!(told(&ok(&s, "ppt_edit_table", fill)), []);
    let checked = ok(&s, "check", json!({"doc": "d1", "contrast": 4.5}));
    assert_eq!(checked["data"]["contrast"].as_array().unwrap().len(), 1, "{checked:#}");
}

#[test]
fn a_fill_taken_off_tells_the_text_the_tables_style_then_hides() {
    let s = held();
    let (table, _) = table(&s);
    let cells = |fill: &str| {
        let given = json!({"doc": "d1", "target": table, "action": "format_cells", "rows": [1], "fill": fill});
        ok(&s, "ppt_edit_table", given)
    };
    cells("#1B3A2A");
    let text = |colour: &str| {
        let items = json!([{"target": format!("{table}/row1"), "color": colour, "size": 12}]);
        ok(&s, "ppt_format_text", json!({"doc": "d1", "items": items}))
    };
    assert_eq!(told(&text("#FFFFFF")), []);
    // white on the style's light band
    let back = cells("inherit");
    assert_eq!(
        back["checks"]["contrast"][0]["shape"],
        json!(format!("{table}/cell1,0")),
        "{back:#}"
    );
    assert_eq!(told(&text("inherit")), []);
    let checked = ok(&s, "check", json!({"doc": "d1", "contrast": 4.5}));
    assert_eq!(checked["data"]["contrast"], json!([]), "{checked:#}");
}

/// test_chart_cases' smartart.pptx: a three-node list (256.3) and a two-level list (257.3), each
/// with its stored drawing.
pub const SMARTART: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/e1258408478858ac17395b476a206a3b81bc83a2f77531076c4e5cd3a9009fe5.pptx"
);

#[test]
fn a_diagram_a_call_left_without_a_drawing_is_told_as_not_measured_once() {
    let format = SlidesFormat {
        min_contrast: MinContrast::given(&json!(4.5), &Value::Null).unwrap(),
        ..SlidesFormat::new(repo_office_tables())
    };
    let s = session_with(SMARTART, format);
    let unknown = |reply: &Value| {
        reply["checks"]["contrast_unknown"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    // a text changed in its drawing too: measured
    let text = json!({"doc": "d1", "action": "set_text", "target": "256.3", "node": 0, "text": "Plans"});
    assert!(unknown(&ok(&s, "edit_smartart", text)).is_empty());
    let own = json!({"shape": "256.3", "text": "the diagram's own text", "behind": "unknown", "over": "diagram"});
    let node = json!({"doc": "d1", "action": "add_node", "target": "256.3", "text": "Close"});
    assert_eq!(unknown(&ok(&s, "edit_smartart", node)), std::slice::from_ref(&own));
    // moved, or another shape written: not told again; a check says it
    let moved = json!({"doc": "d1", "items": [{"targets": ["256.3"], "x": 50}]});
    assert!(unknown(&ok(&s, "ppt_set_shape", moved)).is_empty());
    let checked = ok(&s, "check", json!({"doc": "d1", "slides": [1], "contrast": 4.5}));
    assert_eq!(checked["data"]["contrast_unknown"], json!([own]));
}
