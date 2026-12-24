// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::xlsx_validate_data;
use crate::args::XlsxValidateData;
use crate::call::BookCall;
use ooxml_base::Cancel;
use ooxml_sheets::cells::ReadSettings;
use ooxml_sheets::source::{Regions, SourceCache};
use ooxml_sheets::{NewBook, NewCell, NewValue, Workbook};
use ooxml_tools::{Done, Limits, ToolArgs, ToolError};
use serde_json::{json, Map, Value};
use std::sync::Arc;

struct Never;

impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

fn cell(column: u32, value: NewValue) -> NewCell {
    NewCell {
        column,
        value,
        style: 0,
    }
}

fn text(value: &str) -> NewValue {
    NewValue::Text(value.to_owned())
}

/// A made-up stock list: SKU, Price, Score and Category, with a repeated SKU, a price stored
/// as text, scores off the half steps and a category whose case differs.
fn stock() -> Arc<Workbook> {
    let rows: Vec<(&str, NewValue, f64, &str)> = vec![
        ("SKU-0001", NewValue::Number(4.5), 1.5, "Hardware"),
        ("SKU-0002", text("12"), 2.25, "garden"),
        ("SKU-0001", NewValue::Number(-1.0), 2.75, "Garden"),
        ("SKU-0004", NewValue::Number(3.0), 6.0, " Garden "),
        ("bad", NewValue::Number(3.0), 6.0, "Tools"),
    ];
    let mut cells = vec![(
        1,
        vec![
            cell(1, text("SKU")),
            cell(2, text("Price")),
            cell(3, text("Score")),
            cell(4, text("Category")),
        ],
    )];
    for (n, (sku, price, score, category)) in rows.into_iter().enumerate() {
        let row = u32::try_from(n).unwrap() + 2;
        cells.push((
            row,
            vec![
                cell(1, text(sku)),
                cell(2, price),
                cell(3, NewValue::Number(score)),
                cell(4, text(category)),
            ],
        ));
    }
    let book = NewBook {
        sheet: "Stock".into(),
        rows: cells,
        dimension: "A1:D6".into(),
        formats: Vec::new(),
    };
    Arc::new(Workbook::open(Arc::from(book.write().unwrap()), &ooxml_base::Limits::default()).unwrap())
}

fn check(book: &Arc<Workbook>, arguments: Value, limits: &Limits) -> Result<Done, ToolError> {
    let regions = Regions::of(book).unwrap();
    let sources = SourceCache::default();
    let settings = ReadSettings::default();
    let (args, _) = XlsxValidateData::accept(arguments.clone(), Some("xlsx")).unwrap();
    let arguments: Map<String, Value> = arguments.as_object().cloned().unwrap();
    let call = BookCall {
        book,
        regions: &regions,
        sources: &sources,
        versions: &ooxml_sheets::calculated::Versions::default(),
        cancel: &ooxml_base::NeverCancel,
        settings: &settings,
        seen: &ooxml_sheets::calculated::Seen::default(),
        limits,
        noted: &crate::Noted::default(),
        doc: "d1",
        version: 0,
        name: "stock.xlsx",
        policies: &[],
        tool: "xlsx_validate_data",
        arguments: &arguments,
        datasets: None,
        others: &[],
        editor: None,
        opened: None,
        office: ooxml_fonts::testing::repo_office(),
    };
    xlsx_validate_data(&args, &call, &Never)
}

fn schema() -> Value {
    json!({"doc": "d1", "schema": {"sheets": ["Stock", "Nope"], "tables": [{
        "table": "t:Stock!A1", "key": ["SKU"],
        "columns": [
            {"name": "SKU", "pattern": "SKU-\\d{4}"},
            {"name": "Price", "type": "number", "min": "0"},
            {"name": "Score", "type": "number", "min": "1", "max": "5", "step": 0.5},
            {"name": "Category", "enum": ["Hardware", "Garden"]},
            {"name": "Colour", "required": true}]}]}})
}

#[test]
fn problems_are_given_by_code_and_address_never_by_content() {
    let done = check(&stock(), schema(), &Limits::DEFAULT).unwrap();
    let data = done.data.unwrap().into_value();
    assert_eq!(data["ok"], json!(false));
    assert_eq!(
        data["counts"],
        json!({"missing_sheet": 1, "missing_column": 1, "wrong_type": 1, "out_of_range": 3,
               "off_step": 2, "not_in_enum": 3, "pattern_mismatch": 1, "duplicate_key": 1})
    );
    let problems = data["problems"].as_array().unwrap();
    assert_eq!(problems[0]["at"], "Nope!");
    assert_eq!(problems[1]["code"], "missing_column");
    assert!(problems[1]["message"]
        .as_str()
        .unwrap()
        .starts_with("t:Stock!A1: no column Colour; nearest: "));
    let steps: Vec<&Value> = problems.iter().filter(|p| p["code"] == "off_step").collect();
    assert_eq!(
        steps[0]["message"],
        "Stock!C3:C4 (Score), 2 cells: not 1 plus a whole number of steps of 0.5"
    );
    // the same problem in the cells below joins one run
    let ranges: Vec<&Value> = problems.iter().filter(|p| p["code"] == "out_of_range").collect();
    assert_eq!(ranges[1]["at"], "Stock!C5:C6");
    assert_eq!(ranges[1]["cells"], 2);
    let hints: Vec<&Value> = problems.iter().filter_map(|p| p.get("hint")).collect();
    assert_eq!(hints, [&json!("case_differs"), &json!("space_differs")]);
    let text = serde_json::to_string(&data).unwrap() + &done.summary;
    for content in ["Tools", "bad", "garden", "SKU-0002", "12"] {
        assert!(!text.contains(&format!("\"{content}\"")), "{content} in {text}");
    }
    assert_eq!(
        done.summary,
        "d1: 1 tables checked; problem cells: 1 missing sheet, 1 missing column, 1 wrong type, 3 out of range, 2 off step, 3 not in enum, 1 pattern mismatch, 1 duplicate key; problems 1-11 of 11"
    );
}

#[test]
fn a_bad_schema_is_refused_where_it_is_with_the_way_out() {
    let book = stock();
    let refused = |schema: Value| {
        check(&book, json!({"doc": "d1", "schema": schema}), &Limits::DEFAULT)
            .err()
            .unwrap()
            .to_json()
    };
    let error = refused(json!({"tables": [{"table": "t:Stock!A1", "columns": [{"name": "Price", "min": "1"}]}]}));
    assert_eq!(
        error["details"],
        json!({"code": "bad_schema", "path": "tables[0].columns[0].min"})
    );
    assert_eq!(error["field"], "schema");
    assert_eq!(
        error["valid_options"],
        json!(["number", "percent", "date", "time", "datetime"])
    );
    let error = refused(json!({"tables": [{"table": "t:Stock!A1", "columns": [{"name": "SKU", "pattern": "("}]}]}));
    assert_eq!(
        error["message"],
        "schema tables[0].columns[0].pattern: is not a Python regular expression (at character 1)"
    );
    // no options: describe of the workbook
    assert_eq!(error["try_call"]["tool"], "describe");
    let error = refused(json!({"tables": [{"range": "Stock!A1:D6", "name": "TRUE", "key": ["SKU"]}]}));
    assert_eq!(error["details"]["path"], "tables[0]");
}

#[test]
fn a_region_declared_for_the_check_is_read_with_its_names() {
    let arguments = json!({"doc": "d1", "schema": {"tables": [{
        "range": "Stock!A2:D6", "name": "Rows", "header_rows": 0, "key": ["Column A"]}]}});
    let data = check(&stock(), arguments, &Limits::DEFAULT)
        .unwrap()
        .data
        .unwrap()
        .into_value();
    assert_eq!(
        data["tables"],
        json!([{"table": "t:Rows", "range": "Stock!A2:D6", "rows": 5, "columns": 1}])
    );
    assert_eq!(data["problems"][0]["first"], "Stock!A2");
    let arguments = json!({"doc": "d1", "schema": {"tables": [{
        "range": "Nope!A1:B2", "name": "Rows", "key": ["A"]}]}});
    let data = check(&stock(), arguments, &Limits::DEFAULT)
        .unwrap()
        .data
        .unwrap()
        .into_value();
    assert_eq!(data["problems"][0]["message"], "t:Rows: not found (sheet_not_found)");
}

#[test]
fn a_check_is_paged_and_its_cursor_reads_on() {
    let limits = Limits {
        list_items: 5,
        ..Limits::DEFAULT
    };
    let book = stock();
    let first = check(&book, schema(), &limits).unwrap();
    assert_eq!(first.data.as_ref().unwrap().to_value()["cut"], json!({"problems": 6}));
    let cursor = first.next_cursor.unwrap();
    let mut again = schema();
    again["cursor"] = Value::from(cursor);
    let second = check(&book, again, &limits).unwrap();
    assert!(
        second.summary.ends_with("problems 6-10 of 11; more with next_cursor"),
        "{}",
        second.summary
    );
    let mut other = json!({"doc": "d1", "schema": {"sheets": ["Stock"]}});
    other["cursor"] = Value::from(second.next_cursor.unwrap());
    let error = check(&book, other, &limits).err().unwrap().to_json();
    assert_eq!(error["message"], "cursor belongs to another query than this one of d1");
}
