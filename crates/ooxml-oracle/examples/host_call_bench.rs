//! `cargo run --release -p ooxml-oracle --example host_call_bench -- <case> [repeat]`: what
//! the host's path around a tool costs (phase 5, A1), on made-up documents, through one
//! `HostSession` holding the three formats, each call given as JSON text and its reply
//! written as JSON text, as the Python binding does. The cases:
//!
//! - `table-one`: 50,000 rows of 10 cells through one `xlsx_write_table` (the cells-a-write
//!   limit raised to hold them);
//! - `table-chunks`: the same rows as 101 calls of at most 5,000 cells (the default limit);
//! - `small-xlsx`, `small-docx`, `small-pptx`: 100 small writes and 100 small reads of one
//!   document of the kind;
//! - `read-large`: 10,000 rows written, then `xlsx_read` of them all in pages of the largest reply (500 rows, 24,000 characters)
//!   (`repeat` times);
//! - `setup`: the documents and the rows only, for the cost of the rest to be told apart.
//!
//! Prints one JSON line: the case, its calls, wall seconds. CPU time is the caller's to take
//! (the process's, by `wait4`), as no safe call gives it here.
//!
//! Must not: run as a test; it is a timing.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::indexing_slicing
)]

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_host::{CallAs, Host, HostSession, HostSettings, HostTools};
use ooxml_session::{Format, SessionConfig};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct NoFonts;
impl FontSource for NoFonts {
    fn face(&self, _: &FaceRequest) -> Result<Option<FaceData>, BaseError> {
        Ok(None)
    }
}
struct NoStore;
impl PartStore for NoStore {
    fn load(&self, _: &str) -> Result<Option<Arc<[u8]>>, BaseError> {
        Ok(None)
    }
    fn store(&self, _: &str, _: Arc<[u8]>) -> Result<(), BaseError> {
        Ok(())
    }
}
struct Clocks(Instant);
impl Clock for Clocks {
    fn now(&self) -> Timestamp {
        Timestamp { seconds: 0, nanos: 0 }
    }
    fn monotonic(&self) -> Duration {
        self.0.elapsed()
    }
}
struct Unbounded;
impl CacheBudget for Unbounded {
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

const ROWS: usize = 50_000;
const COLUMNS: usize = 10;

fn session(cells_per_write: usize) -> HostSession {
    let formats: Vec<Arc<dyn Format>> = vec![
        Arc::new(ooxml_session_word::WordFormat::default()),
        Arc::new(ooxml_session_slides::SlidesFormat::default()),
        Arc::new(ooxml_session_sheets::SheetsFormat::default()),
    ];
    let mut settings = HostSettings::default();
    settings.limits.cells_per_write = cells_per_write;
    let host = Arc::new(Host::new(formats, settings, Arc::new(HostTools)));
    let context = Context {
        fonts: Arc::new(NoFonts),
        parts: Arc::new(NoStore),
        clock: Arc::new(Clocks(Instant::now())),
        budget: Arc::new(Unbounded),
        cancel: Arc::new(Never),
        limits: Limits::default(),
        locale: Locale::default(),
    };
    host.session(SessionConfig::default(), context)
}

/// One call as the binding makes it: the arguments read from their text, the reply and the
/// record written as text; the reply's envelope back, refused calls stopping the bench.
fn call(s: &HostSession, tool: &str, arguments: &str) -> Value {
    let given = serde_json::from_str(arguments).unwrap_or(Value::String(arguments.to_owned()));
    let (result, record) = s.call_recorded(tool, given, &CallAs::default()).unwrap();
    let text = serde_json::to_string(&Value::Object(result.to_json())).unwrap();
    let _ = serde_json::to_string(&record.shape).unwrap();
    let _ = serde_json::to_string(&Value::from(result.app.touched.clone())).unwrap();
    let _ = serde_json::to_string(&Value::from(result.app.changed_parts.clone())).unwrap();
    let reply: Value = serde_json::from_str(&text).unwrap();
    assert!(reply["ok"] == true, "{tool} refused: {text:.600}");
    reply
}

fn new_document(s: &HostSession, kind: &str) -> String {
    let reply = call(s, "new_document", &json!({"kind": kind}).to_string());
    reply["doc"].as_str().unwrap().to_owned()
}

/// Made-up rows: an order list (numbers, texts, dates, booleans), the same every run.
fn rows(count: usize) -> Vec<Value> {
    let mut seed: u64 = 42;
    let mut next = move |n: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    let regions = ["North", "South", "East", "West"];
    let states = ["open", "closed", "pending"];
    (0..count)
        .map(|i| {
            let day = next(700);
            json!([
                {"number": i + 1},
                {"text": format!("Customer {:04}", next(5000))},
                {"text": format!("user{}@example.com", next(100_000))},
                {"text": regions[usize::try_from(next(4)).unwrap()]},
                {"text": states[usize::try_from(next(3)).unwrap()]},
                {"number": f64::from(u32::try_from(next(1_000_000)).unwrap()) / 100.0},
                {"number": next(99) + 1},
                {"number": f64::from(u32::try_from(next(300)).unwrap()) / 1000.0},
                {"date": format!("2024-{:02}-{:02}", day % 12 + 1, day % 28 + 1)},
                {"bool": next(10) < 7}
            ])
        })
        .collect()
}

const HEADERS: [&str; COLUMNS] = [
    "id",
    "customer",
    "email",
    "region",
    "status",
    "amount",
    "quantity",
    "discount",
    "order_date",
    "active",
];

/// The rows as `xlsx_write_table` calls' texts, at most `per_call` rows each, the headers
/// in the first.
fn table_calls(doc: &str, rows: &[Value], per_call: usize) -> Vec<String> {
    let mut calls = Vec::new();
    let mut at = 1;
    // (the first call's headers count among its cells)
    let first = per_call.saturating_sub(1).min(rows.len());
    let chunks = std::iter::once(&rows[..first]).chain(rows[first..].chunks(per_call));
    for (k, chunk) in chunks.enumerate() {
        let mut arguments = json!({"doc": doc, "at": format!("Sheet1!A{at}"), "rows": chunk});
        if k == 0 {
            arguments["headers"] = json!(HEADERS);
            at += 1;
        }
        at += chunk.len();
        calls.push(arguments.to_string());
    }
    calls
}

fn small(s: &HostSession, kind: &str) -> usize {
    let doc = new_document(s, kind);
    let mut calls = 0;
    match kind {
        "xlsx" => {
            for k in 1..=100 {
                let cell = json!({"doc": doc, "cells": [{"address": format!("Sheet1!B{k}"), "number": k}]});
                call(s, "xlsx_set_cells", &cell.to_string());
                call(
                    s,
                    "xlsx_read",
                    &json!({"doc": doc, "target": format!("Sheet1!A1:C{k}")}).to_string(),
                );
                calls += 2;
            }
        }
        "docx" => {
            for k in 1..=100 {
                let insert = json!({"doc": doc, "at": "end", "markdown": format!("Paragraph {k} of a made-up note.")});
                call(s, "word_insert_markdown", &insert.to_string());
                call(s, "word_read", &json!({"doc": doc}).to_string());
                calls += 2;
            }
        }
        _ => {
            let added = call(
                s,
                "ppt_add_slide",
                &json!({"doc": doc, "layout": "Title Only"}).to_string(),
            );
            let slide = added["created"][0].as_str().unwrap_or("1").to_owned();
            for k in 1..=100 {
                let item = json!({"preset": "textbox", "box": {"x": 40, "y": 40 + k, "w": 200, "h": 30}, "text": format!("Box {k}")});
                let shape = json!({"doc": doc, "slide": slide, "items": [item]});
                call(s, "ppt_add_shape", &shape.to_string());
                call(
                    s,
                    "ppt_read_slides",
                    &json!({"doc": doc, "detail": "outline"}).to_string(),
                );
                calls += 2;
            }
        }
    }
    call(s, "close_document", &json!({"doc": doc}).to_string());
    calls + 1
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let case = args.first().map_or("table-chunks", String::as_str);
    let repeat: usize = args.get(1).and_then(|r| r.parse().ok()).unwrap_or(1);
    let s = session(if case == "table-one" {
        (ROWS + 1) * COLUMNS
    } else {
        5_000
    });
    let started = Instant::now();
    let mut calls = 0;
    match case {
        "setup" => {
            let doc = new_document(&s, "xlsx");
            let _ = table_calls(&doc, &rows(ROWS), 500);
        }
        "table-one" | "table-chunks" => {
            let doc = new_document(&s, "xlsx");
            let per_call = if case == "table-one" { ROWS + 1 } else { 500 };
            let texts = table_calls(&doc, &rows(ROWS), per_call);
            let begun = Instant::now();
            for text in &texts {
                call(&s, "xlsx_write_table", text);
                calls += 1;
            }
            eprintln!("writes: {:.3} s", begun.elapsed().as_secs_f64());
        }
        "read-large" => {
            let doc = new_document(&s, "xlsx");
            for text in &table_calls(&doc, &rows(10_000), 500) {
                call(&s, "xlsx_write_table", text);
            }
            let begun = Instant::now();
            for _ in 0..repeat {
                let mut cursor = Value::Null;
                loop {
                    let mut arguments =
                        json!({"doc": doc, "target": "Sheet1!A1:J10001", "limit": 500, "max_chars": 24_000});
                    if !cursor.is_null() {
                        arguments["cursor"] = cursor.clone();
                    }
                    let reply = call(&s, "xlsx_read", &arguments.to_string());
                    calls += 1;
                    cursor = reply["next_cursor"].clone();
                    if cursor.is_null() {
                        break;
                    }
                }
            }
            eprintln!("reads: {:.3} s", begun.elapsed().as_secs_f64());
        }
        "small-xlsx" | "small-docx" | "small-pptx" => {
            for _ in 0..repeat {
                calls += small(&s, &case["small-".len()..]);
            }
        }
        other => panic!("no case {other}"),
    }
    println!(
        "{}",
        json!({"case": case, "calls": calls, "wall_s": started.elapsed().as_secs_f64()})
    );
}
