//! A reference to a value (`{{d:made/1/note}}`) in every text a deck's tools write (made-up data):
//! in a drawing's text it is put in before the text is measured, as text whatever it holds, and
//! kept on its shape; in what is read of a drawing otherwise it is refused, in what is not it stays;
//! one left on a slide as text is told by a write's checks and by `check`, ordinary braces never.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_add_svg::{row, svg};
use crate::slides_contrast_told::SMARTART;
use crate::slides_host::{call, session};
use crate::slides_tiles::{ok, part, DECK};
use ooxml_host::HostSession;
use ooxml_session::datasets::DatasetEntry;
use ooxml_session::DocKind;
use ooxml_tools::datasets::Dataset;
use ooxml_tools::sources::Cell;
use serde_json::{json, Value};
use std::sync::Arc;

const PHOTO: &[u8] = include_bytes!("../data/icons/photo.png");
const LEFT: &str = "unresolved_references";

/// A deck with an empty slide `$s` and the dataset `d:made`.
fn host() -> HostSession {
    let s = with_made(DECK);
    ok(&s, "ppt_add_slide", json!({"doc": "d1", "layout": "Blank", "ref": "s"}));
    s
}

/// `deck` with the dataset `d:made`: a key, a note and a score.
fn with_made(deck: &[u8]) -> HostSession {
    let s = session(deck);
    let text = |t: &str| Cell::Text(t.to_owned());
    let notes = [
        "Access",
        "<b> & \"it's\"",
        "a  b\nc",
        "straße",
        " \n ",
        "{{d:made/1/note}}",
    ];
    let rows = (1..)
        .zip(notes)
        .map(|(n, note)| vec![text(&n.to_string()), text(note), Cell::Int((n * 2).to_string())]);
    let columns = ["key", "note", "score"].map(str::to_owned).to_vec();
    let made = Dataset::new(columns, rows.collect()).unwrap().with_keys(1).unwrap();
    s.keep_datasets(vec![DatasetEntry::new("made", Arc::new(made), None)])
        .unwrap();
    s
}

fn draw(s: &HostSession, inner: &str) -> Value {
    call(s, "ppt_add_svg", json!({"doc": "d1", "slide": "$s", "svg": svg(inner)}))
}

/// The texts of the shapes of `slide`.
fn texts(s: &HostSession, slide: &str) -> Vec<String> {
    let read = ok(
        s,
        "ppt_read_slides",
        json!({"doc": "d1", "slides": [slide], "detail": "full"}),
    );
    let mut out = Vec::new();
    held(&read["data"], &mut out);
    out
}

fn held(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            out.extend(map.get("text").and_then(Value::as_str).map(str::to_owned));
            map.values().for_each(|v| held(v, out));
        }
        Value::Array(list) => list.iter().for_each(|v| held(v, out)),
        _ => {}
    }
}

fn message(reply: &Value) -> &str {
    assert_eq!(reply["ok"], json!(false), "{reply:#}");
    reply["error"]["message"].as_str().unwrap()
}

/// What `check` tells is left on the deck.
fn left(s: &HostSession) -> Value {
    ok(s, "check", json!({"doc": "d1"}))["data"][LEFT].clone()
}

#[test]
fn a_drawings_text_has_the_values_it_names() {
    let s = host();
    let drawing = "<text id='t' x='40' y='60' font-size='14'>Level {{d:made/1/score}}: {{d:made/1/note}}</text>\
         <text id='m' x='40' y='90' font-size='14'>{{d:made/2/note}}</text>\
         <text id='u' x='40' y='120' font-size='14' text-transform='uppercase'>{{d:made/4/note}} {{d:made/1/score}}</text>\
         <text id='c' x='40' y='150' font-size='14'><![CDATA[{{d:made/1/note}}]]><tspan x='40' dy='20'>{{d:made/2/score}}</tspan></text>";
    let reply = draw(&s, drawing);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert_eq!(reply["data"]["facts"].as_array().unwrap().len(), 5, "{reply:#}");
    assert!(reply["checks"].get(LEFT).is_none(), "{reply:#}");
    let slide = part(&s, "/slides/");
    for text in [
        "Level 2: Access",
        "&lt;b&gt; &amp; \"it's\"",
        "STRASSE 2",
        ">Access<",
        ">4<",
    ] {
        assert!(slide.contains(text), "{text}: {:#?}", texts(&s, "$s"));
    }
    // each value is its text's own: a colour by value finds the shape
    let styled = ok(
        &s,
        "style_by_value",
        json!({"doc": "d1", "scale": {"targets": ["{{d:made/2/score}}"], "steps": [{"fill": "63BE7B", "min": 0}]}}),
    );
    assert_eq!(styled["changed"].as_array().unwrap().len(), 1, "{styled:#}");
    ok(&s, "undo", json!({"doc": "d1"}));
    ok(&s, "undo", json!({"doc": "d1"}));
    assert!(!part(&s, "/slides/").contains("Level 2"));
}

/// The box is that of the value, not of the code.
#[test]
fn a_value_is_measured() {
    let one = |text: &str| {
        let s = host();
        let drawing = format!("<text id='t' x='40' y='60' font-size='14'>{text}</text>");
        let reply = draw(&s, &drawing);
        row(&reply, "$t").clone()
    };
    let (named, typed) = (one("Level {{d:made/1/score}}"), one("Level 2"));
    assert_eq!(named[3], typed[3]);
}

#[test]
fn white_space_of_a_value_is_that_of_its_text() {
    let s = host();
    let text = |style: &str| format!("<text x='40' y='60' font-size='14' {style}>{{{{d:made/3/note}}}}</text>");
    let reply = draw(&s, &text(""));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    assert!(part(&s, "/slides/").contains(">a b c<"));
    let reply = draw(&s, &text("style='white-space:pre'"));
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
    let slide = part(&s, "/slides/");
    assert!(slide.contains(">a  b<") && slide.contains(">c<"));
}

/// A value of white space only makes no box of nothing, and the reply says so.
#[test]
fn an_empty_value_makes_no_box() {
    let s = host();
    let reply = draw(
        &s,
        "<rect width='90' height='40' fill='#eee'/><text id='e' x='40' y='60' font-size='14'>{{d:made/5/note}}</text>",
    );
    if reply["ok"] == json!(true) {
        assert_eq!(reply["data"]["made"].as_array().unwrap().len(), 1, "{reply:#}");
        assert!(reply.to_string().contains("white space only"), "{reply:#}");
    } else {
        assert!(message(&reply).contains("blank"), "{reply:#}");
    }
}

#[test]
fn a_reference_in_what_is_read_is_refused_and_in_the_rest_left() {
    let s = host();
    let read = draw(&s, "<rect width='{{d:made/1/score}}' height='40'/>");
    assert!(message(&read).contains("the width of a rect"), "{read:#}");
    let style = draw(&s, "<rect width='90' height='40' style='opacity:{{d:made/1/score}}'/>");
    assert!(message(&style).contains("the style of a rect"), "{style:#}");
    let rest =
        "<rect id='r' data-of='{{d:made/1/score}}' aria-description='{{d:made/9/score}}' width='90' height='40'/>";
    let reply = draw(&s, rest);
    assert_eq!(reply["ok"], json!(true), "{reply:#}");
}

/// What is refused is what the text names, not what a value holds.
#[test]
fn an_unknown_row_is_refused_and_nothing_is_made() {
    let s = host();
    let before = part(&s, "/slides/");
    let reply = draw(&s, "<text x='40' y='60' font-size='14'>{{d:made/77/score}}</text>");
    assert!(message(&reply).contains("77"), "{reply:#}");
    assert_eq!(part(&s, "/slides/"), before);
}

/// As many references in one text as in a shape's, however the drawing breaks it up.
#[test]
fn a_text_takes_fifty_references() {
    let s = host();
    let before = part(&s, "/slides/");
    let text = |n: usize| {
        let spans = "<tspan>{{d:made/1/score}} </tspan>".repeat(n);
        format!("<text x='40' y='60' font-size='9'>{spans}</text>")
    };
    let refused = draw(&s, &text(51));
    assert!(message(&refused).contains("more than 50 references"), "{refused:#}");
    assert_eq!(part(&s, "/slides/"), before);
    assert_eq!(draw(&s, &text(50))["ok"], json!(true));
}

#[test]
fn a_call_repeated_with_its_key_draws_once() {
    let s = host();
    let arguments = json!({"doc": "d1", "slide": "$s", "key": "k1",
        "svg": svg("<text id='t' x='40' y='60' font-size='14'>Level {{d:made/1/score}}</text>")});
    let first = ok(&s, "ppt_add_svg", arguments.clone());
    let slide = part(&s, "/slides/");
    let again = ok(&s, "ppt_add_svg", arguments);
    assert_eq!(part(&s, "/slides/"), slide);
    assert_eq!(again["data"]["made"], first["data"]["made"]);
}

#[test]
fn a_new_slides_title_and_body_have_the_values_they_name() {
    let s = host();
    let reply = ok(
        &s,
        "ppt_add_slide",
        json!({"doc": "d1", "layout": "Title and Content", "title": "Level {{d:made/1/score}}", "ref": "n",
            "body": "- One\n  - Two {{d:made/2/score}}", "notes": "Say {{d:made/3/score}}"}),
    );
    assert!(reply["checks"].get(LEFT).is_none(), "{reply:#}");
    let slide = part(&s, "/slides/");
    assert!(
        slide.contains("Level 2") && slide.contains("Two 4"),
        "{:#?}",
        texts(&s, "$n")
    );
    assert!(part(&s, "/notesSlides/").contains("Say 6"));
    let targets = json!(["{{d:made/1/score}}", "{{d:made/2/score}}"]);
    let styled = ok(
        &s,
        "style_by_value",
        json!({"doc": "d1", "scale": {"targets": targets, "steps": [{"fill": "63BE7B", "min": 0}]}}),
    );
    assert_eq!(styled["changed"].as_array().unwrap().len(), 2, "{styled:#}");
}

/// One written as text looks the same, so it is told too, as is a value that reads like one: each
/// shape's by the write that made it, all by `check`; ordinary braces are not.
#[test]
fn a_reference_left_as_text_is_told() {
    let s = host();
    let add = |y: u32, text: &str| {
        let item = json!({"preset": "rect", "box": {"x": 40, "y": y, "w": 300, "h": 40}, "text": text});
        ok(
            &s,
            "ppt_add_shape",
            json!({"doc": "d1", "slide": "$s", "items": [item]}),
        )["checks"]
            .clone()
    };
    assert!(add(40, "{{name}} and {{ a: b }}").get(LEFT).is_none());
    let mut told = Vec::new();
    for (y, text) in [(100, "\\{{d:made/1/note}}"), (160, "{{d:made/6/note}}")] {
        let checks = add(y, text);
        let entries = checks[LEFT].as_array().unwrap();
        assert_eq!(entries.len(), 1, "{checks:#}");
        assert_eq!(entries[0][1], json!("{{d:made/1/note}}"));
        assert!(checks[format!("{LEFT}_note")]
            .as_str()
            .unwrap()
            .contains("literal text"));
        told.extend(entries.clone());
    }
    assert_ne!(told[0], told[1]);
    assert_eq!(left(&s), Value::from(told));
}

/// Each argument that takes a reference and has no test above: the tool, its arguments with one, the
/// parts it writes and what they then say.
const TEXTS: &str = r##"[
["ppt_comments", {"action": "add", "author": "A", "items": [{"target": "$s", "text": "Level {{d:made/1/score}}"}]}, "omments/", ">Level 2<"],
["ppt_edit_master", {"action": "set_footer", "text": "Level {{d:made/1/score}}"}, "/slides/", ">Level 2<"],
["ppt_edit_master", {"action": "set_prompt", "target": "L2.2", "text": "Level {{d:made/1/score}}"}, "/slideLayouts/", ">Level 2<"],
["ppt_edit_master", {"action": "rename_layout", "target": "L2", "text": "Level {{d:made/1/score}}"}, "/slideLayouts/", "name=\"Level 2\""],
["ppt_add_shape", {"slide": "$s", "items": [{"preset": "rect", "box": {"x": 9, "y": 9, "w": 90, "h": 90}, "alt_text": "Level {{d:made/1/score}}"}]}, "/slides/", "descr=\"Level 2\""],
["ppt_set_shape", {"items": [{"targets": ["$r"], "alt_text": "Level {{d:made/1/score}}"}]}, "/slides/", "descr=\"Level 2\""],
["ppt_set_shape", {"items": [{"targets": ["$r"], "alt_title": "Level {{d:made/1/score}}"}]}, "/slides/", "title=\"Level 2\""],
["ppt_add_picture", {"slide": "$s", "items": [{"image": "b1", "alt_text": "Level {{d:made/1/score}}"}]}, "/slides/", "descr=\"Level 2\""],
["ppt_add_picture", {"slide": "$s", "image": "b1", "alt_text": "Level {{d:made/1/score}}"}, "/slides/", "descr=\"Level 2\""],
["ppt_add_table", {"slide": "$s", "box": {"x": 9, "y": 9, "w": 90, "h": 90}, "data": [["A"]], "alt_text": "Level {{d:made/1/score}}"}, "/slides/", "descr=\"Level 2\""],
["ppt_add_table", {"slide": "$s", "box": {"x": 9, "y": 9, "w": 90, "h": 90}, "from": "d:made", "from_columns": ["key"], "header": ["Level {{d:made/1/score}}"]}, "/slides/", ">Level 2<"],
["ppt_edit_table", {"action": "set_cells", "target": "$t", "from": "d:made", "from_columns": ["key"], "header": ["Level {{d:made/1/score}}"]}, "/slides/", ">Level 2<"],
["ppt_manage_slides", {"action": "duplicate", "slide": "$s", "notes": "Level {{d:made/1/score}}"}, "/notesSlides/", ">Level 2<"],
["ppt_manage_slides", {"action": "import", "source_doc": "d2", "slide": "s:256", "notes": "Level {{d:made/1/score}}"}, "/notesSlides/", ">Level 2<"],
["edit_chart", {"action": "set_title", "target": "$c", "text": "Level {{d:made/1/score}}"}, "/charts/", ">Level 2<"],
["edit_chart", {"action": "rename_category", "target": "$c", "renames": [{"category": "A", "text": "Level {{d:made/1/score}}"}]}, "/charts/", ">Level 2<"],
["edit_chart", {"action": "set_point_labels", "target": "$c", "series": 0, "labels": ["Level {{d:made/1/score}}", "B"]}, "/charts/", ">Level 2<"],
["set_properties", {"title": "Level {{d:made/1/score}}"}, "docProps/core", ">Level 2<"]
]"##;

#[test]
fn every_other_text_has_the_values_it_names() {
    let cases: Vec<(String, Value, String, String)> = serde_json::from_str(TEXTS).unwrap();
    let mut wrong = Vec::new();
    for (tool, mut arguments, place, says) in cases {
        let s = host();
        s.add_blob(Arc::from(PHOTO), "photo.png", None).unwrap();
        s.open(Arc::from(DECK), DocKind::Pptx, "other.pptx").unwrap();
        let area = json!({"x": 40, "y": 100, "w": 300, "h": 80});
        let plain = json!([{"preset": "rect", "box": area, "ref": "r"}]);
        ok(&s, "ppt_add_shape", json!({"doc": "d1", "slide": "$s", "items": plain}));
        let table = json!({"doc": "d1", "slide": "$s", "box": area, "rows": 9, "columns": 1, "ref": "t"});
        ok(&s, "ppt_add_table", table);
        let chart = json!({"doc": "d1", "action": "add", "target": "$s", "chart_type": "column", "box": area, "ref": "c",
            "categories": ["A", "B"], "data": [{"name": "One", "values": [1, 2]}]});
        ok(&s, "edit_chart", chart);
        let before = part(&s, &place).contains(&says);
        arguments["doc"] = json!("d1");
        let reply = call(&s, &tool, arguments.clone());
        let now = part(&s, &place);
        if before || !now.contains(&says) || now.contains("{{d:made") {
            wrong.push(format!("{tool} {arguments}: {}", reply["error"]));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_diagrams_text_has_the_value_it_names() {
    let s = with_made(SMARTART);
    let text =
        json!({"doc": "d1", "action": "set_text", "target": "256.3", "node": 0, "text": "Level {{d:made/1/score}}"});
    let reply = ok(&s, "edit_smartart", text);
    assert_eq!(reply["data"]["facts"].as_array().unwrap().len(), 1, "{reply:#}");
    assert!(part(&s, "/diagrams/data").contains(">Level 2<"));
}
