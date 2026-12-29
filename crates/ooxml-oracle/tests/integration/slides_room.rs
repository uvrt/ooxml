//! How much text fits, through a host: `room` and `cut` of a text past its box, `row_changes`
//! of the cells a call writes, `set_cells` with `fit_rows` (one undo step), and `ppt_read_slides`'
//! `room` before anything is written.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_host::{call, session};
use ooxml_host::HostSession;
use serde_json::{json, Value};

const DECK: &[u8] = include_bytes!(
    "../../frozen/pptx-agent/streams/inputs/1de2f0dba5bf8e0c8e82e4b03c7f46c06e0714f48ec6e6112a95f15f24ccfcb9.pptx"
);
const LONG: &str = "The regional teams agreed to move the harbour survey forward by two weeks so that the \
                    results reach the planning board before the budget round closes in early spring";

fn first(text: &str, characters: &Value) -> String {
    text.chars().take(characters.as_u64().unwrap() as usize).collect()
}

/// A table of three rows 21.6 pt tall, its second column 220 pt wide, Arial 12 pt.
fn table(s: &HostSession) -> String {
    let added = call(
        s,
        "ppt_add_table",
        json!({"doc": "d1", "slide": "s:257", "box": {"x": 40, "y": 200, "w": 440, "h": 64.8}, "rows": 3, "columns": 2,
            "size": 12, "data": [["Topic", "Status"], ["Survey", "Open"], ["Budget", "Closed"]]}),
    );
    let id = added["created"][0].as_str().unwrap().to_owned();
    let sized = edit(s, &id, "set_heights", json!({"sizes": [21.6, 21.6, 21.6]}));
    assert_eq!(sized["data"]["heights"], json!([21.6, 21.6, 21.6]));
    id
}

fn edit(s: &HostSession, table: &str, action: &str, more: Value) -> Value {
    let mut arguments = json!({"doc": "d1", "target": table, "action": action});
    arguments
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    call(s, "ppt_edit_table", arguments)
}

fn set(s: &HostSession, table: &str, text: &str, fit: bool) -> Value {
    let cells = json!([{"row": 1, "col": 1, "text": text}]);
    edit(
        s,
        table,
        "set_cells",
        if fit {
            json!({"cells": cells, "fit_rows": true})
        } else {
            json!({"cells": cells})
        },
    )
}

fn room(s: &HostSession, targets: Value, size: Value) -> Value {
    call(
        s,
        "ppt_read_slides",
        json!({"doc": "d1", "detail": "room", "targets": targets, "size": size}),
    )
}

/// The text cut where a box says it has room fits, and with a line more it does not.
#[test]
fn a_box_says_how_much_of_its_text_fits() {
    let s = session(DECK);
    let made = call(
        &s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:258", "items": [{"preset": "rect", "box": {"x": 40, "y": 300, "w": 150, "h": 60}, "text": LONG}]}),
    );
    let id = made["created"][0].as_str().unwrap();
    let told = &made["checks"]["overflows"][0];
    let count = LONG.chars().count() as u64;
    let characters = told["room"]["characters"].as_u64().unwrap();
    assert_eq!(
        (told["room"]["lines"].as_u64(), told["cut"].as_u64()),
        (Some(2), Some(count - characters)),
        "{told}"
    );
    let write = |text: &str| {
        let written = call(
            &s,
            "ppt_set_text",
            json!({"doc": "d1", "items": [{"target": id, "text": text}]}),
        );
        written["data"]["fits"][id].clone()
    };
    let fits = write(&first(LONG, &told["room"]["characters"]));
    assert_eq!((&fits["fits"], fits.get("room")), (&json!(true), None), "{fits}");
    let next: String = LONG.chars().take(characters as usize + 12).collect();
    let past = write(&next);
    assert_eq!((&past["fits"], &past["room"]), (&json!(false), &told["room"]), "{past}");
}

/// A cell's text that makes its row taller, or shorter again, is told with the height drawn, the
/// cell that sets it, the height without it and what to cut; the stored heights stay.
#[test]
fn a_cell_written_says_which_rows_changed() {
    let s = session(DECK);
    let id = table(&s);
    let grown = set(&s, &id, LONG, false);
    let row = &grown["data"]["row_changes"][0];
    let height = row["height"].as_f64().unwrap();
    assert!(
        height > 60.0 && grown["data"]["row_changes"].as_array().unwrap().len() == 1,
        "{grown}"
    );
    assert_eq!(grown["data"]["heights"], json!([21.6, 21.6, 21.6]));
    assert_eq!(
        (&row["row"], &row["was"], &row["set_by"], &row["next"]),
        (&json!(1), &json!(21.6), &json!("cell1,1"), &json!(21.6))
    );
    // cut so, the row is as tall as it was; through ppt_set_text the same is told, by table
    let count = LONG.chars().count() as u64 - row["cut"].as_u64().unwrap();
    let cell = format!("{id}/cell1,1");
    let write = |text: &str| {
        let written = call(
            &s,
            "ppt_set_text",
            json!({"doc": "d1", "items": [{"target": cell, "text": text}]}),
        );
        written["data"]["row_changes"][&id][0].clone()
    };
    let back = write(&first(LONG, &json!(count)));
    assert_eq!(back, json!({"row": 1, "height": 21.6, "was": height}));
    assert_eq!(write(LONG), *row);
    assert_eq!(write(LONG), Value::Null);
    // as tall as fit_rows makes it
    let fitted = edit(&s, &id, "fit_rows", json!({"rows": [1]}));
    assert_eq!(fitted["data"]["heights"][1], json!(height), "{fitted}");
}

/// A cell merged over two rows makes the last of them taller, and says so.
#[test]
fn a_cell_over_two_rows_makes_the_last_taller() {
    let s = session(DECK);
    let id = table(&s);
    edit(
        &s,
        &id,
        "merge",
        json!({"span": {"row": 0, "col": 1, "to_row": 1, "to_col": 1}}),
    );
    let told = edit(
        &s,
        &id,
        "set_cells",
        json!({"cells": [{"row": 0, "col": 1, "text": LONG}]}),
    );
    let rows = &told["data"]["row_changes"];
    assert_eq!(
        (rows.as_array().unwrap().len(), &rows[0]["row"], &rows[0]["set_by"]),
        (1, &json!(1), &json!("cell0,1")),
        "{told}"
    );
    let kept = LONG.chars().count() as u64 - rows[0]["cut"].as_u64().unwrap();
    let back = edit(
        &s,
        &id,
        "set_cells",
        json!({"cells": [{"row": 0, "col": 1, "text": first(LONG, &json!(kept))}]}),
    );
    assert_eq!(back["data"]["row_changes"][0]["height"], json!(21.6), "{back}");
    let fitted = edit(
        &s,
        &id,
        "set_cells",
        json!({"cells": [{"row": 0, "col": 1, "text": LONG}], "fit_rows": true}),
    );
    let after = edit(&s, &id, "set_flags", json!({"flags": {"first_row": true}}));
    let sum: f64 = after["data"]["heights"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h.as_f64().unwrap())
        .sum();
    assert!(
        (sum - fitted["data"]["frame_h"]["to"].as_f64().unwrap()).abs() < 0.03,
        "{fitted} {after}"
    );
}

/// Two edits of one table in one batch: each tells what it changed itself, from what the one before
/// left; the same as two calls.
#[test]
fn two_edits_of_a_table_in_a_batch_each_tell_their_own_rows() {
    let short = "The survey moves forward by two weeks so that the board sees the results";
    let s = session(DECK);
    let id = table(&s);
    let write = |row: usize, text: &str| json!({"doc": "d1", "target": id, "action": "set_cells", "cells": [{"row": row, "col": 1, "text": text}]});
    let (long, less, empty) = (write(1, LONG), write(1, short), write(1, ""));
    let calls = [&long, &less, &empty].map(|a| call(&s, "ppt_edit_table", a.clone())["data"]["row_changes"].clone());
    let own = session(DECK);
    assert_eq!(table(&own), id);
    let ops: Vec<Value> = [&long, &less, &empty]
        .iter()
        .map(|a| json!({"tool": "ppt_edit_table", "arguments": a}))
        .collect();
    let batch = call(&own, "batch", json!({"ops": ops}));
    let told = |at: usize| &batch["data"]["ops"][at]["data"]["row_changes"];
    for (at, alone) in calls.iter().enumerate() {
        assert_eq!(told(at), alone, "{batch}");
        assert_eq!(alone[0]["row"], json!(1), "{batch}");
    }
    assert_eq!(told(1)[0]["was"], told(0)[0]["height"], "{batch}");
    assert_eq!(
        (&told(2)[0]["was"], &told(2)[0]["height"]),
        (&told(1)[0]["height"], &json!(21.6)),
        "{batch}"
    );
}

/// `set_cells` with `fit_rows` stores the written rows' heights in the same undo step and answers
/// without the table, the rows told as without it (their text sets them, stored or not); another action says it ignored it.
#[test]
fn cells_are_written_and_their_rows_fitted_in_one_step() {
    let s = session(DECK);
    let id = table(&s);
    let plain = set(&s, &id, LONG, false);
    call(&s, "undo", json!({"doc": "d1"}));
    let done = set(&s, &id, LONG, true);
    let data = &done["data"];
    let (told, unfitted) = (&data["row_changes"][0], &plain["data"]["row_changes"][0]);
    for key in ["row", "height", "was", "set_by", "cut"] {
        assert_eq!((key, &told[key]), (key, &unfitted[key]), "{done} {plain}");
    }
    assert!(
        told["cut"].is_u64() && told["next"].as_f64() <= unfitted["next"].as_f64(),
        "{done}"
    );
    let height = &told["height"];
    assert_eq!(
        (data.get("cells"), data.get("heights"), &done["changed"][1]),
        (None, None, &json!(format!("{id}/cell1,1"))),
        "{done}"
    );
    let frame = 21.6 * 2.0 + height.as_f64().unwrap();
    assert!((data["frame_h"]["to"].as_f64().unwrap() - frame).abs() < 0.02, "{done}");
    let other = edit(
        &s,
        &id,
        "set_flags",
        json!({"flags": {"first_row": true}, "fit_rows": true}),
    );
    assert_eq!(other["data"]["heights"], json!([21.6, height, 21.6]));
    assert!(
        other["warnings"][0]
            .as_str()
            .unwrap()
            .starts_with("fit_rows is for set_cells"),
        "{other}"
    );
    call(&s, "undo", json!({"doc": "d1"}));
    let back = edit(&s, &id, "set_flags", json!({"flags": {"first_row": true}}));
    assert_eq!(
        (&back["data"]["heights"], &back["data"]["cells"][1][1]),
        (&json!([21.6, 21.6, 21.6]), &json!("Open")),
        "{back}"
    );
}

/// What a shape, a cell and a column hold is told before they are written, from the text there or a
/// sample; so many characters of the sample fit.
#[test]
fn room_is_told_before_anything_is_written() {
    let s = session(DECK);
    let id = table(&s);
    set(&s, &id, LONG, true);
    let (cell, column) = (format!("{id}/cell1,1"), format!("{id}/col1"));
    let told = room(&s, json!([cell, column, format!("{id}/cell2,0")]), Value::Null);
    let told = &told["data"]["targets"];
    assert_eq!(told[0]["from"], json!("the text there now"), "{told}");
    let rows = &told[1]["rows"];
    assert_eq!(
        (&rows[0]["row"], &rows[1]["row"], &rows[2]["row"]),
        (&json!(0), &json!(1), &json!(2)),
        "{told}"
    );
    assert_eq!(
        (&rows[1]["room"]["lines"], &rows[0]["room"]["lines"]),
        (&told[0]["room"]["lines"], &json!(1))
    );
    assert_eq!(told[2]["from"], json!("a sample sentence (en)"));
    let again = set(
        &s,
        &id,
        &first(&format!("{LONG} {LONG}"), &told[0]["room"]["characters"]),
        false,
    );
    assert!(
        again["data"]
            .get("row_changes")
            .is_none_or(|r| r[0]["height"].as_f64() < r[0]["was"].as_f64()),
        "{again}"
    );
    // larger letters, fewer of them; a row too low for one says so
    let large = room(&s, json!([cell, format!("{id}/cell0,1")]), json!(20));
    let large = &large["data"]["targets"];
    assert!(
        large[0]["room"]["characters"].as_u64() < told[0]["room"]["characters"].as_u64()
            && large[0]["room"]["at"] == 20.0,
        "{large}"
    );
    assert!(
        large[1]["no_room"].as_str().unwrap().starts_with("not one line fits"),
        "{large}"
    );

    let made = call(
        &s,
        "ppt_add_shape",
        json!({"doc": "d1", "slide": "s:258", "items": [{"preset": "rect", "box": {"x": 40, "y": 300, "w": 150, "h": 60}, "text": ""}]}),
    );
    let shape = room(&s, json!([made["created"][0]]), json!(12));
    let shape = &shape["data"]["targets"][0];
    assert!(
        shape["room"]["lines"] == 3 && shape["per_line"].as_u64().unwrap() > 15,
        "{shape}"
    );
}

/// `targets` and `size` belong to `room`, and are never dropped in silence; a target that is none is
/// refused.
#[test]
fn room_and_its_options_go_together() {
    let s = session(DECK);
    let id = table(&s);
    let other = call(
        &s,
        "ppt_read_slides",
        json!({"doc": "d1", "detail": "compact", "targets": [id], "size": 12}),
    );
    assert_eq!(
        other["warnings"],
        json!([
            "targets ignored: only details room and write take them",
            "size ignored: only detail room takes it"
        ])
    );
    for targets in [
        Value::Null,
        json!([]),
        json!([id]),
        json!([format!("{id}/col9")]),
        json!(["L2.2"]),
    ] {
        let refused = room(&s, targets.clone(), Value::Null);
        assert_eq!(refused["ok"], json!(false), "{targets}: {refused}");
    }
}
