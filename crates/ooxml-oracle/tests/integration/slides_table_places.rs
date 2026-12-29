//! Where a table's rows and columns are on the slide, as `ppt_read_slides`' geometry tells it through a host
//! (decision table-places-2026-12-29).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_cell_icons::run;
use crate::slides_host::session;
use crate::slides_tiles::DECK;
use ooxml_host::HostSession;
use serde_json::{json, Value};

/// The `nth` table of the slide `$s` in geometry: its size, and where its rows and columns are.
pub fn grid(s: &HostSession, nth: usize) -> Value {
    let read = run(s, r#"ppt_read_slides {"slides": ["$s"], "detail": "geometry"}"#);
    let shapes = read["data"].as_array().unwrap();
    let mut tables = shapes.iter().filter_map(|shape| shape.get("table"));
    tables.nth(nth).unwrap().clone()
}

#[test]
fn rows_and_columns_are_told_where_they_are_drawn() {
    let s = session(DECK);
    let table = r#"
    ppt_add_slide {"layout": "Blank", "ref": "s"}
    ppt_add_table {"slide": "$s", "box": {"x": 40, "y": 100, "w": 640, "h": 0}, "widths": [90, 550], "size": 12, "ref": "t",
     "data": [["Point", "What we saw"], ["Keys", "Two are gone"], ["Lamps", "All work"]]}"#;
    run(&s, table);
    let told =
        json!({"rows": 3, "columns": 2, "row_y": [100.0, 121.6, 143.2, 164.8], "column_x": [40.0, 130.0, 680.0]});
    assert_eq!(grid(&s, 0), told);
    // a text taller than its row's stored height moves the rows below it
    let more = r#"
    ppt_edit_table {"target": "$t", "action": "set_cells", "cells": [{"row": 1, "col": 0, "text": "Keys\nto\ncount"}]}"#;
    run(&s, more);
    assert_eq!(grid(&s, 0)["row_y"], json!([100.0, 121.6, 172.0, 193.6]));
    // of a table drawn turned no row is at one y
    run(&s, r#"ppt_set_shape {"items": [{"targets": ["$t"], "rotation": 30}]}"#);
    assert_eq!(grid(&s, 0), json!({"rows": 3, "columns": 2}));
}
