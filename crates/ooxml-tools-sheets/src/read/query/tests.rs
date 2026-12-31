//! A query's filters, types and sort over made-up rows, as xlsx-agent 0.1.43's `query.py`
//! gives them.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use super::filter::{iso_key, loose_text};
use super::matches::{matches, Filter, Matches, Rows, SortBy, Typed};
use super::Refused;
use ooxml_tools::ToolError;
use serde_json::{json, Map, Value};

/// Rows of made-up values: each a JSON cell as a read gives it (`t`, `v`, `serial`).
struct Made {
    columns: Vec<String>,
    rows: Vec<Vec<Value>>,
}

impl Rows for Made {
    fn columns(&self) -> &[String] {
        &self.columns
    }

    fn column(&self, name: &str) -> Result<usize, ToolError> {
        let folded = ooxml_base::pystr::casefold(name);
        self.columns
            .iter()
            .position(|c| ooxml_base::pystr::casefold(c) == folded)
            .ok_or_else(|| ToolError::internal(format!("no column {name}"), "test"))
    }

    fn count(&self) -> usize {
        self.rows.len()
    }

    fn value(&self, position: usize, offset: usize) -> Result<Typed, ToolError> {
        let mut json: Map<String, Value> = self.rows[position - 1][offset].as_object().cloned().unwrap_or_default();
        json.insert(
            "a".into(),
            Value::from(format!("S!{}{}", ["A", "B", "C"][offset], position + 1)),
        );
        Ok(Typed {
            json,
            row: u64::try_from(position + 1).unwrap(),
        })
    }

    fn date1904(&self) -> bool {
        false
    }

    fn none_unchecked(&self) -> bool {
        true
    }
}

fn n(v: f64) -> Value {
    json!({"t": "number", "v": v})
}

fn s(v: &str) -> Value {
    json!({"t": "text", "v": v})
}

fn blank() -> Value {
    json!({"t": "blank", "v": null})
}

fn made() -> Made {
    Made {
        columns: vec!["Name".into(), "Price".into(), "Day".into()],
        rows: vec![
            vec![
                s("Bolt"),
                n(5.0),
                json!({"t": "date", "v": "2026-01-05", "serial": 46027.0}),
            ],
            vec![
                s("nut"),
                n(2.5),
                json!({"t": "date", "v": "2026-01-06", "serial": 46028.0}),
            ],
            vec![s("Washer A"), s("n/a"), blank()],
            vec![
                s("bolt"),
                n(7.0),
                json!({"t": "date", "v": "2026-01-04", "serial": 46026.0}),
            ],
            vec![
                blank(),
                n(5.0),
                json!({"t": "date", "v": "2026-01-05", "serial": 46027.0}),
            ],
        ],
    }
}

fn filter<'a>(column: &'a str, op: &'a str, value: Option<&'a Value>) -> Filter<'a> {
    Filter {
        column,
        op,
        value,
        values: None,
        loose: false,
    }
}

fn found(rows: &Made, filters: &[Filter<'_>], sort: &[SortBy<'_>]) -> Matches {
    match matches(rows, filters, sort) {
        Ok(found) => found,
        Err(Refused::Query(e)) => panic!("{}: {}", e.code, e.message),
        Err(Refused::Tool(e)) => panic!("{e:?}"),
    }
}

#[test]
fn numbers_compare_as_stored_and_other_types_are_not_compared() {
    let rows = made();
    let five = Value::from("5");
    let got = found(&rows, &[filter("price", "gte", Some(&five))], &[]);
    assert_eq!(got.rows, vec![1, 4, 5]);
    assert_eq!(got.types, vec![("Price".to_owned(), "number")]);
    assert_eq!(got.not_compared.len(), 1);
    assert_eq!(got.not_compared[0].1.count, 1);
    assert_eq!(got.not_compared[0].1.first, vec!["S!B4".to_owned()]);
}

#[test]
fn text_eq_is_exact_contains_ignores_case_and_loose_ignores_space() {
    let rows = made();
    let bolt = Value::from("bolt");
    assert_eq!(found(&rows, &[filter("Name", "eq", Some(&bolt))], &[]).rows, vec![4]);
    assert_eq!(
        found(&rows, &[filter("Name", "contains", Some(&bolt))], &[]).rows,
        vec![1, 4]
    );
    let washer = Value::from("washera");
    let mut loose = filter("Name", "eq", Some(&washer));
    loose.loose = true;
    let got = found(&rows, &[loose], &[]);
    assert_eq!(got.rows, vec![3]);
    assert_eq!(got.loosened[0].1.count, 1);
    assert_eq!(loose_text("Straße \u{200b}X"), "strassex");
}

#[test]
fn dates_compare_by_day_and_sort_puts_blanks_last() {
    let rows = made();
    let day = Value::from("2026-01-05");
    assert_eq!(found(&rows, &[filter("Day", "eq", Some(&day))], &[]).rows, vec![1, 5]);
    let by = [SortBy {
        column: "Day",
        desc: true,
    }];
    assert_eq!(found(&rows, &[], &by).rows, vec![2, 1, 5, 4, 3]);
    let by_name = [SortBy {
        column: "Name",
        desc: false,
    }];
    assert_eq!(found(&rows, &[], &by_name).rows, vec![1, 4, 2, 3, 5]);
}

#[test]
fn a_test_the_column_type_does_not_take_is_refused_with_its_tests() {
    let rows = made();
    let five = Value::from("5");
    let Err(Refused::Query(e)) = matches(&rows, &[filter("Name", "gte", Some(&five))], &[]) else {
        panic!("not refused");
    };
    assert_eq!(e.code, "wrong_type");
    assert_eq!(e.column_type.as_deref(), Some("text"));
    assert!(e.valid_options.contains(&"contains".to_owned()));
    let Err(Refused::Query(e)) = matches(&rows, &[filter("Price", "eq", None)], &[]) else {
        panic!("not refused");
    };
    assert_eq!(e.code, "bad_filter");
    let word = Value::from("x");
    let Err(Refused::Query(e)) = matches(&rows, &[filter("Price", "gte", Some(&word))], &[]) else {
        panic!("not refused");
    };
    assert!(e.message.contains("is to be a number"), "{}", e.message);
}

#[test]
fn a_truth_test_with_a_placeholder_value_is_read_with_a_note() {
    let rows = Made {
        columns: vec!["Done".into()],
        rows: vec![
            vec![json!({"t": "bool", "v": true})],
            vec![json!({"t": "bool", "v": false})],
        ],
    };
    let empty = Value::from("");
    let got = found(&rows, &[filter("Done", "is_true", Some(&empty))], &[]);
    assert_eq!(got.rows, vec![1]);
    assert_eq!(
        got.notes,
        vec!["is_true on Done takes no value: its value changes nothing".to_owned()]
    );
    let no = Value::from("false");
    assert!(matches(&rows, &[filter("Done", "is_true", Some(&no))], &[]).is_err());
}

#[test]
fn iso_text_keys_as_serials_do() {
    assert_eq!(iso_key("2026-01-05", "date", false), Some(46027));
    assert_eq!(
        iso_key("2026-01-05T12:00:00Z", "datetime", false),
        Some(46027 * 86_400_000 + 43_200_000)
    );
    assert_eq!(iso_key("10:30", "time", false), Some(37_800_000));
    assert_eq!(iso_key("10:30:00.5", "time", false), Some(37_800_500));
    assert_eq!(iso_key("PT36H0M0S", "time", false), Some(129_600_000));
    assert_eq!(iso_key("PT", "time", false), None);
    assert_eq!(iso_key("25:00", "time", false), None);
    assert_eq!(iso_key("2026-02-30", "date", false), None);
    assert_eq!(iso_key("2026-01-05", "time", false), None);
}

#[test]
fn a_first_row_that_passes_and_is_dropped_for_its_type_leaves_each_filter_told() {
    let mut rows = made();
    // a number in the text column: it meets both filters, and is dropped at the end
    rows.rows[0][0] = n(5.0);
    let (five, three) = (json!("5"), json!(3));
    let both = [filter("Name", "eq", Some(&five)), filter("Price", "gte", Some(&three))];
    for filters in [&both[..1], &both[..]] {
        let matches = found(&rows, filters, &[]);
        assert_eq!(matches.rows, Vec::<usize>::new());
        let (mut data, mut warnings) = (Map::new(), Vec::new());
        matches.filters.report(&mut data, &mut warnings);
        assert_eq!(
            data["where_unmatched"],
            json!([{"at": "where[0]", "column": "Name", "t": "text", "has": ["nut", "Washer A", "bolt"]}])
        );
        assert_eq!(warnings.len(), 1);
    }
}
