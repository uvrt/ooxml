//! The offsets alike shapes share told once, through a host (made-up data; decision
//! `equal-differences-once-2026-12-26`): `check`'s `misaligned` and a changing call's `layout` facts,
//! and the fix of the one shape that departs from them.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_follow::{ok, DECK};
use crate::slides_host::session;
use crate::slides_same::slide;
use ooxml_host::HostSession;
use serde_json::{json, Value};

/// Boxes in a row, a label over each `offsets` points in from it.
fn labelled(offsets: &[i64]) -> Value {
    let mut shapes = Vec::new();
    for (i, by) in (0..).zip(offsets) {
        let x = 40 + 180 * i;
        shapes.push(json!({"preset": "rect", "box": {"x": x, "y": 126, "w": 160, "h": 90}, "fill": "#DDE6F0"}));
        shapes.push(
            json!({"preset": "textbox", "box": {"x": x + by, "y": 100, "w": 90, "h": 24}, "text": "Desk",
            "frame": {"insets": {"left": 0, "top": 0, "right": 0, "bottom": 0}}}),
        );
    }
    Value::from(shapes)
}

/// What `check` says of the slide's own shapes (its layout's placeholders left out).
pub(crate) fn misaligned(s: &HostSession, slide: &str, ids: &[String]) -> Vec<Value> {
    let found = ok(s, "check", json!({"slides": [slide]}));
    let told = found["data"]["misaligned"].as_array().cloned().unwrap_or_default();
    told.into_iter()
        .filter(|e| ids.iter().any(|id| e["shape"] == json!(id)))
        .collect()
}

#[test]
fn labels_all_in_from_their_boxes_are_one_line_and_the_one_flush_is_told_with_its_fix() {
    let s = session(DECK);
    let (one, ids) = slide(&s, "one", &labelled(&[4, 4, 4, 4, 0]));
    let told = misaligned(&s, &one, &ids);
    let flush = json!({"shape": ids[9], "edge": "left", "line": ids[8], "off": 0.0, "others_off": 4.0,
        "fix": format!("ppt_set_shape {} x=764", ids[9])});
    let shared = json!({"shape": ids[1], "edge": "left", "line": ids[0], "off": 4.0, "more": 3});
    assert_eq!(told, [flush, shared.clone()]);
    // the fix as it stands leaves one line
    ok(&s, "ppt_set_shape", json!({"items": [{"targets": [ids[9]], "x": 764}]}));
    let mut all = shared;
    all["more"] = json!(4);
    assert_eq!(misaligned(&s, &one, &ids), [all]);
}

#[test]
fn a_label_placed_elsewhere_is_no_departure() {
    let s = session(DECK);
    let (one, ids) = slide(&s, "one", &labelled(&[4, 4, 4, 4, 60]));
    let told = misaligned(&s, &one, &ids);
    assert_eq!(told.len(), 1, "{told:#?}");
    assert_eq!(told[0]["more"], json!(3));
}

#[test]
fn turned_labels_keep_an_entry_each_and_flipped_ones_share() {
    for (change, entries) in [(json!({"rotation": 180}), 4), (json!({"flip_h": true}), 1)] {
        let s = session(DECK);
        let (one, ids) = slide(&s, "one", &labelled(&[4; 4]));
        let labels: Vec<&String> = ids.iter().skip(1).step_by(2).collect();
        let mut item = json!({"targets": labels});
        item.as_object_mut()
            .unwrap()
            .extend(change.as_object().unwrap().clone());
        ok(&s, "ppt_set_shape", json!({"items": [item]}));
        let told = misaligned(&s, &one, &ids);
        assert_eq!(told.len(), entries, "{change}: {told:#?}");
    }
}

#[test]
fn a_changing_call_tells_a_shared_offset_once_and_its_fix_for_the_one_off_it_works() {
    let s = session(DECK);
    let bars = |by: [i64; 4]| -> Value {
        let mut shapes = Vec::new();
        for (column, by) in (0..).zip(by) {
            for row in 0..3 {
                let x = 40 + 220 * column + if row == 2 { by } else { 0 };
                shapes.push(json!({"preset": "rect", "fill": "#DDE6F0", "box": {"x": x, "y": 60 + 150 * row, "w": 200, "h": 120}}));
            }
        }
        Value::from(shapes)
    };
    ok(&s, "ppt_add_slide", json!({"layout": "Blank", "ref": "a"}));
    let reply = ok(&s, "ppt_add_shape", json!({"slide": "$a", "items": bars([2, 3, 2, 2])}));
    let facts = reply["checks"]["layout"].as_array().unwrap();
    assert_eq!(facts.len(), 2, "{facts:#?}");
    let shared = facts.iter().find(|f| f.get("more").is_some()).unwrap();
    assert_eq!((&shared["more"], shared.get("fix")), (&json!(2), None));
    let off = facts.iter().find(|f| f.get("more").is_none()).unwrap();
    let id = reply["created"][5].as_str().unwrap();
    assert_eq!(off["fix"], json!(format!("ppt_set_shape {id} x=262")));
    let moved = ok(&s, "ppt_set_shape", json!({"items": [{"targets": [id], "x": 262}]}));
    let left = moved["checks"]["layout"].as_array().unwrap();
    assert_eq!((left.len(), &left[0]["more"]), (1, &json!(3)), "{left:#?}");
}
