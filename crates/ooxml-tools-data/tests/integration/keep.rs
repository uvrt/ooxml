//! A data tool's whole answer kept as a dataset (`id`): every matching row, not only the
//! page; an explicit `limit` keeping the first; refused past the values a dataset holds with
//! the `limit` that fits (tool rules 2 and 4); each value's sources its record, or the
//! filter selecting a group's or a distinct value's records with their count; the recipe in
//! the dataset's provenance, with the key the application registered the file with (round 64,
//! F3); refused where the host keeps no datasets; a grouped join's groups sourced at their
//! joined rows; a dataset named where an export goes refused naming only the tools the session
//! offers.
//!
//! Every name and figure here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_data::ChunkCache;
use ooxml_tools::datasets::{DatasetAccess, DefinedFrom, Definition, NamedDataset};
use ooxml_tools::offered::Offered;
use ooxml_tools::sources::Cell;
use ooxml_tools::{Limits, ToolError};
use ooxml_tools_data::{DataSession, DataSettings, RegisterOptions, SourceKey};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Made-up staff: 120 people in two departments.
fn staff() -> String {
    let mut out = String::from("id,dept,amount\n");
    for i in 1..=120 {
        out.push_str(&format!(
            "{i},{},{}.5\n",
            if i % 2 == 1 { "sales" } else { "ops" },
            i * 10
        ));
    }
    out
}

/// Made-up departments and their floors.
const DEPTS: &str = "dept,floor\nsales,2\nops,5\n";

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A scratch directory with the exports registered, removed when dropped.
pub(super) struct Scratch(PathBuf, DataSession);

impl Scratch {
    pub(super) fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ooxml-tools-data-keep-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("staff.csv"), staff()).unwrap();
        std::fs::write(dir.join("depts.csv"), DEPTS).unwrap();
        let s = DataSession::new(DataSettings::new(dir.join("cache")), Arc::new(ChunkCache::new(1 << 22))).unwrap();
        s.register("staff.csv", dir.join("staff.csv"), RegisterOptions::default())
            .unwrap();
        s.register("depts.csv", dir.join("depts.csv"), RegisterOptions::default())
            .unwrap();
        Self(dir, s)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A session's datasets as a host hands them to a call: what it defines, kept here.
pub(super) struct Kept {
    max_cells: usize,
    defined: Mutex<Vec<Definition>>,
}

impl Kept {
    pub(super) fn new(max_cells: usize) -> Self {
        Self {
            max_cells,
            defined: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn only(&self) -> Definition {
        let defined = self.defined.lock().unwrap();
        assert_eq!(defined.len(), 1, "{defined:?}");
        defined[0].clone()
    }
}

impl DatasetAccess for Kept {
    fn dataset(&self, address: &str, _field: Option<&str>) -> Result<NamedDataset, ToolError> {
        let defined = self.defined.lock().unwrap();
        let found = defined
            .iter()
            .find(|d| format!("d:{}", d.id) == address)
            .unwrap_or_else(|| panic!("no dataset {address}"));
        Ok(NamedDataset {
            id: found.id.clone(),
            dataset: Arc::clone(&found.dataset),
            doc: None,
            version: None,
            origin: found.origin.clone(),
            defined_at: None,
            closed: false,
            stale: false,
        })
    }

    fn define(&self, definition: Definition, _field: &str) -> Result<String, ToolError> {
        let address = format!("d:{}", definition.id);
        self.defined.lock().unwrap().push(definition);
        Ok(address)
    }

    fn max_cells(&self) -> Option<usize> {
        Some(self.max_cells)
    }
}

pub(super) fn keeping(s: &Scratch, kept: &Kept, tool: &str, args: Value) -> Value {
    Value::Object(
        s.1.run_keeping(tool, args, &Limits::DEFAULT, None, Some(kept), None)
            .to_json(),
    )
}

#[test]
fn a_query_keeps_every_matching_row_with_its_record() {
    let s = Scratch::new();
    let kept = Kept::new(50_000);
    let args = json!({"export": "staff.csv", "where": [{"column": "dept", "op": "eq", "value": "ops"}],
                      "columns": ["id", "amount"], "id": "ops_staff"});
    let reply = keeping(&s, &kept, "data_query", args.clone());
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["datasets"], json!(["d:ops_staff"]), "{reply}");
    assert_eq!(
        reply["data"]["kept"],
        json!({"id": "d:ops_staff", "rows": 60}),
        "{reply}"
    );
    // the page is still a page
    assert_eq!(reply["data"]["rows"].as_array().unwrap().len(), 50, "{reply}");
    let made = kept.only();
    assert_eq!(made.from, DefinedFrom::Nothing);
    assert_eq!(made.origin.as_deref(), Some("staff.csv/root"));
    let dataset = &made.dataset;
    assert_eq!(dataset.columns(), ["id", "amount"]);
    assert_eq!(dataset.rows().len(), 60);
    assert_eq!(dataset.rows()[0], vec![Cell::Int("2".into()), Cell::Float(20.5)]);
    assert_eq!(dataset.types().unwrap()[0].as_deref(), Some("number"));
    assert_eq!(dataset.sources().unwrap()[0][1], vec!["staff.csv/root#2".to_owned()]);
    let provenance = dataset.provenance().unwrap();
    assert_eq!(provenance["tool"], "data_query");
    assert_eq!(provenance["file"], "staff.csv");
    assert_eq!(provenance["table"], "root");
    assert_eq!(provenance["matched"], 60);
    assert_eq!(provenance["arguments"]["id"], "ops_staff");
    assert_eq!(provenance["key"].as_str().unwrap().len(), 64, "the whole content key");
}

#[test]
fn a_limit_keeps_the_first_rows_and_past_the_cap_says_the_limit_that_fits() {
    let s = Scratch::new();
    let kept = Kept::new(100);
    let top = json!({"export": "staff.csv", "sort": [{"column": "amount", "desc": true}], "limit": 3,
                     "columns": ["id"], "id": "top"});
    let reply = keeping(&s, &kept, "data_query", top);
    assert_eq!(reply["data"]["kept"]["rows"], 3, "{reply}");
    assert_eq!(kept.only().dataset.rows()[0], vec![Cell::Int("120".into())]);

    // 120 rows of 3 columns are past 100 values: keep the first 33
    let all = json!({"export": "staff.csv", "id": "all"});
    let reply = keeping(&s, &kept, "data_query", all);
    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["error"]["code"], "limit", "{reply}");
    assert_eq!(reply["error"]["field"], "id", "{reply}");
    assert!(
        reply["error"]["message"].as_str().unwrap().contains("360 values"),
        "{reply}"
    );
    assert_eq!(reply["error"]["try_call"]["arguments"]["limit"], 33, "{reply}");
    assert_eq!(kept.defined.lock().unwrap().len(), 1, "nothing kept past the cap");
}

#[test]
fn a_group_keeps_every_group_its_sources_the_filter_and_count() {
    let s = Scratch::new();
    let kept = Kept::new(50_000);
    let args = json!({"export": "staff.csv", "group_by": "dept",
                      "measures": [{"fn": "sum", "column": "amount"}],
                      "where": [{"column": "amount", "op": "gte", "value": 100}], "limit": 1, "id": "by_dept"});
    let reply = keeping(&s, &kept, "data_group", args);
    assert_eq!(reply["ok"], true, "{reply}");
    let made = kept.only();
    let dataset = &made.dataset;
    assert_eq!(dataset.columns(), ["dept", "sum(amount)"]);
    assert_eq!(dataset.rows().len(), 1);
    assert_eq!(dataset.keys(), 1);
    let source = &dataset.sources().unwrap()[0][1][0];
    assert!(
        source.starts_with("staff.csv/root where amount gte \"100\" and dept eq "),
        "{source}"
    );
    assert!(source.ends_with("(56 records)"), "{source}");
    assert_eq!(dataset.provenance().unwrap()["matched"], 111);
}

#[test]
fn distinct_values_and_a_join_are_kept_with_their_records() {
    let s = Scratch::new();
    let kept = Kept::new(50_000);
    let reply = keeping(
        &s,
        &kept,
        "data_distinct",
        json!({"export": "staff.csv", "column": "dept", "id": "depts"}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let made = kept.defined.lock().unwrap().pop().unwrap();
    assert_eq!(made.dataset.columns(), ["dept", "count"]);
    assert_eq!(made.dataset.rows().len(), 2);
    assert!(made.dataset.sources().unwrap()[0][0][0].ends_with("(60 records)"));

    let reply = keeping(
        &s,
        &kept,
        "data_join",
        json!({"left": "staff.csv", "right": "depts.csv", "on": [["dept", "dept"]], "columns": ["id", "floor"],
               "id": "floors"}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let made = kept.only();
    assert_eq!(made.dataset.rows().len(), 120);
    assert_eq!(
        made.dataset.sources().unwrap()[0],
        vec![vec!["staff.csv/root#1".to_owned()], vec!["depts.csv/root#1".to_owned()]]
    );
    assert_eq!(made.dataset.provenance().unwrap()["right"]["file"], "depts.csv");
}

/// A made-up SHA-256 an application holds for a file: any 64 hex digits (trusted, never checked).
const HELD: &str = "5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e5e";

#[test]
fn provenance_gives_the_key_the_application_registered_and_the_content_key_apart() {
    let s = Scratch::new();
    let held = RegisterOptions {
        key: Some(SourceKey::parse(HELD).unwrap()),
        ..RegisterOptions::default()
    };
    s.1.register("held.csv", s.0.join("staff.csv"), held).unwrap();
    let kept = Kept::new(50_000);
    let reply = keeping(
        &s,
        &kept,
        "data_join",
        json!({"left": "held.csv", "right": "depts.csv", "on": [["dept", "dept"]], "columns": ["id", "floor"],
               "id": "floors"}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let provenance = kept.only().dataset.provenance().unwrap().clone();
    assert_eq!(provenance["registered_key"], HELD, "{provenance:?}");
    let content = provenance["key"].as_str().unwrap();
    assert_eq!(content.len(), 64);
    assert_ne!(content, HELD, "the content key is the store's, not the file's");
    // depts.csv was registered without a key: none is made up for it
    assert!(provenance["right"].get("registered_key").is_none(), "{provenance:?}");
    assert_eq!(provenance["right"]["key"].as_str().unwrap().len(), 64);

    // data_open lists it beside the shortened content key; an export without one says nothing
    let opened = keeping(&s, &kept, "data_open", json!({"export": "held.csv"}));
    let listed = &opened["data"]["exports"][0];
    assert_eq!(listed["registered_key"], HELD, "{opened}");
    assert_eq!(listed["key"].as_str().unwrap(), &content[..16], "{opened}");
    let plain = keeping(&s, &kept, "data_open", json!({"export": "depts.csv"}));
    assert!(plain["data"]["exports"][0].get("registered_key").is_none(), "{plain}");
}

#[test]
fn without_datasets_an_id_is_refused_and_a_dataset_is_no_export() {
    let s = Scratch::new();
    let reply = Value::Object(
        s.1.run(
            "data_query",
            json!({"export": "staff.csv", "id": "x"}),
            &Limits::DEFAULT,
            None,
        )
        .to_json(),
    );
    assert_eq!(reply["error"]["code"], "refused", "{reply}");
    assert!(reply["error"]["try_call"]["arguments"].get("id").is_none(), "{reply}");
    // an empty id is none (rule 1)
    let reply = Value::Object(
        s.1.run(
            "data_query",
            json!({"export": "staff.csv", "id": ""}),
            &Limits::DEFAULT,
            None,
        )
        .to_json(),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    // a dataset where an export goes, the data tools alone: the registered exports
    let reply = Value::Object(
        s.1.run("data_query", json!({"export": "d:by_dept"}), &Limits::DEFAULT, None)
            .to_json(),
    );
    assert_eq!(reply["error"]["code"], "invalid_arguments", "{reply}");
    assert_eq!(
        reply["error"]["valid_options"],
        json!(["depts.csv", "staff.csv"]),
        "{reply}"
    );
    assert!(!reply.to_string().contains("xlsx_"), "{reply}");
}

#[test]
fn a_dataset_named_as_an_export_is_refused_naming_only_offered_tools() {
    let s = Scratch::new();
    let kept = Kept::new(50_000);
    let args = json!({"export": "staff.csv", "group_by": "dept", "id": "by_dept"});
    assert_eq!(keeping(&s, &kept, "data_group", args)["ok"], true);
    let named = |offered: &Offered| {
        Value::Object(
            s.1.run_keeping(
                "data_query",
                json!({"export": "d:by_dept"}),
                &Limits::DEFAULT,
                None,
                Some(&kept),
                Some(offered),
            )
            .to_json(),
        )
    };
    // The workbook tools offered: read it with xlsx_read, or derive from it.
    let reply = named(&Offered::new(["data_query", "xlsx_read", "xlsx_derive"]));
    assert_eq!(reply["error"]["try_call"]["tool"], "xlsx_read", "{reply}");
    assert!(
        reply["error"]["message"].as_str().unwrap().contains("xlsx_derive"),
        "{reply}"
    );
    // xlsx_read alone: xlsx_derive is not named.
    let reply = named(&Offered::new(["data_query", "xlsx_read"]));
    assert!(!reply.to_string().contains("xlsx_derive"), "{reply}");
    // The data tools alone: the call that kept it, its id left out, to call again.
    let reply = named(&Offered::new(["data_query", "data_group"]));
    assert!(!reply.to_string().contains("xlsx_"), "{reply}");
    assert_eq!(reply["error"]["try_call"]["tool"], "data_group", "{reply}");
    assert_eq!(
        reply["error"]["try_call"]["arguments"],
        json!({"export": "staff.csv", "group_by": ["dept"]}),
        "{reply}"
    );
    assert!(
        reply["error"]["message"].as_str().unwrap().contains("staff.csv"),
        "{reply}"
    );
    // The tool that kept it is not offered: the registered exports.
    let reply = named(&Offered::new(["data_query"]));
    assert_eq!(
        reply["error"]["valid_options"],
        json!(["depts.csv", "staff.csv"]),
        "{reply}"
    );
}

#[test]
fn a_grouped_join_keeps_every_group_sourced_at_its_joined_rows() {
    let s = Scratch::new();
    let kept = Kept::new(50_000);
    let args = json!({"left": "staff.csv", "right": "depts.csv", "on": "dept", "kind": "anti",
                      "right_where": {"column": "floor", "op": "gt", "value": 3},
                      "where": {"column": "amount", "op": "lt", "value": 100},
                      "group_by": "dept", "measures": [{"fn": "count"}, {"fn": "count_distinct", "column": "id"}],
                      "limit": 1, "id": "low_not_high"});
    let reply = keeping(&s, &kept, "data_join", args);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["data"]["rows"], json!([["sales", 5, 5]]), "{reply}");
    assert_eq!(
        reply["data"]["kept"],
        json!({"id": "d:low_not_high", "rows": 1}),
        "{reply}"
    );
    let made = kept.only();
    assert_eq!(made.dataset.columns(), ["dept", "count", "count_distinct(id)"]);
    assert_eq!(
        made.dataset.sources().unwrap()[0][0][0],
        "staff.csv/root without a match in depts.csv/root where floor gt \"3\" where amount lt \"100\" and dept eq \"sales\" (5 joined rows)"
    );
    let provenance = made.dataset.provenance().unwrap();
    assert_eq!(provenance["right"]["file"], "depts.csv");
    assert_eq!(provenance["tool"], "data_join");
    assert_eq!(provenance["matched"], 5);
}
