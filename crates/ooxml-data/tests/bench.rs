//! The store's benchmark on a made-up export of 1,000,000 rows and 12 columns, with its
//! limits: a regression past one fails. rust.yml's `data-bench` job runs it on Linux,
//! released, with the page cache dropped for the cold scan:
//!
//! ```text
//! OOXML_DATA_DROP_CACHES=1 cargo test --release -p ooxml-data --test bench -- --ignored --nocapture
//! ```
//!
//! Each measurement prints one `BENCH` line with its limit.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use arrow_array::cast::AsArray;
use arrow_array::types::Float64Type;
use common::{fill, key, Scratch};
use ooxml_data::{format, ChunkCache, Limits, Store};
use std::sync::Arc;
use std::time::{Duration, Instant};

const ROWS: usize = 1_000_000;
/// The team's target: an open within 5 ms (the data toolset's proposal).
const OPEN_MS: f64 = 5.0;
/// 64 stores open add at most 4 MB of resident memory.
const OPEN_64_MB: f64 = 4.0;
/// A one-column scan with the file in the page cache.
const WARM_SCAN_MS: f64 = 30.0;
/// A one-column scan with the page cache dropped.
const COLD_SCAN_MS: f64 = 300.0;
/// The column scanned: `price`, Float64.
const PRICE: usize = 2;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn median(mut times: Vec<Duration>) -> Duration {
    times.sort();
    times[times.len() / 2]
}

fn bench(name: &str, value: f64, unit: &str, limit: Option<f64>) {
    match limit {
        Some(limit) => println!("BENCH {name} = {value:.3} {unit} (limit {limit} {unit})"),
        None => println!("BENCH {name} = {value:.3} {unit}"),
    }
}

/// The sum of a Float64 column, every chunk read from the file.
fn scan(store: &Store, column: usize) -> f64 {
    (0..store.chunk_rows().len())
        .map(|k| {
            let chunk = store.read_column_chunk(column, k).unwrap();
            chunk.as_primitive::<Float64Type>().iter().flatten().sum::<f64>()
        })
        .sum()
}

/// The process's resident memory, from /proc (Linux only).
fn resident_mb() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmRSS:"))?;
    let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024.0)
}

/// Drops the page cache, where allowed (Linux, password-less sudo: the CI runner).
fn drop_page_cache() -> bool {
    if std::env::var("OOXML_DATA_DROP_CACHES").as_deref() != Ok("1") {
        return false;
    }
    let status = std::process::Command::new("sudo")
        .args(["-n", "sh", "-c", "sync; echo 3 > /proc/sys/vm/drop_caches"])
        .status();
    status.is_ok_and(|s| s.success())
}

/// Builds the made-up store; its file.
fn build(scratch: &Scratch) -> std::path::PathBuf {
    let cache = scratch.cache(Limits::default());
    let start = Instant::now();
    let built = cache
        .get_or_build(&key("bench"), "csv", |w| fill(w, ROWS, format::CHUNK_ROWS))
        .unwrap();
    bench("build_s", start.elapsed().as_secs_f64(), "s", None);
    let path = built.store.path().to_path_buf();
    let mb = std::fs::metadata(&path).unwrap().len() as f64 / 1048576.0;
    bench("file_mb", mb, "MB", None);
    path
}

/// The median of 200 opens, ms.
fn open_median(path: &std::path::Path) -> f64 {
    let opens: Vec<Duration> = (0..200)
        .map(|_| {
            let start = Instant::now();
            let store = Store::open(path).unwrap();
            let took = start.elapsed();
            assert_eq!(store.rows(), ROWS as u64);
            took
        })
        .collect();
    bench("open_max_ms", ms(*opens.iter().max().unwrap()), "ms", None);
    let open = ms(median(opens));
    bench("open_median_ms", open, "ms", Some(OPEN_MS));
    open
}

/// The resident memory 64 open stores take, MB (where /proc tells).
fn open_64(path: &std::path::Path) -> Option<f64> {
    // In a fresh process: in this one, the heap the build freed would hold the stores
    // without growing the resident set.
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "open_64_child",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(OPEN_64_CHILD, path)
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let taken = text
        .lines()
        .find_map(|l| l.split_once("RSS_TAKEN_MB ").map(|(_, mb)| mb.trim().to_owned()))
        .and_then(|mb| mb.parse::<f64>().ok());
    match taken {
        Some(mb) => bench("open_64_stores_rss_mb", mb, "MB", Some(OPEN_64_MB)),
        None => println!("BENCH open_64_stores_rss_mb: not measured (no /proc)"),
    }
    taken
}

/// The environment variable naming the store `open_64_child` opens.
const OPEN_64_CHILD: &str = "OOXML_DATA_BENCH_OPEN_64";

/// `open_64`'s child process: opens the store 64 times and prints the resident memory that
/// took. Does nothing unless `OOXML_DATA_BENCH_OPEN_64` names a store.
#[test]
#[ignore = "run by the benchmark as its own process"]
fn open_64_child() {
    let Some(path) = std::env::var_os(OPEN_64_CHILD) else {
        return;
    };
    let path = std::path::PathBuf::from(path);
    // One open first, so the code and the allocator's first pages are already resident.
    drop(Store::open(&path).unwrap());
    let before = resident_mb();
    let stores: Vec<Store> = (0..64).map(|_| Store::open(&path).unwrap()).collect();
    let after = resident_mb();
    assert_eq!(stores.len(), 64);
    if let Some((before, after)) = before.zip(after) {
        println!("\nRSS_TAKEN_MB {}", after - before);
    }
}

/// A scan with the page cache dropped, ms (where it can be dropped).
fn cold_scan(store: &Store) -> Option<f64> {
    let cold = drop_page_cache().then(|| {
        let start = Instant::now();
        scan(store, PRICE);
        ms(start.elapsed())
    });
    match cold {
        Some(cold) => bench("cold_scan_ms", cold, "ms", Some(COLD_SCAN_MS)),
        None => println!("BENCH cold_scan_ms: not measured (no page cache drop)"),
    }
    cold
}

/// The median of 7 scans with the file in the page cache, ms.
fn warm_scan(store: &Store, expected: f64) -> f64 {
    let times = (0..7)
        .map(|_| {
            let start = Instant::now();
            assert_eq!(scan(store, PRICE), expected);
            start.elapsed()
        })
        .collect();
    let warm = ms(median(times));
    bench("warm_scan_ms", warm, "ms", Some(WARM_SCAN_MS));
    warm
}

/// A scan from the chunk cache, and four threads scanning the one store at once.
fn cached_and_threaded(store: &Arc<Store>, expected: f64) {
    let chunks = ChunkCache::from_limits(&Limits::default());
    let cached_scan = || -> f64 {
        (0..store.chunk_rows().len())
            .map(|k| {
                let chunk = store.column_chunk(PRICE, k, &chunks).unwrap();
                chunk.as_primitive::<Float64Type>().iter().flatten().sum::<f64>()
            })
            .sum()
    };
    cached_scan();
    let start = Instant::now();
    assert_eq!(cached_scan(), expected);
    bench("cached_scan_ms", ms(start.elapsed()), "ms", None);

    let start = Instant::now();
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let store = store.clone();
            std::thread::spawn(move || scan(&store, PRICE))
        })
        .collect();
    for thread in threads {
        assert_eq!(thread.join().unwrap(), expected);
    }
    bench("four_thread_scans_ms", ms(start.elapsed()), "ms", None);
}

#[test]
#[ignore = "a release benchmark: rust.yml's data-bench job"]
fn a_million_rows_by_twelve_columns() {
    let scratch = Scratch::new("bench");
    let path = build(&scratch);
    let open = open_median(&path);
    let rss = open_64(&path);
    let store = Arc::new(Store::open(&path).unwrap());
    let cold = cold_scan(&store);
    let expected = scan(&store, PRICE);
    let warm = warm_scan(&store, expected);
    cached_and_threaded(&store, expected);

    assert!(open <= OPEN_MS, "open median {open} ms is past {OPEN_MS} ms");
    if let Some(mb) = rss {
        assert!(mb <= OPEN_64_MB, "64 stores open took {mb} MB, past {OPEN_64_MB} MB");
    }
    if let Some(cold) = cold {
        assert!(
            cold <= COLD_SCAN_MS,
            "the cold scan took {cold} ms, past {COLD_SCAN_MS} ms"
        );
    }
    assert!(
        warm <= WARM_SCAN_MS,
        "the warm scan took {warm} ms, past {WARM_SCAN_MS} ms"
    );
}
