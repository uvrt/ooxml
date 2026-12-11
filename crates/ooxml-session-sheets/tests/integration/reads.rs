//! Round 61's read repros through a session, on made-up workbooks: a cell's whole text up to
//! Excel's 32,767 characters read back in parts by `xlsx_read`'s cursor; a page that ends at a
//! row's end on a wide sheet of long texts (Q1); a declared table's rows under a merged group
//! label given its value and flagged `merged_cells_filled`, as a detected region's are; and
//! `describe`'s `more_columns`, one shape (Q2).

use crate::common::{call, session};
use ooxml_base::Limits;
use ooxml_session::{DocId, DocKind, Session};
use ooxml_sheets::{NewBook, NewCell, NewValue};
use ooxml_tools_sheets::config::{declarations, SessionConfig};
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

fn number(column: u32, value: f64) -> NewCell {
    NewCell {
        column,
        value: NewValue::Number(value),
        style: 0,
    }
}

/// A one-sheet workbook of `rows`, its sheet's XML given `after` its cells (merged areas).
fn book(sheet: &str, rows: Vec<(u32, Vec<NewCell>)>, dimension: &str, after: &str) -> Vec<u8> {
    let bytes = NewBook {
        sheet: sheet.into(),
        rows,
        dimension: dimension.into(),
        formats: Vec::new(),
    }
    .write()
    .unwrap();
    if after.is_empty() {
        return bytes;
    }
    let package = ooxml_opc::Package::open(Arc::from(bytes), &Limits::default()).unwrap();
    let xml = String::from_utf8(package.read(SHEET).unwrap().unwrap().to_vec()).unwrap();
    assert!(xml.contains("</sheetData>"));
    let xml = xml.replacen("</sheetData>", &format!("</sheetData>{after}"), 1);
    package.with_bytes(SHEET, Arc::from(xml.into_bytes())).save().unwrap()
}

fn opened(s: &Session, bytes: Vec<u8>) -> DocId {
    s.open(Arc::from(bytes.as_slice()), DocKind::Xlsx, "made-up.xlsx")
        .unwrap()
}

/// Every page of `arguments` read, following the cursor.
fn pages(s: &Session, arguments: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    let mut asked = arguments.clone();
    loop {
        let done = call(s, "xlsx_read", asked.clone());
        assert_eq!(done["ok"], json!(true), "{done}");
        out.push(done["data"].clone());
        match done["next_cursor"].as_str() {
            Some(cursor) => asked["cursor"] = json!(cursor),
            None => return out,
        }
        assert!(out.len() < 200, "the cursor reads on");
    }
}

/// The texts of `pages`' cells in order, each cell's parts joined, by address.
fn texts(pages: &[Value]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for cell in pages
        .iter()
        .flat_map(|p| p["rows"].as_array().unwrap())
        .flat_map(|r| r.as_array().unwrap())
    {
        let a = cell["a"].as_str().unwrap().to_owned();
        let v = cell["v"].as_str().unwrap_or_default();
        match cell["from"].as_u64() {
            Some(from) if from > 0 => {
                let last = out.last_mut().unwrap();
                assert_eq!(last.0, a);
                assert_eq!(last.1.chars().count(), usize::try_from(from).unwrap());
                last.1.push_str(v);
            }
            _ => out.push((a, v.to_owned())),
        }
    }
    out
}

#[test]
fn a_cells_text_of_32403_characters_reads_back_whole_through_the_cursor() {
    // The team's regression (round 61, item 1): every read gave the same prefix of about
    // 11,500 characters, whatever text_chars, max_chars or cursor said.
    let s = session();
    let d = opened(&s, book("Sheet1", vec![(2, vec![text(1, "below")])], "A2", ""));
    let long = format!("{}END", "lorem ipsum ".repeat(2700));
    assert_eq!(long.chars().count(), 32_403);
    let set = call(
        &s,
        "xlsx_set_cells",
        json!({"doc": d.to_string(), "cells": [{"address": "Sheet1!A1", "text": long}]}),
    );
    assert_eq!(set["ok"], json!(true), "{set}");
    for (target, max_chars) in [("Sheet1!A1", None), ("Sheet1!A1", Some(8000)), ("Sheet1!A1:A2", None)] {
        let mut arguments = json!({"doc": d.to_string(), "target": target, "text_chars": 32_767});
        if let Some(max_chars) = max_chars {
            arguments["max_chars"] = json!(max_chars);
        }
        let read = pages(&s, &arguments);
        assert!(read.len() >= 2, "{target}: a text longer than a page comes in parts");
        let first = &read[0];
        assert_eq!(first["cut"]["continues"], "Sheet1!A1");
        assert_eq!(first["rows"][0][0]["length"], 32_403);
        assert_eq!(first["rows"][0][0]["from"], 0);
        let found = texts(&read);
        assert_eq!(found[0], ("Sheet1!A1".to_owned(), long.clone()), "{target}");
        if target.ends_with("A2") {
            assert_eq!(found[1], ("Sheet1!A2".to_owned(), "below".to_owned()));
        }
        for page in &read {
            let size = serde_json::to_string(page).unwrap().chars().count();
            assert!(
                size <= max_chars.unwrap_or(24_000),
                "{target}: a page of {size} characters"
            );
        }
    }
    // The hint of a read that cuts the text gives it whole: text_chars its length, paged.
    let cut = call(&s, "xlsx_read", json!({"doc": d.to_string(), "target": "Sheet1!A1:A2"}));
    let hint = cut["data"]["cut"]["text"]["call"].clone();
    assert_eq!(hint["text_chars"], 32_403, "{cut}");
    assert_eq!(texts(&pages(&s, &hint))[0].1, long);
}

#[test]
fn a_page_of_a_wide_sheet_of_long_texts_ends_at_a_rows_end() {
    // Q1: a page that reaches its character cap ends before the row that does not fit (no
    // more E38 then F38); every cell comes once, in order.
    let s = session();
    let rows: Vec<(u32, Vec<NewCell>)> = (1..=40)
        .map(|r| {
            (
                r,
                (1..=8)
                    .map(|c| text(c, &format!("{}-{r}-{c}", "note ".repeat(60))))
                    .collect(),
            )
        })
        .collect();
    let d = opened(&s, book("Wide", rows, "A1:H40", ""));
    let read = pages(
        &s,
        &json!({"doc": d.to_string(), "target": "Wide!A1:H40", "limit": 500}),
    );
    assert!(read.len() > 3);
    for page in &read {
        assert!(page["cut"].get("cells").is_none(), "{}", page["cut"]);
        for row in page["rows"].as_array().unwrap() {
            assert_eq!(row.as_array().unwrap().len(), 8);
        }
    }
    let cells = texts(&read);
    assert_eq!(cells.len(), 320);
    assert_eq!(cells[319].0, "Wide!H40");
}

/// The made-up `Controls` sheet: groups, ids and scores, the group label merged over A2:A4.
fn controls() -> Vec<u8> {
    let rows = vec![
        (
            1,
            vec![text(1, "Group"), text(2, "Id"), text(3, "Score"), text(4, "Owner")],
        ),
        (
            2,
            vec![text(1, "Access"), text(2, "C-1"), number(3, 3.0), text(4, "Ann")],
        ),
        (3, vec![text(2, "C-2"), number(3, 2.0), text(4, "Bo")]),
        (4, vec![text(2, "C-3"), number(3, 4.0), text(4, "Cy")]),
        (
            5,
            vec![text(1, "Backup"), text(2, "C-4"), number(3, 1.0), text(4, "Di")],
        ),
    ];
    book(
        "Controls",
        rows,
        "A1:D5",
        r#"<mergeCells count="1"><mergeCell ref="A2:A4"/></mergeCells>"#,
    )
}

fn declared(fields: &Value) -> Session {
    let s = session();
    let tables = declarations(&json!({"name": "controls", "sheets": "Controls", "header_row": 1, "fields": fields}));
    let config = SessionConfig {
        tables: Some(tables.unwrap()),
        policies: Vec::new(),
    };
    s.format_settings().set(DocKind::Xlsx, Arc::new(config));
    s
}

#[test]
fn a_declared_tables_rows_under_a_merged_group_label_get_its_value() {
    // Item 2: as a detected region's (read/regions, "Banners and merged data cells"). Plain,
    // and read through a span (the Owner column hidden from the model).
    let plain = json!([
        {"column": "A", "id": "group"}, {"column": "B", "id": "id"},
        {"column": "C", "id": "score"}, {"column": "D", "id": "owner"},
    ]);
    let hiding = json!([
        {"column": "A", "id": "group"}, {"column": "B", "id": "id"},
        {"column": "C", "id": "score"}, {"column": "D", "hidden": true},
    ]);
    for fields in [plain, hiding] {
        let s = declared(&fields);
        let d = opened(&s, controls());
        let read = call(&s, "xlsx_read", json!({"doc": d.to_string(), "target": "t:controls"}));
        assert_eq!(read["ok"], json!(true), "{read}");
        let groups: Vec<Value> = read["data"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r[0]["v"].clone())
            .collect();
        assert_eq!(
            groups,
            [json!("Access"), json!("Access"), json!("Access"), json!("Backup")],
            "{fields}"
        );
        let described = call(&s, "describe", json!({"doc": d.to_string()}));
        let region = described["data"]["regions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["address"] == "t:controls")
            .unwrap()
            .clone();
        let flags = region["flags"].as_array().unwrap();
        let filled = flags.iter().find(|f| f.to_string().contains("merged_cells_filled"));
        let filled = filled.unwrap_or_else(|| panic!("{region}"));
        assert!(filled.to_string().contains("Controls!A2:A4"), "{filled}");
        // A read of the sheet's cells as cells is as stored.
        let cells = call(
            &s,
            "xlsx_read",
            json!({"doc": d.to_string(), "target": "Controls!A3", "cells_only": true}),
        );
        assert_eq!(cells["data"]["rows"][0][0]["v"], Value::Null, "{cells}");
    }
}

#[test]
fn describes_more_columns_is_one_shape_its_count_and_names() {
    // Q2: a table of 60 columns gives more_columns as {count, names}, whatever level of the
    // catalogue fits; never a bare list or a bare number.
    let s = session();
    let d = opened(&s, book("Sheet1", vec![(100, vec![text(1, "far")])], "A100", ""));
    let headers: Vec<String> = (1..=60).map(|c| format!("Field {c}")).collect();
    let rows: Vec<Value> = (1..=40)
        .map(|r| {
            (1..=60)
                .map(|c| json!({"text": format!("A longish made-up text for row {r}, column {c}")}))
                .collect()
        })
        .collect();
    let written = call(
        &s,
        "xlsx_write_table",
        json!({"doc": d.to_string(), "at": "Sheet1!A1", "headers": headers, "rows": rows,
               "table": true, "name": "wide"}),
    );
    assert_eq!(written["ok"], json!(true), "{written}");
    let described = call(&s, "describe", json!({"doc": d.to_string()}));
    let region = described["data"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["address"] == "t:wide")
        .unwrap()
        .clone();
    let shown = region["columns"].as_array().unwrap().len();
    let more = &region["more_columns"];
    assert_eq!(more["count"], 60 - shown, "{more}");
    let names = more["names"].as_array().unwrap();
    assert!(!names.is_empty() && names.len() <= 60 - shown, "{more}");
    assert_eq!(names[0], json!(format!("Field {}", shown + 1)));
}
