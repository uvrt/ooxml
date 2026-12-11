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
use ooxml_tools_data::{DataLimits, DataSession, DataSettings, RegisterOptions};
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

/// Registered without a key.
fn plain() -> RegisterOptions {
    RegisterOptions::default()
}

/// Each file written to `scratch` and registered in `s` without a key.
fn registered(s: &DataSession, scratch: &Scratch, files: &[(&str, &[u8])]) {
    for (name, bytes) in files {
        s.register(name, scratch.file(name, bytes), plain()).unwrap();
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
    s.register("q3.zip", scratch.file("q3.zip", &quarter()), plain())
        .unwrap();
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
    s.register("staff.csv", scratch.file("staff.csv", STAFF.as_bytes()), plain())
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
    registered(&s, &scratch, &[("staff.csv", STAFF.as_bytes()), ("q3.zip", &quarter())]);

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
    s.register("notes.csv", scratch.file("notes.csv", text.as_bytes()), plain())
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
    s.register("staff.csv", scratch.file("staff.csv", STAFF.as_bytes()), plain())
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
    s.register("mixed.csv", scratch.file("mixed.csv", AMBIGUOUS.as_bytes()), plain())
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
        ..DataLimits::default()
    };
    settings.zip.max_entries = 2;
    let s = scratch.session(settings);
    s.register("staff.csv", scratch.file("staff.csv", STAFF.as_bytes()), plain())
        .unwrap();
    s.register(
        "events.ndjson",
        scratch.file("events.ndjson", EVENTS.as_bytes()),
        plain(),
    )
    .unwrap();
    s.register("q3.zip", scratch.file("q3.zip", &quarter()), plain())
        .unwrap();

    let reply = run(&s, "data_open", json!({"export": "q3.zip"}));
    assert_eq!(reply["error"]["code"], "limit", "{reply}");
    assert!(reply["error"]["message"].as_str().unwrap().contains("entries is 2"));

    assert_eq!(run(&s, "data_open", json!({"export": "staff.csv"}))["ok"], true);
    // Past the open limit, the least recently used export closes, named in the warnings.
    let reply = run(&s, "data_query", json!({"export": "events.ndjson"}));
    assert_eq!(reply["ok"], true, "{reply}");
    let warnings = reply["warnings"].to_string();
    assert!(warnings.contains("closed staff.csv (least recently used"), "{reply}");
    assert_eq!(s.open_exports(), ["events.ndjson"]);

    // Rule 3: closing what is not open changes nothing, and fails nothing.
    let closed = s.run("data_close", json!({"export": "staff.csv"}), &Limits::DEFAULT, None);
    assert!(!closed.is_error());
    assert!(closed.app.unchanged);
}

#[test]
fn every_definition_is_well_formed() {
    use ooxml_tools::ToolArgs;
    use ooxml_tools_data::args::{
        DataClose, DataDistinct, DataGroup, DataJoin, DataOpen, DataProfile, DataQuery, DataSearch,
    };
    for problems in [
        DataOpen::problems(),
        DataQuery::problems(),
        DataProfile::problems(),
        DataDistinct::problems(),
        DataSearch::problems(),
        DataGroup::problems(),
        DataJoin::problems(),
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
fn the_definitions_say_the_host_runs_them_alone_on_no_document() {
    // The host runs a data tool alone, never in a batch, and it names exports, not
    // documents: the definitions say so too (round 61, #784's follow-up).
    for spec in DataSession::specs() {
        assert!(spec.documents.is_empty(), "{}: {:?}", spec.name, spec.documents);
        assert!(!spec.flags.batchable, "{} is batchable", spec.name);
        assert!(!spec.flags.read_batchable, "{} is read-batchable", spec.name);
        let exported = spec.export(None);
        assert_eq!(exported["documents"], json!([]), "{}", spec.name);
        assert_eq!(exported["batchable"], json!(false), "{}", spec.name);
    }
}

#[test]
fn the_definitions_cost_what_the_plan_said() {
    // Each definition's estimated tokens (`cost::cost`), exactly: a change to one is seen.
    let expected = [
        ("data_open", 443),
        ("data_query", 543),
        ("data_profile", 172),
        ("data_distinct", 355),
        ("data_search", 214),
        ("data_group", 523),
        ("data_join", 545),
        ("data_close", 76),
    ];
    let mut found = Vec::new();
    for spec in DataSession::specs() {
        let cost = spec.cost(None);
        println!(
            "{}: {} chars, {} estimated, {:.0} counted",
            spec.name,
            cost.chars,
            cost.estimated,
            cost.counted()
        );
        found.push((spec.name.clone(), cost.estimated));
    }
    let total: u64 = found.iter().map(|(_, n)| n).sum();
    println!("all: {total} estimated");
    let expected: Vec<(String, u64)> = expected.iter().map(|(n, e)| ((*n).to_owned(), *e)).collect();
    assert_eq!(found, expected);
    assert_eq!(total, 2_871);
}

/// Made-up departments: two of the staff's, and one nobody is in.
const DEPTS: &str = "dept,floor\nsales,2\nops,1\nlegal,5\n";

#[test]
fn distinct_values_come_most_frequent_first_and_page_on() {
    let scratch = Scratch::new("distinct");
    let s = scratch.session(scratch.settings());
    s.register("staff.csv", scratch.file("staff.csv", STAFF.as_bytes()), plain())
        .unwrap();
    let reply = run(&s, "data_distinct", json!({"export": "staff.csv", "column": "dept"}));
    assert_eq!(reply["ok"], true, "{reply}");
    no_path(&reply, &scratch.0);
    let data = &reply["data"];
    assert_eq!(data["columns"], json!(["value", "count"]));
    assert_eq!(data["rows"], json!([["sales", 3], ["hr", 1], ["ops", 1]]), "{reply}");
    assert_eq!(
        (data["total"].clone(), data["matched"].clone(), data["blanks"].clone()),
        (json!(3), json!(6), json!(1))
    );
    assert_eq!(data["type"], "text");
    assert_eq!(data["from"]["file"], "staff.csv");
    // Rule 1: opened with the defaults, said.
    assert!(reply["warnings"].to_string().contains("default readings"), "{reply}");

    // Filtered, as data_query filters.
    let reply = run(
        &s,
        "data_distinct",
        json!({"export": "staff.csv", "column": "active", "where": {"column": "amount", "op": ">=", "value": 99}}),
    );
    assert_eq!(reply["data"]["rows"], json!([[true, 3]]), "{reply}");
    assert_eq!(reply["data"]["matched"], 3, "{reply}");

    // Rule 4: a page at a time, each value once, the cut said with the cursor.
    let mut args = json!({"export": "staff.csv", "column": "dept", "limit": 1});
    let mut seen = Vec::new();
    loop {
        let reply = run(&s, "data_distinct", args.clone());
        seen.extend(reply["data"]["rows"].as_array().unwrap().iter().map(|r| r[0].clone()));
        let Some(cursor) = reply["next_cursor"].as_str() else {
            assert!(reply["data"].get("cut").is_none(), "{reply}");
            break;
        };
        assert_eq!(reply["data"]["cut"]["by"], "limit", "{reply}");
        assert_eq!(reply["data"]["cut"]["rows"], 3 - seen.len(), "{reply}");
        args["cursor"] = json!(cursor);
    }
    assert_eq!(seen, [json!("sales"), json!("hr"), json!("ops")]);

    // Rule 2: a column that is not there lists those that are, at the field that named it.
    let reply = run(&s, "data_distinct", json!({"export": "staff.csv", "column": "region"}));
    assert_eq!(reply["error"]["field"], "column", "{reply}");
    assert_eq!(reply["error"]["valid_options"][1], "name", "{reply}");
}

#[test]
fn a_search_finds_text_and_values_in_every_table() {
    let scratch = Scratch::new("search");
    let s = scratch.session(scratch.settings());
    s.register("staff.csv", scratch.file("staff.csv", STAFF.as_bytes()), plain())
        .unwrap();
    s.register(
        "events.ndjson",
        scratch.file("events.ndjson", EVENTS.as_bytes()),
        plain(),
    )
    .unwrap();
    let reply = run(&s, "data_search", json!({"export": "staff.csv", "text": "SALES"}));
    assert_eq!(reply["ok"], true, "{reply}");
    let data = &reply["data"];
    assert_eq!(data["columns"], json!(["table", "row", "column", "value"]));
    assert_eq!(
        data["rows"],
        json!([
            ["root", 1, "dept", "sales"],
            ["root", 3, "dept", "sales"],
            ["root", 6, "dept", "sales"]
        ]),
        "{reply}"
    );
    assert_eq!(data["total"], 3);
    assert_eq!(data["by_table"], json!({"root": 3}));
    assert_eq!(data["from"]["file"], "staff.csv");

    // A number finds equal numbers, a day its dates: by value, never as text.
    let reply = run(&s, "data_search", json!({"export": "staff.csv", "text": "80"}));
    assert_eq!(reply["data"]["rows"], json!([["root", 2, "amount", 80.0]]), "{reply}");
    let reply = run(&s, "data_search", json!({"export": "staff.csv", "text": "2026-01-05"}));
    let rows: Vec<i64> = reply["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r[1].as_i64().unwrap())
        .collect();
    assert_eq!(rows, [1, 4], "{reply}");

    // Every table: a child table's values too.
    let reply = run(&s, "data_search", json!({"export": "events.ndjson", "text": "b"}));
    assert_eq!(reply["data"]["by_table"]["root.tags"], 1, "{reply}");

    // A regular expression, text columns only.
    let reply = run(
        &s,
        "data_search",
        json!({"export": "staff.csv", "text": "^(ann|bo) ", "regex": true}),
    );
    assert_eq!(reply["data"]["total"], 2, "{reply}");

    // Rule 2: an empty text and a pattern refused each give the call that works.
    let reply = run(&s, "data_search", json!({"export": "staff.csv", "text": ""}));
    assert_eq!(reply["error"]["field"], "text", "{reply}");
    assert_eq!(reply["error"]["try_call"]["fill"], json!(["text"]), "{reply}");
    let reply = run(
        &s,
        "data_search",
        json!({"export": "staff.csv", "text": "(?=x)ann", "regex": true}),
    );
    assert_eq!(reply["error"]["field"], "text", "{reply}");
    assert!(
        reply["error"]["message"].as_str().unwrap().contains("lookaround"),
        "{reply}"
    );
    let try_call = reply["error"]["try_call"]["arguments"].clone();
    assert!(try_call.get("regex").is_none(), "{reply}");
    assert_eq!(run(&s, "data_search", try_call)["ok"], true);
}

#[test]
fn search_pages_say_what_they_left_out() {
    let scratch = Scratch::new("search-pages");
    let s = scratch.session(scratch.settings());
    let mut text = String::from("id,note\n");
    for i in 1..=300 {
        writeln!(text, "{i},made-up note number {i} of a long list").unwrap();
    }
    s.register("notes.csv", scratch.file("notes.csv", text.as_bytes()), plain())
        .unwrap();
    let small = Limits {
        result_chars: 4_000,
        ..Limits::DEFAULT
    };
    let mut args = json!({"export": "notes.csv", "text": "note", "limit": 500});
    let mut seen = Vec::new();
    loop {
        let reply = run_within(&s, "data_search", args.clone(), &small);
        assert_eq!(reply["total"], 300, "{reply}");
        seen.extend(
            reply["data"]["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r[1].as_i64().unwrap()),
        );
        let Some(cursor) = reply["next_cursor"].as_str() else {
            break;
        };
        assert_eq!(reply["data"]["cut"]["by"], "chars", "{reply}");
        assert_eq!(reply["data"]["cut"]["rows"], 300 - seen.len(), "{reply}");
        args["cursor"] = json!(cursor);
    }
    assert_eq!(seen, (1..=300).collect::<Vec<_>>());
}

#[test]
fn groups_give_their_measures_and_take_avg_as_mean() {
    let scratch = Scratch::new("group");
    let s = scratch.session(scratch.settings());
    s.register("staff.csv", scratch.file("staff.csv", STAFF.as_bytes()), plain())
        .unwrap();
    // Rule 1: `by` as group_by, `avg` as mean, a single sort key as a list; each said.
    let reply = run(
        &s,
        "data_group",
        json!({"export": "staff.csv", "by": "dept",
               "measures": [{"fn": "count"}, {"fn": "sum", "column": "amount"}, {"fn": "avg", "column": "amount"}],
               "sort": {"column": "sum(amount)", "desc": true}}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    let warnings = reply["warnings"].to_string();
    assert!(warnings.contains("avg"), "{warnings}");
    assert!(warnings.contains("by"), "{warnings}");
    let data = &reply["data"];
    assert_eq!(
        data["columns"],
        json!(["dept", "count", "sum(amount)", "mean(amount)"]),
        "{reply}"
    );
    assert_eq!(
        data["rows"],
        json!([
            [null, 1, 300.0, 300.0],
            ["sales", 3, 219.5, 109.75],
            ["ops", 1, 80.0, 80.0],
            ["hr", 1, 15.25, 15.25]
        ]),
        "{reply}"
    );
    assert_eq!(data["total"], 4);
    assert_eq!(data["matched"], 6);
    // The blank amount each amount measure passed over (rule 4: nothing dropped unsaid).
    assert_eq!(data["blanks"], json!({"sum(amount)": 1, "mean(amount)": 1}), "{reply}");

    // No measures: the count of rows; no group_by: one group.
    let reply = run(
        &s,
        "data_group",
        json!({"export": "staff.csv", "where": {"column": "active", "op": "is_true"}}),
    );
    assert_eq!(reply["data"]["columns"], json!(["count"]), "{reply}");
    assert_eq!(reply["data"]["rows"], json!([[4]]), "{reply}");

    // Rule 4: paged, each group once.
    let mut args = json!({"export": "staff.csv", "group_by": ["dept"], "limit": 3});
    let reply = run(&s, "data_group", args.clone());
    assert_eq!(reply["data"]["cut"], json!({"rows": 1, "by": "limit"}), "{reply}");
    args["cursor"] = reply["next_cursor"].clone();
    let reply = run(&s, "data_group", args);
    assert_eq!(reply["data"]["rows"], json!([[null, 1]]), "{reply}");
    assert!(reply["next_cursor"].is_null(), "{reply}");

    // Rule 2: a sum without a column, a sum of text, a sort or a group_by not there; each
    // with the way out.
    let reply = run(
        &s,
        "data_group",
        json!({"export": "staff.csv", "group_by": "dept", "measures": {"fn": "sum"}}),
    );
    assert_eq!(reply["error"]["field"], "measures", "{reply}");
    assert_eq!(
        reply["error"]["try_call"]["fill"],
        json!(["measures[0].column"]),
        "{reply}"
    );
    let reply = run(
        &s,
        "data_group",
        json!({"export": "staff.csv", "measures": [{"fn": "sum", "column": "name"}]}),
    );
    assert_eq!(reply["error"]["field"], "measures", "{reply}");
    assert_eq!(
        reply["error"]["valid_options"],
        json!(["count", "min", "max"]),
        "{reply}"
    );
    let reply = run(
        &s,
        "data_group",
        json!({"export": "staff.csv", "group_by": "dept", "sort": {"column": "total"}}),
    );
    assert_eq!(reply["error"]["field"], "sort", "{reply}");
    assert_eq!(reply["error"]["valid_options"], json!(["dept", "count"]), "{reply}");
    let reply = run(&s, "data_group", json!({"export": "staff.csv", "group_by": "region"}));
    assert_eq!(reply["error"]["field"], "group_by", "{reply}");
}

#[test]
fn joins_by_keys_across_exports_and_a_child_with_its_parent() {
    let scratch = Scratch::new("join");
    let s = scratch.session(scratch.settings());
    s.register("staff.csv", scratch.file("staff.csv", STAFF.as_bytes()), plain())
        .unwrap();
    s.register("depts.csv", scratch.file("depts.csv", DEPTS.as_bytes()), plain())
        .unwrap();
    s.register(
        "events.ndjson",
        scratch.file("events.ndjson", EVENTS.as_bytes()),
        plain(),
    )
    .unwrap();

    // Two exports by a key both name `dept`; `on` written flat (rule 1, said).
    let reply = run(
        &s,
        "data_join",
        json!({"left": "staff.csv", "right": "depts.csv", "on": ["dept", "dept"],
               "columns": ["id", "dept", "floor"], "kind": "left"}),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    no_path(&reply, &scratch.0);
    assert!(reply["warnings"].to_string().contains("one pair"), "{reply}");
    let data = &reply["data"];
    assert_eq!(data["from"]["left"]["file"], "staff.csv", "{reply}");
    assert_eq!(data["from"]["right"]["file"], "depts.csv", "{reply}");
    assert_eq!(data["on"], json!([["dept", "dept"]]));
    assert_eq!(data["types"], json!(["int", "text", "int"]));
    assert_eq!(
        data["rows"],
        json!([
            [1, "sales", 2],
            [2, "ops", 1],
            [3, "sales", 2],
            [4, null, null],
            [5, "hr", null],
            [6, "sales", 2]
        ]),
        "{reply}"
    );
    assert_eq!(
        data["at"],
        json!([[1, 1], [2, 2], [3, 1], [4, null], [5, null], [6, 1]]),
        "{reply}"
    );
    assert_eq!(data["total"], 6);

    // Inner, filtered on the right and sorted, a page at a time.
    let args = json!({"left": "staff.csv", "right": "depts.csv", "on": [["dept", "dept"]],
                      "columns": ["id"], "where": {"column": "floor", "op": "eq", "value": 2},
                      "sort": {"column": "id", "desc": true}, "limit": 2});
    let reply = run(&s, "data_join", args.clone());
    assert_eq!(reply["data"]["rows"], json!([[6], [3]]), "{reply}");
    assert_eq!(reply["data"]["cut"], json!({"rows": 1, "by": "limit"}), "{reply}");
    let mut next = args;
    next["cursor"] = reply["next_cursor"].clone();
    assert_eq!(run(&s, "data_join", next)["data"]["rows"], json!([[1]]));

    // A child table with its parent: on left out, right the same export.
    let reply = run(
        &s,
        "data_join",
        json!({"left": "events.ndjson", "right_table": "root.tags", "columns": ["kind", "value"]}),
    );
    assert_eq!(
        reply["data"]["rows"],
        json!([["login", "a"], ["login", "b"]]),
        "{reply}"
    );
}

#[test]
fn join_refusals_carry_the_way_out() {
    let scratch = Scratch::new("join-refusals");
    let s = scratch.session(scratch.settings());
    s.register("staff.csv", scratch.file("staff.csv", STAFF.as_bytes()), plain())
        .unwrap();
    s.register("depts.csv", scratch.file("depts.csv", DEPTS.as_bytes()), plain())
        .unwrap();
    // Rule 2: a bare name both sides have, not the key; no relation; an unknown export; an
    // `on` item of three names.
    let reply = run(
        &s,
        "data_join",
        json!({"left": "staff.csv", "right": "depts.csv", "on": [["name", "dept"]], "columns": ["dept"]}),
    );
    assert_eq!(reply["error"]["code"], "ambiguous", "{reply}");
    assert_eq!(reply["error"]["valid_options"], json!(["left.dept", "right.dept"]));
    let reply = run(&s, "data_join", json!({"left": "staff.csv", "right": "depts.csv"}));
    assert_eq!(reply["error"]["field"], "on", "{reply}");
    assert_eq!(
        reply["error"]["try_call"]["fill"],
        json!(["on[0][0]", "on[0][1]"]),
        "{reply}"
    );
    let reply = run(&s, "data_join", json!({"left": "staff.csv", "right": "floors.csv"}));
    assert_eq!(reply["error"]["field"], "right", "{reply}");
    assert!(
        reply["error"]["valid_options"].to_string().contains("depts.csv"),
        "{reply}"
    );
    let reply = run(
        &s,
        "data_join",
        json!({"left": "staff.csv", "right": "depts.csv", "on": [["id", "floor", "dept"]]}),
    );
    assert_eq!(reply["error"]["field"], "on", "{reply}");
}

#[test]
fn a_damaged_member_is_skipped_with_why_and_the_others_open() {
    let scratch = Scratch::new("damaged");
    let s = scratch.session(scratch.settings());
    let mut bytes = zip(&[
        ("good.csv", STAFF.as_bytes(), Method::Stored),
        ("bad.csv", b"id,n\n1,2\n", Method::Stored),
    ]);
    // Flip a byte of bad.csv's stored data: its CRC-32 no longer agrees.
    let at = bytes.windows(9).position(|w| w == b"id,n\n1,2\n").unwrap();
    bytes[at + 5] = b'7';
    s.register("q.zip", scratch.file("q.zip", &bytes), plain()).unwrap();
    let reply = run(&s, "data_open", json!({"export": "q.zip"}));
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["data"]["exports"][0]["export"], "q.zip/good.csv");
    let skipped = reply["data"]["skipped"].as_object().unwrap();
    assert!(
        skipped
            .iter()
            .any(|(why, m)| m == &json!(["q.zip/bad.csv"]) && why.contains("CRC-32")),
        "{skipped:?}"
    );
    no_path(&reply, &scratch.0);
}
