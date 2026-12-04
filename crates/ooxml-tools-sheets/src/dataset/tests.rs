//! A dataset read as a table: its values typed, what its addresses name, its keys. Every
//! name and figure is made up.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::{DatasetTable, DerivedDetail};
use ooxml_sheets::address::{parse_address, Address, DatasetAddress};
use ooxml_sheets::source::{cut_sources, SourceErrorKind};
use ooxml_tools::datasets::Dataset;
use ooxml_tools::sources::{Cell, Clock, Day};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;

fn regions() -> Dataset {
    let row = |region: &str, total: f64, when: Cell| vec![Cell::Text(region.into()), Cell::Float(total), when];
    Dataset::new(
        vec!["Region".into(), "total".into(), "when".into()],
        vec![
            row("North", 3.5, Cell::Date(Day::new(2026, 3, 1).unwrap())),
            row("South", 0.25, Cell::Text("2026-04-01".into())),
            row("East", 1.0, Cell::Blank),
        ],
    )
    .unwrap()
    .with_keys(1)
    .unwrap()
    .with_types(vec![Some("text".into()), Some("percent".into()), None])
    .unwrap()
    .with_sources(vec![
        vec![vec![], vec!["Sales!C2:C3".into(), "Sales!C5".into()], vec![]],
        vec![vec![], vec!["t:Sales/{S-01,S-02,S-03}/Amount".into()], vec![]],
        vec![vec![], vec![], vec![]],
    ])
    .unwrap()
}

fn address(text: &str) -> DatasetAddress {
    match parse_address(text).unwrap() {
        Address::Dataset(address) => address,
        other => panic!("not a dataset: {other:?}"),
    }
}

#[test]
fn values_are_typed_by_their_columns_label_with_their_address() {
    let data = regions();
    let table = DatasetTable::new("d:by_region", &data);
    let total = table.value(1, 1, None);
    assert_eq!(
        total.json(),
        json!({"a": "d:by_region/#1/total", "v": 3.5, "t": "percent"})
            .as_object()
            .unwrap()
            .clone()
    );
    assert_eq!(table.value(1, 2, None).v, json!("2026-03-01"));
    assert_eq!(table.value(1, 2, None).t, "date");
    let text = table.value(2, 2, None);
    assert_eq!(
        (text.t, text.issue),
        ("text", Some("date_as_text")),
        "ISO text unlabelled"
    );
    assert_eq!(table.value(3, 2, None).t, "blank");
}

#[test]
fn a_datetime_rounds_to_the_millisecond_and_a_time_stays_in_its_day() {
    let at = Clock {
        hour: 23,
        minute: 59,
        second: 59,
        micro: 999_600,
    };
    let data = Dataset::new(
        vec!["at".into(), "clock".into()],
        vec![vec![
            Cell::DateTime(Day::new(2026, 12, 31).unwrap(), at),
            Cell::Time(at),
        ]],
    )
    .unwrap();
    let table = DatasetTable::new("t", &data);
    assert_eq!(table.value(1, 0, None).v, json!("2027-01-01T00:00:00"));
    assert_eq!(table.value(1, 1, None).v, json!("23:59:59.999"));
}

#[test]
fn addresses_select_rows_by_position_key_range_and_key_set() {
    let data = regions();
    let table = DatasetTable::new("by_region", &data);
    let by_key = table.select(&address("d:by_region/South/total"), None).unwrap();
    assert_eq!(
        (by_key.text.as_str(), by_key.order()),
        ("d:by_region/#2/total", vec![2])
    );
    let set = table.select(&address("d:by_region/{East,North}"), None).unwrap();
    assert_eq!(set.order(), vec![3, 1]);
    let range = table.select(&address("d:by_region/#2:"), None).unwrap();
    assert_eq!((range.order(), range.offsets.len()), (vec![2, 3], 3));
    let past = table.select(&address("d:by_region/#2:#9"), None).unwrap_err();
    assert_eq!(past.kind, SourceErrorKind::Region("position_out_of_range"));
    assert_eq!(past.valid_options, vec!["d:by_region/#2:#3"]);
    let missing = table.select(&address("d:by_region/West"), None).unwrap_err();
    assert_eq!(missing.kind, SourceErrorKind::NotFound { what: "key" });
}

#[test]
fn a_dataset_without_a_key_column_names_the_columns_that_could_be() {
    let data = regions().with_keys(0).unwrap();
    let table = DatasetTable::new("by_region", &data);
    let refused = table.select(&address("d:by_region/North"), None).unwrap_err();
    assert_eq!(refused.kind, SourceErrorKind::Region("no_key_column"));
    assert_eq!(refused.valid_options, vec!["Region"], "a percent is no key");
    assert!(
        refused
            .message
            .starts_with("d:by_region has no key column; name the column"),
        "{}",
        refused.message
    );
    let keyed = table.select(&address("d:by_region/North"), Some("region")).unwrap();
    assert_eq!(keyed.order(), vec![1]);
}

#[test]
fn a_values_sources_are_cut_by_unit() {
    let data = regions();
    let table = DatasetTable::new("by_region", &data);
    let value = table.value(2, 1, Some(2));
    assert_eq!(value.sources, Some((vec!["t:Sales/{S-01,S-02}/Amount".to_owned()], 1)));
    assert_eq!(
        cut_sources(&table.cell_sources(1, 1), 8),
        (vec!["Sales!C2:C3".to_owned(), "Sales!C5".to_owned()], 0)
    );
}

#[test]
fn a_derives_detail_gives_its_lists_and_filled_values() {
    let detail = DerivedDetail {
        date1904: true,
        lists: HashMap::from([((1, 0), vec![Cell::Text("a".into()), Cell::Text("b".into())])]),
        filled_from: HashMap::from([((2, 0), "Default".to_owned())]),
        ..DerivedDetail::default()
    };
    let data = regions().with_detail(Arc::new(detail));
    let table = DatasetTable::new("by_region", &data);
    assert!(table.date1904());
    let list = table.value(1, 0, None);
    assert_eq!((list.t, list.v.clone()), ("list", json!(["a", "b"])));
    assert_eq!(table.value(2, 0, None).filled.as_deref(), Some("Default"));
}
