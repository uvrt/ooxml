//! Icons tied to a table's cells kept with them through the edits of a host's calls, on made-up tables:
//! where each stands afterwards, what the reply says of it, and that one undo takes both back; what a
//! person did to them in PowerPoint (made here in the saved file); and what `check` tells of those that
//! stand wrong, each `fix` followed.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_cell_icons::{after, run, said, MARKS, TABLE};
use crate::slides_tiles::{ok, part, DECK};
use ooxml_host::HostSession;
use ooxml_opc::{Limits, Package};
use ooxml_session::DocId;
use ooxml_slides::cell_bond::CellBond;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::{Deck, ShapeIndex};
use ooxml_xml::view::{attr, elements, local};
use ooxml_xml::Element;
use serde_json::{json, Value};
use std::sync::Arc;

/// Row 1 made three lines tall: 50.4 pt, 28.8 more.
pub const GROWN: &str = r#"
    ppt_edit_table {"target": "259.4", "action": "set_cells", "cells": [{"row": 1, "col": 1, "text": "Plan\nthe\nroute"}]}"#;
/// Where the icons of [`MARKS`] stand before and after it.
pub const PUT: &str = "1,0 101 103.4 | 2,0 101 125 | 3,0 101 146.6";
const ALONG: &str = "1,0 101 117.8 | 2,0 101 153.8 | 3,0 101 175.4";
const SLIDE: &str = "/ppt/slides/slide4.xml";

fn saved(s: &HostSession) -> Package {
    let saved = s.save(&DocId::parse("d1").unwrap()).unwrap().data;
    Package::open(Arc::from(saved), &Limits::default()).unwrap()
}

/// Each icon tied to a cell of the last slide as the deck is saved: the cell, and its left and top.
pub fn icons(s: &HostSession) -> String {
    fn offset(shape: &Element) -> Option<(f64, f64)> {
        let of = |e: &Element, name: &str| attr(e, name)?.parse::<f64>().ok().map(|emu| emu / 12_700.0);
        let own = (local(shape) == "off")
            .then(|| Some((of(shape, "x")?, of(shape, "y")?)))
            .flatten();
        own.or_else(|| elements(shape).find_map(offset))
    }
    let deck = Deck::read(saved(s)).unwrap();
    let tree = deck
        .package()
        .tree(&deck.slides().last().unwrap().part)
        .unwrap()
        .unwrap();
    let index = ShapeIndex::of_part(tree.root());
    let shapes = index.shapes().iter().filter_map(|at| shape_at(tree.root(), &at.path));
    let icons = shapes.filter_map(|shape| {
        let cell = CellBond::of(shape)?.cell(tree.root(), &index);
        let (x, y) = offset(shape)?;
        let cell = cell.map_or("gone".to_owned(), |cell| format!("{},{}", cell.row, cell.column));
        Some(format!(
            "{cell} {} {}",
            (x * 10.0).round() / 10.0,
            (y * 10.0).round() / 10.0
        ))
    });
    icons.collect::<Vec<_>>().join(" | ")
}

/// A session on the deck of `s` as it is saved, its last slide changed by `change` as a person would.
fn person(s: &HostSession, change: impl FnOnce(String) -> String) -> HostSession {
    let package = saved(s);
    let own = String::from_utf8(package.read_owned(SLIDE).unwrap().unwrap()).unwrap();
    let changed = change(own.clone());
    assert_ne!(changed, own);
    let deck = package
        .with_bytes(SLIDE, Arc::from(changed.into_bytes()))
        .save()
        .unwrap();
    after(&deck, &[])
}

/// The slide `xml` with the shape `id` moved by `(dx, dy)` points.
fn moved(xml: &str, id: u32, (dx, dy): (i64, i64)) -> String {
    let shape = xml.find(&format!(r#"<p:cNvPr id="{id}""#)).unwrap();
    let from = shape + xml[shape..].find(r#"<a:off x=""#).unwrap();
    let to = from + xml[from..].find("/>").unwrap();
    let numbers: Vec<i64> = xml[from..to].split('"').filter_map(|n| n.parse().ok()).collect();
    let (x, y) = (numbers[0] + dx * 12_700, numbers[1] + dy * 12_700);
    format!(r#"{}<a:off x="{x}" y="{y}"{}"#, &xml[..from], &xml[to..])
}

#[test]
fn icons_stay_in_the_middle_of_their_rows_and_one_undo_takes_both_back() {
    let s = after(DECK, &[TABLE, MARKS]);
    let before = part(&s, "");
    assert_eq!(icons(&s), PUT);
    let reply = run(&s, GROWN);
    assert_eq!(icons(&s), ALONG);
    let along = json!([{"table": "259.4", "moved_along": ["259.5", "259.8", "259.11"]}]);
    assert_eq!(said(&reply, "/checks/icons"), &along);
    // (what the call was not asked for is not what it changed)
    assert_eq!(said(&reply, "/changed"), &json!(["259.4", "259.4/cell1,1"]));
    run(&s, "undo {}");
    assert!(part(&s, "") == before, "one step");
    run(&s, r#"undo {"redo": true}"#);
    assert_eq!(icons(&s), ALONG);
    // saved, opened again and edited: the text of one line again
    let s = after(&saved(&s).save().unwrap(), &[]);
    let shorter = r#"
    ppt_set_text {"items": [{"target": "259.4/cell1,1", "text": "Plan"}]}"#;
    run(&s, shorter);
    assert_eq!(icons(&s), PUT);
}

#[test]
fn icons_follow_rows_put_in_and_go_with_those_taken_out() {
    let s = after(DECK, &[TABLE, MARKS]);
    let reply = run(
        &s,
        r#"ppt_edit_table {"target": "$t", "action": "insert_row", "index": 1}"#,
    );
    assert_eq!(icons(&s), "2,0 101 125 | 3,0 101 146.6 | 4,0 101 168.2", "{reply:#}");
    let reply = run(
        &s,
        r#"ppt_edit_table {"target": "$t", "action": "delete_row", "index": 3}"#,
    );
    assert_eq!(icons(&s), "2,0 101 125 | 3,0 101 146.6");
    assert_eq!(said(&reply, "/removed"), &json!(["259.8"]));
    let gone = json!([{"table": "259.4", "moved_along": ["259.11"], "deleted_with_cell": ["259.8"]}]);
    assert_eq!(said(&reply, "/checks/icons"), &gone);
    // the table moved alone, moved with its icons, its columns; a call that takes one off it lets it go
    run(
        &s,
        r#"ppt_arrange {"action": "move", "targets": ["$t"], "dx": 40, "dy": 10}"#,
    );
    assert_eq!(icons(&s), "2,0 141 135 | 3,0 141 156.6");
    let both = r#"
    ppt_arrange {"action": "move", "targets": ["$t", "$go1", "$go3"], "dx": -40, "dy": -10}"#;
    assert_eq!(said(&run(&s, both), "/checks/icons"), &Value::Null);
    assert_eq!(icons(&s), "2,0 101 125 | 3,0 101 146.6");
    run(
        &s,
        r#"ppt_edit_table {"target": "$t", "action": "set_widths", "columns": [0], "sizes": [80]}"#,
    );
    assert_eq!(icons(&s), "2,0 111 125 | 3,0 111 146.6");
    let apart = r#"
    ppt_set_shape {"items": [{"targets": ["$t"], "x": 100}, {"targets": ["$go1"], "x": 600}]}"#;
    let reply = run(&s, apart);
    let told = json!([{"table": "259.4", "moved_along": ["259.11"], "let_go": ["259.5"]}]);
    assert_eq!(
        (said(&reply, "/checks/icons"), icons(&s).as_str()),
        (&told, "3,0 131 146.6")
    );
    run(&s, r#"ppt_arrange {"action": "delete", "targets": ["$t"]}"#);
    assert_eq!(icons(&s), "");
}

#[test]
fn an_icon_stays_with_a_merged_cell_and_two_in_one_stay_apart() {
    let merge = r#"
    ppt_edit_table {"target": "$t", "action": "merge", "span": {"row": 1, "col": 0, "to_row": 2}}"#;
    let first = r#"
    ppt_add_picture {"items": [{"image": "b1", "target": "$t/cell1,0", "tile": {}}]}"#;
    let s = after(DECK, &[TABLE, merge, first, GROWN]);
    assert_eq!(icons(&s), "1,0 101 128.6", "in the middle of both rows");
    // its first row goes, and the cell lives on
    run(
        &s,
        r#"ppt_edit_table {"target": "$t", "action": "delete_row", "index": 1}"#,
    );
    assert_eq!(icons(&s), "1,0 101 103.4");
    run(
        &s,
        r#"ppt_edit_table {"target": "$t", "action": "delete_row", "index": 1}"#,
    );
    assert_eq!(icons(&s), "");
    // two with an icon each merged: neither moves until their rows do; parted, each is in its own
    let s = after(DECK, &[TABLE, MARKS, merge]);
    assert_eq!(icons(&s), PUT);
    run(&s, GROWN);
    assert_eq!(icons(&s), "1,0 101 117.8 | 2,0 101 139.4 | 3,0 101 175.4");
    let split = r#"
    ppt_edit_table {"target": "$t", "action": "split", "span": {"row": 1, "col": 0}}"#;
    run(&s, split);
    assert_eq!(icons(&s), ALONG);
}

#[test]
fn a_place_chosen_by_hand_is_kept_and_an_icon_moved_out_is_let_go() {
    let s = after(DECK, &[TABLE, MARKS]);
    // 5 pt right and 3 down in its cell, and out of its cell
    let s = person(&s, |xml| moved(&moved(&xml, 8, (5, 3)), 11, (0, 60)));
    let reply = run(&s, GROWN);
    assert_eq!(icons(&s), "1,0 101 117.8 | 2,0 106 156.8");
    let told = json!([{"table": "259.4", "moved_along": ["259.5", "259.8"], "let_go": ["259.11"]}]);
    assert_eq!(said(&reply, "/checks/icons"), &told);
    let reply = run(
        &s,
        r#"ppt_edit_table {"target": "259.4", "action": "delete_row", "index": 1}"#,
    );
    assert_eq!(icons(&s), "1,0 106 106.4", "{reply:#}");
    // (a person's rows: the icons stayed as they were put, and follow at the next edit)
    let s = after(DECK, &[TABLE, MARKS]);
    let s = person(&s, |xml| moved(&xml, 4, (40, 10)));
    run(&s, GROWN);
    assert_eq!(icons(&s), "1,0 141 127.8 | 2,0 141 163.8 | 3,0 141 185.4");
}

#[test]
fn a_new_row_under_the_id_of_one_a_person_took_out_has_not_its_icon() {
    let without = |row: usize| {
        move |xml: String| {
            let (from, to) = (xml.match_indices("<a:tr ").nth(row).unwrap().0, "</a:tr>");
            let end = from + xml[from..].find(to).unwrap() + to.len();
            [&xml[..from], &xml[end..]].concat()
        }
    };
    let s = person(&after(DECK, &[TABLE, MARKS]), without(3));
    assert_eq!(icons(&s), "1,0 101 103.4 | 2,0 101 125 | gone 101 146.6");
    let icons_told = |s: &HostSession| said(&run(s, r#"check {"slides": ["s:259"]}"#), "/data/icons").clone();
    let gone = json!({"icon": "259.11", "gone": true, "fix": "ppt_arrange delete 259.11"});
    assert_eq!(icons_told(&s), json!([gone]));
    let reply = run(&s, r#"ppt_edit_table {"target": "259.4", "action": "insert_row"}"#);
    assert!(part(&s, "slides/slide4.xml").matches(r#"val="10004""#).count() == 1);
    assert_eq!(
        said(&reply, "/checks/icons"),
        &json!([{"table": "259.4", "let_go": ["259.11"]}])
    );
    assert_eq!(icons(&s), "1,0 101 103.4 | 2,0 101 125");
    // the second taken out: the third stayed where it was
    let s = person(&after(DECK, &[TABLE, MARKS]), without(2));
    let gone = json!({"icon": "259.8", "gone": true, "fix": "ppt_arrange delete 259.8"});
    let stayed = json!({"icon": "259.11", "cell": "259.4/cell2,0", "off": 21.6, "fix": "ppt_arrange align 259.11 to 259.4/cell2,0"});
    assert_eq!(icons_told(&s), json!([gone, stayed]));
    fixed(&s, &icons_told(&s));
    assert_eq!(
        (icons_told(&s), icons(&s).as_str()),
        (Value::Null, "1,0 101 103.4 | 2,0 101 125")
    );
}

/// The `fix` of each of `told` called.
fn fixed(s: &HostSession, told: &Value) {
    for fix in told
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["fix"].as_str().unwrap())
    {
        let mut words = fix.splitn(3, ' ');
        let (tool, target, given) = (words.next().unwrap(), words.next().unwrap(), words.next().unwrap());
        let mut item = json!({"targets": [target]});
        for (name, value) in given.split(' ').filter_map(|word| word.split_once('=')).take(4) {
            item[name] = serde_json::from_str(value).unwrap_or_default();
        }
        let arguments = match tool {
            "ppt_arrange" => {
                let words: Vec<&str> = given.split(' ').collect();
                let mut arguments = json!({"doc": "d1", "action": target, "targets": [words[0]]});
                for word in &words[1..] {
                    match word.split_once('=') {
                        Some((name, value)) => arguments[name] = json!(value),
                        None if *word != "to" => arguments["to"] = json!(word),
                        None => {}
                    }
                }
                arguments
            }
            "ppt_set_shape" => json!({"doc": "d1", "items": [item]}),
            _ => {
                let insets: Value = serde_json::from_str(given.trim_start_matches("insets=")).unwrap();
                json!({"doc": "d1", "items": [{"target": target, "insets": insets}]})
            }
        };
        ok(s, tool, arguments);
    }
}

#[test]
fn a_batch_and_a_theme_say_once_what_moved() {
    let s = after(DECK, &[TABLE, MARKS]);
    let write = |row: usize, text: &str| {
        let cells = json!([{"row": row, "col": 1, "text": text}]);
        json!({"tool": "ppt_edit_table", "arguments": {"doc": "d1", "target": "259.4", "action": "set_cells", "cells": cells}})
    };
    let mut ops = vec![
        write(1, "Plan\nthe route"),
        write(1, "Plan"),
        write(2, "Book\nthe boats"),
        write(3, "Load\nand leave"),
    ];
    ops.push(json!({"tool": "ppt_edit_table", "arguments": {"doc": "d1", "target": "259.4", "action": "delete_row", "index": 1}}));
    let reply = ok(&s, "batch", json!({"ops": ops}));
    let told = json!([{"table": "259.4", "moved_along": ["259.8", "259.11"], "deleted_with_cell": ["259.5"]}]);
    assert_eq!(said(&reply, "/checks/icons"), &told);
    assert_eq!(said(&reply, "/removed"), &json!(["259.5"]));
    // twelve slides whose text another face wraps
    let one = r#"
    ppt_edit_table {"target": "$t", "action": "set_cells", "cells": [{"row": 1, "col": 1, "text": "Plan the route along the coast of the north"}]}"#;
    let copies = r#"
    ppt_manage_slides {"action": "duplicate", "slide": "$s"}"#
        .repeat(11);
    let s = after(DECK, &[TABLE, one, MARKS, &copies]);
    assert_eq!(icons(&s), PUT);
    let theme = r#"
    ppt_set_theme {"fonts": {"major": "Courier New", "minor": "Courier New"}}"#;
    let reply = run(&s, theme);
    let tables = said(&reply, "/checks/icons").as_array().unwrap();
    let first = json!({"table": "259.4", "moved_along": ["259.5", "259.8", "259.11"]});
    assert_eq!((tables.len(), &tables[0]), (10, &first));
    assert_eq!(said(&reply, "/checks/icons_left_out"), &json!(2));
    assert_eq!(
        icons(&s),
        "1,0 101 110.6 | 2,0 101 139.4 | 3,0 101 161",
        "the last of them"
    );
}

#[test]
fn check_tells_icons_off_their_rows_with_the_call_that_puts_them_right() {
    let told = |s: &HostSession| {
        let reply = run(s, r#"check {"slides": ["s:259"]}"#);
        (
            said(&reply, "/data/icons").clone(),
            said(&reply, "/data/misaligned").clone(),
        )
    };
    // four nobody tied, in the middle of their rows as those were; then the first row grows
    let by_hand = |left: f64| {
        let item = |row: usize| {
            let y = 84.8 + 21.6 * row as f64;
            json!({"image": "b1", "box": {"x": left, "y": y, "w": 12, "h": 12}})
        };
        let items: Vec<Value> = (1..4).map(item).collect();
        format!("ppt_add_picture {}", json!({"slide": "$s", "items": items}))
    };
    let s = after(DECK, &[TABLE, &by_hand(104.0)]);
    assert_eq!(told(&s).0, Value::Null);
    run(&s, GROWN);
    let off = |icon: u32, row: usize, off: f64| {
        let (icon, cell) = (format!("259.{icon}"), format!("259.4/cell{row},0"));
        let fix = format!("ppt_arrange align {icon} to {cell}");
        json!({"icon": icon, "cell": cell, "off": off, "fix": fix})
    };
    let (found, _) = told(&s);
    assert_eq!(found, json!([off(5, 1, -14.4), off(6, 2, -28.8), off(7, 3, -28.8)]));
    fixed(&s, &found);
    assert_eq!(told(&s).0, Value::Null);
    // (tied by it: they follow the row back)
    run(&s, &GROWN.replace("Plan\\nthe\\nroute", "Plan"));
    assert_eq!(icons(&s), "1,0 104 106.4 | 2,0 104 128 | 3,0 104 149.6");
    // at the left of their cells they stay there
    let s = after(DECK, &[TABLE, &by_hand(84.0), GROWN]);
    let (found, _) = told(&s);
    let fix = json!("ppt_arrange align 259.5 to 259.4/cell1,0 edge=middle");
    assert_eq!(said(&found, "/0/fix"), &fix);
    fixed(&s, &found);
    assert_eq!(told(&s).0, Value::Null);
    assert_eq!(icons(&s), "1,0 84 120.8 | 2,0 84 156.8 | 3,0 84 178.4");
    // as high as the first line of each row is a choice, and so is a picture over the table
    let choice = r#"
    ppt_add_picture {"slide": "$s", "items": [{"image": "b1", "box": {"x": 180, "y": 90, "w": 90, "h": 90}}]}"#;
    assert_eq!(told(&after(DECK, &[TABLE, GROWN, choice])).0, Value::Null);
    // one tied moved by a tool, one larger than its row, those over the text of their cells
    let moved = r#"
    ppt_set_shape {"items": [{"targets": ["$go2"], "y": 128}]}"#;
    let s = after(DECK, &[TABLE, MARKS, moved]);
    let (found, misaligned) = told(&s);
    assert_eq!((&found, &misaligned), (&json!([off(8, 2, 3.0)]), &Value::Null));
    fixed(&s, &found);
    assert_eq!(told(&s).0, Value::Null);
    let large = r#"
    ppt_edit_table {"target": "$t", "action": "set_cells", "cells": [
     {"row": 3, "col": 1, "text": "FULL"}]}
    ppt_add_picture {"items": [{"image": "b1", "target": "$t/cell1,0", "size": 30},
     {"image": "b1", "target": "$t/cell2,1", "anchor": "left"}, {"image": "b1", "target": "$t/cell3,1", "anchor": "left"}]}"#;
    // (lines that leave no room at their end)
    let s = after(DECK, &[TABLE, &large.replace("FULL", &"to a ".repeat(40))]);
    let (found, _) = told(&s);
    let insets = r#"insets={"left": 22.8, "top": 3.6, "right": 7.2, "bottom": 3.6}"#;
    let expected = json!([
        {"icon": "259.5", "cell": "259.4/cell1,0", "larger": true, "fix": "ppt_set_shape 259.5 x=101.9 y=104.3 w=16.2 h=16.2"},
        {"icon": "259.6", "cell": "259.4/cell2,1", "over_text": 12.0, "fix": "ppt_set_shape 259.6 x=420.8"},
        {"icon": "259.7", "cell": "259.4/cell3,1", "over_text": 12.0, "fix": format!("ppt_format_text 259.4/cell3,1 {insets}")},
    ]);
    assert_eq!(found, expected);
    fixed(&s, &found);
    assert_eq!(told(&s).0, Value::Null);
}

#[test]
fn an_icon_in_a_group_with_other_shapes_stays_and_is_told_where_that_is_wrong() {
    let group = r#"
    ppt_add_shape {"slide": "$s", "items": [{"preset": "ellipse", "box": {"x": 20, "y": 150, "w": 9, "h": 9}, "ref": "dot"}]}
    ppt_arrange {"action": "group", "targets": ["$go3", "$dot"]}"#;
    let told = |s: &HostSession| said(&run(s, r#"check {"slides": ["s:259"]}"#), "/data/icons").clone();
    let s = after(DECK, &[TABLE, MARKS, group]);
    assert_eq!(told(&s), Value::Null, "it stands right");
    let reply = run(&s, GROWN);
    let along = json!([{"table": "259.4", "moved_along": ["259.5", "259.8"]}]);
    assert_eq!(said(&reply, "/checks/icons"), &along);
    let found = told(&s);
    let fix = "ppt_arrange align 259.11 to 259.4/cell3,0";
    assert_eq!(
        found,
        json!([{"icon": "259.11", "cell": "259.4/cell3,0", "off": -28.8, "fix": fix}])
    );
    fixed(&s, &found);
    assert_eq!(told(&s), Value::Null);
    // its row goes, and it with that; the group's other shape stays
    let reply = run(
        &s,
        r#"ppt_edit_table {"target": "$t", "action": "delete_row", "index": 3}"#,
    );
    assert_eq!(said(&reply, "/removed"), &json!(["259.11"]));
    assert!(part(&s, "slides/slide4.xml").contains(r#"prst="ellipse""#));
}

#[test]
fn a_copy_that_follows_its_sample_keeps_its_icons_in_its_own_rows() {
    let copy = r#"
    ppt_manage_slides {"action": "duplicate", "slide": "$s", "ref": "copy"}"#;
    let s = after(DECK, &[TABLE, MARKS, copy]);
    run(&s, &GROWN.replace("259.4", "260.4"));
    assert_eq!(icons(&s), ALONG, "on the copy, the last slide");
    // the sample's table goes 40 pt right and 10 down with its icons, whose rows are lower than the copy's
    let moved = r#"
    ppt_arrange {"action": "move", "targets": ["$t"], "dx": 40, "dy": 10}"#;
    run(&s, moved);
    let follow = r#"
    ppt_follow_sample {"sample": "$s", "copies": ["$copy"]}"#;
    run(&s, follow);
    assert_eq!(icons(&s), "1,0 141 127.8 | 2,0 141 163.8 | 3,0 141 185.4");
    // icons the sample gets after its copy was made, whose first row is taller already
    let s = after(DECK, &[TABLE, copy, &GROWN.replace("259.4", "260.4"), MARKS]);
    let reply = run(&s, follow);
    assert_eq!(icons(&s), ALONG);
    assert_eq!(said(&reply, "/checks/icons"), &Value::Null, "they are listed as added");
    run(&s, follow);
    assert_eq!(icons(&s), ALONG, "and stay there");
}
