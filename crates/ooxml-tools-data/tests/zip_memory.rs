//! A registered zip is read where it lies: opening one with 50 MB more in it costs no more
//! memory. Each zip is opened (and its export queried) by a fresh process, whose peak
//! resident memory is compared: on Linux from `/proc/self/status`, on macOS from
//! `/usr/bin/time -l`; elsewhere the test says it measured nothing.
//!
//! Every name and byte here is made up.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_data::ChunkCache;
use ooxml_tools::Limits;
use ooxml_tools_data::{DataSession, DataSettings, RegisterOptions};
use ooxml_zip::{Method, NewEntry, Writer};
use serde_json::json;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

/// The environment variable naming the zip and the cache the child opens.
const CHILD: &str = "OOXML_TOOLS_DATA_ZIP_MEMORY";

/// What the larger zip holds beyond the smaller one, bytes.
const FILLER: usize = 50 << 20;

/// The peak the larger zip may add, MB: far below the 50 MB a whole read would.
const MOST_MB: f64 = 10.0;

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

/// A made-up export of 2,000 rows.
fn export() -> String {
    let mut text = String::from("id,city,amount\n");
    for i in 0..2_000 {
        writeln!(text, "{i},city {},{}.25", i % 17, i * 3).unwrap();
    }
    text
}

/// A zip of the export and `filler` bytes of a made-up attachment (stored: a whole read
/// would hold every byte of it).
fn archive(dir: &Path, name: &str, filler: usize) -> PathBuf {
    let csv = export();
    let blob = vec![0x5au8; filler];
    let bytes = zip(&[
        ("exports/orders.csv", csv.as_bytes(), Method::Deflated),
        ("media/attachment.bin", &blob, Method::Stored),
    ]);
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// The peak resident memory, MB, of the child opening the zip at `zip`; `None` where this
/// platform does not tell.
fn peak_of(zip: &Path, cache: &Path) -> Option<f64> {
    let exe = std::env::current_exe().unwrap();
    let args = [
        "--exact",
        "zip_memory_child",
        "--ignored",
        "--nocapture",
        "--test-threads=1",
    ];
    let target = format!("{}\n{}", zip.display(), cache.display());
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
fn a_larger_zip_costs_no_more_memory() {
    let dir = std::env::temp_dir().join(format!("ooxml-tools-data-zip-memory-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let small = archive(&dir, "small.zip", 1 << 10);
    let large = archive(&dir, "large.zip", FILLER);
    let peaks = (
        peak_of(&small, &dir.join("cache-small")),
        peak_of(&large, &dir.join("cache-large")),
    );
    let _ = std::fs::remove_dir_all(&dir);
    let (Some(small), Some(large)) = peaks else {
        println!("peak memory: not measured on this platform");
        return;
    };
    println!("peak memory: {small:.1} MB with a 1 KB attachment, {large:.1} MB with 50 MB");
    assert!(
        large - small < MOST_MB,
        "the 50 MB zip took {:.1} MB more",
        large - small
    );
}

/// The child: opens the zip `CHILD` names and queries its export, then prints its peak
/// resident memory (Linux). Does nothing unless `CHILD` is set.
#[test]
#[ignore = "run by a_larger_zip_costs_no_more_memory as its own process"]
fn zip_memory_child() {
    let Ok(target) = std::env::var(CHILD) else {
        return;
    };
    let (zip, cache) = target.split_once('\n').unwrap();
    let s = DataSession::new(DataSettings::new(cache), Arc::new(ChunkCache::new(1 << 22))).unwrap();
    s.register("q.zip", zip, RegisterOptions::default()).unwrap();
    let opened = s.run("data_open", json!({"export": "q.zip"}), &Limits::DEFAULT, None);
    assert!(!opened.is_error(), "{:?}", opened.to_json());
    let reply = s.run(
        "data_group",
        json!({"export": "q.zip/exports/orders.csv", "group_by": "city"}),
        &Limits::DEFAULT,
        None,
    );
    let reply = reply.to_json();
    assert_eq!(reply.get("total"), Some(&json!(17)), "{reply:?}");
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        if let Some(line) = status.lines().find(|l| l.starts_with("VmHWM:")) {
            println!("peak_kb {}", line.split_whitespace().nth(1).unwrap_or("0"));
        }
    }
}
