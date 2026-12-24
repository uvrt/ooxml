#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{
    after_cells, after_column_delete, after_column_insert, after_rows, cells_moved, facts_record, facts_written, Moved,
};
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

#[test]
fn a_table_record_follows_rows_and_columns_put_in_and_taken_out() {
    let record = object(json!({"v": 1, "header_row": 1, "first_row": 2, "columns": [
        {"col": 0, "rows": "1-2"}, {"col": 2, "rows": "1-2"}
    ]}));
    // above the block, or at its top when put in: the block moves
    let down = after_rows(Some(&record), 1, 1).unwrap();
    assert_eq!(
        (down["header_row"].clone(), down["first_row"].clone()),
        (json!(2), json!(3))
    );
    let up = after_rows(Some(&record), 0, -1).unwrap();
    assert_eq!(
        (up["header_row"].clone(), up["first_row"].clone()),
        (json!(0), json!(1))
    );
    // inside it: dropped; below it: kept
    assert_eq!(after_rows(Some(&record), 2, 1), None);
    assert_eq!(after_rows(Some(&record), 1, -1), None);
    assert_eq!(after_rows(Some(&record), 4, 1), Some(record.clone()));
    // columns: the entries at or right of an insert move right; a deleted one goes
    let right = after_column_insert(Some(&record), 1).unwrap();
    assert_eq!(
        right["columns"],
        json!([{"col": 0, "rows": "1-2"}, {"col": 3, "rows": "1-2"}])
    );
    let left = after_column_delete(Some(&record), 0).unwrap();
    assert_eq!(left["columns"], json!([{"col": 1, "rows": "1-2"}]));
    assert_eq!(after_column_delete(Some(&left), 1), None);
}

#[test]
fn cell_facts_move_with_their_cells() {
    let kept = object(json!({"v": 1, "facts": [
        {"value": 1, "p": 0, "at": 0, "cell": [0, 0]},
        {"value": 2, "p": 0, "at": 0, "cell": [2, 1]},
        {"value": 3, "p": 0, "at": 0}
    ], "labels": [{"text": "x", "cell": [1, 1]}]}));
    let after = cells_moved(Some(&kept), Moved::RowIn(1), &[]).unwrap().unwrap();
    assert_eq!(after["facts"][1]["cell"], json!([3, 1]));
    assert_eq!(after["facts"][0]["cell"], json!([0, 0]));
    assert_eq!(after["labels"][0]["cell"], json!([2, 1]));
    let after = cells_moved(Some(&kept), Moved::RowOut(2), &[]).unwrap().unwrap();
    assert_eq!(after["facts"].as_array().unwrap().len(), 2);
    let after = cells_moved(Some(&kept), Moved::ColumnOut(0), &[]).unwrap().unwrap();
    assert_eq!(after["facts"][0]["cell"], json!([2, 0]));
    // cells written some other way: their facts go; nothing to follow: nothing stored
    let after = cells_moved(Some(&kept), Moved::None, &[(0, 0), (1, 1)])
        .unwrap()
        .unwrap();
    assert!(!after.contains_key("labels"));
    assert_eq!(cells_moved(Some(&kept), Moved::RowIn(9), &[]), None);
    assert_eq!(cells_moved(None, Moved::RowIn(0), &[]), None);
}

#[test]
fn tags_kept_in_one_go_are_those_kept_one_by_one() {
    use super::tags::{held, stored, stored_each, tags_part, value, FACTS_TAG};
    let slide = "ppt/slides/slide2.xml";
    // a made-up deck: test_golden's pilot-retrospective.pptx
    let sample: &[u8] = include_bytes!(
        "../../../ooxml-oracle/frozen/pptx-agent/streams/inputs/ea2c5453e264914b79f4286ed5bd13b1e8426687424b16ff42f75b438b19b03f.pptx"
    );
    let deck = ooxml_opc::Package::open(std::sync::Arc::from(sample), &ooxml_opc::Limits::default()).unwrap();
    let mut one = deck.clone();
    for (local, text) in [("2", Some("a")), ("3", Some("b")), ("2", None), ("2", Some("c"))] {
        one = stored(&one, slide, local, FACTS_TAG, text).unwrap().package.unwrap();
    }
    let first = stored_each(&deck, slide, FACTS_TAG, &[("2", Some("a")), ("3", Some("b"))]).unwrap();
    let each = stored_each(
        &first.package.unwrap(),
        slide,
        FACTS_TAG,
        &[("2", None), ("3", Some("b")), ("2", Some("c"))],
    )
    .unwrap();
    // the tags parts it found, for the edit to depend on
    assert!(each.read.contains("ppt/tags/tag1.xml") && each.read.contains("ppt/tags/tag2.xml"));
    let each = each.package.unwrap();
    assert!(each.same_content_except(&one, |_| false));
    let all = held(&each, slide, FACTS_TAG).unwrap();
    assert_eq!(all.len(), 2);
    for (local, (tags, text)) in all {
        assert_eq!(tags_part(&each, slide, &local).unwrap(), Some(tags));
        assert_eq!(value(&each, slide, &local, FACTS_TAG).unwrap(), text);
    }
    // the same again changes nothing
    let again = stored_each(&each, slide, FACTS_TAG, &[("2", Some("c")), ("3", Some("b"))]).unwrap();
    assert!(again.package.is_none());
}
