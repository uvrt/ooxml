//! A shape's shadow, soft edge and gradient from the middle through a host (made-up data;
//! decision `shape-effects-2026-12-24`): copies keep them -- a duplicated slide or shape, tiles
//! like it -- and a revised sample's reach its copies; a freeform takes them in the call that
//! makes it.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_tiles::{host, ok, tiles, DECK};
use ooxml_host::HostSession;
use serde_json::{json, Value};

fn shadow(alpha: u32) -> Value {
    json!({"color": format!("#000000 alpha={alpha}%"), "blur": 10.0, "distance": 4.0, "angle": 90.0})
}

/// The `geometry` entry of each shape on `slide`.
fn shapes(s: &HostSession, slide: &str) -> Vec<Value> {
    let arguments = json!({"doc": "d1", "detail": "geometry", "slides": [slide]});
    ok(s, "ppt_read_slides", arguments)["data"].as_array().unwrap().clone()
}

/// The one shape named `name` on `slide`.
fn named(s: &HostSession, slide: &str, name: &str) -> Value {
    let found = shapes(s, slide);
    found.into_iter().find(|e| e["name"] == name).unwrap()
}

/// Slide 256 with a shape "Card" that has a shadow, a soft edge and a gradient in rings: its address.
fn card(s: &HostSession) -> Value {
    let stops = json!([{"position": 0, "color": "bg1"}, {"position": 100, "color": "accent1"}]);
    let item = json!({"preset": "rect", "name": "Card", "box": {"x": 10, "y": 10, "w": 90, "h": 60}, "text": "a",
        "gradient": {"kind": "rect", "stops": stops}, "shadow": shadow(18), "soft_edge": 3});
    let arguments = json!({"doc": "d1", "slide": "s:256", "items": [item]});
    ok(s, "ppt_add_shape", arguments)["created"][0].clone()
}

fn assert_kept(shape: &Value) {
    assert_eq!(shape["shadow"], shadow(18), "{shape:#}");
    assert_eq!(shape["soft_edge"], json!(3.0), "{shape:#}");
    assert_eq!(shape["gradient"]["kind"], json!("rect"), "{shape:#}");
}

#[test]
fn a_copied_slide_shape_and_tile_keep_them() {
    let s = host(DECK, 3);
    let card = card(&s);
    let twin = json!({"doc": "d1", "action": "duplicate", "targets": [card], "dx": 100});
    let twin = ok(&s, "ppt_arrange", twin)["created"][0].clone();
    let copies = shapes(&s, "s:256");
    assert_kept(copies.iter().find(|e| e["id"] == twin).unwrap());

    let made = tiles(&s, "{name}", json!({"like": card, "grid": {"columns": 3, "gap": 4}}));
    assert_eq!(made["ok"], json!(true), "{made:#}");
    let like = shapes(&s, "s:258");
    let like: Vec<&Value> = like.iter().filter(|e| e["shadow"].is_object()).collect();
    assert_eq!(like.len(), 3, "{made:#}");
    like.into_iter().for_each(assert_kept);

    let slide = json!({"doc": "d1", "action": "duplicate", "slide": "s:256", "ref": "copy"});
    let copy = ok(&s, "ppt_manage_slides", slide)["refs"]["copy"].clone();
    assert_kept(&named(&s, copy.as_str().unwrap(), "Card"));
}

#[test]
fn copies_follow_a_samples_shadow_and_soft_edge_and_keep_them() {
    let s = host(DECK, 3);
    let card = card(&s);
    let slide = json!({"doc": "d1", "action": "duplicate", "slide": "s:256", "ref": "copy"});
    let copy = ok(&s, "ppt_manage_slides", slide)["refs"]["copy"].clone();
    let copy = copy.as_str().unwrap();
    let revise = |change: Value| {
        let mut item = json!({"targets": [card]});
        for (key, value) in change.as_object().unwrap() {
            item[key] = value.clone();
        }
        ok(&s, "ppt_set_shape", json!({"doc": "d1", "items": [item]}));
        ok(
            &s,
            "ppt_follow_sample",
            json!({"doc": "d1", "sample": "s:256", "copies": [copy]}),
        )
    };
    // another change of the sample leaves them
    let reply = revise(json!({"x": 40}));
    let shape = named(&s, copy, "Card");
    assert_eq!(shape["box"]["x"], json!(40.0), "{reply:#}");
    assert_kept(&shape);
    // its own shadow and soft edge follow
    let reply = revise(json!({"shadow": shadow(60), "soft_edge": 5}));
    let shape = named(&s, copy, "Card");
    assert_eq!(shape["shadow"], shadow(60), "{reply:#}");
    assert_eq!(shape["soft_edge"], json!(5.0), "{reply:#}");
}

#[test]
fn a_freeform_takes_a_shadow_a_soft_edge_and_each_gradient() {
    let s = host(DECK, 3);
    let stops = json!([{"position": 0, "color": "bg1"}, {"position": 100, "color": "accent1"}]);
    let paths = ["M 40 40 L 140 40 L 90 120 Z", "M 40 40 C 60 140 120 140 140 40"];
    let kinds = ["linear", "circle", "rect", "shape"];
    let items: Vec<Value> = paths
        .iter()
        .flat_map(|path| kinds.map(|kind| (path, kind)))
        .map(|(path, kind)| {
            json!({"path": path, "gradient": {"kind": kind, "stops": stops}, "shadow": shadow(18), "soft_edge": 3})
        })
        .collect();
    let reply = ok(
        &s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:256", "items": items}),
    );
    let found = shapes(&s, "s:256");
    for (at, address) in reply["created"].as_array().unwrap().iter().enumerate() {
        let shape = found.iter().find(|e| e["id"] == *address).unwrap();
        assert_eq!(shape["shadow"], shadow(18), "{shape:#}");
        assert_eq!(shape["soft_edge"], json!(3.0), "{shape:#}");
        // (a linear one says no kind: it is the one meant without it)
        let kind = shape["gradient"]["kind"].as_str().unwrap_or("linear");
        assert_eq!(Some(&kind), kinds.get(at % 4), "{shape:#}");
        assert!(shape["path"].is_string(), "{shape:#}");
    }

    // an open path with a gradient is not one with neither a line nor a fill
    let hidden = json!({"path": paths[1], "gradient": {"kind": "circle", "stops": stops}, "line": {"color": "none"}});
    let reply = ok(
        &s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:256", "items": [hidden]}),
    );
    assert_eq!(reply["warnings"], json!([]), "{reply:#}");
    // without a fill it stays a line, its shadow the line's
    let line = json!({"path": paths[1], "shadow": shadow(18)});
    let reply = ok(
        &s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:256", "items": [line]}),
    );
    let found = shapes(&s, "s:256");
    let shape = found.iter().find(|e| e["id"] == reply["created"][0]).unwrap();
    assert_eq!(shape["fill"], json!({"kind": "none"}), "{shape:#}");
    assert_eq!(shape["shadow"], shadow(18), "{shape:#}");
}
