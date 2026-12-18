//! Registered files and what is open: a file registered with its key reopens from its store
//! without being read (even when gone), a gone file with no store is refused as not found,
//! a zip of more data members than may be open lists them a page at a time and opens one by
//! name, and past the open limit the least recently used export closes, named in the reply.
//!
//! Every name, key and figure here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_data::ChunkCache;
use ooxml_tools::Limits;
use ooxml_tools_data::{DataLimits, DataSession, DataSettings, RegisterOptions, SourceKey};
use ooxml_zip::{Method, NewEntry, Writer};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

const CITIES: &str = "id,city,amount\n1,Alpha,10.5\n2,Beta,20\n3,Gamma,7.25\n";
const PARTS: &str = "part,qty\nbolt,40\nnut,12\n";

/// Made-up keys: any 64 hex digits (the tools trust them, never check them).
const KEY_A: &str = "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a";
const KEY_Z: &str = "0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c";

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A scratch directory, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ooxml-tools-data-store-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// A session over this directory's cache: a new one stands for a new process.
    fn session(&self, data: DataLimits) -> DataSession {
        let mut settings = DataSettings::new(self.0.join("cache"));
        settings.data = data;
        DataSession::new(settings, Arc::new(ChunkCache::new(1 << 22))).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn keyed(key: &str) -> RegisterOptions {
    RegisterOptions {
        key: Some(SourceKey::parse(key).unwrap()),
        ..RegisterOptions::default()
    }
}

fn run(s: &DataSession, tool: &str, args: Value) -> Value {
    run_within(s, tool, args, &Limits::DEFAULT)
}

fn run_within(s: &DataSession, tool: &str, args: Value, limits: &Limits) -> Value {
    Value::Object(s.run(tool, args, limits, None).to_json())
}

fn zip(members: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut w = Writer::new();
    for (name, data) in members {
        let entry = NewEntry {
            name: name.clone(),
            method: Method::Deflated,
            dos_time: 0,
            dos_date: 33,
            external_attr: 0,
            create_system: 3,
        };
        w.add(&entry, data).unwrap();
    }
    w.finish(b"").unwrap()
}

/// A zip of `n` made-up exports `m00.csv`... and a made-up PDF.
fn many(n: usize) -> Vec<u8> {
    let mut members: Vec<(String, Vec<u8>)> = (0..n)
        .map(|i| (format!("m{i:02}.csv"), format!("n,sq\n{i},{}\n", i * i).into_bytes()))
        .collect();
    members.push(("notes/readme.pdf".to_owned(), b"%PDF-1.7 made up".to_vec()));
    zip(&members)
}

#[test]
fn a_file_registered_with_its_key_reopens_from_its_store_without_being_read() {
    let scratch = Scratch::new("keyed");
    let path = scratch.file("cities.csv", CITIES.as_bytes());
    let first = scratch.session(DataLimits::default());
    first.register("cities.csv", &path, keyed(KEY_A)).unwrap();
    let built = run(&first, "data_open", json!({"export": "cities.csv"}));
    assert_eq!(built["ok"], true, "{built}");
    let key = built["data"]["exports"][0]["key"].clone();

    // Another process, the file gone: the store recorded under the key opens.
    std::fs::remove_file(&path).unwrap();
    let again = scratch.session(DataLimits::default());
    again.register("cities.csv", &path, keyed(KEY_A)).unwrap();
    let started = Instant::now();
    let reopened = run(&again, "data_open", json!({"export": "cities.csv"}));
    println!("keyed reopen: {:.2} ms", started.elapsed().as_secs_f64() * 1e3);
    assert_eq!(reopened["ok"], true, "{reopened}");
    assert_eq!(reopened["data"]["exports"][0]["key"], key);
    assert_eq!(reopened["data"]["exports"][0]["tables"][0]["rows"], 3);
    let rows = run(
        &again,
        "data_query",
        json!({"export": "cities.csv", "sort": [{"column": "amount"}]}),
    );
    assert_eq!(rows["data"]["rows"][0][1], "Gamma", "{rows}");

    // Other readings were never built: the file is needed, and it is gone.
    let other = run(&again, "data_open", json!({"export": "cities.csv", "header": false}));
    assert_eq!(other["error"]["code"], "not_found", "{other}");
}

#[test]
fn a_wrong_key_opens_that_keys_store() {
    // The key is the application's word for the file: trusted, never checked.
    let scratch = Scratch::new("wrong");
    let s = scratch.session(DataLimits::default());
    s.register(
        "cities.csv",
        scratch.file("cities.csv", CITIES.as_bytes()),
        keyed(KEY_A),
    )
    .unwrap();
    assert_eq!(run(&s, "data_open", json!({"export": "cities.csv"}))["ok"], true);
    s.register("parts.csv", scratch.file("parts.csv", PARTS.as_bytes()), keyed(KEY_A))
        .unwrap();
    let reply = run(&s, "data_open", json!({"export": "parts.csv"}));
    assert_eq!(
        reply["data"]["exports"][0]["tables"][0]["columns"],
        json!(["id", "city", "amount"])
    );
}

#[test]
fn a_gone_file_with_no_store_is_not_found_by_its_name() {
    let scratch = Scratch::new("gone");
    let s = scratch.session(DataLimits::default());
    // With a key, a file that is not there registers: no store of it, so not found.
    s.register("orders.csv", scratch.0.join("orders.csv"), keyed(KEY_A))
        .unwrap();
    s.register(
        "cities.csv",
        scratch.file("cities.csv", CITIES.as_bytes()),
        RegisterOptions::default(),
    )
    .unwrap();
    let reply = run(&s, "data_open", json!({"export": "orders.csv"}));
    assert_eq!(reply["error"]["code"], "not_found", "{reply}");
    let message = reply["error"]["message"].as_str().unwrap();
    assert!(
        message.starts_with("orders.csv: its registered file is gone"),
        "{reply}"
    );
    assert_eq!(reply["error"]["valid_options"], json!(["cities.csv"]), "{reply}");
    assert!(!reply.to_string().contains(&*scratch.0.to_string_lossy()));

    // Without a key, a file deleted after it was registered: not found too, never internal.
    std::fs::remove_file(scratch.0.join("cities.csv")).unwrap();
    let reply = run(&s, "data_query", json!({"export": "cities.csv"}));
    assert_eq!(reply["error"]["code"], "not_found", "{reply}");

    // A zip gone, no store: the same.
    s.register("q4.zip", scratch.0.join("q4.zip"), keyed(KEY_Z)).unwrap();
    let reply = run(&s, "data_open", json!({"export": "q4.zip/m01.csv"}));
    assert_eq!(reply["error"]["code"], "not_found", "{reply}");
    // Without a key, a file that cannot be read is refused at registration.
    assert!(s
        .register("none.csv", scratch.0.join("none.csv"), RegisterOptions::default())
        .unwrap_err()
        .contains("cannot be read"));
}

#[test]
fn a_zips_member_opens_by_its_key_with_the_zip_gone() {
    let scratch = Scratch::new("zipkey");
    let path = scratch.file("q4.zip", &many(3));
    let first = scratch.session(DataLimits::default());
    first.register("q4.zip", &path, keyed(KEY_Z)).unwrap();
    let opened = run(&first, "data_open", json!({"export": "q4.zip"}));
    assert_eq!(opened["data"]["exports"].as_array().unwrap().len(), 3, "{opened}");
    // each member carries the zip's key: the file the application holds (round 64, F3)
    assert!(
        opened["data"]["exports"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["registered_key"] == KEY_Z),
        "{opened}"
    );

    std::fs::remove_file(&path).unwrap();
    let again = scratch.session(DataLimits::default());
    again.register("q4.zip", &path, keyed(KEY_Z)).unwrap();
    let reply = run(&again, "data_query", json!({"export": "q4.zip/m02.csv"}));
    assert_eq!(reply["data"]["rows"], json!([[2, 4]]), "{reply}");
    // The whole zip needs its directory: the file.
    let reply = run(&again, "data_open", json!({"export": "q4.zip"}));
    assert_eq!(reply["error"]["code"], "not_found", "{reply}");
}

#[test]
fn a_zip_of_more_members_than_may_be_open_lists_them_a_page_at_a_time() {
    let scratch = Scratch::new("listing");
    let s = scratch.session(DataLimits {
        max_open: 4,
        ..DataLimits::default()
    });
    s.register(
        "big.zip",
        scratch.file("big.zip", &many(40)),
        RegisterOptions::default(),
    )
    .unwrap();
    let small = Limits {
        result_chars: 2_000,
        ..Limits::DEFAULT
    };
    let first = run_within(&s, "data_open", json!({"export": "big.zip"}), &small);
    assert_eq!(first["ok"], true, "{first}");
    assert!(s.open_exports().is_empty());
    let data = &first["data"];
    assert_eq!(data["data_members"], 40);
    assert_eq!(data["columns"], json!(["export", "bytes", "kind"]));
    assert_eq!(data["members"][0], json!(["big.zip/m00.csv", 9, "csv"]), "{first}");
    assert_eq!(first["total"], 41);
    let warnings = first["warnings"].to_string();
    assert!(warnings.contains("more than the 4 that may be open"), "{warnings}");
    assert!(warnings.contains(r#"\"export\": \"big.zip/m00.csv\""#), "{warnings}");

    // Rule 4: every member is listed across the pages, none twice, the PDF with why.
    let mut seen: Vec<Value> = data["members"].as_array().unwrap().clone();
    let mut reply = first.clone();
    while let Some(cursor) = reply["next_cursor"].as_str() {
        reply = run_within(&s, "data_open", json!({"export": "big.zip", "cursor": cursor}), &small);
        seen.extend(reply["data"]["members"].as_array().unwrap().iter().cloned());
    }
    assert_eq!(seen.len(), 41);
    assert_eq!(seen[40][0], "big.zip/notes/readme.pdf");
    assert!(seen[40][2].as_str().unwrap().starts_with("not a data export"));

    // A member opens by its export.
    let one = run(&s, "data_open", json!({"export": "big.zip/m07.csv"}));
    assert_eq!(one["data"]["exports"][0]["tables"][0]["rows"], 1, "{one}");
}

#[test]
fn past_the_open_limit_the_least_recently_used_closes() {
    let scratch = Scratch::new("lru");
    let s = scratch.session(DataLimits {
        max_open: 2,
        ..DataLimits::default()
    });
    for name in ["a.csv", "b.csv", "c.csv"] {
        s.register(name, scratch.file(name, CITIES.as_bytes()), RegisterOptions::default())
            .unwrap();
    }
    run(&s, "data_open", json!({"export": "a.csv"}));
    run(&s, "data_open", json!({"export": "b.csv"}));
    // a.csv used last: b.csv is the least recently used.
    run(&s, "data_query", json!({"export": "a.csv"}));
    let reply = run(&s, "data_open", json!({"export": "c.csv"}));
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(
        reply["warnings"]
            .to_string()
            .contains("closed b.csv (least recently used"),
        "{reply}"
    );
    assert_eq!(s.open_exports(), ["a.csv", "c.csv"]);

    // A zip whose members fit opens them all, closing what must go, never its own.
    s.register("q.zip", scratch.file("q.zip", &many(2)), RegisterOptions::default())
        .unwrap();
    let reply = run(&s, "data_open", json!({"export": "q.zip"}));
    assert!(reply["warnings"].to_string().contains("closed a.csv, c.csv"), "{reply}");
    assert_eq!(s.open_exports(), ["q.zip/m00.csv", "q.zip/m01.csv"]);
}
