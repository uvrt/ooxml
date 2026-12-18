//! A JSON export's tables as a call names them: the records' table read by default when
//! they are wrapped in one object, a child joined with its parent by default, and a table
//! named by the last parts of its name; plus a CSV column of JSON kept as text beside what
//! its JSON makes. Tool rules 1 (intent: the table meant) and 2 (refusals list the names).
//!
//! Every name and figure here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_data::ChunkCache;
use ooxml_tools::Limits;
use ooxml_tools_data::{DataSession, DataSettings, RegisterOptions};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// Made-up orders wrapped in an envelope, each with its lines.
const ORDERS: &str = r#"{"count": 3, "value": [
 {"id": 1, "customer": "Ann", "lines": [{"sku": "a-1", "qty": 2}, {"sku": "b-2", "qty": 1}]},
 {"id": 2, "customer": "Bo", "lines": []},
 {"id": 3, "customer": "Cy", "lines": [{"sku": "a-1", "qty": 5}]}
], "next": null}"#;

/// Made-up shelves and bins, both with `items`.
const STOCK: &str = r#"{"shelves": [{"n": 1, "items": [{"k": "x"}]}, {"n": 2, "items": []}],
 "bins": [{"n": 9, "items": [{"k": "y"}]}, {"n": 8, "items": []}]}"#;

struct Scratch(PathBuf, DataSession);

impl Scratch {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let dir = std::env::temp_dir().join(format!("ooxml-tools-data-nested-tables-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let s = DataSession::new(DataSettings::new(dir.join("cache")), Arc::new(ChunkCache::new(1 << 22))).unwrap();
        for (file, text) in files {
            std::fs::write(dir.join(file), text).unwrap();
            s.register(file, dir.join(file), RegisterOptions::default()).unwrap();
        }
        Self(dir, s)
    }

    fn run(&self, tool: &str, args: Value) -> Value {
        Value::Object(self.1.run(tool, args, &Limits::DEFAULT, None).to_json())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn an_envelopes_records_table_is_read_by_default_and_listed() {
    let s = Scratch::new("default-table", &[("orders.json", ORDERS), ("flat.csv", "a,b\n1,2\n")]);
    let opened = s.run("data_open", json!({"export": "orders.json"}));
    assert_eq!(opened["data"]["exports"][0]["default_table"], "root.value", "{opened}");
    let rows = s.run(
        "data_query",
        json!({"export": "orders.json", "columns": ["id", "customer"]}),
    );
    assert_eq!(rows["data"]["from"]["table"], "root.value", "{rows}");
    assert_eq!(rows["data"]["rows"], json!([[1, "Ann"], [2, "Bo"], [3, "Cy"]]));
    let grouped = s.run("data_group", json!({"export": "orders.json", "group_by": "customer"}));
    assert_eq!(grouped["total"], 3, "{grouped}");
    // The root is still there by name; a flat export has no default_table but its root.
    let root = s.run("data_query", json!({"export": "orders.json", "table": "root"}));
    assert_eq!(root["data"]["rows"], json!([[3, 3, null]]), "{root}");
    let flat = s.run("data_open", json!({"export": "flat.csv"}));
    assert!(flat["data"]["exports"][0].get("default_table").is_none(), "{flat}");
}

#[test]
fn two_arrays_as_large_leave_the_root_the_default() {
    let s = Scratch::new("default-tie", &[("stock.json", STOCK)]);
    let opened = s.run("data_open", json!({"export": "stock.json"}));
    assert!(opened["data"]["exports"][0].get("default_table").is_none(), "{opened}");
    let rows = s.run("data_query", json!({"export": "stock.json"}));
    assert_eq!(rows["data"]["from"]["table"], "root", "{rows}");
}

#[test]
fn a_grandchild_joins_its_parent_by_default() {
    let s = Scratch::new("join-parent", &[("orders.json", ORDERS)]);
    let joined = s.run(
        "data_join",
        json!({"left": "orders.json", "left_table": "lines", "columns": ["sku", "customer"]}),
    );
    assert_eq!(joined["ok"], true, "{joined}");
    assert_eq!(
        joined["data"]["rows"],
        json!([["a-1", "Ann"], ["b-2", "Ann"], ["a-1", "Cy"]])
    );
    assert!(
        joined["summary"]
            .as_str()
            .unwrap()
            .contains("root.value.lines and orders.json root.value"),
        "{joined}"
    );
    // The records' table joins the root, its parent.
    let joined = s.run("data_join", json!({"left": "orders.json", "columns": ["id", "count"]}));
    assert_eq!(joined["data"]["rows"], json!([[1, 3], [2, 3], [3, 3]]), "{joined}");
}

#[test]
fn a_table_is_named_by_its_unique_last_parts() {
    let s = Scratch::new("last-part", &[("orders.json", ORDERS), ("stock.json", STOCK)]);
    for name in ["lines", "value.lines", "root.value.lines"] {
        let rows = s.run(
            "data_query",
            json!({"export": "orders.json", "table": name, "columns": "sku"}),
        );
        assert_eq!(rows["data"]["from"]["table"], "root.value.lines", "{name}: {rows}");
        assert_eq!(rows["total"], 3);
    }
    // Several end so: refused, with their full names.
    let err = s.run(
        "data_distinct",
        json!({"export": "stock.json", "table": "items", "column": "k"}),
    );
    assert_eq!(err["error"]["code"], "ambiguous", "{err}");
    assert_eq!(err["error"]["field"], "table");
    assert_eq!(
        err["error"]["valid_options"],
        json!(["root.shelves.items", "root.bins.items"])
    );
    let rows = s.run(
        "data_distinct",
        json!({"export": "stock.json", "table": "bins.items", "column": "k"}),
    );
    assert_eq!(rows["total"], 1, "{rows}");
    // None end so: every table, by its full name. A part must be whole.
    let err = s.run("data_query", json!({"export": "orders.json", "table": "ines"}));
    assert_eq!(err["error"]["code"], "not_found", "{err}");
    assert_eq!(
        err["error"]["valid_options"],
        json!(["root", "root.value", "root.value.lines"])
    );
    let err = s.run("data_join", json!({"left": "orders.json", "right_table": "nope"}));
    assert_eq!(err["error"]["field"], "right_table", "{err}");
}

/// Made-up hosts: their properties as JSON text in a CSV column.
const HOSTS: &str =
    "id,props\n1,\"{\"\"zone\"\": \"\"a\"\", \"\"ports\"\": [80, 443]}\"\n2,\"{\"\"zone\"\": \"\"b\"\"}\"\n";

#[test]
fn a_csv_column_of_json_keeps_its_text_beside_what_its_json_makes() {
    let s = Scratch::new("json-text", &[("hosts.csv", HOSTS)]);
    let opened = s.run("data_open", json!({"export": "hosts.csv"}));
    let export = &opened["data"]["exports"][0];
    assert_eq!(
        export["tables"][0]["columns"],
        json!(["id", "props", "props.zone", "props.ports#items"]),
        "{opened}"
    );
    assert_eq!(
        export["tables"][0]["readings"],
        json!({"props": {"json_parsed": true}}),
        "{opened}"
    );
    assert_eq!(export["tables"][1]["table"], "root.props.ports");
    let rows = s.run(
        "data_query",
        json!({"export": "hosts.csv", "columns": ["props", "props.zone"]}),
    );
    assert_eq!(rows["data"]["rows"][1], json!(["{\"zone\": \"b\"}", "b"]), "{rows}");
    // Read as text: its JSON is left unread.
    let text = s.run(
        "data_open",
        json!({"export": "hosts.csv", "read": [{"column": "props", "as": "text"}]}),
    );
    let export = &text["data"]["exports"][0];
    assert_eq!(export["tables"][0]["columns"], json!(["id", "props"]), "{text}");
    assert_eq!(export["tables"].as_array().unwrap().len(), 1);
    // A read naming a column the export does not have is a refusal with the way out.
    let err = s.run(
        "data_open",
        json!({"export": "hosts.csv", "read": [{"column": "zone", "as": "text"}]}),
    );
    assert_eq!(err["error"]["code"], "refused", "{err}");
    assert!(
        err["error"]["message"].as_str().unwrap().contains("\"props.zone\""),
        "{err}"
    );
}
