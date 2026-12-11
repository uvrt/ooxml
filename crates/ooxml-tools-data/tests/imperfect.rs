//! `data_open` on imperfect made-up exports (round 62, B2 and B3): what it reports of an
//! encoding, lines passed over, extra fields, blanks and text columns, and each refusal's
//! way out (tool rule 2): the call with `skip_lines`, `encoding` or `blank_values` that
//! reads. Every name and figure here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_data::ChunkCache;
use ooxml_tools::Limits;
use ooxml_tools_data::{DataSession, DataSettings, RegisterOptions};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A scratch directory with a session, removed when dropped.
struct Scratch(PathBuf, DataSession);

impl Scratch {
    fn new(name: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ooxml-tools-data-imperfect-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let session =
            DataSession::new(DataSettings::new(dir.join("cache")), Arc::new(ChunkCache::new(1 << 22))).unwrap();
        Self(dir, session)
    }

    fn register(&self, name: &str, bytes: &[u8]) {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        self.1.register(name, path, RegisterOptions::default()).unwrap();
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

/// Made-up renewals: a title and a date line above the header, an extra field, and dates
/// with "Never" among them.
const RENEWALS: &str = "Contract renewals\nGenerated 2026-12-01\n\nid,renewed\n1,2026-01-05\n2,Never\n\
                        3,2026-02-01,late\n4,2026-03-01\n5,2026-04-01\n";

#[test]
fn data_open_reports_what_it_did_to_an_imperfect_export() {
    let s = Scratch::new("report");
    s.register("renewals.csv", RENEWALS.as_bytes());
    let reply = s.run("data_open", json!({"export": "renewals.csv"}));
    assert_eq!(reply["ok"], true, "{reply}");
    let export = &reply["data"]["exports"][0];
    assert_eq!(export["skipped_lines"], 3, "{export}");
    assert_eq!(export["skipped"], json!(["Contract renewals", "Generated 2026-12-01"]));
    assert_eq!(
        (&export["extra_rows"], &export["extra_records"]),
        (&json!(1), &json!([3]))
    );
    let table = &export["tables"][0];
    assert_eq!(table["columns"], json!(["id", "renewed", "_extra1"]));
    assert_eq!(
        table["readings"]["renewed"]["text_because"],
        json!({"type": "date", "values": 1, "first": [{"record": 2, "value": "Never"}]})
    );
    assert!(export.get("encoding").is_none());

    // Named as blanks: dates, the blank counted.
    let reply = s.run("data_open", json!({"export": "renewals.csv", "blank_values": "Never"}));
    let table = &reply["data"]["exports"][0]["tables"][0];
    assert_eq!(table["types"][1], "date", "{reply}");
    assert_eq!(table["readings"]["renewed"], json!({"blank_values": 1}));

    // Windows-1252, found and said; a header line given.
    s.register("latin.csv", b"Prijslijst\nnaam,prijs\nCr\xE8me,3\n");
    let reply = s.run("data_open", json!({"export": "latin.csv", "header_line": 2}));
    let export = &reply["data"]["exports"][0];
    assert_eq!(
        (&export["encoding"], &export["encoding_by"]),
        (&json!("windows-1252"), &json!("fallback"))
    );
    assert_eq!(export["tables"][0]["columns"], json!(["naam", "prijs"]), "{reply}");
    assert_eq!(export["skipped_lines"], 1);
}

#[test]
fn refusals_give_the_call_that_reads() {
    let s = Scratch::new("refusals");
    s.register("renewals.csv", RENEWALS.as_bytes());
    // A date column with "Never": the values and records, and the read with blank_values.
    let call = json!({"export": "renewals.csv", "read": {"column": "renewed", "as": "date"}});
    let reply = s.run("data_open", call);
    assert_eq!(reply["error"]["code"], "refused", "{reply}");
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("\"Never\" (record 2)") && message.contains("read as date") && !message.contains("as_type"),
        "{message}"
    );
    let try_call = reply["error"]["try_call"].clone();
    assert_eq!(
        try_call["arguments"]["read"],
        json!([{"column": "renewed", "as": "date", "blank_values": ["Never"]}]),
        "{reply}"
    );
    let reply = s.run("data_open", try_call["arguments"].clone());
    assert_eq!(reply["ok"], true, "{reply}");

    // A title with an unclosed quote: the call passing it over.
    s.register("broken.csv", b"\"Units, as of today\nregion,units\nNorth,5\n");
    let reply = s.run("data_query", json!({"export": "broken.csv"}));
    let try_call = &reply["error"]["try_call"];
    assert_eq!(try_call["tool"], "data_open", "{reply}");
    assert_eq!(try_call["arguments"], json!({"export": "broken.csv", "skip_lines": 1}));
    let reply = s.run("data_open", json!({"export": "broken.csv", "skip_lines": 1}));
    assert_eq!(reply["ok"], true, "{reply}");

    // Two encodings in one export: the encoding to give.
    s.register("mixed.csv", b"a,b\n\xC3\xA9,1\n\xE9,2\n");
    let reply = s.run("data_open", json!({"export": "mixed.csv"}));
    assert_eq!(reply["error"]["field"], "encoding", "{reply}");
    let try_call = reply["error"]["try_call"].clone();
    assert_eq!(try_call["arguments"]["encoding"], "windows-1252");
    assert_eq!(s.run("data_open", try_call["arguments"].clone())["ok"], true);

    // An encoding that is not one, and lines that disagree.
    let reply = s.run("data_open", json!({"export": "mixed.csv", "encoding": "klingon"}));
    assert_eq!(reply["error"]["field"], "encoding", "{reply}");
    assert!(reply["error"]["valid_options"].to_string().contains("windows-1252"));
    let reply = s.run(
        "data_open",
        json!({"export": "mixed.csv", "skip_lines": 1, "header_line": 3}),
    );
    assert_eq!(reply["error"]["field"], "header_line", "{reply}");
    assert_eq!(
        reply["error"]["try_call"]["arguments"],
        json!({"export": "mixed.csv", "skip_lines": 1})
    );
    // Both agreeing, and an empty encoding (a placeholder), read.
    let reply = s.run(
        "data_open",
        json!({"export": "mixed.csv", "skip_lines": 0, "header_line": 1, "encoding": "", "blank_values": []}),
    );
    assert_eq!(reply["error"]["field"], "encoding", "{reply}");

    // A typed column that reads two ways nothing settles: the readings, and the call
    // that gives one; never internal.
    s.register("amounts.csv", b"n\n\"1,234\"\n12\n");
    let reply = s.run(
        "data_open",
        json!({"export": "amounts.csv", "read": {"column": "n", "as": "float"}}),
    );
    assert_eq!(reply["error"]["code"], "ambiguous", "{reply}");
    assert_eq!(reply["error"]["valid_options"], json!([".", ","]));
    let try_call = reply["error"]["try_call"].clone();
    assert_eq!(try_call["fill"], json!(["read[0].decimal"]));
    assert_eq!(
        try_call["arguments"]["read"],
        json!([{"column": "n", "as": "float", "decimal": "."}])
    );
    assert_eq!(s.run("data_open", try_call["arguments"].clone())["ok"], true);
}

#[test]
fn a_header_line_is_taken_as_skip_lines() {
    let s = Scratch::new("header-line");
    s.register("latin.csv", b"Prijslijst\nnaam,prijs\nCr\xE8me,3\n");
    let reply = s.run("data_open", json!({"export": "latin.csv", "header_line": 2}));
    assert_eq!(reply["data"]["exports"][0]["skipped_lines"], 1, "{reply}");
    assert!(
        reply["warnings"]
            .to_string()
            .contains("header_line 2 read as skip_lines 1"),
        "{reply}"
    );
    let reply = s.run(
        "data_open",
        json!({"export": "latin.csv", "skip_lines": 1, "header_line": 2}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let reply = s.run(
        "data_open",
        json!({"export": "latin.csv", "skip_lines": 1, "header_line": 3}),
    );
    assert_eq!(reply["error"]["field"], "header_line", "{reply}");
    assert_eq!(
        reply["error"]["try_call"]["arguments"],
        json!({"export": "latin.csv", "skip_lines": 1})
    );
}
