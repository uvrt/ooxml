//! A part over the text of a table's cells, as a batch, a changing call, `check` and a save tell it
//! (made-up data; decision table-text-covered-2026-12-31). What counts is tested where it is judged
//! (`ooxml-slides-layout`, `checks/forms/cells_tests.rs`).

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::slides_cell_icons::{after, run, said, MARKS, TABLE};
use crate::slides_host::session;
use crate::slides_tiles::{ok, DECK};
use serde_json::{json, Value};

const LONG: &str =
    "Eight former technicians still have an account, because their supplier does not report that they have left.";

fn op(tool: &str, mut arguments: Value) -> Value {
    arguments["doc"] = json!("d1");
    json!({"tool": tool, "arguments": arguments})
}

fn slide() -> Value {
    op("ppt_add_slide", json!({"layout": "Blank", "ref": "s"}))
}

/// A table that the caller takes to end at 400 points: a head and five rows that say `text`.
fn table(text: &str) -> Value {
    let row = [text, text, "Remove the accounts."];
    let mut data = vec![["What is missing", "Possible consequence", "What to do"]];
    data.extend([row; 5]);
    let at = json!({"x": 40, "y": 130, "w": 880, "h": 270});
    op(
        "ppt_add_table",
        json!({"slide": "$s", "box": at, "data": data, "size": 16, "ref": "t"}),
    )
}

/// A band of 50 points just below that.
fn band() -> Value {
    let item = json!({"preset": "rect", "fill": "accent1", "box": {"x": 40, "y": 412, "w": 880, "h": 50}, "text": "What works", "ref": "b"});
    op("ppt_add_shape", json!({"slide": "$s", "items": [item]}))
}

/// The one collision of `reply`'s checks: over cells of a table, and as `check` and a save tell it.
fn one(s: &ooxml_host::HostSession, reply: &Value) -> Value {
    let found = &reply["checks"]["collisions"];
    assert_eq!(found.as_array().unwrap().len(), 1, "{reply:#}");
    let read = ok(s, "check", json!({"doc": "d1", "slides": ["$s"]}));
    assert_eq!(&read["data"]["collisions"], found);
    let saved = ok(
        s,
        "save_document",
        json!({"doc": "d1", "name": "a.pptx", "format": "pptx"}),
    );
    assert_eq!(&saved["data"]["unresolved"]["collisions"], found);
    found[0].clone()
}

#[test]
fn a_band_on_a_table_that_grew_past_its_box_is_told_by_the_batch_that_made_both() {
    let s = session(DECK);
    let reply = ok(&s, "batch", json!({"ops": [slide(), table(LONG), band()]}));
    let told = one(&s, &reply);
    assert_eq!(told["detail"], "text");
    assert!(told["other"].as_str().unwrap().contains("/cell"), "{told}");
    assert!(
        told["cells"].as_u64().unwrap() >= 2 && told["area"].as_f64().unwrap() > 0.0,
        "{told}"
    );
}

#[test]
fn a_table_that_grows_under_a_band_is_told_by_the_edit() {
    let s = session(DECK);
    let reply = ok(&s, "batch", json!({"ops": [slide(), table("Short"), band()]}));
    assert_eq!(reply["checks"].get("collisions"), None, "{reply:#}");
    // two rows of four lines more: the table ends below the band, and still on the slide
    let cells: Vec<Value> = (1..3)
        .map(|row| json!({"row": row, "col": 0, "text": LONG.repeat(2)}))
        .collect();
    let grow = json!({"doc": "d1", "target": "$t", "action": "set_cells", "cells": cells});
    let told = one(&s, &ok(&s, "ppt_edit_table", grow));
    assert_eq!(told["detail"], "text");
}

/// `check` tells an icon over its cell's text by `icons`, with the fix, and not again as a collision.
#[test]
fn an_icon_over_its_cells_text_is_told_once() {
    let s = after(DECK, &[TABLE, MARKS]);
    let clean = run(&s, r#"check {"slides": ["$s"]}"#);
    assert_eq!(said(&clean, "/data/collisions"), &json!([]), "icons in their cells");
    let wrote = run(
        &s,
        r#"ppt_edit_table {"target": "$t", "action": "set_cells", "cells": [{"row": 2, "col": 0, "text": "Words under the icon in the middle of it"}]}"#,
    );
    let told = said(&wrote, "/checks/collisions").as_array().unwrap();
    assert_eq!(told.len(), 1, "{wrote:#}");
    let read = run(&s, r#"check {"slides": ["$s"]}"#);
    let icons = said(&read, "/data/icons").as_array().unwrap();
    assert!(
        icons
            .iter()
            .any(|icon| icon.get("over_text").is_some() && icon["cell"] == told[0]["other"]),
        "{read:#}"
    );
    assert_eq!(said(&read, "/data/collisions"), &json!([]));
    // asked for the collisions alone, they tell it
    let alone = run(&s, r#"check {"slides": ["$s"], "include": ["collisions"]}"#);
    assert_eq!(said(&alone, "/data/collisions").as_array().unwrap(), told);
}

/// `count` texts one below the other, and a card over them all.
fn covered(count: usize) -> Value {
    let texts = (0..count).map(|n| {
        let at = json!({"x": 60, "y": 100 + 30 * n, "w": 300, "h": 24});
        json!({"preset": "rect", "fill": "none", "box": at, "text": format!("Step {n} of the plan")})
    });
    let over = json!({"preset": "rect", "fill": "accent1", "box": {"x": 40, "y": 80, "w": 400, "h": 300}});
    op(
        "ppt_add_shape",
        json!({"slide": "$s", "items": texts.chain([over]).collect::<Vec<_>>()}),
    )
}

/// A shape without text that hides another's is told as a pair, and over more than three texts as one entry.
#[test]
fn a_card_that_hides_texts_is_told_by_the_batch_that_made_it() {
    let s = session(DECK);
    let told = one(&s, &ok(&s, "batch", json!({"ops": [slide(), covered(1)]})));
    assert_eq!(told["detail"], "text");
    assert!(told["shape"].is_string() && told["other"].is_string(), "{told}");
    assert!(told["area"].as_f64().unwrap() > 100.0, "{told}");
    let s = session(DECK);
    let told = one(&s, &ok(&s, "batch", json!({"ops": [slide(), covered(5)]})));
    assert_eq!((&told["detail"], told.get("other")), (&json!("text"), None));
    assert_eq!(told["others"].as_array().unwrap().len(), 5, "{told}");
    assert!(told["area"].as_f64().unwrap() > 100.0, "{told}");
}
