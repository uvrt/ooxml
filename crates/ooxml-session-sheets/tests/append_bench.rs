//! Repeated appends to one Excel table (round 61, r61-append): a made-up table of 8 columns
//! written with `xlsx_write_table`, then grown to 100,000 rows by `t:Orders` appends of 5,000
//! cells each (the per-call cap), every append its own undo step. It measures the time and
//! CPU of an append near 10k rows and near 100k rows (flat: an append's cost must not grow
//! with the table), the resident memory each row adds, and the peak; then undoes the last
//! append and saves. rust.yml's `sheets-bench` job runs it on Linux, released; there the
//! limits fail a regression. The time limits are on CPU time, which a busy shared runner
//! changes far less than the wall time (the wall times are printed, with no limit).
//!
//! Run: `cargo test --release -p ooxml-session-sheets --test append_bench -- --ignored --nocapture`
//! (`ROWS=40000` for a shorter run; the limits are checked only at the full size, on Linux).
// Tests may unwrap, panic and index (docs/architecture/README.md, section 2.5).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

#[path = "integration/common.rs"]
#[allow(dead_code)]
mod common;

use common::{call, session};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_session::{DocId, DocKind, Format, NewDocument, Session};
use ooxml_session_sheets::SheetsFormat;
use ooxml_tools::TryCall;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Instant;

const COLUMNS: usize = 8;
/// Rows a call holds: 5,000 cells.
const ROWS_PER_CALL: usize = 5_000 / COLUMNS;
/// The table's rows at the end.
const ROWS: usize = 100_000;
/// Appends each measurement window averages over.
const WINDOW: usize = 10;

/// Limits on a Linux CI runner (ubuntu-latest). CPU time: 2.5x the slower of two CI runs
/// (r61-close, 2026-12-11: runs 48804695752 and 48805659499, 5.17 s and 5.48 s of CPU in
/// all, 30 and 33 ms an append near 100k rows, CPU time within 1% of the wall time; main's
/// runs that day took 4.1 s: runners differ by about 1.35x). Memory: 1.5x of run
/// 48668100402 (3.27 KB a row, a 406 MB peak).
const TOTAL_CPU_S: f64 = 13.7;
const APPEND_CPU_MS_AT_100K: f64 = 83.0;
const PEAK_MB: f64 = 610.0;
const KB_PER_ROW: f64 = 4.9;

/// Made-up row `n`: an id, a name, a region, a quantity, a price, a date, a flag and a note.
fn row(n: usize) -> Value {
    let regions = ["North", "South", "East", "West"];
    json!([
        {"number": n},
        {"text": format!("Item {n}")},
        {"text": regions[n % 4]},
        {"number": n % 97},
        {"number": (n % 1000) as f64 / 4.0},
        {"date": format!("2026-{:02}-{:02}", n % 12 + 1, n % 28 + 1)},
        {"bool": n.is_multiple_of(2)},
        {"text": format!("Note {}", n % 50)},
    ])
}

fn rows(first: usize, count: usize) -> Value {
    Value::Array((first..first + count).map(row).collect())
}

/// The process's CPU time so far, in seconds: /proc's ticks on Linux, `ps` elsewhere.
fn cpu_s() -> f64 {
    if let Ok(stat) = std::fs::read_to_string("/proc/self/stat") {
        // the fields after the command's closing parenthesis: utime and stime are 14 and 15
        let rest = stat.rsplit_once(')').map_or("", |(_, r)| r);
        let fields: Vec<&str> = rest.split_whitespace().collect();
        let ticks = |i: usize| fields.get(i).and_then(|f| f.parse::<f64>().ok()).unwrap_or(0.0);
        return (ticks(11) + ticks(12)) / 100.0;
    }
    let out = std::process::Command::new("ps")
        .args(["-o", "time=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    text.split(':')
        .fold(0.0, |acc, part| acc * 60.0 + part.parse::<f64>().unwrap_or(0.0))
}

/// A field of /proc/self/status in MB (`VmRSS`, `VmHWM`), on Linux.
fn status_mb(field: &str) -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with(field))?;
    let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024.0)
}

/// The resident memory now, in MB: /proc on Linux, `ps` elsewhere.
fn resident_mb() -> f64 {
    if let Some(mb) = status_mb("VmRSS:") {
        return mb;
    }
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .unwrap_or(0.0)
        / 1024.0
}

fn bench(name: &str, value: f64, unit: &str, limit: Option<f64>) {
    match limit {
        Some(limit) => println!("BENCH {name} = {value:.2} {unit} (limit {limit} {unit})"),
        None => println!("BENCH {name} = {value:.2} {unit}"),
    }
}

/// One window of appends: the table's rows at its end, wall and CPU ms per append.
struct Window {
    rows: usize,
    wall_ms: f64,
    cpu_ms: f64,
}

/// A new workbook in `s` with the table `Orders`: its headers and the first call's rows.
fn opened_table(s: &Session) -> DocId {
    let retry = TryCall {
        tool: "new_document".into(),
        arguments: serde_json::Map::new(),
        fill: Vec::new(),
    };
    let new = NewDocument {
        size: None,
        title: None,
        author: None,
        template: None,
        created: "2026-01-05T09:00:00Z",
        locale: None,
        retry: &retry,
    };
    let bytes = SheetsFormat::new(repo_office_tables())
        .new_document(&new, &s.open_env())
        .unwrap();
    let id = s.open(Arc::from(bytes), DocKind::Xlsx, "orders.xlsx").unwrap();
    let headers = ["Id", "Name", "Region", "Qty", "Price", "Date", "Paid", "Note"];
    let first = call(
        s,
        "xlsx_write_table",
        json!({"doc": id.to_string(), "at": "Sheet1!A1", "table": true, "name": "Orders", "headers": headers,
               "rows": rows(0, ROWS_PER_CALL - 1)}),
    );
    assert_eq!(first["ok"], json!(true), "{first}");
    id
}

/// The measurements printed, and held to their limits where `checked` (the full size, on Linux).
fn report(checked: bool, (total, total_cpu): (f64, f64), kb_per_row: f64, (early, late): (&Window, &Window)) {
    let limit = |value: f64| checked.then_some(value);
    bench("append_total_s", total, "s", None);
    bench("append_total_cpu_s", total_cpu, "s", limit(TOTAL_CPU_S));
    bench(&format!("append_ms_near_{}", early.rows), early.wall_ms, "ms", None);
    bench(&format!("append_cpu_ms_near_{}", early.rows), early.cpu_ms, "ms", None);
    bench(&format!("append_ms_near_{}", late.rows), late.wall_ms, "ms", None);
    bench(
        &format!("append_cpu_ms_near_{}", late.rows),
        late.cpu_ms,
        "ms",
        limit(APPEND_CPU_MS_AT_100K),
    );
    bench("append_rss_kb_per_row", kb_per_row, "KB", limit(KB_PER_ROW));
    let peak = status_mb("VmHWM:");
    match peak {
        Some(peak) => bench("append_peak_rss_mb", peak, "MB", limit(PEAK_MB)),
        None => println!("BENCH append_peak_rss_mb: not measured (no /proc)"),
    }
    if let (true, Some(peak)) = (checked, peak) {
        assert!(total_cpu <= TOTAL_CPU_S, "{total_cpu:.1} s of CPU past {TOTAL_CPU_S} s");
        assert!(
            late.cpu_ms <= APPEND_CPU_MS_AT_100K,
            "{:.1} ms of CPU an append past {APPEND_CPU_MS_AT_100K} ms",
            late.cpu_ms
        );
        assert!(kb_per_row <= KB_PER_ROW, "{kb_per_row:.2} KB/row past {KB_PER_ROW}");
        assert!(peak <= PEAK_MB, "{peak:.0} MB past {PEAK_MB} MB");
    }
}

#[test]
#[ignore = "a benchmark: cargo test --release --test append_bench -- --ignored --nocapture"]
fn a_hundred_thousand_rows_appended_in_five_thousand_cell_calls() {
    let target: usize = std::env::var("ROWS").ok().and_then(|v| v.parse().ok()).unwrap_or(ROWS);
    let s = session();
    let (start, start_cpu) = (Instant::now(), cpu_s());
    let id = opened_table(&s);
    let d = id.to_string();
    let mut written = ROWS_PER_CALL - 1;
    let resident_start = resident_mb();
    let mut windows: Vec<Window> = Vec::new();
    let (mut wall, mut cpu) = (Instant::now(), cpu_s());
    let mut appends = 0;
    while written < target {
        let count = ROWS_PER_CALL.min(target - written);
        let done = call(
            &s,
            "xlsx_write_table",
            json!({"doc": d, "at": "t:Orders", "rows": rows(written, count)}),
        );
        assert_eq!(done["ok"], json!(true), "{done}");
        written += count;
        appends += 1;
        if appends % WINDOW == 0 || written >= target {
            let n = (appends - 1) % WINDOW + 1;
            let now = cpu_s();
            let window = Window {
                rows: written,
                wall_ms: wall.elapsed().as_secs_f64() * 1e3 / n as f64,
                cpu_ms: (now - cpu) * 1e3 / n as f64,
            };
            println!(
                "rows {:>7}  append {:>7.1} ms  cpu {:>7.1} ms  rss {:>7.1} MB",
                window.rows,
                window.wall_ms,
                window.cpu_ms,
                resident_mb()
            );
            windows.push(window);
            (wall, cpu) = (Instant::now(), now);
        }
    }
    let total = (start.elapsed().as_secs_f64(), cpu_s() - start_cpu);
    let rows_added = (written - (ROWS_PER_CALL - 1)) as f64;
    let kb_per_row = (resident_mb() - resident_start) * 1024.0 / rows_added;
    let near = |rows: usize| windows.iter().min_by_key(|w| w.rows.abs_diff(rows)).unwrap();
    // the last append undone, and the workbook saved
    let undone = call(&s, "undo", json!({"doc": d}));
    assert_eq!(undone["ok"], json!(true), "{undone}");
    assert!(!s.save(&id).unwrap().is_empty());
    let checked = target == ROWS && status_mb("VmHWM:").is_some();
    report(checked, total, kb_per_row, (near(10_000), near(target)));
}
