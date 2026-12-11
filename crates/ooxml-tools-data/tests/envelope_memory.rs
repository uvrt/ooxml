//! A JSON export whose records are wrapped in one object (`{"value": [...]}`, as many APIs
//! write them) is read an item at a time, as an array of the same records is: its build
//! costs no more memory than the array's, and opening it again once its store is there
//! reads none of it into memory. Each open is a fresh process, whose peak resident memory is
//! compared: on Linux from `/proc/self/status`, on macOS from `/usr/bin/time -l`; elsewhere
//! the test says it measured nothing.
//!
//! Every name and figure here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_data::ChunkCache;
use ooxml_tools::Limits;
use ooxml_tools_data::{DataSession, DataSettings, RegisterOptions};
use serde_json::json;
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

/// The environment variable naming the export and the cache the child opens.
const CHILD: &str = "OOXML_TOOLS_DATA_ENVELOPE_MEMORY";

/// The made-up records: about 12 MB of JSON.
const RECORDS: usize = 100_000;

/// The peak an envelope may add over the array, or a reopen over a tiny export, MB: far
/// below the several times the export's bytes a whole read would hold.
const MOST_MB: f64 = 12.0;

/// Made-up orders, as `[...]` or wrapped as `{"count": n, "value": [...]}`.
fn export(records: usize, wrapped: bool) -> String {
    let mut text = String::with_capacity(records * 130);
    if wrapped {
        write!(text, "{{\"count\": {records}, \"value\": ").unwrap();
    }
    text.push('[');
    for i in 0..records {
        if i > 0 {
            text.push(',');
        }
        write!(
            text,
            "{{\"id\": {i}, \"customer\": \"customer {}\", \"amount\": {}.5, \"lines\": [{{\"sku\": \"sku-{}\", \"qty\": {}}}]}}",
            i % 977,
            i % 5000,
            i % 31,
            i % 7 + 1
        )
        .unwrap();
    }
    text.push(']');
    if wrapped {
        text.push_str(", \"next\": null}");
    }
    text
}

/// The peak resident memory, MB, of a child opening `export` with the cache `cache`; `None`
/// where this platform does not tell.
fn peak_of(export: &Path, cache: &Path) -> Option<f64> {
    let exe = std::env::current_exe().unwrap();
    let args = [
        "--exact",
        "envelope_memory_child",
        "--ignored",
        "--nocapture",
        "--test-threads=1",
    ];
    let target = format!("{}\n{}", export.display(), cache.display());
    if cfg!(target_os = "linux") {
        let out = Command::new(exe).args(args).env(CHILD, &target).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let text = String::from_utf8(out.stdout).unwrap();
        let kb: f64 = text
            .lines()
            .find_map(|l| l.strip_prefix("peak_kb "))
            .and_then(|v| v.trim().parse().ok())?;
        Some(kb / 1024.0)
    } else if cfg!(target_os = "macos") {
        let out = Command::new("/usr/bin/time")
            .arg("-l")
            .arg(exe)
            .args(args)
            .env(CHILD, &target)
            .output()
            .ok()?;
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let text = String::from_utf8_lossy(&out.stderr);
        let bytes: f64 = text
            .lines()
            .find(|l| l.contains("maximum resident set size"))
            .and_then(|l| l.split_whitespace().next())
            .and_then(|v| v.parse().ok())?;
        Some(bytes / (1024.0 * 1024.0))
    } else {
        None
    }
}

#[test]
fn an_envelope_streams_as_an_array_does_and_a_reopen_reads_nothing_into_memory() {
    let dir = std::env::temp_dir().join(format!("ooxml-tools-data-envelope-memory-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, text: String| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    let tiny = write("tiny.json", export(10, true));
    let wrapped = write("wrapped.json", export(RECORDS, true));
    let array = write("array.json", export(RECORDS, false));
    let peaks = (
        peak_of(&tiny, &dir.join("cache-tiny")),
        peak_of(&array, &dir.join("cache-array")),
        peak_of(&wrapped, &dir.join("cache-wrapped")),
        // The store is there now: the export is hashed, and nothing of it parsed.
        peak_of(&wrapped, &dir.join("cache-wrapped")),
    );
    let _ = std::fs::remove_dir_all(&dir);
    let (Some(tiny), Some(array), Some(wrapped), Some(reopened)) = peaks else {
        println!("peak memory: not measured on this platform");
        return;
    };
    println!(
        "peak memory: {tiny:.1} MB tiny, {array:.1} MB array, {wrapped:.1} MB envelope, {reopened:.1} MB envelope \
         reopened"
    );
    assert!(
        wrapped - array < MOST_MB,
        "the envelope took {:.1} MB more than the array",
        wrapped - array
    );
    assert!(
        reopened - tiny < MOST_MB,
        "reopening the envelope took {:.1} MB more than a tiny export",
        reopened - tiny
    );
}

/// The child: opens the export `CHILD` names and queries its records, then prints its peak
/// resident memory (Linux). Does nothing unless `CHILD` is set.
#[test]
#[ignore = "run by an_envelope_streams_as_an_array_does_and_a_reopen_reads_nothing_into_memory as its own process"]
fn envelope_memory_child() {
    let Ok(target) = std::env::var(CHILD) else {
        return;
    };
    let (export, cache) = target.split_once('\n').unwrap();
    let s = DataSession::new(DataSettings::new(cache), Arc::new(ChunkCache::new(1 << 22))).unwrap();
    s.register("orders.json", export, RegisterOptions::default()).unwrap();
    let opened = s.run("data_open", json!({"export": "orders.json"}), &Limits::DEFAULT, None);
    assert!(!opened.is_error(), "{:?}", opened.to_json());
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        if let Some(line) = status.lines().find(|l| l.starts_with("VmHWM:")) {
            println!("peak_kb {}", line.split_whitespace().nth(1).unwrap_or("0"));
        }
    }
}
