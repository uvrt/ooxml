//! Round 63's read and describe repros through a session, on made-up workbooks (R2, R3.4):
//! a range read lists every note, link and merged area inside the range asked for, past the
//! values too (`annotated`, `merges`); `describe` gives each sheet's AutoFilter and a table's
//! own, and a protected sheet's `allow` list, which protects it again as it was.

use crate::common::{call, session};
use ooxml_base::Limits;
use ooxml_session::{DocId, DocKind, Session};
use ooxml_sheets::{NewBook, NewCell, NewValue};
use serde_json::{json, Value};
use std::sync::Arc;

const SHEET: &str = "xl/worksheets/sheet1.xml";

fn text(column: u32, value: &str) -> NewCell {
    NewCell {
        column,
        value: NewValue::Text(value.to_owned()),
        style: 0,
    }
}

/// A made-up stock list in A1:C4 of `Stock`, its sheet's XML given `after` its cells.
fn stock(s: &Session, after: &str) -> (DocId, String) {
    let rows = (1..=4)
        .map(|r| (r, vec![text(1, &format!("P-{r}")), text(2, "Bolt"), text(3, "Shelf")]))
        .collect();
    let bytes = NewBook {
        sheet: "Stock".into(),
        rows,
        dimension: "A1:C4".into(),
        formats: Vec::new(),
    }
    .write()
    .unwrap();
    let bytes = if after.is_empty() {
        bytes
    } else {
        let package = ooxml_opc::Package::open(Arc::from(bytes), &Limits::default()).unwrap();
        let xml = String::from_utf8(package.read(SHEET).unwrap().unwrap().to_vec()).unwrap();
        let xml = xml.replacen("</sheetData>", &format!("</sheetData>{after}"), 1);
        package.with_bytes(SHEET, Arc::from(xml.into_bytes())).save().unwrap()
    };
    let id = s
        .open(Arc::from(bytes.as_slice()), DocKind::Xlsx, "made-up.xlsx")
        .unwrap();
    let d = id.to_string();
    (id, d)
}

fn ok(done: &Value) -> &Value {
    assert_eq!(done["ok"], json!(true), "{done}");
    &done["data"]
}

fn note(s: &Session, d: &str, address: &str, text: &str) {
    let done = call(
        s,
        "xlsx_set_cells",
        json!({"doc": d, "cells": [{"address": address, "comment": {"text": text, "author": "Audit"}}]}),
    );
    ok(&done);
}

#[test]
fn a_range_read_lists_a_note_on_an_empty_cell_past_the_values() {
    // The repro: values in A1:C4, a note on the empty H40; a one-cell read found it, a range
    // read clipped to the values did not.
    let s = session();
    let (_, d) = stock(&s, "");
    note(&s, &d, "Stock!B2", "Counted twice");
    note(&s, &d, "Stock!H40", "Recount in May");
    for target in ["Stock!A1:H50", "Stock!A:H", "Stock!1:60"] {
        let done = call(&s, "xlsx_read", json!({"doc": d, "target": target, "comments": true}));
        let data = ok(&done);
        assert_eq!(data["range"], json!("Stock!A1:C4"), "{done}");
        assert_eq!(data["rows"][1][1]["comment"]["text"], json!("Counted twice"), "{done}");
        assert_eq!(
            data["annotated"],
            json!([{"a": "Stock!H40", "v": null, "t": "blank",
                    "comment": {"author": "Audit", "text": "Recount in May"}}]),
            "{target}: {done}"
        );
    }
    // outside the range asked for, or without comments: not given
    let done = call(
        &s,
        "xlsx_read",
        json!({"doc": d, "target": "Stock!A1:H30", "comments": true}),
    );
    assert!(ok(&done).get("annotated").is_none(), "{done}");
    let done = call(&s, "xlsx_read", json!({"doc": d, "target": "Stock!A1:H50"}));
    assert!(ok(&done).get("annotated").is_none(), "{done}");
    // the first page only
    let done = call(
        &s,
        "xlsx_read",
        json!({"doc": d, "target": "Stock!A1:H50", "comments": true, "limit": 2}),
    );
    let cursor = done["next_cursor"].as_str().unwrap().to_owned();
    assert!(ok(&done).get("annotated").is_some(), "{done}");
    let next = call(
        &s,
        "xlsx_read",
        json!({"doc": d, "target": "Stock!A1:H50", "comments": true, "limit": 2, "cursor": cursor}),
    );
    assert!(ok(&next).get("annotated").is_none(), "{next}");
}

#[test]
fn a_link_and_a_merged_area_past_the_values_are_given_too() {
    let s = session();
    let after = r#"<mergeCells count="2"><mergeCell ref="A2:B2"/><mergeCell ref="E20:F21"/></mergeCells><hyperlinks><hyperlink ref="G12" location="Stock!A1"/></hyperlinks>"#;
    let (_, d) = stock(&s, after);
    let done = call(
        &s,
        "xlsx_read",
        json!({"doc": d, "target": "Stock!A1:H30", "hyperlinks": true, "merges": true}),
    );
    let data = ok(&done);
    assert_eq!(
        data["annotated"],
        json!([{"a": "Stock!G12", "v": null, "t": "blank", "link": {"location": "Stock!A1"}}]),
        "{done}"
    );
    assert_eq!(data["merges"], json!(["Stock!A2:B2", "Stock!E20:F21"]), "{done}");
}

#[test]
fn a_sheet_with_notes_and_no_values_lists_its_notes() {
    let s = session();
    let (_, d) = stock(&s, "");
    let done = call(
        &s,
        "xlsx_manage_sheets",
        json!({"doc": d, "action": "add", "name": "Notes"}),
    );
    ok(&done);
    note(&s, &d, "Notes!C3", "Empty on purpose");
    let done = call(
        &s,
        "xlsx_read",
        json!({"doc": d, "target": "Notes!A1:F10", "comments": true}),
    );
    let data = ok(&done);
    assert_eq!(data["annotated"][0]["a"], json!("Notes!C3"), "{done}");
    assert_eq!(
        data["annotated"][0]["comment"]["text"],
        json!("Empty on purpose"),
        "{done}"
    );
}

#[test]
fn notes_past_the_values_are_listed_up_to_a_limit_and_the_rest_counted() {
    let s = session();
    let (_, d) = stock(&s, "");
    let cells: Vec<Value> = (1..=105)
        .map(|r| json!({"address": format!("Stock!J{r}"), "comment": {"text": format!("n{r}")}}))
        .collect();
    ok(&call(&s, "xlsx_set_cells", json!({"doc": d, "cells": cells})));
    let done = call(
        &s,
        "xlsx_read",
        json!({"doc": d, "target": "Stock!A1:J200", "comments": true}),
    );
    let data = ok(&done);
    assert_eq!(data["annotated"].as_array().unwrap().len(), 100, "{done}");
    assert_eq!(
        data["cut"]["annotated"],
        json!({"count": 5, "from": "Stock!J101"}),
        "{done}"
    );
}

fn sheet_of<'a>(described: &'a Value, name: &str) -> &'a Value {
    described["sheets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == json!(name))
        .unwrap_or_else(|| panic!("no sheet {name} in {described}"))
}

#[test]
fn describe_gives_a_sheets_autofilter_and_whether_it_filters() {
    let s = session();
    let (_, d) = stock(&s, "");
    let described = call(&s, "describe", json!({"doc": d}));
    assert!(
        sheet_of(ok(&described), "Stock").get("autofilter").is_none(),
        "{described}"
    );
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Stock!A1:C1"], "autofilter": "on"}),
    );
    ok(&done);
    let described = call(&s, "describe", json!({"doc": d}));
    let sheet = sheet_of(ok(&described), "Stock");
    assert_eq!(sheet["autofilter"], json!("A1:C4"), "{described}");
    assert!(sheet.get("filtered").is_none(), "{described}");
    let done = call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Stock!A1:C1"], "filter": [{"column": "A", "values": ["P-2"]}]}),
    );
    ok(&done);
    let described = call(&s, "describe", json!({"doc": d}));
    assert_eq!(
        sheet_of(ok(&described), "Stock")["filtered"],
        json!(true),
        "{described}"
    );
}

#[test]
fn describe_says_a_table_without_a_filter_or_with_criteria() {
    let s = session();
    let (_, d) = stock(&s, "");
    let rows = json!([[{"text": "Q-1"}, {"number": 4}], [{"text": "Q-2"}, {"number": 9}]]);
    ok(&call(
        &s,
        "xlsx_write_table",
        json!({"doc": d, "at": "Stock!F1", "headers": ["Code", "Qty"], "rows": rows, "table": true, "name": "Counts"}),
    ));
    let table = |described: &Value| {
        described["tables"]
            .as_array()
            .or_else(|| described["regions"].as_array())
            .unwrap()
            .iter()
            .find(|r| r["address"] == json!("t:Counts"))
            .cloned()
            .unwrap_or_else(|| panic!("no t:Counts in {described}"))
    };
    let described = call(&s, "describe", json!({"doc": d}));
    let found = table(ok(&described));
    assert!(
        found.get("autofilter").is_none() && found.get("filtered").is_none(),
        "{found}"
    );
    ok(&call(
        &s,
        "xlsx_format",
        json!({"doc": d, "target": ["Stock!F1:G1"], "filter": [{"column": "Code", "values": ["Q-2"]}]}),
    ));
    let described = call(&s, "describe", json!({"doc": d}));
    assert_eq!(table(ok(&described))["filtered"], json!(true), "{described}");
}

#[test]
fn describe_lists_a_protected_sheets_allow_list_which_protects_it_again_the_same() {
    let s = session();
    let (id, d) = stock(&s, "");
    let manage = |args: Value| {
        let mut args = args;
        args["doc"] = json!(d);
        args["sheet"] = json!("Stock");
        call(&s, "xlsx_manage_sheets", args)
    };
    let allow = json!(["format_cells", "sort", "autofilter", "select_unlocked"]);
    ok(&manage(
        json!({"action": "protect", "password": "s3cret-pw", "allow": allow}),
    ));
    let protection = |s: &Session| {
        let bytes = s.snapshot(&id).unwrap().package().read(SHEET).unwrap().unwrap();
        let xml = String::from_utf8(bytes.to_vec()).unwrap();
        let at = xml.find("<sheetProtection").unwrap();
        let tag = &xml[at..at + xml[at..].find("/>").unwrap()];
        // without the password's hash and salt, which a new protection writes afresh
        tag.split(' ')
            .filter(|a| {
                !["hashValue", "saltValue", "spinCount", "algorithmName"]
                    .iter()
                    .any(|n| a.starts_with(n))
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let first = protection(&s);
    let described = call(&s, "describe", json!({"doc": d}));
    let sheet = sheet_of(ok(&described), "Stock").clone();
    assert_eq!(sheet["protected"], json!(true), "{described}");
    assert_eq!(sheet["password"], json!(true), "{described}");
    let text = described.to_string();
    assert!(
        !text.contains("hashValue") && !text.contains("saltValue") && !text.contains("s3cret-pw"),
        "{text}"
    );
    let listed = sheet["allow"].as_array().unwrap().clone();
    let mut sorted: Vec<String> = listed.iter().map(|v| v.as_str().unwrap().to_owned()).collect();
    sorted.sort();
    assert_eq!(
        sorted,
        ["autofilter", "format_cells", "select_unlocked", "sort"],
        "{described}"
    );
    // the application's round trip: unprotect, change, protect again with what describe gave
    ok(&manage(json!({"action": "unprotect", "password": "s3cret-pw"})));
    ok(&manage(
        json!({"action": "protect", "password": "s3cret-pw", "allow": listed}),
    ));
    assert_eq!(protection(&s), first);
}
