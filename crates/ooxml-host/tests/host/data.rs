//! The host's `data` family: offered only with a data directory (a call refused naming the
//! setting otherwise), exports registered by the application and queried by name, listed by
//! `describe` without a host path, run alone (never in a batch), the session's cancel
//! reaching an import, and refusals naming only the tools the session offers.
//!
//! Every name and figure here is made up.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::toy::{call, empty_session, session_cancelled_by, session_with};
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
    assert_eq!(reply["total"], 2, "{reply}");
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

/// An opening the session's cancel stops says so, not that the file cannot be read, and takes
/// no document's place.
#[test]
fn the_sessions_cancel_stops_an_opening() {
    let flag = Arc::new(Flag(AtomicBool::new(false)));
    let s = session_cancelled_by(HostSettings::default(), Arc::clone(&flag) as Arc<dyn Cancel>);
    s.add_blob(crate::toy::package(), "deck.pptx", None).unwrap();
    flag.0.store(true, Ordering::Release);
    let stopped = call(&s, "open_document", json!({"blob": "b1"}));
    assert_eq!(stopped["error"]["code"], "timeout", "{stopped}");
    assert_eq!(s.session().documents().len(), 1); // the one it began with
    flag.0.store(false, Ordering::Release);
    assert_eq!(call(&s, "open_document", json!({"blob": "b1"}))["doc"], "d2");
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

#[test]
fn an_id_keeps_the_answer_among_the_sessions_datasets() {
    let scratch = Scratch::new();
    let s = session_with(scratch.settings());
    s.register_data("staff.csv", scratch.0.join("staff.csv"), RegisterOptions::default())
        .unwrap();
    let reply = call(
        &s,
        "data_group",
        json!({"export": "staff.csv", "group_by": "dept", "id": "by_dept"}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["datasets"], json!(["d:by_dept"]), "{reply}");
    assert_eq!(s.stores().datasets.ids(), ["d:by_dept"]);
    let described = call(&s, "describe", json!({"doc": "d1"}));
    let listed = described["data"]["datasets"].to_string();
    assert!(
        listed.contains("d:by_dept") && listed.contains("staff.csv/root"),
        "{described}"
    );
    // a failed keep keeps nothing
    let reply = call(
        &s,
        "data_query",
        json!({"export": "staff.csv", "columns": ["nope"], "id": "gone"}),
    );
    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(s.stores().datasets.ids(), ["d:by_dept"]);
}

#[test]
fn a_registered_locale_settles_its_own_export_only() {
    let scratch = Scratch::new();
    let s = session_with(scratch.settings());
    let ambiguous = "n,day\n\"1,500\",03/04/2026\n\"2,250\",04/05/2026\n";
    for name in ["be.csv", "plain.csv"] {
        std::fs::write(scratch.0.join(name), ambiguous).unwrap();
    }
    let nl = ooxml_tools_data::locales::for_import("nl-BE").unwrap();
    let own = RegisterOptions {
        locale: Some(nl),
        ..RegisterOptions::default()
    };
    s.register_data("be.csv", scratch.0.join("be.csv"), own).unwrap();
    s.register_data("plain.csv", scratch.0.join("plain.csv"), RegisterOptions::default())
        .unwrap();
    let be = call(&s, "data_query", json!({"export": "be.csv"}));
    assert_eq!(be["data"]["types"], json!(["float", "date"]), "{be}");
    assert_eq!(be["data"]["rows"][0], json!([1.5, "2026-04-03"]), "{be}");
    assert_eq!(be["data"]["from"]["locale"], "nl-BE", "{be}");
    let plain = call(&s, "data_query", json!({"export": "plain.csv"}));
    assert_eq!(plain["data"]["types"], json!(["text", "text"]), "{plain}");
    assert!(plain["data"]["from"].get("locale").is_none(), "{plain}");
}

#[test]
fn describe_without_a_document_lists_the_sessions_exports_datasets_and_documents() {
    let scratch = Scratch::new();
    let s = empty_session(scratch.settings());
    // nothing open or registered: no key at all, the summary says so
    let described = call(&s, "describe", json!({}));
    assert_eq!(described["ok"], true, "{described}");
    assert_eq!(described["data"], json!({}), "{described}");
    assert!(
        described["summary"].as_str().unwrap().contains("no open document"),
        "{described}"
    );
    // an export registered, then kept as a dataset: both listed, no documents key
    s.register_data("staff.csv", scratch.0.join("staff.csv"), RegisterOptions::default())
        .unwrap();
    let described = call(&s, "describe", json!({}));
    assert_eq!(
        described["data"],
        json!({"exports": [{"export": "staff.csv", "kind": "csv"}]}),
        "{described}"
    );
    let kept = call(
        &s,
        "data_group",
        json!({"export": "staff.csv", "group_by": "dept", "id": "by_dept"}),
    );
    assert_eq!(kept["ok"], true, "{kept}");
    let described = call(&s, "describe", json!({}));
    let keys: Vec<&String> = described["data"].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["datasets", "exports"], "{described}");
    assert_eq!(described["data"]["datasets"][0]["id"], "d:by_dept", "{described}");
    assert_eq!(
        described["data"]["exports"][0]["tables"],
        json!([{"table": "root", "rows": 3}]),
        "{described}"
    );
    assert_eq!(described["summary"], "The session: 1 dataset, 1 export", "{described}");
    assert!(described["doc"].is_null(), "{described}");
    assert!(
        !described.to_string().contains(&*scratch.0.to_string_lossy()),
        "a host path in {described}"
    );
}

#[test]
fn describe_without_a_document_names_the_open_ones_and_with_one_is_unchanged() {
    let scratch = Scratch::new();
    let s = session_with(scratch.settings());
    let with = call(&s, "describe", json!({"doc": "d1"}));
    assert!(with["data"].get("documents").is_none(), "{with}");
    let described = call(&s, "describe", json!({}));
    assert_eq!(described["ok"], true, "{described}");
    assert_eq!(
        described["data"],
        json!({"documents": [{"doc": "d1", "kind": "pptx"}]}),
        "{described}"
    );
    assert_eq!(described["summary"], "The session: 1 open document", "{described}");
    // (only reading: the document's version did not move)
    assert_eq!(call(&s, "describe", json!({"doc": "d1"}))["data"], with["data"]);
    // a read_batch op too
    let batch = call(
        &s,
        "read_batch",
        json!({"ops": [{"tool": "describe", "arguments": {}}]}),
    );
    assert_eq!(batch["ok"], true, "{batch}");
    assert!(
        batch
            .to_string()
            .contains(r#""documents":[{"doc":"d1","kind":"pptx"}]"#),
        "{batch}"
    );
}

#[test]
fn a_refusal_names_only_the_tools_the_session_offers() {
    let scratch = Scratch::new();
    let s = session_with(scratch.settings());
    s.register_data("staff.csv", scratch.0.join("staff.csv"), RegisterOptions::default())
        .unwrap();
    let offered = s.offered(s.roles());
    assert!(offered.offers("data_query") && offered.offers("describe"));
    assert!(!offered.offers("xlsx_read"), "the host has no workbook tools");
    let kept = call(
        &s,
        "data_group",
        json!({"export": "staff.csv", "group_by": "dept", "id": "by_dept"}),
    );
    assert_eq!(kept["ok"], true, "{kept}");
    // A dataset where an export goes: the call that kept it, no workbook tool named.
    let reply = call(&s, "data_query", json!({"export": "d:by_dept"}));
    assert!(!reply.to_string().contains("xlsx_"), "{reply}");
    assert_eq!(reply["error"]["try_call"]["tool"], "data_group", "{reply}");
    assert_eq!(
        reply["error"]["try_call"]["arguments"],
        json!({"export": "staff.csv", "group_by": ["dept"]}),
        "{reply}"
    );

    // The application sends data_query alone: data_group is not offered, so the way out is
    // the registered exports.
    let scratch = Scratch::new();
    let s = session_with(scratch.settings()).with_tools(Some(vec!["data_query".to_owned(), "own_tool".to_owned()]));
    s.register_data("staff.csv", scratch.0.join("staff.csv"), RegisterOptions::default())
        .unwrap();
    let offered = s.offered(s.roles());
    assert_eq!(offered.names().collect::<Vec<_>>(), ["data_query"]);
    assert_eq!(
        call(
            &s,
            "data_group",
            json!({"export": "staff.csv", "group_by": "dept", "id": "by_dept"})
        )["ok"],
        true
    );
    let reply = call(&s, "data_query", json!({"export": "d:by_dept"}));
    assert_eq!(reply["error"]["valid_options"], json!(["staff.csv"]), "{reply}");
}

#[test]
fn the_field_setting_raises_and_lowers_what_an_export_reads() {
    let scratch = Scratch::new();
    let notes: String = "lorem ipsum ".chars().cycle().take(40_000).collect();
    std::fs::write(scratch.0.join("notes.csv"), format!("id,notes\n1,{notes}\n")).unwrap();
    let query = |max_field_bytes: Option<u64>| {
        let mut settings = scratch.settings();
        if let Some(bytes) = max_field_bytes {
            let given = json!({"max_field_bytes": bytes});
            assert!(settings.take_limits(given.as_object().unwrap()).unwrap().is_empty());
        }
        let s = session_with(settings);
        s.register_data("notes.csv", scratch.0.join("notes.csv"), RegisterOptions::default())
            .unwrap();
        call(&s, "data_query", json!({"export": "notes.csv", "text_chars": 10}))
    };
    // Lowered, it is refused with its whole length, record, column and the setting.
    let reply = query(Some(30_000));
    assert_eq!(reply["error"]["details"]["setting"], "max_field_bytes", "{reply}");
    assert_eq!(reply["error"]["details"]["given"], 40_000, "{reply}");
    assert_eq!(reply["error"]["details"]["record"], 1, "{reply}");
    assert_eq!(reply["error"]["details"]["column"], "notes", "{reply}");
    // 2 MiB by default: it reads. Its store, built so, is refused under the lower setting
    // (by its longest field), never reused past it.
    assert_eq!(query(None)["ok"], true);
    let reply = query(Some(30_000));
    assert_eq!(reply["error"]["details"]["given"], 40_000, "{reply}");
    assert_eq!(query(Some(50_000))["ok"], true);
}
