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

/// Rows of `columns[0]`'s values `labels`, each with a number.
fn labelled(labels: Vec<Cell>) -> SourceRows {
    let mut rows = dated();
    rows.types = None;
    rows.rows = labels.into_iter().map(|l| vec![l, Cell::Int("1".to_owned())]).collect();
    rows
}

/// The rows matched to `wanted`, or the refusal's code and message.
fn rows_for(labels: Vec<Cell>, wanted: &[Value]) -> Result<Vec<usize>, String> {
    let (rows, call) = (labelled(labels), read());
    let source = Source {
        rows: &rows,
        locale: Locale::default(),
        read: &call,
    };
    matched(&source, 0, wanted, "columns[0]").map_err(|e| e.message().to_owned())
}

/// A chart made from logical values finds their rows again, as it wrote them.
#[test]
fn logical_rows_match_the_categories_written_for_them() {
    let labels = || vec![Cell::Bool(true), Cell::Bool(false)];
    assert_eq!(rows_for(labels(), &[json!("FALSE"), json!("TRUE")]), Ok(vec![1, 0]));
    assert_eq!(rows_for(labels(), &[json!("True"), json!("False")]), Ok(vec![0, 1]));
}

/// Calculated numbers match the text a category has now, the one written earlier (`%.15g`)
/// and the whole number itself.
#[test]
fn calculated_rows_match_the_categories_written_now_and_earlier() {
    let labels = || vec![Cell::Float(1.0 / 3.0), Cell::Float(0.1 + 0.2), Cell::Float(0.000_01)];
    let rows = Ok(vec![0, 1, 2]);
    assert_eq!(
        rows_for(labels(), &[json!("0.333333333"), json!("0.3"), json!("0.00001")]),
        rows
    );
    assert_eq!(
        rows_for(labels(), &[json!("0.333333333333333"), json!("0.3"), json!("1e-05")]),
        rows
    );
    assert_eq!(
        rows_for(labels(), &[json!(1.0 / 3.0), json!(0.1 + 0.2), json!(0.000_01)]),
        rows
    );
}

/// Two values one label is written for: each category goes to the row it names exactly, never
/// to the other's, and one that could be either row is refused.
#[test]
fn values_with_one_label_never_take_each_others_row() {
    let (third, typed) = (Cell::Float(1.0 / 3.0), Cell::Float(0.333_333_333));
    for (labels, rows) in [
        (vec![third.clone(), typed.clone()], vec![0, 1]),
        (vec![typed.clone(), third.clone()], vec![1, 0]),
    ] {
        let earlier = [json!("0.333333333333333"), json!("0.333333333")];
        assert_eq!(rows_for(labels, &earlier), Ok(rows));
    }
    let twice = rows_for(
        vec![third.clone(), typed],
        &[json!("0.333333333"), json!("0.333333333")],
    );
    assert!(twice.unwrap_err().starts_with("the chart has two categories alike"));
    // two calculated values, neither the label's own number
    let near = Cell::Float(1.0 / 3.0 + 1e-12);
    let either = rows_for(vec![third, near], &[json!("0.333333333"), json!("other")]);
    assert_eq!(either.unwrap_err(), "rows 1 and 2 of d:dated have the same category");
    // one row, the label of one category and the earlier label of another
    let both = [json!("0.333333333"), json!("0.333333333333333")];
    let one = rows_for(vec![Cell::Float(1.0 / 3.0), Cell::Float(0.5)], &both);
    assert!(one
        .unwrap_err()
        .starts_with("row 1 of d:dated is two of the chart's categories"));
}

/// A category is a label: a blank gives none, nor does a number that is not finite.
#[test]
fn a_category_that_is_blank_or_not_finite_is_refused() {
    for (value, kind) in [
        (Cell::Blank, "blank"),
        (Cell::Text(String::new()), "blank"),
        (Cell::Float(f64::INFINITY), "a number that is not finite"),
    ] {
        let (rows, call) = (labelled(vec![value]), read());
        let source = Source {
            rows: &rows,
            locale: Locale::default(),
            read: &call,
        };
        let refused = labels(&source, 0, &[0], "columns[0]").unwrap_err();
        let place = rows.where_is(0, 0);
        assert_eq!(
            refused.message(),
            format!("{place} is {kind}: a category needs a label")
        );
    }
}
