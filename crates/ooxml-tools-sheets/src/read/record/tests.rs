//! Values recorded over a made-up table Shelf (Ref, notes), as xlsx-agent 0.1.43's
//! `record.py` keeps them: one row per key in the table's order, sources the cells judged,
//! keys matched among the rows with text, a shared key refused alone, every problem refused
//! at once with its way out (rule 2), adding to a dataset, and numbers by their value.
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::engine::{earlier_rows, record_values, Item, RecordError, Recorded, RecordedDetail, Table};
use ooxml_sheets::cells::{CellData, ValueType};
use ooxml_sheets::source::{Region, RegionKind, Shape, SourceRows, SourceValue};
use ooxml_sheets::{Area, Cell};
use ooxml_tools::sources::Cell as DataCell;
use serde_json::{json, Value};

fn region(rows: usize) -> Region {
    Region {
        kind: RegionKind::Table,
        name: "Shelf".into(),
        scope: None,
        hidden: false,
        sheet: "S".into(),
        sheet_id: Some(1),
        area: Area {
            first: Cell { row: 1, column: 1 },
            last: Cell {
                row: u32::try_from(rows + 1).unwrap(),
                column: 2,
            },
        },
        header_rows: 1,
        totals_rows: 0,
        columns: vec!["Ref".into(), "notes".into()],
        key: None,
        flags: Vec::new(),
        headers: Vec::new(),
        notes: Vec::new(),
        about: None,
        shape: Shape::Rows,
        capacity: None,
        derived: Vec::new(),
        span: None,
        title: None,
        fills: Vec::new(),
    }
}

fn column(letter: char, values: &[Option<&str>]) -> SourceRows {
    let typed = |v: &Option<&str>| match v {
        Some(t) => SourceValue {
            v: CellData::Text((*t).to_owned()),
            t: ValueType::Text,
            format: None,
            shown: None,
        },
        None => SourceValue {
            v: CellData::Blank,
            t: ValueType::Blank,
            format: None,
            shown: None,
        },
    };
    SourceRows {
        address: "t:Shelf".into(),
        columns: vec![letter.to_string()],
        rows: values.iter().map(|v| vec![typed(v)]).collect(),
        sources: (0..values.len())
            .map(|i| vec![format!("S!{letter}{}", i + 2)])
            .collect(),
        key_first: false,
        types: vec![Some("text")],
        formats: vec![None],
        cache: Vec::new(),
        unverified: None,
        cleaned: None,
        unmatched: None,
        warnings: Vec::new(),
        near: Vec::new(),
    }
}

/// Shelf: S-01 done, S-02 (a heading row, no text), S-02 text, S-03 empty, S-04 text twice,
/// a row with text and no key, S-010 text.
fn shelf(region: &Region) -> Table<'_> {
    let keys = [
        Some("S-01"),
        Some("S-02"),
        Some("S-02"),
        Some("S-03"),
        Some("S-04"),
        Some("S-04"),
        None,
        Some("S-010"),
    ];
    let notes = [
        Some("all done"),
        None,
        Some("half"),
        Some("  "),
        Some("a"),
        Some("b"),
        Some("orphan"),
        Some("later"),
    ];
    Table {
        region,
        key_name: "Ref".into(),
        source_name: "notes".into(),
        keys: keys.iter().map(|k| k.map(str::to_owned)).collect(),
        key_rows: column('A', &keys),
        source_rows: column('B', &notes),
        cache: Vec::new(),
    }
}

fn items(values: &[Value]) -> Vec<Item<'_>> {
    values
        .iter()
        .map(|v| Item {
            key: v.get("key"),
            value: v.get("value"),
            note: v.get("note"),
        })
        .collect()
}

fn record(table: &Table<'_>, values: &Value, number: bool) -> Result<Recorded, RecordError> {
    let values = values.as_array().unwrap();
    record_values(table, ("outcome", number), &items(values), None, Vec::new())
}

#[test]
fn values_are_kept_in_row_order_traced_to_the_cells_judged() {
    let region = region(8);
    let table = shelf(&region);
    let recorded = record(
        &table,
        &json!([{"key": "S-02", "value": "partly", "note": "half"}, {"key": "S-01", "value": "done"}]),
        false,
    )
    .unwrap();
    assert_eq!(recorded.columns, ["Ref", "outcome", "note"]);
    assert_eq!(
        recorded.rows,
        vec![
            vec![
                DataCell::Text("S-01".into()),
                DataCell::Text("done".into()),
                DataCell::Blank
            ],
            vec![
                DataCell::Text("S-02".into()),
                DataCell::Text("partly".into()),
                DataCell::Text("half".into())
            ],
        ]
    );
    assert_eq!(
        recorded.sources[1],
        vec![
            vec!["S!A4".to_owned()],
            vec!["S!B4".to_owned()],
            vec!["S!B4".to_owned()]
        ]
    );
    // the heading row sharing S-02 has no text: left out, said in a note
    assert_eq!(recorded.notes.len(), 1);
    assert!(recorded.notes[0].starts_with("1 row(s) without text in notes share a key"));
    // the rows with text and no value, by key; the one with no key by place; S-04 held twice
    let missing: Vec<&str> = recorded.not_recorded.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(missing, ["S-04", "S-04", "S-010"]);
    assert_eq!(recorded.repeated, ["S-04"]);
    assert_eq!(recorded.no_key, ["t:Shelf/#7"]);
    assert_eq!(recorded.shared, ["t:Shelf/#5", "t:Shelf/#6"]);
    assert_eq!(recorded.counts, [("done".to_owned(), 1), ("partly".to_owned(), 1)]);
}

#[test]
fn a_shared_key_is_refused_alone_and_the_rest_recorded() {
    let region = region(8);
    let table = shelf(&region);
    let recorded = record(
        &table,
        &json!([{"key": "S-04", "value": "x"}, {"key": "S-01", "value": "y"}]),
        false,
    )
    .unwrap();
    assert_eq!(recorded.recorded(), 1);
    assert_eq!(
        Value::Object(recorded.refused[0].clone()),
        json!({"code": "key_shared", "item": 0, "key": "S-04", "rows": ["t:Shelf/#5/Ref", "t:Shelf/#6/Ref"]})
    );
    // with nothing else to record, the call is refused
    let error = record(&table, &json!([{"key": "S-04", "value": "x"}]), false)
        .err()
        .unwrap();
    assert_eq!(error.code, "key_shared");
}

#[test]
fn every_problem_is_refused_at_once_with_its_way_out() {
    let region = region(8);
    let table = shelf(&region);
    let error = record(
        &table,
        &json!([{"key": "s 10", "value": "x"}, {"key": "S-03", "value": "x"}, {"key": "S-01", "value": "x"},
                {"key": "S-01", "value": "y"}, {"key": "S-02", "value": "  "}, {"key": "nope", "value": "x"}]),
        false,
    )
    .err()
    .unwrap();
    assert_eq!(error.code, "unknown_key");
    assert_eq!(error.field, "values");
    let problems: Vec<Value> = error.problems.iter().cloned().map(Value::Object).collect();
    assert_eq!(
        problems,
        vec![
            json!({"code": "unknown_key", "item": 0, "like": [{"row": "t:Shelf/#8/Ref", "key": "S-010"}]}),
            json!({"code": "empty_source", "item": 1, "row": "t:Shelf/#4/notes"}),
            json!({"code": "key_twice", "item": 3, "row": "t:Shelf/#1/Ref", "first": 2}),
            json!({"code": "empty_value", "item": 4, "row": "t:Shelf/#3/Ref"}),
            json!({"code": "unknown_key", "item": 5, "like": []}),
        ]
    );
    assert_eq!(error.valid_options, ["t:Shelf/#8/Ref"]);
    assert_eq!(
        error.message,
        "nothing was recorded from t:Shelf: unknown key (2): values[0], values[5]; source cell empty (nothing there was judged) (1): values[1]; key given twice (1): values[3]; empty value (leave the key out to record nothing for it) (1): values[4]. keys are matched exactly as column 'Ref' holds them; problems' like gives the rows whose key is loosely equal (case, spaces, separators, leading zeros) and that key as held: send it so; leave out the keys whose 'notes' is empty"
    );
}

#[test]
fn numbers_are_kept_by_value_and_counted_once() {
    let region = region(8);
    let table = shelf(&region);
    let recorded = record(
        &table,
        &json!([{"key": "S-01", "value": 3}, {"key": "S-02", "value": "3.0"}, {"key": "S-010", "value": " +007 "}]),
        true,
    )
    .unwrap();
    assert_eq!(recorded.rows[0][1], DataCell::Int("3".into()));
    assert_eq!(recorded.rows[1][1], DataCell::Float(3.0));
    assert_eq!(recorded.counts, [("3".to_owned(), 2), ("7".to_owned(), 1)]);
    let error = record(&table, &json!([{"key": "S-01", "value": "1,5"}]), true)
        .err()
        .unwrap();
    assert_eq!(error.code, "not_number");
}

#[test]
fn adding_keeps_earlier_values_and_refuses_a_changed_one() {
    let region = region(8);
    let table = shelf(&region);
    let made = |type_| RecordedDetail {
        table: "t:Shelf".into(),
        key: "Ref".into(),
        source: "notes".into(),
        column: "outcome".into(),
        type_,
    };
    let first = record(
        &table,
        &json!([{"key": "S-01", "value": "done", "note": "kept"}]),
        false,
    )
    .unwrap();
    let dataset = first.dataset(made("text")).unwrap();
    let values = json!([{"key": "S-01", "value": "done"}, {"key": "S-010", "value": "later"}]);
    let earlier = earlier_rows(&dataset, &made("text")).unwrap();
    let both = record_values(
        &table,
        ("outcome", false),
        &items(values.as_array().unwrap()),
        Some(earlier),
        Vec::new(),
    )
    .unwrap();
    assert_eq!(both.recorded(), 2);
    assert_eq!(both.added, 1);
    assert_eq!(both.rows[0][2], DataCell::Text("kept".into()));
    let changed = json!([{"key": "S-01", "value": "other"}]);
    let earlier = earlier_rows(&dataset, &made("text")).unwrap();
    let error = record_values(
        &table,
        ("outcome", false),
        &items(changed.as_array().unwrap()),
        Some(earlier),
        Vec::new(),
    )
    .err()
    .unwrap();
    assert_eq!(error.code, "already_recorded");
    let mismatch = earlier_rows(&dataset, &made("number")).err().unwrap();
    assert_eq!(mismatch.code, "add_mismatch");
    assert!(mismatch.message.contains("type 'text' (this call 'number')"));
}
