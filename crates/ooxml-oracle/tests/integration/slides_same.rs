//! Equal differences told once, through a host (made-up data; decision
//! `equal-differences-once-2026-12-26`): `ppt_compare_slides`' entries of several shapes with the
//! one fix that repairs them all as each shape's own fixes did, and a filled tile beside an empty
//! one.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_follow::{ok, package, save, DECK};
use crate::slides_host::{call, session};
use ooxml_host::HostSession;
use serde_json::{json, Value};

const TILES: usize = 13;

fn at(i: usize) -> (usize, usize) {
    (40 + (i % 5) * 180, 60 + (i / 5) * 150)
}

/// `TILES` tiles in the look `look`, `text(i)` in each.
fn tiles(look: &Value, text: &dyn Fn(usize) -> Value) -> Value {
    let tile = |i: usize| {
        let (x, y) = at(i);
        let mut tile =
            json!({"preset": "rect", "name": format!("Tile {i}"), "box": {"x": x, "y": y, "w": 160, "h": 120}});
        tile.as_object_mut().unwrap().extend(look.as_object().unwrap().clone());
        tile.as_object_mut()
            .unwrap()
            .extend(text(i).as_object().unwrap().clone());
        tile
    };
    (0..TILES).map(tile).collect()
}

/// A slide with `shapes`: its address and theirs.
pub(crate) fn slide(s: &HostSession, name: &str, shapes: &Value) -> (String, Vec<String>) {
    ok(s, "ppt_add_slide", json!({"layout": "Blank", "ref": name}));
    let made = ok(
        s,
        "ppt_add_shape",
        json!({"slide": format!("${name}"), "items": shapes}),
    );
    let made: Vec<String> = made["created"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    (format!("s:{}", made[0].split('.').next().unwrap()), made)
}

fn compared(s: &HostSession, slide: &str, reference: &str) -> Value {
    let arguments = json!({"slides": [slide], "reference": {"slide": reference}});
    ok(s, "ppt_compare_slides", arguments)
}

/// The calls a grouped entry's `fix` gives, run.
fn run(s: &HostSession, fix: &Value) {
    for one in fix.as_array().unwrap() {
        ok(s, one["tool"].as_str().unwrap(), json!({"items": one["items"]}));
    }
}

/// Every slide's XML as saved.
fn slides(s: &HostSession) -> Vec<(String, String)> {
    let package = package(&save(s));
    let names = package
        .part_names()
        .into_iter()
        .filter(|n| n.starts_with("ppt/slides/slide"));
    let mut all: Vec<_> = names
        .map(|n| {
            (
                n.clone(),
                String::from_utf8(package.read(&n).unwrap().unwrap().to_vec()).unwrap(),
            )
        })
        .collect();
    all.sort();
    all
}

/// A look of tiles (the sample's where its text is centred) and what gives each its words.
fn the_look(align: &'static str, size: i64) -> (Value, impl Fn(usize) -> Value) {
    let look = if align == "center" {
        json!({"fill": "accent1", "line": {"color": "#1F4E79", "width": 1}, "frame": {"anchor": "middle"},
            "shadow": {"color": "#000000", "blur": 4, "distance": 3, "angle": 45}})
    } else {
        json!({"fill": "#C55A11", "line": {"color": "#404040", "width": 2}, "frame": {"anchor": "top"}})
    };
    let words = move |i: usize| {
        let run = json!({"text": format!("Room {i}"), "size": size});
        json!({"paragraphs": [{"align": align, "runs": [run]}]})
    };
    (look, words)
}

#[test]
fn one_fix_gives_every_tile_what_its_own_fixes_gave_it() {
    let (look, words) = the_look("left", 12);
    let (sample_look, sample_words) = the_look("center", 14);
    let made = || {
        let s = session(DECK);
        let (sample, _) = slide(&s, "sample", &tiles(&sample_look, &sample_words));
        let (copy, ids) = slide(&s, "copy", &tiles(&look, &words));
        (s, sample, copy, ids)
    };
    let (s, sample, copy, ids) = made();
    let found = compared(&s, &copy, &sample);
    let told = found["data"]["shapes"].as_array().unwrap();
    assert_eq!(told.len(), 1, "{found:#}");
    assert_eq!(told[0]["shapes"], json!(ids[..12]));
    assert_eq!(told[0]["more"], json!(1));
    let properties: Vec<&str> = told[0]["differ"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["property"].as_str().unwrap())
        .collect();
    assert_eq!(
        properties,
        ["size", "align", "anchor", "fill", "line", "line_width", "shadow"]
    );
    let fix = &told[0]["fix"];
    let tools: Vec<&str> = fix
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["tool"].as_str().unwrap())
        .collect();
    assert_eq!(tools, ["ppt_format_text", "ppt_set_shape"], "{fix:#}");
    for one in fix.as_array().unwrap() {
        assert_eq!(one["items"].as_array().unwrap().len(), 1, "{one:#}");
        assert_eq!(one["items"][0]["targets"], json!(ids), "every shape is named: {one:#}");
    }
    let summary = found["summary"].as_str().unwrap();
    assert!(
        summary.contains("13 differ") && summary.contains("26 near-miss"),
        "{summary}"
    );
    let shadow = fix[1]["items"][0]["shadow"].clone();
    run(&s, fix);

    // each tile's own fixes, as the reply gave them one by one before
    let (apart, _, _, ids) = made();
    for id in &ids {
        for change in [
            json!({"size": 14}),
            json!({"align": "center"}),
            json!({"anchor": "middle"}),
        ] {
            let mut item = json!({"target": id});
            item.as_object_mut()
                .unwrap()
                .extend(change.as_object().unwrap().clone());
            ok(&apart, "ppt_format_text", json!({"items": [item]}));
        }
        for change in [
            json!({"fill": "accent1"}),
            json!({"line": {"color": "#1F4E79"}}),
            json!({"line": {"width": 1}}),
            json!({"shadow": shadow}),
        ] {
            let mut item = json!({"targets": [id]});
            item.as_object_mut()
                .unwrap()
                .extend(change.as_object().unwrap().clone());
            ok(&apart, "ppt_set_shape", json!({"items": [item]}));
        }
    }
    let (one, own) = (slides(&s), slides(&apart));
    assert_eq!(one.len(), own.len());
    for (one, own) in one.iter().zip(&own) {
        assert_eq!(one, own);
    }
    let again = compared(&s, &copy, &sample);
    assert_eq!(again["data"]["shapes"], json!([]), "{again:#}");
}

#[test]
fn only_equal_differences_are_put_together() {
    let s = session(DECK);
    let words = |i: usize| json!({"text": format!("Room {i}")});
    let (sample, _) = slide(&s, "sample", &tiles(&json!({"fill": "#1F4E79"}), &words));
    let mut shapes = tiles(&json!({"fill": "#C55A11"}), &words);
    shapes[1]["fill"] = json!("#548235"); // another value: its own entry
    shapes[2]["box"]["y"] = json!(63); // one difference more, of its own
    let (copy, ids) = slide(&s, "copy", &shapes);
    let found = compared(&s, &copy, &sample);
    let told = found["data"]["shapes"].as_array().unwrap();
    assert_eq!(told.len(), 3, "{found:#}");
    let shared: Vec<&String> = ids.iter().filter(|id| **id != ids[1]).collect();
    assert_eq!(told[0]["shapes"], json!(shared));
    assert!(told[0].get("more").is_none());
    assert_eq!(told[1]["shape"], json!(ids[1]));
    assert_eq!(
        told[1]["differ"][0]["other"],
        json!([{"value": "#548235", "shapes": [ids[1]]}])
    );
    assert_eq!(told[1]["fix"], Value::Null);
    assert_eq!(told[2]["shape"], json!(ids[2]));
    assert_eq!(told[2]["differ"].as_array().unwrap().len(), 1);
    assert_eq!(told[2]["differ"][0]["property"], json!("y"));
    assert_eq!(
        found["data"]["agree"],
        json!(found["data"]["matched"].as_u64().unwrap() - 13)
    );
}

#[test]
fn more_shapes_than_a_fix_names_are_a_second_entry_with_its_own() {
    let s = session(DECK);
    let many = |fill: &str| -> Value {
        let one = |i: usize| {
            json!({"preset": "rect", "name": format!("Dot {i}"), "fill": fill,
            "box": {"x": 20 + (i % 15) * 60, "y": 20 + (i / 15) * 50, "w": 40, "h": 30}})
        };
        (0..130).map(one).collect()
    };
    let (sample, _) = slide(&s, "sample", &many("#1F4E79"));
    let (copy, _) = slide(&s, "copy", &many("#C55A11"));
    let found = compared(&s, &copy, &sample);
    let told = found["data"]["shapes"].as_array().unwrap();
    let named = |e: &Value| e["fix"][0]["items"][0]["targets"].as_array().unwrap().len();
    let more: Vec<u64> = told.iter().map(|e| e["more"].as_u64().unwrap()).collect();
    assert_eq!(told.iter().map(named).collect::<Vec<_>>(), [100, 30]);
    assert_eq!(more, [88, 18]);
    for entry in told {
        run(&s, &entry["fix"]);
    }
    assert_eq!(compared(&s, &copy, &sample)["data"]["shapes"], json!([]));
}

#[test]
fn fifty_differences_of_their_own_still_need_a_second_page() {
    let s = session(DECK);
    let many = |by: usize| -> Value {
        let one = |i: usize| {
            json!({"preset": "rect", "name": format!("Dot {i}"), "fill": "#1F4E79",
            "box": {"x": 20 + (i % 10) * 90, "y": 20 + (i / 10) * 90, "w": 40 + i, "h": 30 + by}})
        };
        (0..50).map(one).collect()
    };
    let (sample, _) = slide(&s, "sample", &many(0));
    let mut shapes = many(0);
    for i in 0..50 {
        shapes[i]["box"]["w"] = json!(41 + i); // each another width than its sample's
    }
    let (copy, _) = slide(&s, "copy", &shapes);
    let first = compared(&s, &copy, &sample);
    let cursor = first["next_cursor"].as_str().unwrap();
    let rest = ok(
        &s,
        "ppt_compare_slides",
        json!({"slides": [copy], "reference": {"slide": sample}, "cursor": cursor}),
    );
    let listed = |reply: &Value| reply["data"]["shapes"].as_array().unwrap().len();
    assert_eq!((listed(&first), listed(&rest)), (40, 10));
    assert_eq!(rest["next_cursor"], Value::Null);
    // the shapes on few slides only come with the first page
    let only = |reply: &Value| reply["data"].get("only").is_some();
    assert_eq!((only(&first), only(&rest)), (true, false));
}

#[test]
fn a_filled_tile_beside_an_empty_one_is_one_line_either_way() {
    let s = session(DECK);
    let look = json!({"fill": "#1F4E79"});
    let words = |i: usize| json!({"text": format!("Room {i}")});
    // text of spaces only is none, as empty_placeholders counts it
    let none = |i: usize| {
        if i.is_multiple_of(2) {
            json!({})
        } else {
            json!({"text": "  "})
        }
    };
    let (filled, _) = slide(&s, "filled", &tiles(&look, &words));
    let (empty, _) = slide(&s, "empty", &tiles(&look, &none));
    for (here, there, said) in [
        (&filled, &empty, ["empty", "filled"]),
        (&empty, &filled, ["filled", "empty"]),
    ] {
        let found = compared(&s, here, there);
        let told = found["data"]["shapes"].as_array().unwrap();
        assert_eq!(told.len(), 1, "{found:#}");
        let line = json!([{"property": "text", "value": said[0], "other": [{"value": said[1]}]}]);
        assert_eq!(told[0]["differ"], line);
        assert_eq!(told[0].get("fix"), None);
    }
}

#[test]
fn other_paragraph_levels_are_one_line_a_shape() {
    let s = session(DECK);
    let one = |levels: &[i64]| -> Value {
        let paragraph = |level: &i64| json!({"level": level, "runs": [{"text": "Desk", "size": 12 + level}]});
        let paragraphs: Vec<Value> = levels.iter().map(paragraph).collect();
        json!([{"preset": "rect", "name": "List", "box": {"x": 40, "y": 60, "w": 300, "h": 200}, "paragraphs": paragraphs}])
    };
    let (sample, _) = slide(&s, "sample", &one(&[0]));
    let (copy, ids) = slide(&s, "copy", &one(&[0, 1, 2]));
    let found = compared(&s, &copy, &sample);
    let differ = &found["data"]["shapes"][0]["differ"];
    let line = json!({"property": "text", "value": "level 0", "reference": "level 0", "on": 0,
        "other": [{"value": "levels 0, 1, 2", "shapes": [ids[0]]}]});
    assert_eq!(*differ, json!([line]), "{found:#}");
}

#[test]
fn a_reference_is_named_by_its_ref() {
    let s = session(DECK);
    let words = |i: usize| json!({"text": format!("Room {i}")});
    let (sample, _) = slide(&s, "sample", &tiles(&json!({"fill": "#1F4E79"}), &words));
    slide(&s, "copy", &tiles(&json!({"fill": "#1F4E79"}), &words));
    let found = compared(&s, "$copy", "$sample");
    assert_eq!(found["data"]["reference"], json!(sample));
    let unknown = call(
        &s,
        "ppt_compare_slides",
        json!({"doc": "d1", "slides": ["$copy"], "reference": {"slide": "$nowhere"}}),
    );
    assert_eq!(unknown["ok"], json!(false));
}
