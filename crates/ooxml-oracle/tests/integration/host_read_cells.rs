//! `HostSession::read_cells` (round 63, R3.7), the application's whole read of a workbook's
//! cells over `xlsx_read`'s pages, on made-up workbooks: a sheet of long texts whose rows
//! pages split and whose texts come in parts reads back whole, each cell once, equal to the
//! workbook's cells; `max_rows` stops with a cursor; a refusal is the tool's.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_base::context::{FaceData, FaceRequest, Timestamp};
use ooxml_base::{BaseError, CacheBudget, Cancel, Clock, Context, FontSource, Limits, Locale, PartStore};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_host::{CallAs, HostBuilder, HostSession, HostSettings};
use ooxml_session::{DocKind, SessionConfig};
use ooxml_session_sheets::SheetsFormat;
use ooxml_sheets::{NewBook, NewCell, NewValue};
use serde_json::{json, Map, Value};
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

fn session() -> HostSession {
    let host = Arc::new(
        HostBuilder::new(HostSettings::default())
            .workbook(SheetsFormat::new(repo_office_tables()))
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

/// The made-up text of row `r`, column `c`: `length` characters, each cell's own.
fn text_of(r: u32, c: u32, length: usize) -> String {
    let stem = format!("r{r}c{c}-");
    stem.chars().cycle().take(length).collect()
}

/// A log sheet: `rows` rows of 6 cells, every text `length` characters long.
fn log(rows: u32, length: usize) -> Vec<u8> {
    let cells = (1..=rows)
        .map(|r| {
            let row = (1..=6)
                .map(|c| NewCell {
                    column: c,
                    value: NewValue::Text(text_of(r, c, length)),
                    style: 0,
                })
                .collect();
            (r, row)
        })
        .collect();
    NewBook {
        sheet: "Log".into(),
        rows: cells,
        dimension: format!("A1:F{rows}"),
        formats: Vec::new(),
    }
    .write()
    .unwrap()
}

fn texts(answer: &Value) -> Vec<Vec<String>> {
    answer["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            row.as_array()
                .unwrap()
                .iter()
                .map(|cell| {
                    assert!(cell.get("from").is_none() && cell.get("length").is_none(), "{cell}");
                    cell["v"].as_str().unwrap().to_owned()
                })
                .collect()
        })
        .collect()
}

#[test]
fn a_sheet_of_long_texts_reads_back_whole_over_its_pages() {
    let s = session();
    // a row of 6 texts of 9,000 characters is wider than a page, and each text alone longer
    // than half a page: rows split between cells, texts in parts
    let d = s.open(Arc::from(log(3, 9_000)), DocKind::Xlsx, "log.xlsx").unwrap();
    let answer = s
        .read_cells(&d.to_string(), "Log!A1:F3", &Map::new(), None, &CallAs::default())
        .unwrap();
    assert!(answer["pages"].as_u64().unwrap() > 3, "{}", answer["pages"]);
    let wanted: Vec<Vec<String>> = (1..=3)
        .map(|r| (1..=6).map(|c| text_of(r, c, 9_000)).collect())
        .collect();
    assert_eq!(texts(&answer), wanted);
    assert_eq!(answer["data"]["target"], json!("Log!A1:F3"));
    assert!(answer.get("next_cursor").is_none());
}

#[test]
fn max_rows_stops_with_a_cursor_and_a_refusal_is_the_tools() {
    let s = session();
    let d = s.open(Arc::from(log(30, 10)), DocKind::Xlsx, "log.xlsx").unwrap();
    let mut options = Map::new();
    options.insert("limit".into(), json!(10));
    let answer = s
        .read_cells(&d.to_string(), "Log!A1:F30", &options, Some(15), &CallAs::default())
        .unwrap();
    assert_eq!(answer["data"]["rows"].as_array().unwrap().len(), 20);
    assert_eq!(answer["pages"], json!(2));
    assert!(answer["next_cursor"].is_string(), "{answer}");
    let refused = s
        .read_cells(&d.to_string(), "Nowhere!A1:B2", &Map::new(), None, &CallAs::default())
        .unwrap_err();
    assert_eq!(refused.code().as_str(), "not_found", "{}", refused.message());
}

/// `R69_BOOK=<a.xlsx> R69_BENCH=cells|page:<row>:<count> cargo test --release -p ooxml-oracle
/// --test integration -- --ignored --nocapture host_read_cells::deep_pages_bench` (round 69):
/// a made-up book whose first sheet has 100,000 rows of 10 short texts (round69/repro's
/// `book-100000.xlsx`) read whole through `read_cells` (1 M cells), or `count` pages of 500
/// rows at `row` after one there to warm the store. Time the process (`/usr/bin/time -l`):
/// the pages' CPU time is the run's less the same run with a count of 0.
#[test]
#[ignore = "a timing: R69_BOOK=<xlsx> R69_BENCH=cells|page:<row>:<count> cargo test --release -- --ignored"]
fn deep_pages_bench() {
    let rows = 100_000u32;
    let what = std::env::var("R69_BENCH").unwrap_or_else(|_| "cells".into());
    let bytes = std::fs::read(std::env::var("R69_BOOK").expect("R69_BOOK: the book to read")).unwrap();
    let s = session();
    let d = s.open(Arc::from(bytes), DocKind::Xlsx, "big.xlsx").unwrap().to_string();
    let sheet = "'Access review'";
    let started = std::time::Instant::now();
    if what == "cells" {
        let answer = s
            .read_cells(
                &d,
                &format!("{sheet}!A1:J{rows}"),
                &Map::new(),
                None,
                &CallAs::default(),
            )
            .unwrap();
        assert_eq!(answer["data"]["rows"].as_array().unwrap().len(), rows as usize);
        println!(
            "cells {} pages {:.3} s",
            answer["pages"],
            started.elapsed().as_secs_f64()
        );
        return;
    }
    let mut parts = what.split(':').skip(1).map(|n| n.parse::<u32>().unwrap());
    let (top, count) = (parts.next().unwrap(), parts.next().unwrap());
    let mut options = Map::new();
    options.insert("limit".into(), json!(500));
    let page = || {
        let answer = s
            .read_cells(
                &d,
                &format!("{sheet}!A{top}:J{rows}"),
                &options,
                Some(1),
                &CallAs::default(),
            )
            .unwrap();
        assert_eq!(answer["pages"], json!(1));
    };
    page();
    let warm = started.elapsed();
    for _ in 0..count {
        page();
    }
    println!(
        "page {top} count {count} warm {:.3} s pages {:.3} s",
        warm.as_secs_f64(),
        (started.elapsed() - warm).as_secs_f64()
    );
}
