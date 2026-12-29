//! Owns: a table's rows stored taller than their text, as the checks state them (`row_slack`).
//!
//! Must not: judge a row (`ooxml_slides_layout::checks::row_slack` does).

use super::pt;
use ooxml_slides_layout::checks::row_slack::RowSlack;
use serde_json::{Map, Value};

const NOTE: &str = "row_slack: table rows stored taller than their text (h, a minimum PowerPoint keeps when text gets shorter: rows copied from a sample keep its height), so gaps differ row to row; fix is the call that sets them to their text's height. Ignore if the heights are meant";
/// At most this many rows listed per table in `row_slack`; `more` counts the rest.
const ROWS: usize = 10;

/// `row_slack`'s entry for a table (0.1's `row_slack_json`): its rows stored taller than their
/// text, points, at most [`ROWS`], and the `fit_rows` call that fits them.
pub(super) fn entry(shape: Value, table: &RowSlack) -> Value {
    let rows: Vec<Value> = table
        .rows
        .iter()
        .take(ROWS)
        .map(|(row, stored, text)| {
            let mut entry = Map::new();
            entry.insert("row".into(), Value::from(*row));
            entry.insert("h".into(), pt(*stored));
            entry.insert("text".into(), pt(*text));
            Value::Object(entry)
        })
        .collect();
    let mut fix = Map::new();
    fix.insert("tool".into(), Value::from("ppt_edit_table"));
    fix.insert("target".into(), shape.clone());
    fix.insert("action".into(), Value::from("fit_rows"));
    let mut entry = Map::new();
    entry.insert("shape".into(), shape);
    entry.insert("rows".into(), Value::from(rows));
    entry.insert("fix".into(), Value::Object(fix));
    if table.rows.len() > ROWS {
        entry.insert("more".into(), Value::from(table.rows.len() - ROWS));
    }
    Value::Object(entry)
}

/// `row_slack` of `found` in `out`; nothing of none.
pub(super) fn list(found: Vec<Value>, out: &mut Map<String, Value>) {
    if !found.is_empty() {
        out.insert("row_slack".into(), Value::from(found));
        out.insert("row_slack_note".into(), Value::from(NOTE));
    }
}
