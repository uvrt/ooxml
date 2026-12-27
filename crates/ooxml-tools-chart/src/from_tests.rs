#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use ooxml_tools::sources::Day;
use serde_json::json;

fn map(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap()
}

fn read() -> TryCall {
    TryCall {
        tool: "edit_chart".to_owned(),
        arguments: map(json!({"doc": "d1", "target": "256.2", "action": "read"})),
        fill: Vec::new(),
    }
}

/// `set_values` takes the new categories and replaces the series' entry where it stands;
/// another series from another source names its own origin.
#[test]
fn set_values_replaces_the_series_entry_where_it_stands() {
    let before = map(json!({"source": "d:a", "version": 1, "categories": {"column": "x"},
        "series": [{"name": "A", "column": "a"}, {"name": "B", "column": "b"}]}));
    let found = map(json!({"source": "d:b", "version": 2, "categories": {"column": "y"},
        "series": [{"name": "A", "column": "c"}]}));
    let after = merged(Some(before), &found, ChartAction::SetValues);
    assert_eq!(
        Value::Object(after),
        json!({"source": "d:b", "version": 2, "categories": {"column": "y"}, "series": [
            {"name": "A", "column": "c"},
            {"name": "B", "source": "d:a", "version": 1, "column": "b"}]})
    );
}

/// `add_series` keeps the record's own origin and appends the new entry naming its own.
#[test]
fn add_series_appends_an_entry_naming_its_own_origin() {
    let before = map(json!({"source": "d:a", "series": [{"name": "A", "column": "a"}]}));
    let found = map(json!({"source": "d:b", "series": [{"name": "C", "column": "c"}]}));
    let after = merged(Some(before), &found, ChartAction::AddSeries);
    assert_eq!(
        Value::Object(after),
        json!({"source": "d:a", "series": [{"name": "A", "column": "a"},
            {"name": "C", "source": "d:b", "column": "c"}]})
    );
    let add = merged(Some(map(json!({"source": "d:a"}))), &found, ChartAction::Add);
    assert_eq!(add, found);
}

fn dated() -> SourceRows {
    SourceRows {
        given: "d:dated".to_owned(),
        address: "d:dated".to_owned(),
        columns: vec!["due".to_owned(), "rating".to_owned()],
        types: Some(vec![Some("date".to_owned()), None]),
        rows: vec![
            vec![Cell::Date(Day::new(2026, 3, 1).unwrap()), Cell::Int("4".to_owned())],
            vec![Cell::Date(Day::new(2026, 3, 2).unwrap()), Cell::Blank],
        ],
        sources: None,
        doc: None,
        name: None,
        version: None,
        stale: false,
        cache: None,
        warnings: Vec::new(),
        near: None,
    }
}

/// A date column's rows match a chart's categories whether they were kept as ISO dates, as
/// serials or as the locale writes them; a row no category takes is refused.
#[test]
fn date_rows_match_categories_written_either_way() {
    let rows = dated();
    let call = read();
    let source = Source {
        rows: &rows,
        locale: Locale::default(),
        read: &call,
    };
    let iso = [json!("2026-03-02"), json!("2026-03-01")];
    assert_eq!(matched(&source, 0, &iso, "columns[0]").unwrap(), vec![1, 0]);
    let serials = [json!(46082), json!(46083)];
    assert_eq!(matched(&source, 0, &serials, "columns[0]").unwrap(), vec![0, 1]);
    let written = [json!("3/1/2026"), json!("3/2/2026")];
    assert_eq!(matched(&source, 0, &written, "columns[0]").unwrap(), vec![0, 1]);
    let short = matched(&source, 0, &iso[..1], "columns[0]").unwrap_err();
    assert_eq!(short.field(), Some("from"));
    assert!(
        short.message().starts_with("row 1 of d:dated match no category"),
        "{}",
        short.message()
    );
}

/// A blank is a blank point; text is refused naming its cell, never converted.
#[test]
fn series_values_are_numbers_or_blank_points() {
    let rows = dated();
    let call = read();
    let source = Source {
        rows: &rows,
        locale: Locale::default(),
        read: &call,
    };
    assert_eq!(
        numbers(&source, 1, &[0, 1], "columns[1]", true).unwrap(),
        vec![Some(4.0), None]
    );
    let refused = numbers(&source, 0, &[0], "from", true).unwrap_err();
    assert_eq!(refused.field(), Some("from"));
    assert!(
        refused.message().contains("is a date, not a number"),
        "{}",
        refused.message()
    );
}
