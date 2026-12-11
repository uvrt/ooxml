//! A 5,000-cell call's arguments (round 61, r61-argcheck): the walk writes a path only for a
//! refusal or a note, so a refusal deep in a large call names its place as before, the
//! typed arguments read in place, and a valid call is accepted whole.

use ooxml_tools::{ArgType, ToolArgs};
use ooxml_tools_sheets::args::{SetCellsCells, XlsxSetCells};
use serde_json::{json, Value};

/// Made-up cells: 625 rows of 8, a number, a text and a date among them.
fn cells() -> Vec<Value> {
    (0..5_000)
        .map(|n| match n % 3 {
            0 => json!({"address": format!("Sheet1!A{}", n + 1), "number": n}),
            1 => json!({"address": format!("Sheet1!B{}", n + 1), "text": format!("Item {n}")}),
            _ => json!({"address": format!("Sheet1!C{}", n + 1), "date": "2026-03-14"}),
        })
        .collect()
}

#[test]
fn five_thousand_cells_are_accepted_and_read_whole() {
    let (call, notes) = XlsxSetCells::accept(json!({"doc": "x1", "cells": cells()}), Some("xlsx")).unwrap();
    assert_eq!(call.cells.len(), 5_000);
    assert_eq!(call.cells[4_321].address, "Sheet1!B4322");
    assert_eq!(call.cells[4_321].text.as_deref(), Some("Item 4321"));
    assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn a_refusal_deep_in_a_large_call_names_its_place() {
    let refused = |at: usize, cell: Value| {
        let mut all = cells();
        all[at] = cell;
        XlsxSetCells::spec()
            .accept(json!({"doc": "x1", "cells": all}))
            .unwrap_err()
            .to_json()
    };
    let wrong = refused(4_321, json!({"address": "Sheet1!A1", "number": "12"}));
    assert_eq!(wrong["message"], json!("cells[4321].number must be a number"));
    assert_eq!(wrong["field"], json!("cells[4321].number"));
    assert_eq!(wrong["try_call"]["arguments"]["cells"][4_321]["number"], json!(0));
    assert_eq!(wrong["try_call"]["fill"], json!(["cells[4321].number"]));
    let unknown = refused(7, json!({"address": "Sheet1!A1", "nubmer": 3}));
    assert_eq!(
        unknown["message"],
        json!("unknown argument 'cells[7].nubmer'; did you mean 'number'?")
    );
    assert_eq!(unknown["field"], json!("cells[7].nubmer"));
    let missing = refused(2, json!({"number": 3}));
    assert_eq!(missing["message"], json!("'cells[2].address' is required"));
    assert_eq!(missing["field"], json!("cells[2].address"));
}

#[test]
fn a_typed_read_names_the_place_it_failed() {
    let items = json!([{"address": "A1"}, {"address": "A2", "row": "x"}]);
    let error = <Vec<SetCellsCells>>::from_arg(&items, "cells").unwrap_err();
    assert_eq!(
        error.to_string(),
        "the validated argument cells[1].row is not a whole number"
    );
    let error = <Vec<SetCellsCells>>::from_arg(&json!([3]), "").unwrap_err();
    assert_eq!(error.to_string(), "the validated argument [0] is not an object");
}
