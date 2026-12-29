//! One change for many shapes through a host (made-up data): `targets` in `ppt_set_shape` and
//! `ppt_format_text`, `count` and `move` in `ppt_arrange`, and what a reply says did not change:
//! no version, no undo step, the same from a repeat and in a batch; values written from a
//! dataset kept beside a format set again.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use ooxml_session::datasets::DatasetEntry;
use ooxml_session::DocId;
use ooxml_tools::datasets::Dataset;
use ooxml_tools::sources::Cell;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Instant;

/// Slides 256 (a title, a body), 257 and 258, and layouts.
const DECK: &[u8] = include_bytes!("../data/scales-values.pptx");
/// Slide 256: a table (22), connectors glued to shapes, groups, a picture.
const SHAPES: &[u8] = include_bytes!("../../../ooxml-tools-slides/src/shapes/arrange/arrange.pptx");

fn ok(s: &HostSession, name: &str, arguments: Value) -> Value {
    let reply = call(s, name, arguments);
    assert_eq!(reply["ok"], json!(true), "{name}: {reply:#}");
    reply
}

/// The refusal of `name` with `arguments`, which changed nothing.
fn refused(s: &HostSession, name: &str, arguments: Value) -> Value {
    let before = version(s);
    let reply = call(s, name, arguments);
    assert_eq!(reply["ok"], json!(false), "{name}: {reply:#}");
    assert_eq!(version(s), before, "{name}: {reply:#}");
    reply["error"].clone()
}

fn version(s: &HostSession) -> Value {
    ok(s, "describe", json!({"doc": "d1"}))["version"].clone()
}

fn package(s: &HostSession) -> Package {
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap();
    Package::open(Arc::from(saved.data.as_slice()), &Limits::default()).unwrap()
}

/// The deck's parts whose names hold `name`, as text, one after another.
fn part(s: &HostSession, name: &str) -> String {
    let package = package(s);
    let names = package.part_names();
    let names = names.iter().filter(|n| n.contains(name) && !n.contains("_rels"));
    names
        .map(|n| String::from_utf8_lossy(&package.read(n).unwrap().unwrap()).into_owned())
        .collect()
}

/// `count` boxes of 60 x 30 pt on slide 258, ten to a row, 65 pt and 35 pt apart.
fn boxes(s: &HostSession, count: usize) -> Vec<String> {
    let items: Vec<Value> = (0..count)
        .map(|n| {
            let place = json!({"x": 40 + 65 * (n % 10), "y": 60 + 35 * (n / 10), "w": 60, "h": 30});
            json!({"preset": "rect", "text": format!("Area {n}"), "box": place})
        })
        .collect();
    let reply = ok(
        s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:258", "items": items}),
    );
    strings(&reply["created"])
}

fn strings(value: &Value) -> Vec<String> {
    let list = value.as_array().unwrap();
    list.iter().map(|v| v.as_str().unwrap().to_owned()).collect()
}

/// Each shape's left and top on its slide: what `ppt_set_shape` says of a change of
/// nothing (at most 20 at once).
fn places(s: &HostSession, addresses: &[String]) -> Vec<(f64, f64)> {
    let reply = ok(
        s,
        "ppt_set_shape",
        json!({"doc": "d1", "items": [{"targets": addresses}]}),
    );
    assert_eq!(reply["changed"], json!([]));
    let of = |address: &String| {
        let place = &reply["data"]["boxes"][address];
        let of = |edge: &str| place[edge].as_f64().unwrap();
        (of("x"), of("y"))
    };
    addresses.iter().map(of).collect()
}

#[test]
fn one_change_fills_seventeen_shapes_and_is_one_undo_step() {
    let s = session(DECK);
    let ids = boxes(&s, 45);
    let before = part(&s, "slides/slide3.xml");
    let chosen = &ids[..17];
    let change = json!({"doc": "d1", "items": [{"targets": chosen, "fill": "F4B183", "line": {"color": "accent2"}}]});
    let reply = ok(&s, "ppt_set_shape", change.clone());
    assert_eq!(strings(&reply["changed"]), chosen);
    assert_eq!(reply["summary"], json!("Changed 17 shape(s)"));
    assert!(reply.get("unchanged").is_none(), "{reply:#}");
    assert_eq!(part(&s, "slides/slide3.xml").matches("F4B183").count(), 17);
    let undone = ok(&s, "undo", json!({"doc": "d1"}));
    assert_eq!(part(&s, "slides/slide3.xml"), before, "{undone:#}");
    // text the same way: a shape, one paragraph, one run, and cells, each at its address
    let steps = [format!("{}/p0", ids[0]), format!("{}/p0/r0", ids[1]), ids[2].clone()];
    let format = json!({"doc": "d1", "items": [{"targets": steps, "bold": true, "align": "center"}]});
    let reply = ok(&s, "ppt_format_text", format);
    assert_eq!(strings(&reply["changed"]), steps);
    let xml = part(&s, "slides/slide3.xml");
    assert_eq!(xml.matches(r#" b="1""#).count(), 3);
}

#[test]
fn a_call_that_changes_nothing_says_so_and_makes_no_step() {
    let s = session(DECK);
    let ids = boxes(&s, 72);
    let line = json!({"color": "FFFFFF", "width": 1});
    let change = json!({"doc": "d1", "items": [{"targets": ids, "fill": "accent1", "line": line, "w": 58}]});
    let first = ok(&s, "ppt_set_shape", change.clone());
    let again = ok(&s, "ppt_set_shape", change.clone());
    assert_eq!(again["changed"], json!([]));
    assert_eq!(again["version"], first["version"]);
    assert_eq!(
        again["summary"],
        json!("Nothing changed: 72 shape(s) already have what was given; no undo step was made")
    );
    assert_eq!(
        again["unchanged"],
        json!([{"set": ["w", "fill", "line"], "targets": ids}])
    );
    // (boxes of the first 20, and how many more there are)
    assert_eq!(again["data"]["boxes_left_out"], json!(52));
    let size = again["unchanged"].to_string().len();
    assert!(size < 900, "{size} characters");
    // an undo takes back the change that was made, so the same call changes it all again
    ok(&s, "undo", json!({"doc": "d1"}));
    assert_eq!(strings(&ok(&s, "ppt_set_shape", change)["changed"]).len(), 72);

    // text: the first format makes a version, the same one none, not even an id's stamp
    let format = json!({"doc": "d1", "items": [{"targets": &ids[..3], "size": 9, "bold": true, "align": "center",
        "bullet": "bullet", "insets": {"left": 1, "top": 1, "right": 1, "bottom": 1}, "wrap": true}]});
    let first = ok(&s, "ppt_format_text", format.clone());
    let xml = part(&s, "slides/slide3.xml");
    let again = ok(&s, "ppt_format_text", format);
    assert_eq!((&again["version"], &again["changed"]), (&first["version"], &json!([])));
    assert_eq!(
        again["unchanged"],
        json!([{"set": ["bold", "size", "align", "bullet", "insets", "wrap"], "targets": &ids[..3]}])
    );
    assert_eq!(part(&s, "slides/slide3.xml"), xml);
}

#[test]
fn a_part_that_changed_is_told_from_the_part_that_did_not() {
    let s = session(DECK);
    let ids = boxes(&s, 3);
    ok(
        &s,
        "ppt_set_shape",
        json!({"doc": "d1", "items": [{"targets": &ids[..2], "fill": "FF0000"}]}),
    );
    let both = json!({"doc": "d1", "items": [{"targets": ids, "fill": "FF0000", "alt_text": "A tile"},
        {"target": ids[0], "alt_text": "A tile", "x": 40}]});
    let reply = ok(&s, "ppt_set_shape", both);
    assert_eq!(strings(&reply["changed"]), ids);
    assert_eq!(
        reply["unchanged"],
        json!([{"set": ["fill", "x"], "targets": [ids[0]]}, {"set": ["fill"], "targets": [ids[1]]}])
    );
    // judged as written: a colour by another name is a change
    let named = json!({"doc": "d1", "items": [{"target": ids[0], "fill": "accent1"}]});
    ok(&s, "ppt_set_shape", named);
    let theirs = json!({"doc": "d1", "items": [{"targets": ids, "fill": "accent1"}]});
    let reply = ok(&s, "ppt_set_shape", theirs);
    assert_eq!(strings(&reply["changed"]), &ids[1..]);
    assert_eq!(
        reply["summary"],
        json!("Changed 2 shape(s); 1 already had what was given")
    );
    // slides: a background the same way
    let slides = json!({"doc": "d1", "items": [{"targets": ["256", "s:257"], "fill": "EEEEEE"}]});
    let first = ok(&s, "ppt_set_shape", slides.clone());
    assert_eq!(first["changed"], json!(["256 background", "257 background"]));
    let again = ok(&s, "ppt_set_shape", slides);
    assert_eq!(again["version"], first["version"]);
    assert_eq!(
        again["unchanged"][0]["targets"],
        json!(["256 background", "257 background"])
    );
}

#[test]
fn a_repeat_and_a_batch_say_it_too() {
    let s = session(DECK);
    let ids = boxes(&s, 2);
    let change = json!({"doc": "d1", "items": [{"targets": ids, "fill": "accent1"}]});
    let made = ok(&s, "ppt_set_shape", change.clone());
    let kept = ok(&s, "ppt_set_shape", change.clone());
    let repeat = ok(&s, "ppt_set_shape", change.clone());
    for key in ["unchanged", "changed", "version"] {
        assert_eq!(repeat[key], kept[key], "{key}");
    }
    assert_eq!(repeat["unchanged"][0]["targets"], json!(ids));
    assert_eq!(repeat["version"], made["version"]);

    let fill = |fill: &str| json!({"tool": "ppt_set_shape", "arguments": {"doc": "d1", "items": [{"targets": ids, "fill": fill}]}});
    let same = ok(
        &s,
        "batch",
        json!({"ops": [fill("accent1"), fill("accent1")], "detail": "full"}),
    );
    assert_eq!(same["version"], made["version"], "{same:#}");
    let summary = same["summary"].as_str().unwrap();
    assert!(summary.ends_with("No undo step was made"), "{summary}");
    assert_eq!(
        same["data"]["ops"][1]["unchanged"],
        json!([{"set": ["fill"], "targets": ids}])
    );
    // one op that changes makes the batch a step; the other says it changed nothing
    let mixed = ok(
        &s,
        "batch",
        json!({"ops": [fill("accent1"), fill("accent2")], "detail": "full"}),
    );
    assert_eq!(strings(&mixed["changed"]), ids);
    assert!(!mixed["summary"].as_str().unwrap().contains("undo"), "{mixed:#}");
    ok(&s, "undo", json!({"doc": "d1"}));
    assert_eq!(ok(&s, "ppt_set_shape", change)["changed"], json!([]));
}

#[test]
fn a_shape_at_fault_is_named_and_nothing_is_changed() {
    let s = session(DECK);
    let ids = boxes(&s, 3);
    let set = |item: Value| json!({"doc": "d1", "items": [item]});
    let gone = refused(
        &s,
        "ppt_set_shape",
        set(json!({"targets": [ids[0], ids[1], "258.999"], "fill": "accent1"})),
    );
    assert_eq!(
        (&gone["code"], &gone["field"]),
        (&json!("not_found"), &json!("items[0].targets[2]"))
    );
    assert!(gone["message"].as_str().unwrap().contains("258.999"), "{gone}");
    let gone = refused(
        &s,
        "ppt_format_text",
        set(json!({"targets": [ids[0], "258.999/p0"], "bold": true})),
    );
    assert_eq!(gone["field"], json!("items[0].targets[1]"));
    // the way out names the shape in its place
    let row = refused(
        &s,
        "ppt_format_text",
        set(json!({"targets": [ids[0], format!("{}/row0", ids[1])], "bold": true})),
    );
    assert_eq!(row["try_call"]["arguments"]["items"][0]["targets"], json!(&ids[..2]));

    let stacked = refused(
        &s,
        "ppt_set_shape",
        set(json!({"targets": ids, "x": 10, "y": 10, "fill": "accent1"})),
    );
    assert_eq!(stacked["field"], json!("items[0].x"));
    assert!(
        stacked["message"].as_str().unwrap().contains("ppt_arrange"),
        "{stacked}"
    );
    ok(&s, "ppt_set_shape", stacked["try_call"]["arguments"].clone());
    let named = refused(&s, "ppt_set_shape", set(json!({"targets": ids, "name": "Tile"})));
    assert_eq!(named["field"], json!("items[0].name"));
    assert_eq!(
        refused(&s, "ppt_set_shape", set(json!({"targets": []})))["field"],
        json!("items[0].targets")
    );
    let two = refused(
        &s,
        "ppt_set_shape",
        set(json!({"target": "256.2", "targets": ids, "fill": "accent2"})),
    );
    assert_eq!(two["field"], json!("items[0].target"));

    // a list in one string is the list; one piece that is no shape, and it is refused as one
    let list = set(json!({"target": ids.join(","), "x": 50}));
    let reply = ok(&s, "ppt_set_shape", list);
    assert_eq!(strings(&reply["changed"]).len(), 3, "{reply:#}");
    assert!(
        reply["warnings"][0].as_str().unwrap().contains("read as targets"),
        "{reply:#}"
    );
    let odd = refused(
        &s,
        "ppt_set_shape",
        set(json!({"target": format!("{},258.", ids[0]), "x": 60})),
    );
    assert!(odd["message"].as_str().unwrap().contains("a list in targets"), "{odd}");
}

#[test]
fn formats_set_again_leave_the_values_and_their_records() {
    let s = session(DECK);
    let rows = (1..=4).map(|n| vec![Cell::Text(format!("Area {n}")), Cell::Int(n.to_string())]);
    let areas = Dataset::new(vec!["name".into(), "score".into()], rows.collect()).unwrap();
    s.keep_datasets(vec![DatasetEntry::new("areas", Arc::new(areas), None)])
        .unwrap();
    let tiles = json!({"doc": "d1", "slide": "s:258", "from": "d:areas", "text": "{name}\n{score}",
        "grid": {"columns": 4, "gap": 4, "box": {"x": 40, "y": 100, "w": 600, "h": 80}}});
    let ids = strings(&ok(&s, "ppt_tiles", tiles)["created"]);
    let records = part(&s, "tags/");
    assert!(records.contains("areas"), "{records}");
    let format = json!({"doc": "d1", "items": [{"targets": ids, "bold": true, "size": 11}]});
    for changed in [4, 0] {
        assert_eq!(
            strings(&ok(&s, "ppt_format_text", format.clone())["changed"]).len(),
            changed
        );
        assert_eq!(part(&s, "tags/"), records);
    }
    // a copy has its original's value: a scale colours both
    let copies = json!({"doc": "d1", "targets": [ids[3]], "action": "duplicate", "count": 2, "dy": 90});
    let copies = strings(&ok(&s, "ppt_arrange", copies)["created"]);
    let steps: Vec<Value> = (1..=4)
        .map(|n| json!({"value": n, "fill": format!("{n}{n}66CC"), "label": format!("L{n}")}))
        .collect();
    let scale = json!({"targets": ["{{d:areas/*/score}}"], "steps": steps});
    let styled = ok(&s, "style_by_value", json!({"doc": "d1", "scale": scale}));
    let styled = strings(&styled["changed"]);
    assert!(copies.iter().chain(&ids).all(|id| styled.contains(id)), "{styled:?}");
}

#[test]
fn copies_are_made_set_by_set_each_offset_from_the_last() {
    let s = session(DECK);
    let ids = boxes(&s, 2);
    let copy = json!({"doc": "d1", "targets": ids, "action": "duplicate", "count": 3, "dx": 5, "dy": 70});
    let made = strings(&ok(&s, "ppt_arrange", copy)["created"]);
    let (at, from) = (places(&s, &made), places(&s, &ids));
    let expected: Vec<(f64, f64)> = (1..=3)
        .flat_map(|k| {
            from.iter()
                .map(move |(x, y)| (x + 5.0 * f64::from(k), y + 70.0 * f64::from(k)))
        })
        .collect();
    assert_eq!(at, expected);
    // in that order in the shape tree, and the grid takes them so
    let xml = part(&s, "slides/slide3.xml");
    let depth = |id: &String| xml.find(&format!("id=\"{}\"", id.split('.').nth(1).unwrap())).unwrap();
    assert!(
        made.windows(2).all(|pair| depth(&pair[0]) < depth(&pair[1])),
        "{made:?}"
    );
    let grid = json!({"doc": "d1", "targets": made, "action": "grid", "columns": 2, "gap": 0,
        "box": {"x": 0, "y": 0, "w": 100, "h": 90}});
    let laid = ok(&s, "ppt_arrange", grid);
    assert_eq!(laid["data"]["boxes"][&made[3]]["y"], json!(30.0), "{laid:#}");
    ok(&s, "undo", json!({"doc": "d1", "steps": 2}));

    let many = |count: i64, more: (&str, Value)| {
        let mut call = json!({"doc": "d1", "targets": ids, "action": "duplicate", "count": count});
        call[more.0] = more.1;
        call
    };
    let over = refused(&s, "ppt_arrange", many(101, ("dx", json!(0))));
    assert_eq!(
        (&over["field"], &over["valid_options"]),
        (&json!("count"), &json!([100]))
    );
    assert_eq!(
        refused(&s, "ppt_arrange", many(2, ("ref", json!("copy"))))["field"],
        json!("ref")
    );
    assert_eq!(
        refused(&s, "ppt_arrange", many(2, ("action", json!("front"))))["field"],
        json!("count")
    );
}

#[test]
fn shapes_move_together_with_what_is_glued_to_them() {
    let s = session(DECK);
    let ids = boxes(&s, 4);
    let link =
        |from: usize, to: usize| json!({"kind": "straight", "from": {"shape": ids[from]}, "to": {"shape": ids[to]}});
    let lines = json!({"doc": "d1", "slide": "s:258", "items": [link(0, 1), link(2, 3)]});
    let lines = strings(&ok(&s, "ppt_add_connector", lines)["created"]);
    let (boxes_at, lines_at) = (places(&s, &ids), places(&s, &lines));
    let down = |at: &[(f64, f64)]| at.iter().map(|(x, y)| (*x, y + 20.0)).collect::<Vec<_>>();
    // the connectors named after the shapes they join: each lands with them, moved once
    let targets = [ids.clone(), lines.clone()].concat();
    let reply = ok(
        &s,
        "ppt_arrange",
        json!({"doc": "d1", "targets": targets, "action": "move", "dy": 20}),
    );
    assert_eq!(strings(&reply["changed"]), targets);
    assert_eq!(reply["summary"], json!("move: 6 shape(s) by 0, 20 pt"));
    assert_eq!(
        (places(&s, &ids), places(&s, &lines)),
        (down(&boxes_at), down(&lines_at))
    );
    ok(&s, "undo", json!({"doc": "d1"}));
    assert_eq!(places(&s, &lines), lines_at);
    // a connector alone stays on the shapes it is glued to, and the reply says so
    let alone = json!({"doc": "d1", "targets": [lines[0]], "action": "move", "dy": 20});
    let reply = ok(&s, "ppt_arrange", alone);
    assert_eq!((&reply["changed"], places(&s, &lines)), (&json!([]), lines_at));
    assert_eq!(
        reply["unchanged"],
        json!([{"set": ["position"], "targets": [lines[0]]}])
    );
    assert!(
        reply["warnings"][0].as_str().unwrap().contains("stays glued to"),
        "{reply:#}"
    );

    // a group and its member: once, with the group
    let group = json!({"doc": "d1", "targets": &ids[2..], "action": "group"});
    let group = strings(&ok(&s, "ppt_arrange", group)["created"]);
    let both = json!({"doc": "d1", "targets": [ids[2], group[0]], "action": "move", "dx": -10, "dy": 5});
    assert_eq!(ok(&s, "ppt_arrange", both)["changed"], json!(group));
    let (x, y) = boxes_at[2];
    assert_eq!(places(&s, &ids[2..3]), [(x - 10.0, y + 5.0)]);

    let nothing = json!({"doc": "d1", "targets": ids, "action": "move", "dx": 0, "dy": 0});
    let before = version(&s);
    let reply = ok(&s, "ppt_arrange", nothing);
    assert_eq!(reply["version"], before);
    assert!(
        reply["summary"].as_str().unwrap().contains("no undo step was made"),
        "{reply:#}"
    );
    let none = refused(
        &s,
        "ppt_arrange",
        json!({"doc": "d1", "targets": ids, "action": "move"}),
    );
    assert_eq!(
        (&none["field"], &none["valid_options"]),
        (&json!("dy"), &json!(["dx", "dy"]))
    );
}

#[test]
fn every_kind_of_shape_moves_by_the_distance() {
    // a table, a picture, connectors, turned and nested groups, a placeholder, a layout's shape
    let s = session(SHAPES);
    let facts = ok(
        &s,
        "ppt_read_slides",
        json!({"doc": "d1", "slides": ["s:256"], "detail": "geometry"}),
    );
    let shapes = facts["data"].as_array().unwrap();
    let ids: Vec<String> = shapes
        .iter()
        .filter_map(|x| Some(x["id"].as_str()?.to_owned()))
        .collect();
    let before: Vec<_> = ids.chunks(20).flat_map(|c| places(&s, c)).collect();
    ok(
        &s,
        "ppt_arrange",
        json!({"doc": "d1", "targets": ids, "action": "move", "dx": 12, "dy": 7}),
    );
    let after: Vec<_> = ids.chunks(20).flat_map(|c| places(&s, c)).collect();
    for ((id, (x, y)), (nx, ny)) in ids.iter().zip(&before).zip(&after) {
        assert!(
            (nx - x - 12.0).abs() < 0.02 && (ny - y - 7.0).abs() < 0.02,
            "{id}: {x},{y} to {nx},{ny}"
        );
    }
    // slides and layouts in one call
    let two = json!({"doc": "d1", "targets": [ids[0], "L1.2"], "action": "move", "dx": 3});
    assert_eq!(ok(&s, "ppt_arrange", two)["changed"], json!([ids[0], "L1.2"]));
}

/// The times of the largest calls and of one edit beside many shapes, `count` boxes that do not
/// overlap (release mode, by hand):
/// `cargo test --release -p ooxml-oracle --test integration many_shapes_timed -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run by hand"]
fn many_shapes_timed() {
    // the median of `times` calls, in ms: each different, so each changes something
    let timed = |s: &HostSession, times: usize, name: &str, arguments: &dyn Fn(usize) -> Value| {
        let mut took: Vec<f64> = (0..times)
            .map(|n| {
                let arguments = arguments(n);
                let start = Instant::now();
                ok(s, name, arguments);
                start.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        took.sort_by(f64::total_cmp);
        took[times / 2]
    };
    let fill = |n: usize| ["accent1", "accent2"][n % 2];
    for count in [50, 100, 200] {
        let s = session(DECK);
        let ids = boxes(&s, count);
        let one = timed(
            &s,
            9,
            "ppt_set_shape",
            &|n| json!({"doc": "d1", "items": [{"target": ids[7], "w": 40 + n}]}),
        );
        let items = timed(&s, 5, "ppt_set_shape", &|n| {
            let items: Vec<Value> = ids.iter().map(|id| json!({"target": id, "fill": fill(n)})).collect();
            json!({"doc": "d1", "items": items})
        });
        println!("{count} shapes: one edit {one:.1} ms, an item a shape {items:.1}");
        let many = timed(
            &s,
            5,
            "ppt_set_shape",
            &|n| json!({"doc": "d1", "items": [{"targets": ids, "fill": fill(n + 1)}]}),
        );
        let same = timed(
            &s,
            5,
            "ppt_set_shape",
            &|_| json!({"doc": "d1", "items": [{"targets": ids, "fill": fill(1)}]}),
        );
        let moved = timed(
            &s,
            5,
            "ppt_arrange",
            &|n| json!({"doc": "d1", "targets": &ids[..count.min(72)], "action": "move", "dx": ([1, -1][n % 2])}),
        );
        let first = [ids[0].clone()];
        let copies = timed(
            &s,
            3,
            "ppt_arrange",
            &|n| json!({"doc": "d1", "targets": first, "action": "duplicate", "count": count, "dx": 2, "dy": n}),
        );
        println!("  targets {many:.1}, again {same:.1}, move of up to 72 {moved:.1}, {count} copies {copies:.1}");
    }
}
