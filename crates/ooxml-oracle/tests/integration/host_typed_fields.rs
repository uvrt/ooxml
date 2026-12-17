//! The typed fields (phase 5, A3e: `xlsx_write_table.rows`, `xlsx_set_cells.cells`) against
//! the frozen fixture `typed_fields.json`, written by the host as it was before they were read
//! typed: every reply (its refusals' messages, fields and ways out) and every record (digest,
//! shape, the logged arguments) byte for byte, for each call given as JSON text the way the
//! binding gives it, and as an op of a `batch` and a `read_batch`. All data made up.
//!
//! Beside the fixture, the calls the host bench and the Python binding make
//! ([`calls_as_the_bench_makes_them_are_written`]): a host built as theirs, large tables in
//! chunks, the headers given after the rows, appends to a table by `t:`, cells set 600 a
//! call, each through `call_text` (the binding's path) and `call` alike.
//!
//! `TYPED_FIELDS_BLESS=1` writes the fixture again (only ever on a host whose answers are the
//! reference).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::{CallAs, CallRecord, HostBuilder, HostSession, HostSettings};
use ooxml_session::SessionConfig;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

struct NoFonts;
impl FontSource for NoFonts {
    fn face(&self, _: &FaceRequest) -> Result<Option<FaceData>, BaseError> {
        Ok(None)
    }
}
struct NoParts;
impl PartStore for NoParts {
    fn load(&self, _: &str) -> Result<Option<Arc<[u8]>>, BaseError> {
        Ok(None)
    }
    fn store(&self, _: &str, _: Arc<[u8]>) -> Result<(), BaseError> {
        Ok(())
    }
}
struct Still;
impl Clock for Still {
    fn now(&self) -> Timestamp {
        Timestamp::default()
    }
    fn monotonic(&self) -> Duration {
        Duration::ZERO
    }
}
struct Unlimited;
impl CacheBudget for Unlimited {
    fn reserve(&self, _: usize) -> bool {
        true
    }
    fn release(&self, _: usize) {}
    fn used(&self) -> usize {
        0
    }
}
struct Never;
impl Cancel for Never {
    fn is_cancelled(&self) -> bool {
        false
    }
}

/// A host of workbooks that logs each call's arguments, with one new workbook `d1`.
fn session() -> HostSession {
    let settings = HostSettings {
        log_arguments: true,
        ..HostSettings::default()
    };
    let host = Arc::new(
        HostBuilder::new(settings)
            .workbook(ooxml_session_sheets::SheetsFormat::new(repo_office_tables()))
            .build(),
    );
    let context = Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::new(Still),
        budget: Arc::new(Unlimited),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: Locale::default(),
    };
    let s = host.session(SessionConfig::default(), context);
    let made = s
        .call("new_document", json!({"kind": "xlsx"}), &CallAs::default())
        .unwrap();
    assert!(!made.is_error());
    assert_eq!(made.doc.as_deref(), Some("d1"));
    s
}

/// The made-up calls: `(tool, arguments as text)`; `D` is the workbook.
const CASES: &[(&str, &str)] = &[
    // write_table: written
    (
        "xlsx_write_table",
        r#"{"doc": "d1", "at": "Sheet1!A1", "headers": ["id", "name", "when"], "rows": [[{"number": 1}, {"text": "Lamp"}, {"date": "2026-01-05"}], [{"number": 2.5}, {"text": "Fan"}, {"bool": true}], [{}, {"blank": true}, {"formula": "=A2+1"}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"rows":[[{"text":"b"},{"number":-0.0},{"number":1e300}],[{"number":9007199254740993}]],"at":"Sheet1!C3","doc":"d1"}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"text":null,"number":3},{"blank":false,"text":"x"},{"markdown":"**b**"}],[{"text":""},{"number":0.1},{"number":-17}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":"[[{\"text\":\"from a string\"},{\"number\":4}]]"}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"text":"first"}]],"rows":[[{"text":"second"}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","table":true,"name":"Orders","headers":["a","b"],"rows":[]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","headers":["a"],"rows":null}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","headers":["a"],"rows":[[{"text":"xé\n\"q\""}],[{"number":1.0E2}]],"overwrite":true}"#,
    ),
    // write_table: refused at or inside rows
    ("xlsx_write_table", r#"{"doc":"d1","at":"Sheet1!A1","rows":{"a":1}}"#),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"text":"a"}],"row"]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"text":"a"},5]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"text":"a"}],[{"txt":"b"}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"text":"a","overwrite":true}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"text":5}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"number":"5"}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"bool":"yes"}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"text":["a"]}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"text":"a","number":1}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"blank":true,"text":"a"}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":"[[{\"text\":\"a\"}"}"#,
    ),
    (
        "xlsx_write_table",
        "{\"doc\":\"d1\",\"at\":\"Sheet1!A1\",\"rows\":\"[[{\\\"text\\\":\\\"a\u{b}b\\\"}]]\"}",
    ),
    ("xlsx_write_table", r#"{"doc":"d1","at":"Sheet1!A1","rows":"not rows"}"#),
    ("xlsx_write_table", r#"{"doc":"d1","rows":[[{"text":"a"}]]}"#),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"text":"a"}]],"colour":"red"}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"text":"a"}]],"from":"d:nothing"}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"number":9007199254740993}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"date":"5 May"}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d9","at":"Sheet1!A1","rows":[[{"text":"{{d:x/1/a}}"}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Nowhere!A1","rows":[[{"text":"{{d:x/1/a}}"}]]}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"text":"a"}]],}"#,
    ),
    (
        "xlsx_write_table",
        r#"{"doc":"d1","at":"Sheet1!A1","rows":[[{"text":"a"}]]} trailing"#,
    ),
    ("xlsx_write_table", "not json at all"),
    (
        "xlsx_write_table",
        r#""{\"doc\":\"d1\",\"at\":\"Sheet1!A1\",\"rows\":[[{\"text\":\"inner\"}]]}""#,
    ),
    ("xlsx_write_table", r#"[1, 2]"#),
    ("xlsx_write_table", ""),
    // set_cells: written
    (
        "xlsx_set_cells",
        r#"{"doc": "d1", "cells": [{"address": "Sheet1!A1", "text": "Lamp"}, {"address": "Sheet1!B1", "number": 3}, {"address": "Sheet1!C1", "date": "2026-02-01", "format": "yyyy-mm-dd"}, {"address": "Sheet1!D1", "formula": "=B1*2"}, {"address": "Sheet1!E1", "bool": false}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"cells":[{"text":"x","address":"Sheet1!A2","comment":{"text":"checked","author":"Ann"}},{"address":"Sheet1!B2","number":2.5,"expect":"empty"},{"address":"Sheet1!C2","markdown":"*i*","text":null}],"doc":"d1","replace_formulas":true}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A3","number":9007199254740993},{"address":"Sheet1!B3","blank":true}]}"#,
    ),
    // set_cells: refused
    ("xlsx_set_cells", r#"{"doc":"d1","cells":[]}"#),
    ("xlsx_set_cells", r#"{"doc":"d1"}"#),
    ("xlsx_set_cells", r#"{"doc":"d1","cells":[{"text":"a"}]}"#),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","value":"a"}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","text":"a","revision":3}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","expect":"Texts"}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","row":2.5}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","row":2.0,"text":"t"}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","comment":{"txt":"a"}}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","text":"a","number":2}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":{"address":"Sheet1!A1","text":"a"}}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":"[{\"address\":\"Sheet1!A1\",\"text\":\"s\"}]"}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"t:none/1/x","comment":{"text":"a"}}]}"#,
    ),
    // set_cells (A3f): members, numbers, rows, notes and expectations as the walk takes them
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","text":"n","comment":{"author":null,"text":"seen"}},{"comment":{"text":""},"address":"Sheet1!B1"}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","text":"a","comment":{"text":"a","colour":"red"}}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","text":"a","comment":{"text":null}}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","text":"a","expect":"empty"},{"address":"Sheet1!A2","number":1,"expect":"blank"},{"address":"Sheet1!A3","bool":true,"expect":"text"},{"address":"Sheet1!A4","date":"2026-03-01","expect":"number","expect_value":"4"},{"address":"Sheet1!A5","formula":"=1","expect":"bool"},{"address":"Sheet1!A6","blank":true,"expect":"error"},{"address":"Sheet1!A7","markdown":"x","expect":"formula"}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","text":"a","expect":"TEXT"}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"t:none/k/x","text":"a","row":3},{"address":"t:none/k/y","text":"b","row":3.0}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"t:none/k/x","text":"a","row":-0.0},{"address":"t:none/j/x","text":"b","row":1e20}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"t:none/k/x","text":"a","row":"3"}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"t:none/k/x","text":"a","row":9223372036854775808}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","number":9007199254740992},{"address":"Sheet1!A2","number":-9007199254740993},{"address":"Sheet1!A3","number":-0.0},{"address":"Sheet1!A4","number":1e300},{"address":"Sheet1!A5","number":18446744073709551615}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","text":"first","text":null,"number":2},{"address":"Sheet1!A2","number":"x","number":5}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","text":"a","number":null,"format":null}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":null,"text":"a"}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","text":"a"},"Sheet1!A2"]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","text":"{{d:x/1/a}}"}]}"#,
    ),
    (
        "xlsx_set_cells",
        "{\"doc\":\"d1\",\"cells\":\"[{\\\"address\\\":\\\"Sheet1!A1\\\",\\\"text\\\":\\\"a\u{b}b\\\"}]\"}",
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","text":"a"},{"address":"Sheet1!A2","bool":"yes"}]}"#,
    ),
    (
        "xlsx_set_cells",
        r#"{"doc":"d1","cells":[{"address":"Sheet1!A1","text":"a","comment":"note"}]}"#,
    ),
    ("xlsx_set_cells", r#"{"doc":"d1","cells":null}"#),
];

/// The arguments as the binding reads them: JSON, else the text itself.
fn given(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned()))
}

/// A record as the fixture keeps it.
fn kept(record: &CallRecord) -> Value {
    json!({
        "tool": record.tool,
        "docs": record.docs,
        "digest": record.digest,
        "shape": record.shape,
        "ok": record.ok,
        "code": record.code,
        "summary": record.summary,
        "version": record.version,
        "arguments": record.arguments.clone().map(Value::Object),
    })
}

/// The call's answer as the fixture keeps it: the reply's JSON text and the record.
fn answer(s: &HostSession, tool: &str, arguments: Value) -> Value {
    kept_answer(s.call_recorded(tool, arguments, &CallAs::default()).unwrap())
}

fn kept_answer((result, record): (ooxml_tools::ToolResult<Value>, CallRecord)) -> Value {
    json!({
        "reply": serde_json::to_string(&Value::Object(result.to_json())).unwrap(),
        "record": kept(&record),
    })
}

/// Each case alone, as a `batch`'s op and as a `read_batch`'s op.
fn answers() -> Value {
    let mut out = Vec::new();
    for (tool, text) in CASES {
        let mut case = Map::new();
        case.insert("tool".into(), Value::from(*tool));
        case.insert("text".into(), Value::from(*text));
        let alone = answer(&session(), tool, given(text));
        // the binding's way: the text itself, read by the host
        let from_text = kept_answer(
            session()
                .call_text(tool, (*text).to_owned(), &CallAs::default())
                .unwrap(),
        );
        assert_eq!(from_text, alone, "{text}");
        case.insert("alone".into(), alone);
        if let Ok(arguments) = serde_json::from_str::<Value>(text) {
            for within in ["batch", "read_batch"] {
                let ops = json!({"ops": [{"tool": tool, "arguments": arguments.clone()}]});
                case.insert(within.into(), answer(&session(), within, ops));
            }
        }
        out.push(Value::Object(case));
    }
    Value::Array(out)
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/integration/typed_fields.json")
}

#[test]
fn typed_fields_answer_as_the_frozen_host() {
    let got = answers();
    if std::env::var_os("TYPED_FIELDS_BLESS").is_some() {
        let mut text = serde_json::to_string_pretty(&got).unwrap();
        text.push('\n');
        std::fs::write(fixture(), text).unwrap();
        return;
    }
    let frozen: Value = serde_json::from_str(&std::fs::read_to_string(fixture()).unwrap()).unwrap();
    let (got, frozen) = (got.as_array().unwrap(), frozen.as_array().unwrap());
    assert_eq!(got.len(), frozen.len());
    for (got, frozen) in got.iter().zip(frozen) {
        assert_eq!(got, frozen, "{}", frozen["text"]);
    }
}

/// A host as the bench and the binding build one: default settings (no arguments logged), every
/// format.
fn bench_host() -> HostSession {
    let host = Arc::new(
        HostBuilder::new(HostSettings::default())
            .word(ooxml_session_word::WordFormat::default())
            .deck(ooxml_session_slides::SlidesFormat::new(repo_office_tables()))
            .workbook(ooxml_session_sheets::SheetsFormat::new(repo_office_tables()))
            .build(),
    );
    let context = Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoParts),
        clock: Arc::new(Still),
        budget: Arc::new(Unlimited),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: Locale::default(),
    };
    host.session(SessionConfig::default(), context)
}

/// `count` made-up rows of three cells from row `first`.
fn made_up_rows(first: usize, count: usize) -> Vec<Value> {
    (first..first + count)
        .map(|i| json!([{"number": i}, {"text": format!("Item {i}")}, {"number": f64::from(u32::try_from(i % 400).unwrap()) / 4.0}]))
        .collect()
}

/// The bench's calls (`table_calls`, `appends`): a table's rows written to `d1` in chunks of
/// 500, the headers set on the first after its rows; an Excel table made in `d2`, then rows
/// appended to it by `t:`.
fn bench_calls() -> Vec<String> {
    let mut first = json!({"doc": "d1", "at": "Sheet1!A1", "rows": made_up_rows(1, 499)});
    first["headers"] = json!(["id", "item", "price"]);
    let mut calls = vec![
        first.to_string(),
        json!({"doc": "d1", "at": "Sheet1!A501", "rows": made_up_rows(500, 500)}).to_string(),
        json!({"doc": "d2", "at": "Sheet1!A1", "headers": ["id", "item", "price"], "rows": made_up_rows(1, 3),
               "table": true, "name": "Orders"})
        .to_string(),
    ];
    for k in 0..3 {
        calls.push(json!({"doc": "d2", "at": "t:Orders", "rows": made_up_rows(1000 + 50 * k, 50)}).to_string());
    }
    calls
}

/// Each bench call is written, through the binding's path (its text, read by the host) and as
/// a value alike: the same replies, every one done.
#[test]
fn calls_as_the_bench_makes_them_are_written() {
    let (by_text, by_value) = (bench_host(), bench_host());
    for s in [&by_text, &by_value] {
        for doc in ["d1", "d2"] {
            let made = s
                .call("new_document", json!({"kind": "xlsx"}), &CallAs::default())
                .unwrap();
            assert_eq!(made.doc.as_deref(), Some(doc));
        }
    }
    for text in bench_calls() {
        let (from_text, _) = by_text
            .call_text("xlsx_write_table", text.clone(), &CallAs::default())
            .unwrap();
        let from_value = by_value
            .call(
                "xlsx_write_table",
                serde_json::from_str(&text).unwrap(),
                &CallAs::default(),
            )
            .unwrap();
        let reply = serde_json::to_string(&Value::Object(from_text.to_json())).unwrap();
        assert!(!from_text.is_error(), "refused: {reply:.600}");
        assert_eq!(
            reply,
            serde_json::to_string(&Value::Object(from_value.to_json())).unwrap()
        );
    }
    set_cells_as_the_binding_makes_them(&by_text, &by_value);
    for (target, last, after) in [
        ("A999:C1001", "Item 999", "Item 1000"),
        ("A153:C155", "Item 1149", "Item 1150"),
    ] {
        let doc = if last == "Item 999" { "d1" } else { "d2" };
        let read = by_text
            .call_text(
                "xlsx_read",
                json!({"doc": doc, "target": format!("Sheet1!{target}")}).to_string(),
                &CallAs::default(),
            )
            .unwrap()
            .0;
        let text = serde_json::to_string(&Value::Object(read.to_json())).unwrap();
        assert!(text.contains(last) && !text.contains(after), "{text:.800}");
    }
}

/// `xlsx_set_cells` as the binding makes it, through `call_text` and `call` alike: 600 cells,
/// a few with a note, then a number past 2^53 refused alike.
fn set_cells_as_the_binding_makes_them(by_text: &HostSession, by_value: &HostSession) {
    for k in 0..2 {
        let cells: Vec<Value> = (0..600)
            .map(|n| {
                let address = format!("Sheet1!{}{}", ["E", "F", "G", "H"][n % 4], 4 * k + n / 4 + 1);
                match n % 3 {
                    0 => json!({"address": address, "number": n}),
                    1 if n % 50 == 1 => {
                        json!({"address": address, "text": format!("Note {n}"), "comment": {"text": "seen"}})
                    }
                    1 => json!({"address": address, "text": format!("Item {n}")}),
                    _ => json!({"address": address, "date": "2026-03-14", "format": "yyyy-mm-dd"}),
                }
            })
            .collect();
        let mut call = json!({"doc": "d1", "cells": cells});
        if k == 1 {
            call["cells"][599]["number"] = json!(9_007_199_254_740_993_u64);
            call["cells"][599]["date"] = Value::Null;
            call["cells"][599]["format"] = Value::Null;
        }
        let text = call.to_string();
        let (from_text, _) = by_text
            .call_text("xlsx_set_cells", text.clone(), &CallAs::default())
            .unwrap();
        let from_value = by_value
            .call(
                "xlsx_set_cells",
                serde_json::from_str(&text).unwrap(),
                &CallAs::default(),
            )
            .unwrap();
        let reply = serde_json::to_string(&Value::Object(from_text.to_json())).unwrap();
        assert_eq!(from_text.is_error(), k == 1, "{reply:.600}");
        assert_eq!(
            reply,
            serde_json::to_string(&Value::Object(from_value.to_json())).unwrap()
        );
    }
}
