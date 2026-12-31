//! Filters of a workbook that find nothing (round 89): a text written in quotes is read
//! without them where only so its column holds it (`xlsx_query`, `xlsx_derive`, its
//! `pivot_values`, the AutoFilter), a cell that holds the quotes is found first, and a filter
//! that finds no rows is named, its column's values in the data alone. All made up.

use crate::common::{call, call_as, session};
use ooxml_session::{CallContext, Session};
use serde_json::{json, Value};
use std::sync::Arc;

const PARTS: [(&str, &str, f64); 5] = [
    ("A1", "Governance", 1.0),
    ("A2", "Access", 3.0),
    ("A3", "Access", 2.0),
    ("A4", "\"Backup\"", 4.0),
    ("A5", "Backup", 5.0),
];

/// A workbook with the table Scores (id, part, score).
fn scores(s: &Session) -> String {
    let doc = super::filters::blank(s).to_string();
    let rows: Vec<Value> = PARTS
        .iter()
        .map(|(id, part, n)| json!([{"text": id}, {"text": part}, {"number": n}]))
        .collect();
    let args = json!({"doc": doc, "at": "Sheet1!A1", "headers": ["id", "part", "score"], "table": true,
                      "name": "Scores", "rows": rows});
    let done = call(s, "xlsx_write_table", args);
    assert_eq!(done["ok"], json!(true), "{done}");
    doc
}

fn query(s: &Session, doc: &str, filters: Value) -> Value {
    let done = call(
        s,
        "xlsx_query",
        json!({"doc": doc, "table": "t:Scores", "where": filters}),
    );
    assert_eq!(done["ok"], json!(true), "{done}");
    done
}

fn warned(done: &Value) -> String {
    done["warnings"].to_string()
}

#[test]
fn a_quoted_text_is_read_without_its_quotes_where_only_so_it_is_found() {
    let s = session();
    let doc = scores(&s);
    for (filter, total) in [
        (json!({"op": "eq", "value": "\"Access\""}), 2),
        (json!({"op": "eq", "value": "\u{2018}ACCESS\u{2019}", "loose": true}), 2),
        (json!({"op": "in", "values": ["Governance", "'Access'"]}), 3),
        (json!({"op": "contains", "value": "\"access\""}), 2),
        (json!({"op": "contains_any", "values": ["\"gov\"", "\"acc\""]}), 3),
    ] {
        let mut item = filter.clone();
        item["column"] = json!("part");
        let done = query(&s, &doc, json!([item]));
        assert_eq!(done["total"], json!(total), "{filter} {done}");
        assert!(warned(&done).contains("read without its quotes"), "{done}");
        assert!(!warned(&done).to_lowercase().contains("access"), "{done}");
    }
    // the cell that holds the quotes is found, and it alone
    let done = query(&s, &doc, json!([{"column": "part", "op": "eq", "value": "\"Backup\""}]));
    assert_eq!((&done["total"], &done["warnings"]), (&json!(1), &json!([])), "{done}");
}

#[test]
fn a_filter_that_finds_no_rows_is_named_with_what_its_column_has() {
    let s = session();
    let doc = scores(&s);
    let done = query(
        &s,
        &doc,
        json!([{"column": "score", "op": "gte", "value": "2"}, {"column": "part", "op": "eq", "value": "Training"}]),
    );
    assert_eq!(
        done["data"]["where_unmatched"],
        json!([{"at": "where[1]", "column": "part", "t": "text",
                "has": ["Governance", "Access", "\"Backup\"", "Backup"]}]),
        "{done}"
    );
    let text = warned(&done);
    assert!(text.contains("where[1] (part eq) finds no rows"), "{text}");
    assert!(!text.contains("Governance") && !text.contains("Training"), "{text}");

    let done = query(&s, &doc, json!([{"column": "score", "op": "lte", "value": "0"}]));
    let range = &done["data"]["where_unmatched"][0];
    assert_eq!((&range["least"], &range["greatest"]), (&json!(1), &json!(5)), "{done}");

    let both =
        json!([{"column": "score", "op": "gte", "value": "4"}, {"column": "part", "op": "eq", "value": "Access"}]);
    let done = query(&s, &doc, both);
    assert!(warned(&done).contains("no row meets them all"), "{done}");
    // what loose would find is said first
    let done = query(&s, &doc, json!([{"column": "part", "op": "eq", "value": "access"}]));
    assert!(
        done["warnings"][0].as_str().is_some_and(|w| w.contains("loose: true")),
        "{done}"
    );
}

#[test]
fn a_derive_says_it_too_measures_or_none_and_from_a_dataset() {
    let s = session();
    let doc = scores(&s);
    let context = CallContext {
        datasets: Some(Arc::new(super::one_value::Kept::default())),
        ..CallContext::default()
    };
    let derive = |more: Value| {
        let mut args = json!({"doc": doc, "from": "t:Scores", "id": "x"});
        if let (Some(args), Value::Object(more)) = (args.as_object_mut(), more) {
            args.extend(more);
        }
        let done = call_as(&s, "xlsx_derive", args, &context);
        assert_eq!(done["ok"], json!(true), "{done}");
        done
    };
    let access = json!([{"column": "part", "op": "eq", "value": "\"Access\""}]);
    assert_eq!(derive(json!({"where": access}))["total"], json!(2));
    let counted = derive(json!({"where": access, "measures": [{"fn": "count"}]}));
    assert_eq!(counted["data"]["matched"], json!(2), "{counted}");
    // a count of no rows is a row: what matched decides, not what came out
    let none = json!([{"column": "part", "op": "eq", "value": "Training"}]);
    let done = derive(json!({"where": none, "measures": [{"fn": "count"}]}));
    assert_eq!(done["total"], json!(1), "{done}");
    assert!(warned(&done).contains("where[0] (part eq) finds no rows"), "{done}");
    let done = derive(json!({"group_by": ["id"], "pivot": "part", "pivot_values": ["\"Access\"", "Backup"]}));
    assert_eq!(done["data"]["columns"], json!(["id", "Access", "Backup"]), "{done}");
    assert!(
        warned(&done).contains("pivot_values[0] read without its quotes"),
        "{done}"
    );

    derive(json!({"id": "all", "sort": [{"column": "id"}]}));
    let done = derive(json!({"from": "d:all", "where": access}));
    assert_eq!(done["total"], json!(2), "{done}");
    let args = json!({"doc": doc, "table": "d:all", "where": access});
    let done = call_as(&s, "xlsx_query", args, &context);
    assert_eq!(done["total"], json!(2), "{done}");
    assert_eq!(
        done["data"]["unquoted"],
        json!([{"at": "where[0].value", "v": "Access"}]),
        "{done}"
    );
}

#[test]
fn a_second_page_reads_it_as_the_first_did() {
    let s = session();
    let doc = scores(&s);
    let mut args = json!({"doc": doc, "table": "t:Scores", "limit": 1,
                          "where": [{"column": "part", "op": "eq", "value": "\"Access\""}]});
    let first = call(&s, "xlsx_query", args.clone());
    args["cursor"] = first["next_cursor"].clone();
    let second = call(&s, "xlsx_query", args);
    assert_eq!(second["data"]["rows"][0][0]["v"], json!("A3"), "{second}");
    assert_eq!(second["data"]["unquoted"], first["data"]["unquoted"], "{second}");
}

#[test]
fn an_autofilter_hides_no_rows_for_a_pair_of_quotes() {
    let s = session();
    let doc = scores(&s);
    let filter = |more: Value| {
        let mut item = json!({"column": "part"});
        if let (Some(item), Value::Object(more)) = (item.as_object_mut(), more) {
            item.extend(more);
        }
        let done = call(
            &s,
            "xlsx_format",
            json!({"doc": doc, "target": ["t:Scores/header"], "filter": [item]}),
        );
        assert_eq!(done["ok"], json!(true), "{done}");
        done
    };
    for (item, hidden) in [
        (json!({"values": ["\"Access\""]}), 3),
        (json!({"op": "eq", "value": "\"Access\""}), 3),
        (json!({"op": "contains", "value": "'acc'"}), 3),
        (json!({"op": "ne", "value": "\"Access\""}), 2),
        (json!({"values": ["\"Backup\""]}), 4),
    ] {
        let done = filter(item.clone());
        let told = &done["data"]["autofilter"];
        assert_eq!(told["hidden_rows"], json!(hidden), "{item} {done}");
        assert_eq!(told.get("unquoted").is_some(), hidden != 4, "{item} {done}");
        assert!(told.get("unmatched").is_none(), "{done}");
    }
    let done = filter(json!({"values": ["Training"]}));
    let told = &done["data"]["autofilter"]["where_unmatched"][0];
    assert_eq!(told["at"], json!("filter[0]"), "{done}");
    assert!(
        warned(&done).contains("filter[0] (part values) finds no rows"),
        "{done}"
    );
}
