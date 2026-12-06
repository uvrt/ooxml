// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::xlsx_read;
use crate::args::XlsxRead;
use crate::call::BookCall;
use ooxml_base::Cancel;
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::source::{Regions, SourceCache};
use ooxml_sheets::{NewBook, NewCell, NewValue, Workbook};
use ooxml_tools::{Done, Limits, ToolError};
use serde_json::{json, Map, Value};
use std::sync::Arc;

struct Never;

impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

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

/// A made-up log: a header and `rows` rows of a key, a count and a note `note` long.
fn log(rows: u32, note: usize) -> Arc<Workbook> {
    let mut cells = vec![(1, vec![text(1, "Ref"), text(2, "Count"), text(3, "Note")])];
    for n in 1..=rows {
        cells.push((
            n + 1,
            vec![
                text(1, &format!("E-{n}")),
                number(2, f64::from(n)),
                text(3, &"x".repeat(note)),
            ],
        ));
    }
    let book = NewBook {
        sheet: "Log".into(),
        rows: cells,
        dimension: format!("A1:C{}", rows + 1),
        formats: Vec::new(),
    };
    Arc::new(Workbook::open(Arc::from(book.write().unwrap()), &ooxml_base::Limits::default()).unwrap())
}

fn args(target: &str) -> XlsxRead {
    XlsxRead {
        target: target.into(),
        doc: Some("d1".into()),
        formats: None,
        formulas: None,
        comments: None,
        hyperlinks: None,
        merges: None,
        validations: None,
        markdown: None,
        sources: None,
        key: None,
        columns: None,
        cells_only: None,
        limit: None,
        max_chars: None,
        text_chars: None,
        cursor: None,
    }
}

fn read(book: &Arc<Workbook>, given: &XlsxRead, arguments: Value) -> Result<Done<Value>, ToolError> {
    let regions = Regions::of(book).unwrap();
    let sources = SourceCache::default();
    let settings = ReadSettings::default();
    let arguments: Map<String, Value> = arguments.as_object().cloned().unwrap();
    let call = BookCall {
        book,
        regions: &regions,
        sources: &sources,
        settings: &settings,
        limits: &Limits::DEFAULT,
        noted: &crate::Noted::default(),
        doc: "d1",
        version: 0,
        name: "book.xlsx",
        policies: &[],
        tool: "xlsx_read",
        arguments: &arguments,
        datasets: None,
        others: &[],
        editor: None,
        opened: None,
    };
    xlsx_read(given, &call, &Never)
}

#[test]
fn a_range_is_clipped_to_the_used_range_and_typed() {
    let book = log(3, 4);
    let done = read(&book, &args("Log!A1:Z9"), json!({"doc": "d1", "target": "Log!A1:Z9"})).unwrap();
    let data = done.data.unwrap();
    assert_eq!(data["range"], "Log!A1:C4");
    assert_eq!(data["requested"], "Log!A1:Z9");
    assert_eq!(data["held_by"], Value::Null);
    assert_eq!(data["sheet"], json!({"name": "Log", "id": 1}));
    assert_eq!(data["rows"][1][1], json!({"a": "Log!B2", "v": 1, "t": "number"}));
    assert_eq!(done.summary, "Log!A1:Z9: rows 1-4 of 4");
    assert_eq!(done.total, Some(4));
}

#[test]
fn a_page_says_what_it_left_out_and_the_cursor_reads_on() {
    let book = log(5, 4);
    let mut given = args("Log!A:C");
    given.limit = Some(2);
    let first = read(&book, &given, json!({"doc": "d1", "target": "Log!A:C", "limit": 2})).unwrap();
    assert_eq!(first.data.as_ref().unwrap()["cut"], json!({"rows": 4}));
    let cursor = first.next_cursor.clone().unwrap();
    assert_eq!(first.summary, "Log!A:C: rows 1-2 of 6; more with next_cursor");
    given.cursor = Some(cursor.clone());
    let second = read(
        &book,
        &given,
        json!({"doc": "d1", "target": "Log!A:C", "limit": 2, "cursor": cursor}),
    )
    .unwrap();
    assert_eq!(second.data.unwrap()["rows"][0][0]["a"], "Log!A3");
}

#[test]
fn a_cursor_of_another_target_is_refused_with_the_first_page_as_the_way_out() {
    // Rule 2: the refusal carries the call that works.
    let book = log(5, 4);
    let mut given = args("Log!A:B");
    given.cursor = Some("2.0.6fdd375e".into());
    let error = read(
        &book,
        &given,
        json!({"doc": "d1", "target": "Log!A:B", "cursor": "2.0.6fdd375e"}),
    )
    .unwrap_err()
    .to_json();
    assert_eq!(error["code"], "invalid_arguments");
    assert_eq!(error["message"], "cursor belongs to another target than Log!A:B");
    assert_eq!(
        error["try_call"]["arguments"],
        json!({"doc": "d1", "target": "Log!A:B"})
    );
}

#[test]
fn long_texts_are_cut_and_counted_with_the_call_that_gives_them() {
    // Rule 4: nothing is cut silently.
    let book = log(3, 3000);
    let done = read(&book, &args("Log!C2:C4"), json!({"doc": "d1", "target": "Log!C2:C4"})).unwrap();
    let data = done.data.unwrap();
    assert_eq!(data["rows"][0][0]["length"], 3000);
    assert_eq!(data["rows"][0][0]["v"].as_str().unwrap().len(), 2000);
    let cut = &data["cut"]["text"];
    assert_eq!(cut["count"], 3);
    assert_eq!(cut["longest"], 3000);
    assert_eq!(cut["call"]["text_chars"], 3000);
}

#[test]
fn a_detected_region_reads_its_data_rows_and_the_columns_asked_for() {
    let book = log(3, 4);
    let mut given = args("t:Log!A1");
    given.columns = Some(vec!["Count".into(), "Ref".into()]);
    let done = read(
        &book,
        &given,
        json!({"doc": "d1", "target": "t:Log!A1", "columns": ["Count", "Ref"]}),
    )
    .unwrap();
    let data = done.data.unwrap();
    assert_eq!(data["columns"], json!(["Count", "Ref"]));
    assert_eq!(data["range"], "Log!A2:C4");
    assert_eq!(
        data["rows"][2],
        json!([{"a": "Log!B4", "v": 3, "t": "number"}, {"a": "Log!A4", "v": "E-3", "t": "text"}])
    );
    assert!(data.get("held_by").is_none());
}

#[test]
fn key_for_a_range_is_refused_with_the_call_without_it() {
    let book = log(3, 4);
    let mut given = args("Log!A1:B2");
    given.key = Some("Ref".into());
    let error = read(&book, &given, json!({"doc": "d1", "target": "Log!A1:B2", "key": "Ref"}))
        .unwrap_err()
        .to_json();
    assert_eq!(error["field"], "key");
    assert_eq!(
        error["try_call"]["arguments"],
        json!({"doc": "d1", "target": "Log!A1:B2"})
    );
}

#[test]
fn key_naming_a_column_without_a_row_by_key_is_read_as_a_column_to_read_with_a_note() {
    let book = log(3, 4);
    let mut given = args("t:Log!A1");
    given.key = Some("Count".into());
    let done = read(
        &book,
        &given,
        json!({"doc": "d1", "target": "t:Log!A1", "key": "Count"}),
    )
    .unwrap();
    assert_eq!(done.warnings.len(), 1);
    assert!(done.warnings[0].starts_with("key read as a column to read"));
    assert_eq!(done.data.unwrap()["columns"], json!(["Ref", "Count", "Note"]));
}

#[test]
fn key_naming_no_column_is_refused_with_the_columns_that_can_be_the_key() {
    // Rule 2: the columns that can be the key are the way out.
    let book = log(3, 4);
    let mut given = args("t:Log!A1/#1");
    given.key = Some("Nope".into());
    let error = read(
        &book,
        &given,
        json!({"doc": "d1", "target": "t:Log!A1/#1", "key": "Nope"}),
    )
    .unwrap_err()
    .to_json();
    assert_eq!(error["code"], "invalid_arguments");
    assert_eq!(error["field"], "key");
    assert_eq!(error["valid_options"], json!(["Ref", "Count"]));
}

#[test]
fn a_row_key_given_as_key_is_read_as_the_row_it_names() {
    let book = log(3, 4);
    let mut given = args("t:Log!A1");
    given.key = Some("E-2".into());
    let done = read(&book, &given, json!({"doc": "d1", "target": "t:Log!A1", "key": "E-2"})).unwrap();
    assert!(done.warnings[0].starts_with("key read as the key of the row to read"));
    let data = done.data.unwrap();
    assert_eq!(data["rows"][0][0]["a"], "Log!A3");
    assert!(!done.summary.contains("E-2"));
}
