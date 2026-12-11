//! Round 61's `describe` repros through a session, on made-up workbooks: a column's width
//! read back as `xlsx_format` set it (#11), and copied by `like` onto whole columns; a token
//! target that gives every column of a wide table (#13); the tables listed before the detected
//! regions and never cut, whatever the target; widths in Excel for Mac's unit (r61-close4).

use crate::common::{call, session};
use ooxml_base::Limits;
use ooxml_opc::Package;
use ooxml_session::{DocId, DocKind, Session};
use ooxml_sheets::{NewBook, NewCell, NewValue};
use ooxml_tools_sheets::config::{declarations, SessionConfig};
use serde_json::{json, Value};
use std::sync::Arc;

fn text(column: u32, value: &str) -> NewCell {
    NewCell {
        column,
        value: NewValue::Text(value.to_owned()),
        style: 0,
    }
}

/// A one-sheet workbook `sheet` of `rows`.
fn opened(s: &Session, sheet: &str, rows: Vec<(u32, Vec<NewCell>)>, dimension: &str) -> DocId {
    let bytes = NewBook {
        sheet: sheet.into(),
        rows,
        dimension: dimension.into(),
        formats: Vec::new(),
    }
    .write()
    .unwrap();
    s.open(Arc::from(bytes.as_slice()), DocKind::Xlsx, "made-up.xlsx")
        .unwrap()
}

fn ok(done: &Value) {
    assert_eq!(done["ok"], json!(true), "{done}");
}

fn described(s: &Session, d: &DocId, extra: &Value) -> Value {
    let mut arguments = json!({"doc": d.to_string()});
    if let (Some(into), Some(from)) = (arguments.as_object_mut(), extra.as_object()) {
        into.extend(from.clone());
    }
    let done = call(s, "describe", arguments);
    ok(&done);
    done["data"].clone()
}

/// The made-up "wide" table of the repro: 60 columns, 40 rows of texts of about 60 characters.
fn wide(s: &Session, d: &DocId, at: &str, name: &str) {
    let headers: Vec<String> = (1..=60).map(|c| format!("Field {c}")).collect();
    let rows: Vec<Value> = (1..=40)
        .map(|r| {
            (1..=60)
                .map(|c| json!({"text": format!("A longish made-up text of about sixty characters, r{r} c{c}")}))
                .collect()
        })
        .collect();
    ok(&call(
        s,
        "xlsx_write_table",
        json!({"doc": d.to_string(), "at": at, "headers": headers, "rows": rows, "table": true, "name": name}),
    ));
}

#[test]
fn a_columns_width_set_by_xlsx_format_reads_back_in_describe() {
    // #11's repro: Sheet1!B:B given width 42; describe gave no width before.
    let s = session();
    let d = opened(
        &s,
        "Sheet1",
        vec![(1, vec![text(1, "Name"), text(2, "Notes")])],
        "A1:B1",
    );
    let before = described(&s, &d, &json!({}));
    assert_eq!(before["sheets"][0].get("widths"), None, "{before}");
    let set = call(
        &s,
        "xlsx_format",
        json!({"doc": d.to_string(), "target": ["Sheet1!B:B"], "width": 42}),
    );
    ok(&set);
    let after = described(&s, &d, &json!({}));
    assert_eq!(after["sheets"][0]["widths"], json!({"B:B": 42}), "{after}");
    // Neighbours of one width are one run; a fraction is kept as Excel's dialog shows it.
    ok(&call(
        &s,
        "xlsx_format",
        json!({"doc": d.to_string(), "target": ["Sheet1!C:D"], "width": 42}),
    ));
    ok(&call(
        &s,
        "xlsx_format",
        json!({"doc": d.to_string(), "target": ["Sheet1!F:F"], "width": 12.5}),
    ));
    let runs = described(&s, &d, &json!({}));
    assert_eq!(runs["sheets"][0]["widths"], json!({"B:D": 42, "F:F": 12.5}), "{runs}");
}

/// The workbook `opened` makes, its sheet given `cols`.
fn opened_with_cols(s: &Session, cols: &str) -> DocId {
    let bytes = NewBook {
        sheet: "Sheet1".into(),
        rows: vec![(1, vec![text(1, "Name"), text(2, "Notes")])],
        dimension: "A1:B1".into(),
        formats: Vec::new(),
    }
    .write()
    .unwrap();
    let package = Package::open(Arc::from(bytes.as_slice()), &Limits::default()).unwrap();
    let part = "xl/worksheets/sheet1.xml";
    let sheet = String::from_utf8(package.read_owned(part).unwrap().unwrap()).unwrap();
    assert!(sheet.contains("<sheetData"), "{sheet}");
    let sheet = sheet.replacen("<sheetData", &format!("{cols}<sheetData"), 1);
    let bytes = package.with_bytes(part, Arc::from(sheet.as_bytes())).save().unwrap();
    s.open(Arc::from(bytes.as_slice()), DocKind::Xlsx, "made-up.xlsx")
        .unwrap()
}

#[test]
fn widths_read_and_set_as_excel_for_mac_counts_them() {
    // r61-close4's repro: Excel for Mac (Calibri 11, a 6 px digit) reads a stored 9.33 as
    // 8.5, Windows' 8.43 (9.140625) as 8.33, and a 0.5 under one character as 0.27
    // (crates/ooxml-oracle/excel/observations/widths-excel.json).
    let s = session();
    let d = opened_with_cols(
        &s,
        r#"<cols><col min="2" max="2" width="9.33" customWidth="1"/><col min="3" max="3" width="9.140625" customWidth="1"/><col min="4" max="4" width="0.5" customWidth="1"/></cols>"#,
    );
    let read = described(&s, &d, &json!({}));
    assert_eq!(
        read["sheets"][0]["widths"],
        json!({"B:B": 8.5, "C:C": 8.33, "D:D": 0.27}),
        "{read}"
    );
    // Given through xlsx_format, a width is stored as Excel stores it for its Column Width:
    // 8.43 is 56 px (9.33203125), 0.5 is 6 px (1), and each reads back as Excel reads it.
    let set = call(
        &s,
        "xlsx_format",
        json!({"doc": d.to_string(), "target": ["Sheet1!E:E"], "width": 8.43}),
    );
    ok(&set);
    assert_eq!(set["data"]["widths"], json!({"Sheet1!E": 9.33203125}), "{set}");
    let small = call(
        &s,
        "xlsx_format",
        json!({"doc": d.to_string(), "target": ["Sheet1!F:F"], "width": 0.5}),
    );
    ok(&small);
    assert_eq!(small["data"]["widths"], json!({"Sheet1!F": 1.0}), "{small}");
    let after = described(&s, &d, &json!({}));
    assert_eq!(
        after["sheets"][0]["widths"],
        json!({"B:B": 8.5, "C:C": 8.33, "D:D": 0.27, "E:E": 8.5, "F:F": 0.55}),
        "{after}"
    );
}

#[test]
fn like_copies_the_source_columns_width_onto_whole_columns() {
    // Their use: columns that continue a long text take the source column's width.
    let s = session();
    let d = opened(
        &s,
        "Sheet1",
        vec![(1, vec![text(1, "Name"), text(2, "Notes")])],
        "A1:B1",
    );
    ok(&call(
        &s,
        "xlsx_format",
        json!({"doc": d.to_string(), "target": ["Sheet1!B:B"], "width": 42}),
    ));
    let copied = call(
        &s,
        "xlsx_format",
        json!({"doc": d.to_string(), "target": ["Sheet1!D:E"], "like": "Sheet1!B1"}),
    );
    ok(&copied);
    assert!(copied["data"]["widths"].get("Sheet1!D").is_some(), "{copied}");
    let after = described(&s, &d, &json!({}));
    assert_eq!(after["sheets"][0]["widths"], json!({"B:B": 42, "D:E": 42}), "{after}");
    // A cell range is no whole column: its column keeps its width.
    ok(&call(
        &s,
        "xlsx_format",
        json!({"doc": d.to_string(), "target": ["Sheet1!G1:G3"], "like": "Sheet1!B1"}),
    ));
    // A source of the default width gives the default back.
    ok(&call(
        &s,
        "xlsx_format",
        json!({"doc": d.to_string(), "target": ["Sheet1!E:E"], "like": "Sheet1!A1"}),
    ));
    let reset = described(&s, &d, &json!({}));
    assert_eq!(reset["sheets"][0]["widths"], json!({"B:B": 42, "D:D": 42}), "{reset}");
}

#[test]
fn a_token_target_gives_every_column_of_a_wide_table() {
    // #13's repro: a 60-column table of long texts; the default target named some columns
    // only; max_tokens 60000 gives every one, and nothing is cut.
    let s = session();
    let d = opened(&s, "Sheet1", vec![(100, vec![text(1, "far")])], "A100");
    wide(&s, &d, "Sheet1!A1", "wide");
    let tight = described(&s, &d, &json!({}));
    let next = tight["cut"]["next"].as_str().unwrap_or_default();
    assert!(next.contains("max_tokens"), "{}", tight["cut"]);
    let whole = described(&s, &d, &json!({"max_tokens": 60000}));
    assert_eq!(whole.get("cut"), None, "{}", whole["cut"]);
    let region = &whole["regions"][0];
    assert_eq!(region["address"], json!("t:wide"));
    assert_eq!(region["columns"].as_array().unwrap().len(), 60);
    assert_eq!(region.get("more_columns"), None);
    // Past the bound: refused with the bound as the way out (rule 2).
    let over = call(&s, "describe", json!({"doc": d.to_string(), "max_tokens": 100_000}));
    assert_eq!(over["ok"], json!(false), "{over}");
    assert!(over.to_string().contains("60000"), "{over}");
}

#[test]
fn the_tables_come_first_and_are_never_cut() {
    // The team's 18-sheet workbook: every declared table went to cut. Here: a declared table,
    // an Excel table and 17 sheets of wide detected blocks, far more than the default target.
    let s = session();
    let fields = json!([{"column": "A", "id": "item"}, {"column": "B", "id": "cost"}]);
    let config = SessionConfig {
        tables: Some(
            declarations(&json!({"name": "budget", "sheets": "Budget", "header_row": 1, "fields": fields})).unwrap(),
        ),
        policies: Vec::new(),
    };
    s.format_settings().set(DocKind::Xlsx, Arc::new(config));
    let rows = vec![
        (1, vec![text(1, "Item"), text(2, "Cost")]),
        (2, vec![text(1, "Paper"), text(2, "12")]),
    ];
    let d = opened(&s, "Budget", rows, "A1:B2");
    for n in 1..=17 {
        let sheet = format!("Notes {n}");
        ok(&call(
            &s,
            "xlsx_manage_sheets",
            json!({"doc": d.to_string(), "action": "add", "name": sheet}),
        ));
        for top in [1, 8, 15] {
            let headers: Vec<String> = (1..=30)
                .map(|c| format!("A longish made-up heading {c} of block {top} on sheet {n}"))
                .collect();
            let rows: Vec<Value> = (1..=3)
                .map(|r| (1..=30).map(|c| json!({"text": format!("note {r}.{c}")})).collect())
                .collect();
            ok(&call(
                &s,
                "xlsx_write_table",
                json!({"doc": d.to_string(), "at": format!("'{sheet}'!A{top}"), "headers": headers, "rows": rows}),
            ));
        }
    }
    wide(&s, &d, "'Notes 17'!A30", "wide");
    for extra in [json!({}), json!({"max_tokens": 1000})] {
        let data = described(&s, &d, &extra);
        let addresses: Vec<&str> = data["regions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["address"].as_str().unwrap())
            .collect();
        assert_eq!(addresses.get(..2), Some(&["t:wide", "t:budget"][..]), "{addresses:?}");
        assert!(
            data["cut"]["regions"].as_u64().unwrap_or(0) > 0,
            "{extra}: {}",
            data["cut"]
        );
    }
    // With room for all, every region comes back.
    let all = described(&s, &d, &json!({"max_tokens": 60000}));
    assert_eq!(all["cut"].get("regions"), None, "{}", all["cut"]);
    assert_eq!(all["regions"].as_array().unwrap().len(), 2 + 17 * 3);
}
