//! Which slides `ppt_follow_sample` takes as copies where none are named, by the record each
//! keeps of its sample, through a host (made-up data; decision `follow-found-by-record-2026-12-25`):
//! shapes with default names and sizes of their own, on any layout; not a slide somebody made
//! something else of, nor one whose record is of another deck's slide that has no id.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_follow::{follow, ok, on, save, xml, DECK};
use crate::slides_follow_boxes::{box_of, deck, set};
use crate::slides_host::call;
use ooxml_host::HostSession;
use ooxml_session::DocKind;
use serde_json::{json, Value};
use std::sync::Arc;

const BY_NAME: &str = "same layout, at least half of the sample's shapes by id and name";

/// Three bars without a name of their own ("Rectangle 5").
fn bars() -> Value {
    let bar = |y: i64| json!({"preset": "rect", "text": "1", "fill": "#223344", "box": {"x": 100, "y": y, "w": 140, "h": 20}});
    json!([bar(100), bar(140), bar(180)])
}

/// Every bar of `slide` with a size and place no shape of the sample has.
fn own_sizes(s: &HostSession, slide: u32, ids: &[String]) {
    for (n, id) in (1..).zip(ids) {
        set(
            s,
            &on(slide, id),
            json!({"x": 100 + n, "w": 40 * n + i64::from(slide) - 250}),
        );
    }
}

/// The slides of a reply's copies, sorted (each duplicate is put after the sample).
fn copies(reply: &Value) -> Vec<String> {
    let all = reply["data"]["copies"].as_array().into_iter().flatten();
    let mut all: Vec<String> = all.map(|c| c["slide"].as_str().unwrap().to_owned()).collect();
    all.sort();
    all
}

#[test]
fn copies_whose_shapes_all_have_sizes_of_their_own_are_found_by_their_record() {
    let (s, ids) = deck(&bars(), 3);
    for slide in [259, 260] {
        own_sizes(&s, slide, &ids);
    }
    let before = box_of(&s, 259, &ids[0]);
    set(&s, &on(258, &ids[0]), json!({"fill": "#C00000"}));
    let reply = follow(&s, json!({}));
    // s:261 is found as before, by its shapes
    assert_eq!(copies(&reply), ["s:259", "s:260", "s:261"], "{reply:#}");
    assert_eq!(reply["data"]["followed"], json!(3), "{reply:#}");
    let found_by = format!("{BY_NAME}, or the record a copy keeps of its sample");
    assert_eq!(reply["data"]["found_by"], json!(found_by));
    assert!(xml(&s, 259, &ids[0]).contains("C00000"));
    assert_eq!(box_of(&s, 259, &ids[0]), before);
}

#[test]
fn copies_follow_a_duplicate_of_their_sample_by_their_record_and_each_slide_is_told_once() {
    // the first version as it was, and with two of its three bars gone
    for whole in [true, false] {
        let (s, ids) = deck(&bars(), 3);
        for slide in [259, 260, 261] {
            own_sizes(&s, slide, &ids);
        }
        let duplicate = json!({"action": "duplicate", "slide": "s:258"});
        let second = ok(&s, "ppt_manage_slides", duplicate)["created"][0].clone();
        let number = second.as_str().unwrap()[2..].parse().unwrap();
        set(&s, &on(number, &ids[0]), json!({"fill": "#C00000"}));
        let gone = |slide: u32| {
            let targets = [on(slide, &ids[1]), on(slide, &ids[2])];
            ok(&s, "ppt_arrange", json!({"action": "delete", "targets": targets}));
        };
        gone(261);
        if !whole {
            gone(258);
        }
        let first = xml(&s, 258, &ids[0]);
        let reply = follow(&s, json!({"sample": second}));
        assert_eq!(copies(&reply), ["s:259", "s:260"], "{reply:#}");
        assert!(xml(&s, 260, &ids[0]).contains("C00000"));
        assert_eq!(xml(&s, 258, &ids[0]), first);
        // the first version is left out as one, or near where too little of it is left
        let near = reply["data"]["near"].as_array().unwrap();
        let mut told: Vec<&str> = near.iter().map(|n| n["slide"].as_str().unwrap()).collect();
        // (s:256, a slide of the deck's own, has shapes of the same default names)
        told.retain(|slide| *slide != "s:256");
        told.sort_unstable();
        assert_eq!(told, if whole { vec!["s:261"] } else { vec!["s:258", "s:261"] });
        let warnings = reply["warnings"].to_string();
        assert_eq!(warnings.matches("s:258").count(), usize::from(whole), "{warnings}");
    }
}

#[test]
fn a_copy_found_by_its_shapes_is_said_as_before() {
    let (s, ids) = deck(&bars(), 1);
    set(&s, &on(258, &ids[0]), json!({"fill": "#C00000"}));
    assert_eq!(follow(&s, json!({}))["data"]["found_by"], json!(BY_NAME));
}

#[test]
fn a_slide_somebody_made_something_else_of_comes_near() {
    let (s, ids) = deck(&bars(), 3);
    for slide in [259, 260, 261] {
        own_sizes(&s, slide, &ids);
    }
    // one bar of three left on s:260; on s:261 none, and new shapes drawn
    let gone = [on(260, &ids[1]), on(260, &ids[2])];
    let all = ids.iter().map(|id| on(261, id));
    let targets: Vec<String> = gone.into_iter().chain(all).collect();
    ok(&s, "ppt_arrange", json!({"action": "delete", "targets": targets}));
    let drawn = json!([{"preset": "ellipse", "box": {"x": 30, "y": 30, "w": 50, "h": 50}},
        {"preset": "ellipse", "box": {"x": 90, "y": 30, "w": 50, "h": 50}}]);
    ok(&s, "ppt_add_shape", json!({"slide": "s:261", "items": drawn}));
    set(&s, &on(258, &ids[0]), json!({"fill": "#C00000"}));
    let left = xml(&s, 260, &ids[0]);
    let reply = follow(&s, json!({}));
    assert_eq!(copies(&reply), ["s:259"], "{reply:#}");
    let near = |slide: &str| {
        let all = reply["data"]["near"].as_array().unwrap();
        all.iter().find(|n| n["slide"] == slide).unwrap().clone()
    };
    assert_eq!(
        [&near("s:260")["shapes"], &near("s:261")["shapes"]],
        ["1 of 3", "0 of 3"]
    );
    let why = near("s:260")["why"].as_str().unwrap().to_owned();
    assert!(why.contains("fewer than half of the shapes"), "{why}");
    assert_eq!(xml(&s, 260, &ids[0]), left);
    // named, it follows
    let named = follow(&s, json!({"copies": ["s:260"]}));
    assert_eq!(named["data"]["followed"], json!(1), "{named:#}");
}

#[test]
fn a_recorded_copy_on_another_layout_follows_and_its_placeholders_stay() {
    // the title's box the layout's, and one the sample states
    for (named, stated) in [(true, false), (false, false), (true, true), (false, true)] {
        let (s, ids) = deck(&bars(), 0);
        if stated {
            set(&s, "258.2", json!({"x": 40, "y": 24, "w": 500, "h": 40}));
        }
        ok(
            &s,
            "ppt_manage_slides",
            json!({"action": "duplicate", "slide": "s:258"}),
        );
        own_sizes(&s, 259, &ids);
        ok(
            &s,
            "ppt_manage_slides",
            json!({"action": "set_layout", "slide": "s:259", "layout": "L2"}),
        );
        let title = xml(&s, 259, "2");
        assert!(title.contains(r#"type="title""#), "{title}");
        let place = |s: &HostSession| {
            let read = ok(s, "ppt_read_slides", json!({"slides": ["s:259"], "detail": "geometry"}));
            read["data"].clone()
        };
        let (at, bar) = (place(&s), box_of(&s, 259, &ids[1]));
        set(&s, &on(258, &ids[0]), json!({"fill": "#C00000"}));
        let more = if named { json!({"copies": ["s:259"]}) } else { json!({}) };
        let reply = follow(&s, more);
        assert_eq!(copies(&reply), ["s:259"], "{reply:#}");
        assert_eq!(reply["data"]["copies"][0].get("overflows"), None, "{reply:#}");
        assert!(xml(&s, 259, &ids[0]).contains("C00000"));
        assert_eq!(xml(&s, 259, "2"), title);
        assert_eq!(box_of(&s, 259, &ids[1]), bar);
        // nothing but that bar's colour moved: each shape has the box it had
        let boxes = |v: &Value| {
            let text = v.to_string();
            text.replace("C00000", "223344")
        };
        assert_eq!(boxes(&place(&s)), boxes(&at));
    }
}

#[test]
fn a_record_of_another_decks_slide_without_an_id_is_not_enough() {
    // the sample is s:258 of d1, whose slides have no creation id; its copy is in d2
    let (s, ids) = deck(&bars(), 0);
    s.open(Arc::from(DECK), DocKind::Pptx, "other.pptx").unwrap();
    let import = json!({"doc": "d2", "action": "import", "source_doc": "d1", "slide": "s:258"});
    let made = ok(&s, "ppt_manage_slides", import);
    let copy = made["created"][0].as_str().unwrap()[2..].parse().unwrap();
    for (n, id) in (1..).zip(&ids) {
        let item = json!({"target": on(copy, id), "x": 100 + n, "w": 40 * n});
        ok(&s, "ppt_set_shape", json!({"doc": "d2", "items": [item]}));
    }
    let ask = json!({"doc": "d2", "sample": "s:258", "sample_doc": "d1"});
    let reply = call(&s, "ppt_follow_sample", ask);
    assert_eq!(reply["ok"], json!(false), "{reply:#}");
    assert!(save(&s).len() > 100);
}

#[test]
fn copies_of_a_sample_of_placeholders_are_found_where_they_have_a_record() {
    let (s, _) = deck(&json!([]), 0);
    let without = call(&s, "ppt_follow_sample", json!({"doc": "d1", "sample": "s:258"}));
    let refused = without["error"]["message"].as_str().unwrap();
    assert!(refused.contains("holds only placeholders"), "{refused}");
    set(&s, "258.2", json!({"fill": "#223344"}));
    ok(
        &s,
        "ppt_manage_slides",
        json!({"action": "duplicate", "slide": "s:258"}),
    );
    set(&s, "258.2", json!({"fill": "#C00000"}));
    let reply = follow(&s, json!({}));
    assert_eq!(copies(&reply), ["s:259"], "{reply:#}");
    assert!(xml(&s, 259, "2").contains("C00000"));
}
