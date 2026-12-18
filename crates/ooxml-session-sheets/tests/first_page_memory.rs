//! The first `xlsx_read` page of a big sheet (round 69, r69-pr2): the sheet's part is
//! scanned as it is inflated, so the page never holds the sheet's text whole. A made-up
//! workbook of 100,000 rows of 10 cells (1 M cells, about 34 MB of sheet XML) and one of
//! 1,000 rows are each opened, and their first page read, by a process of its own, and the
//! peak resident memory of the two is compared: on Linux from `/proc/self/status`, on macOS
//! from `/usr/bin/time -l`; elsewhere the test says it measured nothing. The page's time is
//! printed, with no limit.
//!
//! Run: `cargo test --release -p ooxml-session-sheets --test first_page_memory -- --ignored
//! --nocapture` (`ROWS=500000` for 5 M cells; the limit is checked at the default size
//! only). The books are written under the Cargo target's tmp and deleted after.
//!
//! Every name and figure here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "integration/common.rs"]
#[allow(dead_code)]
mod common;

use common::{call, session};
use ooxml_session::DocKind;
use ooxml_sheets::{NewBook, NewCell, NewValue};
use serde_json::json;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

/// The environment variable naming the book the child opens and its rows.
const CHILD: &str = "OOXML_SESSION_SHEETS_FIRST_PAGE";

/// The big book's rows by default: 1 M cells.
const ROWS: u32 = 100_000;

/// The most the big book's first page may add to the small one's peak, MB. A page that held
/// the sheet's XML whole added 69 MB on macOS; streamed, 36 MB is left: the sheet's cells
/// decoded and typed (r69-pr2, 2026-12-18; round 69 PR4 bounds that by the page).
const MOST_MB: f64 = 50.0;

/// The made-up sheet's name.
const SHEET: &str = "Access review";

/// A made-up access review of `rows` rows of 10 cells: texts, numbers and dates.
fn book(rows: u32) -> Vec<u8> {
    let roles = ["reader", "writer", "admin", "auditor"];
    let states = ["kept", "revoked", "pending"];
    let text = |column: u32, value: String| NewCell {
        column,
        value: NewValue::Text(value),
        style: 0,
    };
    let number = |column: u32, value: f64| NewCell {
        column,
        value: NewValue::Number(value),
        style: 0,
    };
    let cells = (1..=rows)
        .map(|r| {
            let row = vec![
                text(1, format!("user{:05}", r % 9973)),
                text(2, format!("acct-{r:07}")),
                text(3, roles[r as usize % 4].to_owned()),
                text(4, format!("sys{}", r % 37)),
                number(5, f64::from(46_000 + r % 365)),
                number(6, f64::from(46_003 + r % 365)),
                text(7, format!("rev{}", r % 211)),
                text(8, states[r as usize % 3].to_owned()),
                number(9, f64::from(r * 7 % 100_000)),
                text(10, if r % 5 == 0 { "follow up" } else { "ok" }.to_owned()),
            ];
            (r, row)
        })
        .collect();
    NewBook {
        sheet: SHEET.into(),
        rows: cells,
        dimension: format!("A1:J{rows}"),
        formats: Vec::new(),
    }
    .write()
    .unwrap()
}

/// The child's peak resident memory, MB, and its page's time, s, for the book at `path`
/// of `rows` rows; `None` where this platform does not tell.
fn peak_of(path: &Path, rows: u32) -> Option<(f64, f64)> {
    let exe = std::env::current_exe().unwrap();
    let args = [
        "--exact",
        "first_page_child",
        "--ignored",
        "--nocapture",
        "--test-threads=1",
    ];
    let target = format!("{}\n{rows}", path.display());
    let field = |text: &str, key: &str| -> Option<f64> {
        // the test harness may print its name on the line before
        text.lines()
            .find_map(|l| l.split_once(key))
            .and_then(|(_, v)| v.split_whitespace().next()?.parse().ok())
    };
    if cfg!(target_os = "linux") {
        let out = Command::new(exe).args(args).env(CHILD, &target).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let text = String::from_utf8(out.stdout).unwrap();
        Some((field(&text, "peak_kb ")? / 1024.0, field(&text, "page_s ")?))
    } else if cfg!(target_os = "macos") {
        let out = Command::new("/usr/bin/time")
            .arg("-l")
            .arg(exe)
            .args(args)
            .env(CHILD, &target)
            .output()
            .ok()?;
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let (stdout, stderr) = (
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        let bytes: f64 = stderr
            .lines()
            .find(|l| l.contains("maximum resident set size"))
            .and_then(|l| l.split_whitespace().next())
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| panic!("no peak from /usr/bin/time: {stderr}"));
        let page = field(&stdout, "page_s ").unwrap_or_else(|| panic!("no page time: {stdout}"));
        Some((bytes / (1024.0 * 1024.0), page))
    } else {
        None
    }
}

#[test]
#[ignore = "a benchmark: cargo test --release --test first_page_memory -- --ignored --nocapture"]
fn the_first_page_of_a_big_sheet_does_not_hold_its_text() {
    let rows: u32 = std::env::var("ROWS").ok().and_then(|v| v.parse().ok()).unwrap_or(ROWS);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("first-page-memory-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (small, big) = (dir.join("small.xlsx"), dir.join("big.xlsx"));
    std::fs::write(&small, book(1_000)).unwrap();
    let bytes = book(rows);
    let package = ooxml_opc::Package::open(Arc::from(bytes.as_slice()), &ooxml_opc::Limits::default()).unwrap();
    let xml_mb = package.size("xl/worksheets/sheet1.xml").unwrap() as f64 / (1024.0 * 1024.0);
    drop(package);
    std::fs::write(&big, bytes).unwrap();
    let peaks = (peak_of(&small, 1_000), peak_of(&big, rows));
    let _ = std::fs::remove_dir_all(&dir);
    let (Some((small, _)), Some((big, page))) = peaks else {
        println!("peak memory: not measured on this platform");
        return;
    };
    let added = big - small;
    println!(
        "BENCH first_page: {} cells ({xml_mb:.1} MB of sheet XML), peak {big:.1} MB ({small:.1} MB for 10,000 cells: \
         {added:.1} MB more), page {page:.2} s",
        u64::from(rows) * 10
    );
    if rows == ROWS {
        assert!(
            added <= MOST_MB,
            "the first page took {added:.1} MB more, past {MOST_MB} MB"
        );
    }
}

/// The child: opens the book `CHILD` names and reads its first page, then prints the page's
/// time and (Linux) its peak resident memory. Does nothing unless `CHILD` is set.
#[test]
#[ignore = "run by the_first_page_of_a_big_sheet_does_not_hold_its_text as its own process"]
fn first_page_child() {
    let Ok(target) = std::env::var(CHILD) else {
        return;
    };
    let (path, rows) = target.split_once('\n').unwrap();
    let s = session();
    let id = s
        .open(Arc::from(std::fs::read(path).unwrap()), DocKind::Xlsx, "book.xlsx")
        .unwrap();
    let start = Instant::now();
    let page = call(
        &s,
        "xlsx_read",
        json!({"doc": id.to_string(), "cells_only": true, "formulas": true, "limit": 500,
               "target": format!("'{SHEET}'!A1:J{rows}")}),
    );
    let page_s = start.elapsed().as_secs_f64();
    assert_eq!(page["ok"], json!(true), "{page}");
    println!("page_s {page_s}");
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        if let Some(line) = status.lines().find(|l| l.starts_with("VmHWM:")) {
            println!("peak_kb {}", line.split_whitespace().nth(1).unwrap_or("0"));
        }
    }
}
