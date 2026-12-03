#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{after_cells, facts_record, facts_written};
use serde_json::{json, Map, Value};

fn object(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

#[test]
fn a_fact_the_edit_touches_goes_and_the_record_with_it() {
    let kept =
        object(json!({"v": 1, "facts": [{"source": "slide:s:259", "slide": 259, "text": "4", "p": 0, "at": 9}]}));
    assert_eq!(
        facts_written(Some(&kept), None, "Close on 4", "Close on 9", &[]),
        Some(None)
    );
    // moved with the text before it
    let after = facts_written(Some(&kept), None, "Close on 4", "We close on 4", &[])
        .unwrap()
        .unwrap();
    assert_eq!(
        Value::Object(after),
        json!({"v": 1, "facts": [{"source": "slide:s:259", "slide": 259, "text": "4", "p": 0, "at": 12}]})
    );
    // no facts and none new: nothing to store
    assert_eq!(facts_written(None, None, "a", "b", &[]), None);
}

#[test]
fn new_facts_are_kept_in_place_order_beside_another_cells() {
    let kept = object(json!({"v": 1, "facts": [
        {"text": "7", "p": 0, "at": 0, "cell": [0, 0]},
        {"text": "12", "p": 0, "at": 4, "cell": [1, 2]}
    ]}));
    let new = [json!({"source": "d:x/a", "text": "3", "p": 0, "at": 0})];
    let after = facts_written(Some(&kept), Some((1, 2)), "Got 12", "3 Got 12", &new)
        .unwrap()
        .unwrap();
    assert_eq!(
        Value::Object(after),
        json!({"v": 1, "facts": [
            {"text": "7", "p": 0, "at": 0, "cell": [0, 0]},
            {"source": "d:x/a", "text": "3", "p": 0, "at": 0, "cell": [1, 2]},
            {"text": "12", "p": 0, "at": 6, "cell": [1, 2]}
        ]})
    );
    // a new fact not where it says is not kept
    let wrong = [json!({"text": "9", "p": 0, "at": 0})];
    assert_eq!(facts_written(None, None, "", "3", &wrong), Some(None));
}

#[test]
fn a_label_is_the_whole_text_and_stays_it() {
    let kept = object(json!({"v": 1, "facts": [], "labels": [{"text": "Low", "value": 1.5, "p": 0, "at": 0}]}));
    let after = facts_written(Some(&kept), None, "Low", "Lower", &[]).unwrap().unwrap();
    assert_eq!(
        Value::Object(after),
        json!({"v": 1, "facts": [], "labels": [{"text": "Lower", "value": 1.5, "p": 0, "at": 0}]})
    );
    assert_eq!(facts_record(Vec::new(), Vec::new()), None);
}

#[test]
fn a_written_cell_takes_its_column_out_of_the_table_record() {
    let record = object(json!({"v": 1, "header_row": 0, "first_row": 1, "columns": [
        {"col": 0, "rows": "1-3"}, {"col": 1, "rows": "1-3"}
    ]}));
    let after = after_cells(Some(&record), &[(2, 1)]).unwrap();
    assert_eq!(after.get("columns"), Some(&json!([{"col": 0, "rows": "1-3"}])));
    // below the block: kept as it is
    assert_eq!(after_cells(Some(&record), &[(4, 1)]), Some(record.clone()));
    // the last column gone: no record
    assert_eq!(after_cells(Some(&after), &[(0, 0)]), None);
    // a record the rules cannot read is dropped
    assert_eq!(after_cells(Some(&object(json!({"v": 1}))), &[(0, 0)]), None);
}
