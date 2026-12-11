//! The host's `data` family: offered only with a data directory (a call refused naming the
//! setting otherwise), exports registered by the application and queried by name, listed by
//! `describe` without a host path, run alone (never in a batch), and the session's cancel
//! reaching an import.
//!
//! Every name and figure here is made up.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::toy::{call, session_cancelled_by, session_with};
use ooxml_base::Cancel;
use ooxml_host::HostSettings;
use ooxml_tools_data::{DataSettings, RegisterOptions};
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A scratch directory with a made-up export (`staff.csv`), removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ooxml-host-data-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("staff.csv"), "id,dept\n1,sales\n2,ops\n3,sales\n").unwrap();
        Self(dir)
    }

    fn settings(&self) -> HostSettings {
        HostSettings {
            data: Some(DataSettings::new(self.0.join("cache"))),
            ..HostSettings::default()
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A cancel the test sets.
struct Flag(AtomicBool);

impl Cancel for Flag {
    fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[test]
fn without_a_data_directory_the_tools_are_not_offered_and_a_call_names_the_setting() {
    let s = session_with(HostSettings::default());
    assert!(s.host().catalogue().get("data_query").is_none());
    let reply = call(&s, "data_query", json!({"export": "staff.csv"}));
    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(reply["error"]["code"], "refused", "{reply}");
    assert_eq!(reply["error"]["details"]["setting"], "data_dir", "{reply}");
    let error = s
        .register_data("staff.csv", "/nowhere/staff.csv", RegisterOptions::default())
        .unwrap_err();
    assert!(error.contains("data_dir"), "{error}");
    // (describe lists no exports)
    let described = call(&s, "describe", json!({"doc": "d1"}));
    assert!(described["data"].get("exports").is_none(), "{described}");
}

#[test]
fn registered_exports_are_queried_by_name_and_described_without_a_path() {
    let scratch = Scratch::new();
    let s = session_with(scratch.settings());
    let names: Vec<&str> = s.host().catalogue().entries().iter().map(|e| e.name()).collect();
    let at = |n: &str| names.iter().position(|x| *x == n).unwrap();
    assert!(
        at("read_blob") < at("data_open") && at("data_close") < at("read_batch"),
        "{names:?}"
    );
    // nothing registered: describe says nothing of exports
    let described = call(&s, "describe", json!({"doc": "d1"}));
    assert!(described["data"].get("exports").is_none(), "{described}");

    s.register_data("staff.csv", scratch.0.join("staff.csv"), RegisterOptions::default())
        .unwrap();
    let described = call(&s, "describe", json!({"doc": "d1"}));
    assert_eq!(
        described["data"]["exports"],
        json!([{"export": "staff.csv", "kind": "csv"}]),
        "{described}"
    );
    let reply = call(
        &s,
        "data_query",
        json!({"export": "staff.csv", "where": {"column": "dept", "op": "=", "value": "sales"}}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["data"]["total"], 2, "{reply}");
    assert_eq!(reply["data"]["from"]["file"], "staff.csv", "{reply}");
    // (the one acceptance: each note said once)
    let notes: Vec<&str> = reply["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|w| w.as_str())
        .collect();
    let mut once = notes.clone();
    once.dedup();
    assert_eq!(notes, once, "{reply}");
    let described = call(&s, "describe", json!({"doc": "d1"}));
    assert_eq!(
        described["data"]["exports"],
        json!([{"export": "staff.csv", "kind": "csv", "tables": [{"table": "root", "rows": 3}]}]),
        "{described}"
    );
    for text in [reply.to_string(), described.to_string()] {
        assert!(!text.contains(&*scratch.0.to_string_lossy()), "a host path in {text}");
    }
    // a data tool runs alone
    let batch = call(
        &s,
        "batch",
        json!({"ops": [{"tool": "data_query", "arguments": {"export": "staff.csv"}}]}),
    );
    assert_eq!(batch["ok"], false, "{batch}");
    assert!(
        batch["error"]["message"]
            .as_str()
            .unwrap()
            .contains("call it on its own"),
        "{batch}"
    );
    assert_eq!(batch["error"]["try_call"]["tool"], "data_query", "{batch}");
}

#[test]
fn the_sessions_cancel_stops_an_import() {
    let scratch = Scratch::new();
    let flag = Arc::new(Flag(AtomicBool::new(false)));
    let s = session_cancelled_by(scratch.settings(), Arc::clone(&flag) as Arc<dyn Cancel>);
    s.register_data("staff.csv", scratch.0.join("staff.csv"), RegisterOptions::default())
        .unwrap();
    flag.0.store(true, Ordering::Relaxed);
    let reply = call(&s, "data_open", json!({"export": "staff.csv"}));
    assert_eq!(reply["ok"], false, "{reply}");
    assert!(reply.to_string().contains("cancel"), "{reply}");
    flag.0.store(false, Ordering::Relaxed);
    let reply = call(&s, "data_open", json!({"export": "staff.csv"}));
    assert_eq!(reply["ok"], true, "{reply}");
}

#[test]
fn the_changed_definitions_list_every_data_tool() {
    // (0.1 had no data tool: each is added by a registered decision, ooxml-oracle's list)
    let listed = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ooxml-oracle/changed-definitions.toml");
    let text = std::fs::read_to_string(listed).unwrap();
    let mut table = String::new();
    let mut tools: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        if line.starts_with('[') {
            table = line.trim_matches(['[', ']']).to_owned();
        } else if let (Some((tool, _)), "data") = (line.split_once('='), table.as_str()) {
            tools.push(tool.trim().to_owned());
        }
    }
    let mut served: Vec<String> = ooxml_tools_data::TOOLS.iter().map(|t| (*t).to_owned()).collect();
    served.sort();
    assert_eq!(
        tools, served,
        "changed-definitions.toml [data]: one line per data tool, sorted"
    );
}
