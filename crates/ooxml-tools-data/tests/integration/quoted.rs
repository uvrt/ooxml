//! Filters that find nothing (round 89): a text written in quotes is read without them where
//! only so its column holds it, whatever the operator, and what is kept says the filter as it
//! was applied; a filter that finds no rows is named, with some values of its column in the
//! data and none in a warning.
//!
//! Every name and figure here is made up.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::keep::{keeping, Kept, Scratch};
use serde_json::{json, Value};

fn run(tool: &str, args: Value) -> Value {
    let done = keeping(&Scratch::new(), &Kept::new(50_000), tool, args);
    assert_eq!(done["ok"], json!(true), "{done}");
    done
}

fn query(filters: Value) -> Value {
    run(
        "data_query",
        json!({"export": "staff.csv", "where": filters, "limit": 1}),
    )
}

fn warned(done: &Value) -> String {
    done["warnings"].to_string()
}

#[test]
fn every_text_operator_reads_a_quoted_value_as_its_text() {
    for (filter, total, at) in [
        (json!({"op": "eq", "value": "\"ops\""}), 60, "where[0].value"),
        (json!({"op": "contains", "value": "'OP'"}), 60, "where[0].value"),
        (
            json!({"op": "in", "values": ["sales", "\u{201c}ops\u{201d}"]}),
            120,
            "where[0].values[1]",
        ),
        (
            json!({"op": "contains_any", "values": ["\"op\""]}),
            60,
            "where[0].values[0]",
        ),
        (json!({"op": "ne", "value": "\"ops\""}), 60, "where[0].value"),
        (json!({"op": "not_in", "values": ["\"ops\""]}), 60, "where[0].values[0]"),
        (
            json!({"op": "not_contains", "value": "\"op\"", "values": ["\"xx\""]}),
            60,
            "where[0].value",
        ),
    ] {
        let mut item = filter.clone();
        item["column"] = json!("dept");
        let done = query(json!([item]));
        assert_eq!(done["total"], json!(total), "{filter} {done}");
        assert_eq!(done["data"]["unquoted"][0]["at"], json!(at), "{done}");
        let text = warned(&done);
        assert!(text.contains(&format!("{at} read without its quotes")), "{text}");
        assert!(!text.contains("ops"), "{text}");
    }
}

#[test]
fn a_filter_that_finds_nothing_is_named_with_values_of_its_column() {
    let done =
        query(json!([{"column": "id", "op": "gte", "value": "5"}, {"column": "dept", "op": "eq", "value": "legal"}]));
    assert_eq!(done["total"], json!(0), "{done}");
    assert_eq!(
        done["data"]["where_unmatched"],
        json!([{"at": "where[1]", "column": "dept", "t": "text", "has": ["sales", "ops"]}]),
        "{done}"
    );
    let text = warned(&done);
    assert!(text.contains("where[1] (dept eq) finds no rows"), "{text}");
    assert!(!text.contains("sales") && !text.contains("legal"), "{text}");

    let done = query(json!([{"column": "id", "op": "gt", "value": "500"}]));
    assert_eq!(
        done["data"]["where_unmatched"],
        json!([{"at": "where[0]", "column": "id", "t": "int", "least": 1, "greatest": 120}]),
        "{done}"
    );

    let done =
        query(json!([{"column": "id", "op": "eq", "value": "1"}, {"column": "dept", "op": "eq", "value": "ops"}]));
    assert!(done["data"].get("where_unmatched").is_none(), "{done}");
    assert!(warned(&done).contains("no row meets them all"), "{done}");
}

#[test]
fn groups_distinct_values_a_search_and_a_join_read_it_too() {
    let ops = json!([{"column": "dept", "op": "eq", "value": "\"ops\""}]);
    let done = run("data_group", json!({"export": "staff.csv", "where": ops}));
    assert_eq!(done["data"]["matched"], json!(60), "{done}");
    let done = run(
        "data_distinct",
        json!({"export": "staff.csv", "column": "dept", "where": ops}),
    );
    assert_eq!(done["data"]["rows"], json!([["ops", 60]]), "{done}");
    let done = run(
        "data_search",
        json!({"export": "staff.csv", "text": "\"ops\"", "limit": 1}),
    );
    assert_eq!(done["total"], json!(60), "{done}");
    assert_eq!(done["data"]["unquoted"], json!([{"at": "text", "v": "ops"}]), "{done}");

    let join = |more: Value| {
        let mut args = json!({"left": "staff.csv", "right": "depts.csv", "on": [["dept", "dept"]]});
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        run("data_join", args)
    };
    let right = join(json!({"where": [{"column": "right.dept", "op": "eq", "value": "\"ops\""}]}));
    assert_eq!(right["total"], json!(60), "{right}");
    let right = join(json!({"right_where": ops}));
    assert_eq!(right["total"], json!(60), "{right}");
    assert_eq!(
        right["data"]["unquoted"][0]["at"],
        json!("right_where[0].value"),
        "{right}"
    );
    // an anti join gives every row when its right_where finds none: said though rows come back
    let anti = join(json!({"kind": "anti", "right_where": [{"column": "dept", "op": "eq", "value": "legal"}]}));
    assert_eq!(anti["total"], json!(120), "{anti}");
    assert!(
        warned(&anti).contains("right_where[0] (dept eq) finds no rows"),
        "{anti}"
    );
    let grouped =
        join(json!({"group_by": ["floor"], "where": [{"column": "left.dept", "op": "eq", "value": "'ops'"}]}));
    assert_eq!(grouped["data"]["matched"], json!(60), "{grouped}");
}

#[test]
fn what_is_kept_holds_the_filter_as_applied_and_gives_the_same_rows_again() {
    let (s, kept) = (Scratch::new(), Kept::new(50_000));
    let args = json!({"export": "staff.csv", "id": "ops", "columns": ["id"],
                      "where": [{"column": "dept", "op": "in", "values": ["'ops'"]}]});
    keeping(&s, &kept, "data_query", args);
    let first = kept.only();
    let provenance = first.dataset.provenance().unwrap();
    assert_eq!(
        provenance["arguments"]["where"][0]["values"],
        json!(["ops"]),
        "{provenance:?}"
    );
    let again = Kept::new(50_000);
    let done = keeping(&s, &again, "data_query", provenance["arguments"].clone());
    assert!(done.get("warnings").is_none(), "{done}");
    assert_eq!(again.only().dataset.rows(), first.dataset.rows());

    let grouped = Kept::new(50_000);
    let args = json!({"export": "staff.csv", "id": "g", "where": [{"column": "dept", "op": "eq", "value": "\"ops\""}]});
    keeping(&s, &grouped, "data_group", args);
    let sources = format!("{:?}", grouped.only().dataset.sources());
    assert!(!sources.contains("\\\"ops\\\"\\\""), "{sources}");
}

#[test]
fn a_second_page_reads_it_as_the_first_did() {
    let s = Scratch::new();
    let mut args = json!({"export": "staff.csv", "columns": ["id"], "limit": 40,
                          "where": [{"column": "dept", "op": "eq", "value": "\"ops\""}]});
    let first = keeping(&s, &Kept::new(9), "data_query", args.clone());
    args["cursor"] = first["next_cursor"].clone();
    let second = keeping(&s, &Kept::new(9), "data_query", args);
    assert_eq!(second["data"]["rows"].as_array().map(Vec::len), Some(20), "{second}");
    assert_eq!(second["data"]["unquoted"], first["data"]["unquoted"], "{second}");
}
