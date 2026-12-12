//! `data_close` gives memory back: a fresh process opens a made-up export, reads every
//! chunk of every column of it (filling the chunk cache), closes it, and reports its
//! resident memory at each step; the close must return most of what the reads took. Resident memory comes
//! from `/proc/self/status` on Linux and from `ps` on macOS; elsewhere the test says it
//! measured nothing.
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

/// The environment variable naming the directory the child works in.
const CHILD: &str = "OOXML_TOOLS_DATA_CLOSE_MEMORY";

/// The share of the memory the reads took that the close must give back.
const RETURNED: f64 = 0.7;

/// The resident memory of this process, MB, where the platform tells.
fn resident_mb() -> Option<f64> {
    if cfg!(target_os = "linux") {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let line = status.lines().find(|l| l.starts_with("VmRSS:"))?;
        let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb / 1024.0)
    } else if cfg!(target_os = "macos") {
        let out = Command::new("/bin/ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .ok()?;
        let kb: f64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
        Some(kb / 1024.0)
    } else {
        None
    }
}

/// A made-up export of 600,000 rows: ids, texts, amounts, dates.
fn export(path: &Path) {
    let mut text = String::from("id,name,amount,day\n");
    for i in 0..600_000u32 {
        writeln!(
            text,
            "{i},name {} of group {},{}.{:02},2026-{:02}-{:02}",
            i % 9_973,
            i % 31,
            i % 50_000,
            i % 100,
            1 + i % 12,
            1 + i % 28
        )
        .unwrap();
    }
    std::fs::write(path, text).unwrap();
}

#[test]
fn closing_an_export_gives_its_memory_back() {
    let dir = std::env::temp_dir().join(format!("ooxml-tools-data-close-memory-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    export(&dir.join("made-up.csv"));
    let exe = std::env::current_exe().unwrap();
    let out = Command::new(exe)
        .args([
            "--exact",
            "close_memory_child",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD, &dir)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8(out.stdout).unwrap();
    let value = |name: &str| -> Option<f64> {
        text.lines()
            .find_map(|l| l.strip_prefix(name))
            .and_then(|v| v.trim().parse().ok())
    };
    let (Some(opened), Some(read), Some(closed)) = (value("opened_mb "), value("read_mb "), value("closed_mb ")) else {
        println!("this platform does not tell resident memory: nothing measured");
        return;
    };
    let took = read - opened;
    let back = read - closed;
    println!("opened {opened:.1} MB, read {read:.1} MB, closed {closed:.1} MB");
    assert!(
        took > 8.0,
        "the reads took only {took:.1} MB: the test measures nothing"
    );
    assert!(
        back >= RETURNED * took,
        "the close gave back {back:.1} MB of the {took:.1} MB the reads took"
    );
}

/// The child: build the store, then open it, read every chunk of every column, close it, reporting the
/// resident memory after each step.
#[test]
#[ignore = "run by closing_an_export_gives_its_memory_back in a process of its own"]
fn close_memory_child() {
    let Ok(dir) = std::env::var(CHILD) else { return };
    let dir = Path::new(&dir);
    let settings = DataSettings::new(dir.join("cache"));
    let s = DataSession::new(settings, Arc::new(ChunkCache::new(1 << 30))).unwrap();
    s.register("made-up.csv", dir.join("made-up.csv"), RegisterOptions::default())
        .unwrap();
    let limits = Limits::DEFAULT;
    // Built first, then closed: what is measured is an open of the store, as a reopen is.
    let built = s.run("data_open", json!({"export": "made-up.csv"}), &limits, None);
    assert!(!built.is_error());
    s.run("data_close", json!({"export": "made-up.csv"}), &limits, None);

    let opened = s.run("data_open", json!({"export": "made-up.csv"}), &limits, None);
    assert!(!opened.is_error());
    let Some(opened_mb) = resident_mb() else { return };
    // One filter per column that chunk statistics cannot answer, so each query decodes
    // every chunk of its column into the cache (chunks hold 65,536 rows: ten here). A
    // profile no longer does: it takes bounds from the statistics and counts in place.
    // - name: `contains` text no row holds; statistics rule a text test out only when the
    //   chunk is all blank.
    // - amount, day: `eq` a value inside every chunk's minimum and maximum that no row
    //   holds (three decimals; a 30th, where days run 1 to 28).
    // - id: `in` every multiple of 10,000; ids run on, so each chunk's range holds one
    //   and only its values tell which row.
    let ids: Vec<String> = (0..60u32).map(|k| (k * 10_000).to_string()).collect();
    for (filter, total) in [
        (json!({"column": "name", "op": "contains", "value": "no such name"}), 0),
        (json!({"column": "amount", "op": "eq", "value": 45_000.005}), 0),
        (json!({"column": "day", "op": "eq", "value": "2026-06-30"}), 0),
        (json!({"column": "id", "op": "in", "values": ids}), 60),
    ] {
        let read = s.run(
            "data_query",
            json!({"export": "made-up.csv", "where": [filter], "limit": 1}),
            &limits,
            None,
        );
        let reply = read.to_json();
        assert!(!read.is_error(), "{reply:?}");
        assert_eq!(reply["total"], total, "{reply:?}");
    }
    let read_mb = resident_mb().unwrap();
    let closed = s.run("data_close", json!({"export": "made-up.csv"}), &limits, None);
    assert!(!closed.is_error());
    let closed_mb = resident_mb().unwrap();
    println!("\nopened_mb {opened_mb}\nread_mb {read_mb}\nclosed_mb {closed_mb}");
}
