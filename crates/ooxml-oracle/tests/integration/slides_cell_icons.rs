//! Icons in a table's cells: `ppt_add_picture`'s `items` through a host, on made-up tables. Where
//! they stand and how large, the tile behind one, what ties each to its cell (read back from the
//! saved deck) and what an edit makes of that, all of it in one batch, and the refusals.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use crate::slides_tiles::{ok, part, DECK};
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use ooxml_session::DocId;
use ooxml_slides::cell_bond::CellBond;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::{Deck, ShapeIndex};
use serde_json::{json, Value};
use std::sync::Arc;

/// The blobs `b1`, a square icon, and `b2`, one twice as high as wide.
const ICONS: [&str; 2] = [
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#333" d="M9 16 5 12l-1 1 5 6L21 8l-1-1z"/></svg>"##,
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 32"><path fill="#333" d="M2 2h12v14H4v14H2z"/></svg>"##,
];
/// The table `$t` on the blank slide `$s`: a header and three rows of 12 pt text, 21.6 pt high from
/// 80 down; the first column empty, from 80 to 140 across.
pub const TABLE: &str = r#"
    ppt_add_slide {"layout": "Blank", "ref": "s"}
    ppt_add_table {"slide": "$s", "box": {"x": 80, "y": 80, "w": 360, "h": 80}, "widths": [60, 300], "size": 12,
     "data": [["", "Step"], ["", "Plan"], ["", "Book"], ["", "Load"]], "ref": "t"}"#;
/// White icons on tiles, in its three rows.
pub const MARKS: &str = r#"
    ppt_add_picture {"items": [{"image": "b1", "target": "$t/cell1,0", "fill": "bg1", "tile": {}, "ref": "go1"},
     {"image": "b1", "target": "$t/cell2,0", "fill": "bg1", "tile": {}, "ref": "go2"},
     {"image": "b1", "target": "$t/cell3,0", "fill": "bg1", "tile": {"preset": "ellipse", "fill": "accent2"},
      "alt_text": "Done", "ref": "go3"}]}"#;

/// A session on `deck` with the blobs, after the calls `calls`.
pub fn after(deck: &[u8], calls: &[&str]) -> HostSession {
    let s = session(deck);
    for (svg, name) in ICONS.iter().zip(["b1", "b2"]) {
        let blob = s.add_blob(Arc::from(svg.as_bytes()), "icon.svg", Some("image/svg+xml"));
        assert_eq!(blob.unwrap().to_string(), name);
    }
    calls.iter().for_each(|calls| drop(run(&s, calls)));
    s
}

/// The calls `calls` says, each a tool's name and its arguments but the document.
pub fn read(mut calls: &str) -> Vec<(&str, Value)> {
    let mut read = Vec::new();
    while let Some((tool, rest)) = calls.trim_start().split_once(' ') {
        let mut given = serde_json::Deserializer::from_str(rest).into_iter::<Value>();
        let mut arguments = given.next().unwrap().unwrap();
        calls = &rest[given.byte_offset()..];
        arguments["doc"] = json!("d1");
        read.push((tool, arguments));
    }
    read
}

/// The calls of `calls` made in turn, every one done; the last reply.
pub fn run(s: &HostSession, calls: &str) -> Value {
    let replies = read(calls).into_iter().map(|(tool, arguments)| ok(s, tool, arguments));
    replies.last().unwrap()
}

/// What `reply` says at `path`.
pub fn said<'r>(reply: &'r Value, path: &str) -> &'r Value {
    reply.pointer(path).unwrap_or(&Value::Null)
}

/// The boxes of the reply's pictures: left, top, width and height, points.
fn boxes(reply: &Value) -> String {
    let items = said(reply, "/data/items").as_array().unwrap();
    let side = |item: &Value, side: &str| said(item, &format!("/box/{side}")).to_string();
    let boxes = items
        .iter()
        .map(|item| ["x", "y", "w", "h"].map(|name| side(item, name)).join(" "));
    boxes.collect::<Vec<_>>().join(", ").replace(".0", "")
}

/// The cell each bond on the last slide names, as the deck is saved.
pub fn cells(s: &HostSession) -> String {
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap().data;
    let deck = Deck::read(Package::open(Arc::from(saved), &Limits::default()).unwrap()).unwrap();
    let last = &deck.slides().last().unwrap().part;
    let tree = deck.package().tree(last).unwrap().unwrap();
    let index = ShapeIndex::of_part(tree.root());
    let shapes = index.shapes().iter().filter_map(|at| shape_at(tree.root(), &at.path));
    let named = shapes
        .filter_map(CellBond::of)
        .map(|bond| bond.cell(tree.root(), &index));
    let named = named.map(|cell| cell.map_or("none".to_owned(), |c| format!("{},{}", c.row, c.column)));
    named.collect::<Vec<_>>().join(" ")
}

#[test]
fn icons_stand_in_the_middle_of_their_rows_as_drawn_as_large_as_the_text() {
    let s = after(DECK, &[TABLE]);
    // three lines in the first row, whose stored height stays: drawn it is 50.4 pt high
    let grown = r#"
    ppt_edit_table {"target": "$t", "action": "set_cells", "cells": [{"row": 1, "col": 1, "text": "Plan\nthe\nroute"}]}"#;
    assert_eq!(said(&run(&s, grown), "/data/heights"), &json!([21.6, 21.6, 21.6, 21.6]));
    let reply = run(&s, MARKS);
    assert_eq!(boxes(&reply), "101 117.8 18 18, 101 153.8 18 18, 101 175.4 18 18");
    assert_eq!(said(&reply, "/checks/validate/new"), &json!([]));
    // without a tile as large as the text; of its own proportions; where it is asked to stand
    let bare = r#"
    ppt_add_picture {"items": [{"image": "b2", "target": "$t/cell1,0", "anchor": "left"},
     {"image": "b2", "target": "$t/cell2,0", "anchor": "bottom", "align": "right", "size": 10},
     {"image": "b1", "target": "$t/cell3,0", "anchor": "top_left"}]}"#;
    let reply = run(&s, bare);
    assert_eq!(boxes(&reply), "87.2 120.8 6 12, 127.8 160.9 5 10, 87.2 176.3 12 12");
    assert_eq!(cells(&s), "1,0 2,0 3,0 1,0 2,0 3,0");
}

#[test]
fn a_merged_cell_is_one_place_and_the_least_cell_gives_the_size() {
    let s = after(DECK, &[TABLE]);
    let calls = r#"
    ppt_edit_table {"target": "$t", "action": "merge", "span": {"row": 2, "col": 0, "to_row": 3}}
    ppt_edit_table {"target": "$t", "action": "set_widths", "columns": [0], "sizes": [12]}
    ppt_add_picture {"items": [{"image": "b1", "target": "$t/cell1,1"}, {"image": "b1", "target": "$t/cell3,0"},
     {"image": "b1", "target": "$t/cell1,0", "size": 30}]}"#;
    let reply = run(&s, calls);
    // (a column of 12 pt has 9 pt for an icon, and so has every icon without a size)
    assert_eq!(boxes(&reply), "237.5 107.9 9 9, 81.5 140.3 9 9, 71 97.4 30 30");
    assert_eq!(cells(&s), "1,1 2,0 1,0");
    let told = said(&reply, "/warnings").to_string();
    assert!(
        told.contains("items[2] is larger than") && told.contains("(12 x 21.6 pt)"),
        "{told}"
    );
}

#[test]
fn an_icon_and_its_tile_are_one_group_and_each_is_reached() {
    let s = after(DECK, &[TABLE]);
    let reply = run(&s, MARKS);
    assert_eq!(said(&reply, "/created").as_array().unwrap().len(), 3, "{reply:#}");
    let read = r#"
    ppt_read_slides {"slides": ["$s"], "detail": "geometry"}"#;
    let read = run(&s, read);
    for (name, key, alt, preset) in [
        ("go3", "address", json!("Done"), Value::Null),
        ("go3_icon", "icon", json!("Done"), Value::Null),
        ("go3_tile", "tile", Value::Null, json!("ellipse")),
    ] {
        let address = said(&reply, &format!("/refs/{name}"));
        assert_eq!(said(&reply, &format!("/data/items/2/{key}")), address);
        let shapes = said(&read, "/data").as_array().unwrap();
        let shape = shapes.iter().find(|shape| said(shape, "/id") == address).unwrap();
        assert_eq!(
            (said(shape, "/alt_text"), said(shape, "/preset")),
            (&alt, &preset),
            "{shape:#}"
        );
    }
    // white as ppt_set_shape makes one white: the same SVG and PNG in the deck
    let media = part(&s, "ppt/media");
    let one = r#"
    ppt_add_picture {"slide": "$s", "image": "b1", "box": {"x": 500, "y": 80, "w": 12, "h": 12}, "ref": "one"}
    ppt_set_shape {"items": [{"targets": ["$one"], "fill": "bg1"}]}"#;
    run(&s, one);
    assert!(part(&s, "ppt/media") == media.repeat(2), "its own copy of each");
    let look = r#"
    ppt_set_shape {"items": [{"targets": ["$go2_icon"], "fill": "C00000"}, {"targets": ["$go2_tile"], "fill": "bg2"}]}
    check {"slides": ["$s"], "contrast": 4.5}"#;
    assert_eq!(said(&run(&s, look), "/warnings"), &json!([]));
}

#[test]
fn a_box_holds_an_icon_of_a_size_or_the_tile_that_fills_it() {
    let s = after(DECK, &[TABLE]);
    // (the last as a call of that one picture: it fills the box)
    let calls = r#"
    ppt_add_picture {"slide": "$s", "items": [
     {"image": "b1", "box": {"x": 500, "y": 100, "w": 60, "h": 30}, "tile": {"fill": "accent3"}},
     {"image": "b2", "box": {"x": 500, "y": 100, "w": 60, "h": 30}, "size": 16, "anchor": "right"},
     {"image": "b1", "box": {"x": 500, "y": 100, "w": 60, "h": 30}}]}"#;
    let reply = run(&s, calls);
    assert_eq!(boxes(&reply), "500 100 60 30, 552 107 8 16, 500 100 60 30");
    assert_eq!(cells(&s), "");
}

#[test]
fn a_bond_holds_until_an_edit_takes_its_cell_away() {
    let s = after(DECK, &[TABLE, MARKS]);
    // the last row deleted, and another put in its place, which gets its id
    let replaced = r#"
    ppt_edit_table {"target": "$t", "action": "delete_row", "index": 3}
    ppt_edit_table {"target": "$t", "action": "insert_row", "index": 3}"#;
    run(&s, replaced);
    assert_eq!(cells(&s), "1,0 2,0");
    let moved = r#"
    undo {"steps": 2}
    ppt_edit_table {"target": "$t", "action": "insert_row", "index": 1}
    ppt_edit_table {"target": "$t", "action": "insert_column", "index": 0}
    ppt_arrange {"action": "move", "targets": ["$t"], "dx": 40}"#;
    run(&s, moved);
    assert_eq!(cells(&s), "2,1 3,1 4,1");
    // the copy of an icon alone is tied to nothing, that of the slide as its original
    let copied = r#"
    ppt_arrange {"action": "duplicate", "targets": ["$go1"], "dx": 20}
    ppt_manage_slides {"action": "duplicate", "slide": "$s"}"#;
    run(&s, copied);
    assert_eq!(cells(&s), "2,1 3,1 4,1");
    let deleted = r#"
    undo {}
    ppt_arrange {"action": "delete", "targets": ["$t"]}"#;
    run(&s, deleted);
    assert_eq!(cells(&s), "");
}

#[test]
fn one_batch_makes_the_table_and_its_icons_and_changes_them_and_one_undo_takes_all_back() {
    let s = after(DECK, &[]);
    let before = part(&s, "");
    let change = r#"
    ppt_set_shape {"items": [{"targets": ["$go1"], "alt_text": "Planned"}, {"targets": ["$go2_icon"], "fill": "C00000"}]}
    ppt_edit_table {"target": "$t", "action": "insert_row", "index": 1}"#;
    let calls = [TABLE, MARKS, change].concat();
    let ops = read(&calls)
        .into_iter()
        .map(|(tool, given)| json!({"tool": tool, "arguments": given}));
    let reply = ok(&s, "batch", json!({"ops": ops.collect::<Vec<_>>()}));
    assert_eq!(cells(&s), "2,0 3,0 4,0", "{reply:#}");
    let slide = part(&s, "ppt/slides/slide4.xml");
    assert!(slide.contains(r#"descr="Planned""#) && part(&s, "ppt/media").contains("#C00000"));
    run(&s, "undo {}");
    assert!(part(&s, "") == before, "one step");
}

#[test]
fn icons_a_sample_gives_its_copies_are_tied_to_the_cells_of_their_tables() {
    let copy = r#"
    ppt_manage_slides {"action": "duplicate", "slide": "$s", "ref": "copy"}"#;
    let follow = r#"
    ppt_follow_sample {"sample": "$s", "copies": ["$copy"]}"#;
    let s = after(DECK, &[TABLE, copy, MARKS, follow]);
    assert_eq!(part(&s, "ppt/slides/slide").matches(r#"name="Group "#).count(), 6);
    assert_eq!(cells(&s), "1,0 2,0 3,0", "on the copy, the last slide");
    // the table new to the copy as well
    let first = TABLE.replace("ppt_add_table", &format!("{copy}\n    ppt_add_table"));
    let s = after(DECK, &[&first, MARKS, follow]);
    assert_eq!(cells(&s), "1,0 2,0 3,0");
}

#[test]
fn a_table_of_another_program_gets_the_ids_an_icon_is_tied_by() {
    let s = after(DECK, &[TABLE]);
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap().data;
    let package = Package::open(Arc::from(saved), &Limits::default()).unwrap();
    let name = "/ppt/slides/slide4.xml";
    let own = String::from_utf8(package.read_owned(name).unwrap().unwrap()).unwrap();
    let bare = own
        .replace("a16:rowId", "a16:other")
        .replace(r#"val="10002""#, r#"val="10001""#);
    assert_ne!(bare, own);
    let deck = package.with_bytes(name, Arc::from(bare.into_bytes())).save().unwrap();
    let icons = r#"
    ppt_add_picture {"items": [{"image": "b1", "target": "259.4/cell2,0"}, {"image": "b1", "target": "259.4/cell2,1"}]}"#;
    assert_eq!(cells(&after(&deck, &[icons])), "2,0 2,1");
}

#[test]
fn what_is_no_cell_is_refused_with_the_cells_and_the_call_that_works() {
    let s = after(DECK, &[TABLE]);
    let refused = |item: Value| {
        let reply = call(
            &s,
            "ppt_add_picture",
            json!({"doc": "d1", "slide": "$s", "items": [item]}),
        );
        assert_eq!(said(&reply, "/ok"), &json!(false), "{reply:#}");
        said(&reply, "/error").clone()
    };
    for (target, first, count) in [
        ("", "0,0", 8),
        ("/row2", "2,0", 2),
        ("/col1", "0,1", 4),
        ("/cell9,0", "0,0", 8),
    ] {
        let error = refused(json!({"image": "b1", "target": format!("$t{target}")}));
        let options = said(&error, "/valid_options").as_array().unwrap();
        assert_eq!(
            (options.len(), &options[0]),
            (count, &json!(format!("259.4/cell{first}")))
        );
        let works = said(&error, "/try_call/arguments");
        assert_eq!(said(works, "/items/0/target"), &options[0]);
        ok(&s, "ppt_add_picture", works.clone());
    }
    for (item, field) in [
        (r#"{"image": "b1", "target": "259.5", "tile": {}}"#, ""),
        (
            r#"{"image": "b1", "target": "$t/cell1,0", "box": {"x": 0, "y": 0, "w": 9, "h": 9}}"#,
            "",
        ),
        (
            r#"{"image": "b1", "target": "$t/cell1,0", "anchor": "left", "align": "right"}"#,
            ".anchor",
        ),
        (
            r#"{"image": "b1", "target": "$t/cell1,0", "tile": {"preset": "tile"}}"#,
            ".tile.preset",
        ),
        (r#"{"image": "b1", "target": "$t/cell1,0", "fill": "whitish"}"#, ".fill"),
        (r#"{"image": "b9", "target": "$t/cell1,0"}"#, ".image"),
    ] {
        let error = refused(serde_json::from_str(item).unwrap());
        assert_eq!(said(&error, "/field"), &json!(format!("items[0]{field}")));
        assert!(said(&error, "/valid_options/0").is_string(), "{error:#}");
    }
    // no picture, and one picture's arguments beside `items`, which are said in them
    let none = json!({"doc": "d1", "target": "$t/cell1,0"});
    let beside = json!({"doc": "d1", "anchor": "left", "items": [{"image": "b1", "target": "$t/cell1,0"}]});
    for (given, field, stands) in [
        (none, "items", "104 106.4 12 12"),
        (beside, "anchor", "87.2 106.4 12 12"),
    ] {
        let refused = call(&s, "ppt_add_picture", given);
        assert_eq!(said(&refused, "/error/field"), &json!(field));
        let works = said(&refused, "/error/try_call/arguments").clone();
        assert_eq!(boxes(&ok(&s, "ppt_add_picture", works)), stands);
    }
}
