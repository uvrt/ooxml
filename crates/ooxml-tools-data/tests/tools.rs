//! The data tools on made-up exports: a zip's members opened and its other documents
//! skipped with why, queries and profiles paged within their budget, and each tool design
//! rule a data tool touches -- intent accepted with a note (1), refusals with their way out
//! (2), a no-op that changes nothing (3), no silent cut (4).
//!
//! Every name and figure here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_data::ChunkCache;
use ooxml_numfmt::Locale;
use ooxml_tools::Limits;
use ooxml_tools_data::{DataLimits, DataSession, DataSettings};
use ooxml_zip::{Method, NewEntry, Writer};
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Made-up staff: ids, names, departments (one blank), amounts, days, flags.
const STAFF: &str = "\
id,name,dept,amount,day,active
1,Ann Lee,sales,120.5,2026-01-05,true
2,Bo Ng,ops,80,2026-01-06,false
3,Cy Ito,sales,,2026-02-01,true
4,Di Roe,,300,2026-01-05,true
5,Ed Fox,hr,15.25,2025-12-31,false
6,Flo Kim,sales,99,2026-03-10,true
";

/// Made-up events, one JSON object per line, one with a nested list.
const EVENTS: &str = "\
{\"at\":\"2026-01-05T08:00:00Z\",\"kind\":\"login\",\"tags\":[\"a\",\"b\"]}
{\"at\":\"2026-01-05T09:30:00Z\",\"kind\":\"logout\",\"tags\":[]}
";

/// A made-up export whose numbers and dates read both ways.
const AMBIGUOUS: &str = "n,day\n\"1,234\",03/04/2026\n12,04/04/2026\n";

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A scratch directory, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("ooxml-tools-data-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }

    fn settings(&self) -> DataSettings {
        DataSettings::new(self.0.join("cache"))
    }

    fn session(&self, settings: DataSettings) -> DataSession {
        DataSession::new(settings, Arc::new(ChunkCache::new(1 << 22))).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn zip(members: &[(&str, &[u8], Method)]) -> Vec<u8> {
    let mut w = Writer::new();
    for (name, data, method) in members {
        let entry = NewEntry {
            name: (*name).into(),
            method: *method,
            dos_time: 0,
            dos_date: 33,
            external_attr: 0,
            create_system: 3,
        };
        w.add(&entry, data).unwrap();
    }
    w.finish(b"").unwrap()
}

/// A made-up quarter: staff (deflated), events (stored), a PDF and a zip inside.
fn quarter() -> Vec<u8> {
    zip(&[
        ("exports/staff.csv", STAFF.as_bytes(), Method::Deflated),
        ("exports/events.ndjson", EVENTS.as_bytes(), Method::Stored),
        ("notes/readme.pdf", b"%PDF-1.7 made up", Method::Deflated),
        ("old.zip", &zip(&[("a.csv", b"x\n1\n", Method::Stored)]), Method::Stored),
    ])
}

fn run(s: &DataSession, tool: &str, args: Value) -> Value {
    run_within(s, tool, args, &Limits::DEFAULT)
}

fn run_within(s: &DataSession, tool: &str, args: Value, limits: &Limits) -> Value {
    Value::Object(s.run(tool, args, limits, None).to_json())
}

fn no_path(reply: &Value, dir: &Path) {
    let text = reply.to_string();
    assert!(!text.contains(&*dir.to_string_lossy()), "a host path in {text}");
}

#[test]
fn a_zip_opens_its_data_members_and_lists_what_it_skipped() {
    let scratch = Scratch::new("zip");
    let s = scratch.session(scratch.settings());
    s.register("q3.zip", scratch.file("q3.zip", &quarter())).unwrap();
    let reply = run(&s, "data_open", json!({"export": "q3.zip"}));
    assert_eq!(reply["ok"], true, "{reply}");
    no_path(&reply, &scratch.0);
    let exports = reply["data"]["exports"].as_array().unwrap();
    let names: Vec<&str> = exports.iter().map(|e| e["export"].as_str().unwrap()).collect();
    assert_eq!(names, ["q3.zip/exports/staff.csv", "q3.zip/exports/events.ndjson"]);
    let staff = &exports[0]["tables"][0];
    assert_eq!(staff["rows"], 6);
    assert_eq!(
        staff["columns"],
        json!(["id", "name", "dept", "amount", "day", "active"])
    );
    assert_eq!(staff["types"], json!(["int", "text", "text", "float", "date", "bool"]));
    let events: Vec<&str> = exports[1]["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["table"].as_str().unwrap())
        .collect();
    assert_eq!(events, ["root", "root.tags"]);
    let skipped = reply["data"]["skipped"].as_object().unwrap();
    assert_eq!(skipped.len(), 2, "{skipped:?}");
    assert!(skipped.values().any(|m| m == &json!(["q3.zip/notes/readme.pdf"])));
    assert!(skipped
        .iter()
        .any(|(why, m)| m == &json!(["q3.zip/old.zip"]) && why.contains("register it")));

    // Rule 3: opened again as it is, nothing is read again.
    let again = s.run("data_open", json!({"export": "q3.zip"}), &Limits::DEFAULT, None);
    assert!(again.app.unchanged);
    assert!(
        again.warnings.iter().any(|w| w.contains("open already")),
        "{:?}",
        again.warnings
    );

    // A member queried by its name; its provenance names the member, never a path.
    let reply = run(
        &s,
        "data_query",
        json!({"export": "q3.zip/exports/events.ndjson", "table": "root.tags", "columns": ["value"]}),
    );
    assert_eq!(reply["data"]["from"]["file"], "q3.zip/exports/events.ndjson", "{reply}");
    assert_eq!(reply["data"]["rows"], json!([["a"], ["b"]]), "{reply}");
}

#[test]
fn a_query_accepts_what_the_call_means_with_a_note() {
    let scratch = Scratch::new("intent");
    let s = scratch.session(scratch.settings());
    s.register("staff.csv", scratch.file("staff.csv", STAFF.as_bytes()))
        .unwrap();
    // Not opened first: opened with the defaults. `=` and `>=` read as eq and gte, a number
    // as its text, a single filter as a list.
    let reply = run(
        &s,
        "data_query",
        json!({"export": "staff.csv", "columns": ["id", "amount"],
               "where": [{"column": "dept", "op": "=", "value": "sales"},
                         {"column": "amount", "op": ">=", "value": 99}],
               "sort": {"column": "amount", "desc": true}}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["data"]["rows"], json!([[1, 120.5], [6, 99.0]]), "{reply}");
    assert_eq!(reply["data"]["at"], json!([1, 6]));
    assert_eq!(reply["data"]["total"], 2);
    assert_eq!(reply["data"]["from"]["rows"], 6);
    let warnings = reply["warnings"].to_string();
    assert!(warnings.contains("default readings"), "{warnings}");
    assert!(warnings.contains("'='"), "{warnings}");
    assert!(reply["data"].get("cut").is_none(), "{reply}");

    // No filter and no sort: rows in order, from an offset.
    let reply = run(
        &s,
        "data_query",
        json!({"export": "staff.csv", "columns": "id", "offset": 4}),
    );
    assert_eq!(reply["data"]["rows"], json!([[5], [6]]), "{reply}");

    // in with one value given as value: read as values.
    let reply = run(
        &s,
        "data_query",
        json!({"export": "staff.csv", "columns": ["id"], "where": [{"column": "dept", "op": "in", "value": "hr"}]}),
    );
    assert_eq!(reply["data"]["rows"], json!([[5]]), "{reply}");
}

#[test]
fn refusals_carry_the_way_out() {
    let scratch = Scratch::new("refusals");
    let s = scratch.session(scratch.settings());
    s.register("staff.csv", scratch.file("staff.csv", STAFF.as_bytes()))
        .unwrap();
    s.register("q3.zip", scratch.file("q3.zip", &quarter())).unwrap();

    let reply = run(&s, "data_query", json!({"export": "stuff.csv"}));
    assert_eq!(reply["error"]["code"], "not_found", "{reply}");
    assert_eq!(reply["error"]["valid_options"], json!(["q3.zip", "staff.csv"]));
    no_path(&reply, &scratch.0);

    let reply = run(&s, "data_query", json!({"export": "q3.zip/exports/nope.csv"}));
    assert_eq!(
        reply["error"]["valid_options"],
        json!(["q3.zip/exports/staff.csv", "q3.zip/exports/events.ndjson"]),
        "{reply}"
    );

    let reply = run(&s, "data_query", json!({"export": "q3.zip"}));
    assert_eq!(reply["error"]["code"], "ambiguous", "{reply}");

    let reply = run(&s, "data_query", json!({"export": "staff.csv", "table": "root.x"}));
    assert_eq!(reply["error"]["field"], "table", "{reply}");
    assert_eq!(reply["error"]["valid_options"], json!(["root"]));

    let reply = run(
        &s,
        "data_query",
        json!({"export": "staff.csv", "sort": [{"column": "salary"}]}),
    );
    assert_eq!(reply["error"]["field"], "sort", "{reply}");
    assert_eq!(reply["error"]["valid_options"][0], "id");

    let reply = run(
        &s,
        "data_query",
        json!({"export": "staff.csv", "where": [{"column": "amount", "op": "contains", "value": "1"}]}),
    );
    assert_eq!(reply["error"]["details"]["column_type"], "float", "{reply}");
    assert!(reply["error"]["valid_options"].to_string().contains("gte"));

    // A value that does not read: the call without that filter would work.
    let reply = run(
        &s,
        "data_query",
        json!({"export": "staff.csv", "where": [{"column": "day", "op": "gte", "value": "next week"},
                                                {"column": "dept", "op": "eq", "value": "hr"}]}),
    );
    assert_eq!(reply["error"]["code"], "invalid_arguments", "{reply}");
    let try_call = &reply["error"]["try_call"];
    assert_eq!(
        try_call["arguments"]["where"],
        json!([{"column": "dept", "op": "eq", "value": "hr"}])
    );
    assert_eq!(run(&s, "data_query", try_call["arguments"].clone())["ok"], true);

    let reply = run(&s, "data_query", json!({"export": "staff.csv", "cursor": "q2-000000"}));
    assert_eq!(reply["error"]["field"], "cursor", "{reply}");
    assert!(reply["error"]["try_call"].is_object());

    // A pattern past the engine's limit: a limit with its numbers, and the call without the
    // regex that would work.
    let long = "a".repeat(1_001);
    let reply = run(
        &s,
        "data_query",
        json!({"export": "staff.csv", "where": [{"column": "name", "op": "regex", "value": long},
                                                {"column": "dept", "op": "eq", "value": "sales"}]}),
    );
    assert_eq!(reply["error"]["code"], "limit", "{reply}");
    assert_eq!(reply["error"]["field"], "where", "{reply}");
    assert_eq!(reply["error"]["details"]["name"], "max_pattern_chars", "{reply}");
    assert_eq!(reply["error"]["details"]["limit"], 1_000, "{reply}");
    assert_eq!(reply["error"]["details"]["given"], 1_001, "{reply}");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("a shorter pattern"),
        "{reply}"
    );
    let try_call = &reply["error"]["try_call"];
    assert_eq!(
        try_call["arguments"]["where"],
        json!([{"column": "dept", "op": "eq", "value": "sales"}])
    );
    assert_eq!(run(&s, "data_query", try_call["arguments"].clone())["ok"], true);

    let reply = run(&s, "data_tally", json!({}));
    assert!(
        reply["error"]["valid_options"].to_string().contains("data_query"),
        "{reply}"
    );
}

#[test]
fn pages_say_what_they_left_out_and_the_cursor_reads_on() {
    let scratch = Scratch::new("pages");
    let s = scratch.session(scratch.settings());
    let mut text = String::from("id,note\n");
    for i in 1..=300 {
        writeln!(text, "{i},made-up note number {i} of a long list").unwrap();
    }
    s.register("notes.csv", scratch.file("notes.csv", text.as_bytes()))
        .unwrap();
    let small = Limits {
        result_chars: 4_000,
        ..Limits::DEFAULT
    };
    let mut args = json!({"export": "notes.csv", "limit": 500});
    let (mut seen, mut pages) = (Vec::new(), 0);
    loop {
        let reply = run_within(&s, "data_query", args.clone(), &small);
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(reply["total"], 300);
        pages += 1;
        for row in reply["data"]["rows"].as_array().unwrap() {
            seen.push(row[0].as_i64().unwrap());
        }
        match reply["next_cursor"].as_str() {
            Some(cursor) => {
                assert_eq!(reply["data"]["cut"]["by"], "chars", "{reply}");
                assert_eq!(reply["data"]["cut"]["rows"], 300 - seen.len());
                args["cursor"] = json!(cursor);
            }
            None => break,
        }
        assert!(pages < 100);
    }
    assert!(pages > 1);
    assert_eq!(seen, (1..=300).collect::<Vec<_>>());

    // Cut by the limit, and long texts cut and counted.
    let reply = run(
        &s,
        "data_query",
        json!({"export": "notes.csv", "limit": 2, "text_chars": 5}),
    );
    assert_eq!(
        reply["data"]["cut"],
        json!({"rows": 298, "by": "limit", "text": 2}),
        "{reply}"
    );
    assert_eq!(reply["data"]["rows"][0], json!([1, "made-"]));
}

#[test]
fn a_profile_gives_each_column_and_never_guesses_a_count() {
    let scratch = Scratch::new("profile");
    let mut settings = scratch.settings();
    settings.data = DataLimits {
        profile_cap: 3,
        ..DataLimits::default()
    };
    let s = scratch.session(settings);
    s.register("staff.csv", scratch.file("staff.csv", STAFF.as_bytes()))
        .unwrap();
    let reply = run(
        &s,
        "data_profile",
        json!({"export": "staff.csv", "columns": ["id", "dept"]}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(
        reply["data"]["columns"],
        json!(["column", "type", "blanks", "distinct", "min", "max"])
    );
    assert_eq!(reply["data"]["rows"][0], json!(["id", "int", 0, ">3", 1, 6]));
    assert_eq!(reply["data"]["rows"][1], json!(["dept", "text", 1, 3, "hr", "sales"]));

    // Paged by column.
    let small = Limits {
        result_chars: 1_000,
        ..Limits::DEFAULT
    };
    let mut args = json!({"export": "staff.csv"});
    let mut names = Vec::new();
    loop {
        let reply = run_within(&s, "data_profile", args.clone(), &small);
        for row in reply["data"]["rows"].as_array().unwrap() {
            names.push(row[0].as_str().unwrap().to_owned());
        }
        let Some(cursor) = reply["next_cursor"].as_str() else {
            break;
        };
        assert!(reply["data"]["cut"]["columns"].as_u64().unwrap() > 0, "{reply}");
        args["cursor"] = json!(cursor);
    }
    assert_eq!(names, ["id", "name", "dept", "amount", "day", "active"]);
}

#[test]
fn every_reply_names_the_user_locale_that_read_a_column() {
    let scratch = Scratch::new("locale");
    let mut settings = scratch.settings();
    settings.user_locale = Some(Locale::new(',', '.', "dmy", "nl-NL", ';').unwrap());
    let s = scratch.session(settings);
    s.register("mixed.csv", scratch.file("mixed.csv", AMBIGUOUS.as_bytes()))
        .unwrap();
    let opened = run(&s, "data_open", json!({"export": "mixed.csv"}));
    assert_eq!(opened["data"]["locale"], "nl-NL", "{opened}");
    let reply = run(&s, "data_query", json!({"export": "mixed.csv"}));
    let from = &reply["data"]["from"];
    assert_eq!(from["locale"], "nl-NL", "{reply}");
    assert_eq!(from["readings"]["n"]["decimal_by"], "locale", "{reply}");
    assert_eq!(reply["data"]["rows"][0], json!([1.234, "2026-04-03"]));

    // The call's own reading over the locale: a new store, read as asked.
    let reply = run(
        &s,
        "data_open",
        json!({"export": "mixed.csv", "decimal": ".", "date_order": "mdy"}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let reply = run(&s, "data_query", json!({"export": "mixed.csv"}));
    assert_eq!(reply["data"]["rows"][0], json!([1234, "2026-03-04"]), "{reply}");
}

#[test]
fn closing_and_the_limits_on_what_is_open() {
    let scratch = Scratch::new("limits");
    let mut settings = scratch.settings();
    settings.data = DataLimits {
        max_open: 1,
        max_archive_bytes: 64,
        ..DataLimits::default()
    };
    let s = scratch.session(settings);
    s.register("staff.csv", scratch.file("staff.csv", STAFF.as_bytes()))
        .unwrap();
    s.register("events.ndjson", scratch.file("events.ndjson", EVENTS.as_bytes()))
        .unwrap();
    s.register("q3.zip", scratch.file("q3.zip", &quarter())).unwrap();

    let reply = run(&s, "data_open", json!({"export": "q3.zip"}));
    assert_eq!(reply["error"]["code"], "limit", "{reply}");
    assert!(reply["error"]["message"]
        .as_str()
        .unwrap()
        .contains("max_archive_bytes"));

    assert_eq!(run(&s, "data_open", json!({"export": "staff.csv"}))["ok"], true);
    let reply = run(&s, "data_query", json!({"export": "events.ndjson"}));
    assert_eq!(reply["error"]["code"], "limit", "{reply}");
    let try_call = &reply["error"]["try_call"];
    assert_eq!(try_call["tool"], "data_close");
    assert_eq!(
        run(&s, "data_close", try_call["arguments"].clone())["removed"],
        json!(["staff.csv"])
    );
    assert_eq!(run(&s, "data_query", json!({"export": "events.ndjson"}))["ok"], true);

    // Rule 3: closing what is not open changes nothing, and fails nothing.
    let closed = s.run("data_close", json!({"export": "staff.csv"}), &Limits::DEFAULT, None);
    assert!(!closed.is_error());
    assert!(closed.app.unchanged);
}

#[test]
fn every_definition_is_well_formed() {
    use ooxml_tools::ToolArgs;
    use ooxml_tools_data::args::{DataClose, DataOpen, DataProfile, DataQuery};
    for problems in [
        DataOpen::problems(),
        DataQuery::problems(),
        DataProfile::problems(),
        DataClose::problems(),
    ] {
        assert!(problems.is_empty(), "{problems:?}");
    }
    assert_eq!(
        DataSession::specs().iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
        ooxml_tools_data::TOOLS
    );
}

#[test]
fn the_definitions_cost_what_the_plan_said() {
    let mut total = 0;
    for spec in DataSession::specs() {
        let cost = spec.cost(None);
        println!(
            "{}: {} chars, {} estimated, {:.0} counted",
            spec.name,
            cost.chars,
            cost.estimated,
            cost.counted()
        );
        let most = if spec.name == "data_query" { 560 } else { 430 };
        assert!(cost.estimated <= most, "{}: {cost:?}", spec.name);
        total += cost.estimated;
    }
    println!("all: {total} estimated");
    assert!(total <= 1_250, "{total}");
}
