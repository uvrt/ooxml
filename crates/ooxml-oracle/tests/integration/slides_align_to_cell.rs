//! `ppt_arrange` align with a table's cell or row as `to`, through a host on made-up tables: where a shape
//! goes, that it is tied there and moves along from then on, what the reply says of it, what is not tied and
//! what is refused; a table and its icons duplicated as targets of their own; and the cell
//! `ppt_read_slides` names.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_cell_icons::{after, run, said, MARKS, TABLE};
use crate::slides_host::call;
use crate::slides_icons_follow::{icons, GROWN, PUT};
use crate::slides_tiles::{ok, part, DECK};
use serde_json::{json, Value};

/// Three icons of 12 pt placed by their boxes: beside the table, under its first column and under its
/// second.
const LOOSE: &str = r#"
    ppt_add_picture {"slide": "$s", "items": [
     {"image": "b1", "box": {"x": 500, "y": 90, "w": 12, "h": 12}, "ref": "a"},
     {"image": "b1", "box": {"x": 104, "y": 200, "w": 12, "h": 12}, "ref": "b"},
     {"image": "b1", "box": {"x": 300, "y": 210, "w": 12, "h": 12}, "ref": "c"}]}"#;
/// The first column 80 pt wide, 20 more.
const WIDER: &str = r#"
    ppt_edit_table {"target": "$t", "action": "set_widths", "columns": [0], "sizes": [80]}"#;

#[test]
fn a_shape_goes_to_the_middle_of_its_cell_and_moves_with_it_from_then_on() {
    let s = after(DECK, &[TABLE, LOOSE]);
    let before = part(&s, "");
    let reply = run(
        &s,
        r#"ppt_arrange {"action": "align", "targets": ["$a"], "to": "$t/cell2,0"}"#,
    );
    assert_eq!(icons(&s), "2,0 104 128");
    assert_eq!(said(&reply, "/changed"), &json!(["259.5"]));
    assert_eq!(said(&reply, "/data/cells"), &json!({"259.5": "259.4/cell2,0"}));
    assert_eq!(said(&reply, "/data/not_tied"), &Value::Null);
    assert_eq!(said(&reply, "/checks/validate/new"), &json!([]));
    run(&s, "undo {}");
    assert!(part(&s, "") == before, "one step");
    run(&s, r#"undo {"redo": true}"#);
    // several in one row, each in the column it is over
    let row = r#"
    ppt_arrange {"action": "align", "targets": ["$b", "$c"], "to": "$t/row3"}"#;
    let reply = run(&s, row);
    let cells = json!({"259.6": "259.4/cell3,0", "259.7": "259.4/cell3,1"});
    assert_eq!(said(&reply, "/data/cells"), &cells);
    assert_eq!(icons(&s), "2,0 104 128 | 3,0 104 149.6 | 3,1 300 149.6");
    let again = run(&s, row);
    assert_eq!(said(&again, "/changed"), &json!([]), "{again:#}");
    run(&s, GROWN);
    assert_eq!(icons(&s), "2,0 104 156.8 | 3,0 104 178.4 | 3,1 300 178.4");
    // (the third as far from the middle of its cell as it was)
    run(&s, WIDER);
    assert_eq!(icons(&s), "2,0 114 156.8 | 3,0 114 178.4 | 3,1 320 178.4");
    run(
        &s,
        r#"ppt_edit_table {"target": "$t", "action": "delete_row", "index": 3}"#,
    );
    assert_eq!(icons(&s), "2,0 114 156.8");
}

#[test]
fn an_edge_of_a_cell_keeps_the_other_way_where_the_shape_is_in_the_cell() {
    let s = after(DECK, &[TABLE, LOOSE]);
    let align = |edge: &str, cell: &str| {
        let given =
            json!({"doc": "d1", "action": "align", "targets": ["$a"], "edge": edge, "to": format!("$t/{cell}")});
        ok(&s, "ppt_arrange", given);
        icons(&s)
    };
    assert_eq!(align("left", "cell2,0"), "2,0 80 128", "it was in no row of the table");
    assert_eq!(align("middle", "cell3,0"), "3,0 80 149.6");
    assert_eq!(align("bottom", "row1"), "1,0 80 111.2");
    // an icon `ppt_add_picture` put there is left as it is: no version, no step to undo
    let s = after(DECK, &[TABLE, MARKS]);
    let (before, last) = (part(&s, ""), run(&s, r#"check {"slides": ["$s"]}"#));
    let same = r#"
    ppt_arrange {"action": "align", "targets": ["$go2"], "to": "$t/cell2,0"}"#;
    let reply = run(&s, same);
    assert_eq!(
        (said(&reply, "/changed"), said(&reply, "/version")),
        (&json!([]), said(&last, "/version"))
    );
    assert!(part(&s, "") == before);
    // one that stands at a side of its cell stands there still when it is put right
    let left = r#"
    ppt_add_picture {"items": [{"image": "b1", "target": "$t/cell1,0", "anchor": "left", "ref": "a"}]}
    ppt_set_shape {"items": [{"targets": ["$a"], "y": 103}]}
    ppt_arrange {"action": "align", "targets": ["$a"], "to": "$t/cell1,0", "edge": "middle"}"#;
    let s = after(DECK, &[TABLE, left]);
    assert_eq!(icons(&s), "1,0 87.2 106.4");
    run(&s, WIDER);
    assert_eq!(icons(&s), "1,0 87.2 106.4");
}

#[test]
fn what_is_not_tied_is_moved_and_told_and_a_group_is_tied_as_one() {
    let group = r#"
    ppt_add_shape {"slide": "$s", "items": [
     {"preset": "ellipse", "box": {"x": 500, "y": 90, "w": 10, "h": 10}, "ref": "dot"},
     {"preset": "ellipse", "box": {"x": 520, "y": 90, "w": 10, "h": 10}, "ref": "other"}]}
    ppt_arrange {"action": "group", "targets": ["$dot", "$other"], "ref": "pair"}"#;
    let s = after(DECK, &[TABLE, group]);
    let member = r#"
    ppt_arrange {"action": "align", "targets": ["$dot"], "to": "$t/cell1,0"}"#;
    let reply = run(&s, member);
    assert_eq!(icons(&s), "");
    assert_eq!(said(&reply, "/data/not_tied"), said(&reply, "/changed"));
    assert!(said(&reply, "/data/not_tied_note").is_string(), "{reply:#}");
    run(&s, "undo {}");
    let whole = r#"
    ppt_arrange {"action": "align", "targets": ["$pair"], "to": "$t/cell1,1"}"#;
    run(&s, whole);
    assert_eq!(icons(&s), "1,1 275 107.4");
    // shapes one call puts on each other
    let row = r#"
    ppt_arrange {"action": "align", "targets": ["$b", "$c", "$a"], "to": "$t/row3"}"#;
    let on = |at: [u32; 3]| {
        let moved =
            json!([{"targets": ["$a"], "x": at[0]}, {"targets": ["$b"], "x": at[1]}, {"targets": ["$c"], "x": at[2]}]);
        let s = after(
            DECK,
            &[TABLE, LOOSE, &format!("ppt_set_shape {}", json!({ "items": moved }))],
        );
        (
            said(&run(&s, row), "/warnings").clone(),
            said(&run(&s, row), "/warnings").clone(),
        )
    };
    let told = json!(["3 shapes lie on each other in 259.4/cell3,1: 259.6, 259.7, 259.5"]);
    assert_eq!(on([300, 300, 306]), (told, json!([])), "once");
    let told = json!(["2 shapes lie on each other in 259.4/cell3,0: 259.6, 259.5"]);
    assert_eq!(on([104, 104, 300]).0, told);
    assert_eq!(on([84, 96, 300]).0, json!([]), "beside each other in one cell");
    // a row of which the shape is in no column
    let s = after(DECK, &[TABLE, LOOSE]);
    let beside = r#"
    ppt_arrange {"action": "align", "targets": ["$a"], "to": "$t/row1"}"#;
    assert_eq!(said(&run(&s, beside), "/data/not_tied"), &json!(["259.5"]));
    assert_eq!(icons(&s), "");
}

#[test]
fn what_is_no_place_to_align_to_is_refused_with_those_there_are() {
    let s = after(DECK, &[TABLE, LOOSE]);
    let refused = |more: Value| {
        let mut given = json!({"doc": "d1", "action": "align", "targets": ["$a"]});
        given.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let reply = call(&s, "ppt_arrange", given);
        assert_eq!(said(&reply, "/ok"), &json!(false), "{reply:#}");
        said(&reply, "/error").clone()
    };
    for (to, first, count) in [
        ("$t", "0,0", 8),
        ("$t/row9", "0,0", 8),
        ("$t/col1", "0,1", 4),
        ("$t/cell9,0", "0,0", 8),
    ] {
        let error = refused(json!({ "to": to }));
        let options = said(&error, "/valid_options").as_array().unwrap();
        assert_eq!(
            (options.len(), &options[0]),
            (count, &json!(format!("259.4/cell{first}")))
        );
        assert_eq!(said(&error, "/field"), &json!("to"));
        ok(&s, "ppt_arrange", said(&error, "/try_call/arguments").clone());
    }
    let words = json!(["shapes", "slide", "content_area"]);
    for to in ["box", "$b", "259.5/row1"] {
        let error = refused(json!({ "to": to }));
        assert_eq!(
            (said(&error, "/field"), said(&error, "/valid_options")),
            (&json!("to"), &words)
        );
    }
    for (more, field) in [
        (json!({"to": "slide"}), "edge"),
        (json!({"to": "$t/cell1,0", "targets": ["$t"]}), "targets"),
        (
            json!({"to": "$t/cell1,0", "action": "distribute", "axis": "vertical"}),
            "to",
        ),
    ] {
        assert_eq!(said(&refused(more), "/field"), &json!(field));
    }
    // a table of another slide
    let other = r#"
    ppt_add_slide {"layout": "Blank", "ref": "next"}
    ppt_add_shape {"slide": "$next", "items": [{"preset": "rect", "box": {"x": 9, "y": 9, "w": 9, "h": 9}, "ref": "far"}]}"#;
    run(&s, other);
    let error = refused(json!({"to": "$t/cell1,0", "targets": ["$far"]}));
    assert!(
        said(&error, "/message").as_str().unwrap().contains("another slide"),
        "{error:#}"
    );
}

#[test]
fn a_table_and_its_icons_duplicated_as_targets_of_their_own_stay_tied() {
    let s = after(DECK, &[TABLE, MARKS]);
    let twice = r#"
    ppt_arrange {"action": "duplicate", "targets": ["$go1", "$t", "$go2", "$go3"], "dy": 120, "count": 2}"#;
    let reply = run(&s, twice);
    let first = "1,0 101 223.4 | 2,0 101 245 | 3,0 101 266.6";
    let second = "1,0 101 343.4 | 2,0 101 365 | 3,0 101 386.6";
    assert_eq!(icons(&s), format!("{PUT} | {first} | {second}"));
    assert_eq!(said(&reply, "/checks/validate/new"), &json!([]));
    // each with its own table
    let table = said(&reply, "/created/1").as_str().unwrap();
    run(&s, &GROWN.replace("259.4", table));
    let along = "1,0 101 237.8 | 2,0 101 273.8 | 3,0 101 295.4";
    assert_eq!(icons(&s), format!("{PUT} | {along} | {second}"));
}

#[test]
fn geometry_names_the_cell_of_a_tied_icon_and_of_nothing_else() {
    let s = after(DECK, &[TABLE, MARKS, LOOSE]);
    let read = run(&s, r#"ppt_read_slides {"slides": ["$s"], "detail": "geometry"}"#);
    let shapes = said(&read, "/data").as_array().unwrap();
    let cells = shapes
        .iter()
        .filter_map(|shape| Some((shape["id"].as_str()?, shape.get("cell")?.as_str()?)));
    let tied = [
        ("259.5", "259.4/cell1,0"),
        ("259.8", "259.4/cell2,0"),
        ("259.11", "259.4/cell3,0"),
    ];
    assert_eq!(cells.collect::<Vec<_>>(), tied);
}
