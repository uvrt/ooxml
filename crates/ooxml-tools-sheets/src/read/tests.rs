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

/// Every page of `target` read with `max_chars`, following the cursor: each page's rows.
fn pages(book: &Arc<Workbook>, target: &str, max_chars: i64, formulas: bool) -> Vec<Value> {
    let mut given = args(target);
    given.max_chars = Some(max_chars);
    given.formulas = formulas.then_some(true);
    let mut out = Vec::new();
    loop {
        let mut arguments = json!({"doc": "d1", "target": target, "max_chars": max_chars});
        if formulas {
            arguments["formulas"] = json!(true);
        }
        if let Some(cursor) = &given.cursor {
            arguments["cursor"] = json!(cursor);
        }
        let done = read(book, &given, arguments).unwrap();
        out.push(done.data.unwrap());
        match done.next_cursor {
            Some(cursor) => given.cursor = Some(cursor),
            None => return out,
        }
    }
}

/// The cells of `pages`, in the order given.
fn cells_of(pages: &[Value]) -> Vec<Value> {
    pages
        .iter()
        .flat_map(|page| page["rows"].as_array().unwrap().iter())
        .flat_map(|row| row.as_array().unwrap().iter().cloned())
        .collect()
}

#[test]
fn a_page_cut_by_its_budget_at_a_row_end_or_inside_a_row_reads_on_without_a_cell_twice() {
    // The page reads its rows only as far as the budget goes: at every budget, the pages
    // give the one page's cells, each once and in order, the last row that fits exactly
    // ending one page and a row too wide for what is left split.
    let book = log(12, 40);
    let whole = cells_of(&pages(&book, "Log!A1:C13", 100_000, false));
    assert_eq!(whole.len(), 39);
    let (mut at_row_end, mut inside_row) = (false, false);
    for max_chars in 1000..1400 {
        let pages = pages(&book, "Log!A1:C13", max_chars, false);
        assert_eq!(cells_of(&pages), whole, "max_chars {max_chars}");
        let first = &pages[0]["cut"];
        match first.get("cells") {
            Some(_) => inside_row = true,
            None if first.get("chars") == Some(&Value::Bool(true)) => at_row_end = true,
            None => {}
        }
    }
    assert!(at_row_end && inside_row);
}

#[test]
fn a_first_row_wider_than_the_budget_is_split_and_its_first_cell_cut_to_fit() {
    let book = log(3, 1900);
    let pages = pages(&book, "Log!A2:C4", 1000, false);
    let first = &pages[0];
    assert_eq!(first["rows"].as_array().unwrap().len(), 1);
    assert_eq!(first["rows"][0].as_array().unwrap().len(), 2);
    assert_eq!(first["cut"]["cells"], 1);
    assert_eq!(first["cut"]["rows"], 3);
    // The next page starts at the note, alone too big for the page: cut to fit.
    let note = &pages[1]["rows"][0][0];
    assert_eq!(note["a"], "Log!C2");
    assert_eq!(note["length"], 1900);
    assert!(note["v"].as_str().unwrap().len() < 1000);
}

/// A sheet whose B column is one shared formula anchored in B1 over `rows` rows, beside a
/// key and a note.
fn shared(rows: u32) -> Arc<Workbook> {
    let mut body = String::new();
    for n in 1..=rows {
        let f = if n == 1 {
            format!(r#"<f t="shared" si="0" ref="B1:B{rows}">A1*2</f>"#)
        } else {
            r#"<f t="shared" si="0"/>"#.to_owned()
        };
        let note = "n".repeat(60);
        body.push_str(&format!(
            r#"<row r="{n}"><c r="A{n}"><v>{n}</v></c><c r="B{n}">{f}<v>{}</v></c><c r="C{n}" t="inlineStr"><is><t>{note}</t></is></c></row>"#,
            n * 2
        ));
    }
    let xml = format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:C{rows}"/><sheetData>{body}</sheetData></worksheet>"#
    );
    let base = log(1, 1);
    let package = base
        .package()
        .with_bytes("xl/worksheets/sheet1.xml", Arc::from(xml.into_bytes()));
    Arc::new(Workbook::open(Arc::from(package.save().unwrap()), &ooxml_base::Limits::default()).unwrap())
}

#[test]
fn a_page_stopped_early_gives_the_first_cells_of_the_whole_page_shared_formulas_too() {
    // B1 anchors the group. A page reads as if its rows were all read: at every budget its
    // cells are the first of the page a budget too big to stop gives, and a cell keeps its
    // shared_from when the page holds the anchor, rows below it included.
    let book = shared(30);
    for target in ["Log!A1:C30", "Log!A5:C30"] {
        let whole = cells_of(&pages(&book, target, 100_000, true)[..1]);
        let mut stopped = 0;
        for max_chars in (1000..6000).step_by(37) {
            let first = cells_of(&pages(&book, target, max_chars, true)[..1]);
            if first.len() > 1 {
                stopped += usize::from(first.len() < whole.len());
                assert_eq!(first[..], whole[..first.len()], "{target} at {max_chars}");
            }
        }
        assert!(stopped > 10, "{target}: the budget stops the page early");
    }
    let page = &pages(&book, "Log!A1:C30", 2000, true)[0];
    assert!(page["cut"]["rows"].as_u64().unwrap() > 20);
    assert_eq!(page["rows"][3][1]["shared_from"], "Log!B1");
    let below = &pages(&book, "Log!A5:C30", 2000, true)[0]["rows"][0][1];
    assert_eq!(below["a"], "Log!B5");
    assert_eq!(
        below.get("shared_from"),
        None,
        "the anchor lies outside the page: {below}"
    );
}
