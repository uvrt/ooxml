//! The store's benchmark on a made-up export of 1,000,000 rows and 12 columns, with its
//! limits: a regression past one fails. rust.yml's `data-bench` job runs it on Linux,
//! released, with the page cache dropped for the cold scan:
//!
//! ```text
//! OOXML_DATA_DROP_CACHES=1 cargo test --release -p ooxml-data --test bench -- --ignored --nocapture
//! ```
//!
//! The same job imports a made-up 1M x 12 CSV export, a made-up nested NDJSON export of
//! 100,000 parents with child and grandchild arrays, a made-up CSV export of 200,000
//! rows with a column of JSON, and a made-up `;` export of 224,000 rows written for a locale
//! with a decimal comma, with their CPU times and peak memory as limits.
//!
//! The queries of the step-5 tools run on the 224,000-row export (`query_child`), each case
//! with its time and peak memory as limits: its groups, its join with a made-up 5,000-row
//! lookup export, and the nested export's child table joined with its parents.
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
    (0..store.root().chunk_rows().len())
        .map(|k| {
            let chunk = store.root().read_column_chunk(column, k).unwrap();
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
            assert_eq!(store.root().rows(), ROWS as u64);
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
        (0..store.root().chunk_rows().len())
            .map(|k| {
                let chunk = store.root().column_chunk(PRICE, k, &chunks).unwrap();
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
    drop(store);
    import(&scratch);
}

/// The import limits are on the importing process's CPU time, which a busy shared runner
/// changes far less than the wall time: 2.5x the slower of two CI runs (r61-close,
/// 2026-12-11: runs 48804695752 on 6119699b1 and 48805659499 on 424d460aa; the import is
/// one thread, its CPU time within 5% of its wall time). The wall time is printed beside
/// it, with no limit.
///
/// The 1M x 12 CSV export (2.43 s and 1.62 s of CPU).
const IMPORT_CPU_S: f64 = 6.1;
/// The import's peak resident memory, in a fresh process: 1.5x of CI's 38.3 MB.
const IMPORT_PEAK_MB: f64 = 60.0;
/// The nested NDJSON export, 100,000 parents (2.13 s and 1.45 s).
const NESTED_CPU_S: f64 = 5.3;
/// The nested import's peak resident memory, in a fresh process: 1.5x of CI's 25.6 MB.
const NESTED_PEAK_MB: f64 = 39.0;
/// The nested export's parents.
const NESTED_PARENTS: usize = 100_000;

/// The CSV export with a JSON column, 200,000 rows (2.85 s and 1.92 s).
const CELLS_CPU_S: f64 = 7.1;
/// Its peak resident memory, in a fresh process: 1.5x of CI's 36.9 MB (run 48902108454),
/// under the team's 64 MB build budget.
const CELLS_PEAK_MB: f64 = 55.0;
/// The rows of the CSV export with a JSON column.
const CELLS_ROWS: usize = 200_000;
/// The rows of its smaller copy: its peak is within [`CELLS_GROWTH_MB`] of the larger's,
/// as the JSON column, kept as text (round 62), is written a chunk at a time (holding it
/// whole would add some 50 MB).
const CELLS_FEW_ROWS: usize = 50_000;
/// How much more the 200,000 rows' peak may be than the 50,000 rows'.
const CELLS_GROWTH_MB: f64 = 10.0;
/// The environment variable naming the rows `cells_child` imports (`CELLS_ROWS` unless set).
const CELLS_ROWS_VAR: &str = "OOXML_DATA_BENCH_CELLS_ROWS";

/// The export written for a locale (224,000 rows x 8 columns, `;`, decimal commas, dates
/// day first: the team's largest export; 0.44 s and 0.33 s).
const LOCALE_CPU_S: f64 = 1.1;
/// Its peak resident memory, in a fresh process: 1.5x of CI's 16.4 MB.
const LOCALE_PEAK_MB: f64 = 25.0;
/// The rows of the export written for a locale.
const LOCALE_ROWS: usize = 224_000;

/// The environment variable naming the export and the cache `import_child` imports into.
const IMPORT_CHILD: &str = "OOXML_DATA_BENCH_IMPORT";

/// The import benchmark: the made-up export written as CSV (and 100,000 rows of it as
/// NDJSON), imported in a fresh process, whose peak resident memory is its own.
fn import(scratch: &Scratch) {
    let csv = scratch.0.join("export.csv");
    let ndjson = scratch.0.join("export.ndjson");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&csv).unwrap());
    common::write_csv(&mut out, ROWS);
    drop(out);
    let mut out = std::io::BufWriter::new(std::fs::File::create(&ndjson).unwrap());
    common::write_ndjson(&mut out, 100_000);
    drop(out);
    let mut out = std::io::BufWriter::new(std::fs::File::create(scratch.0.join("nested.ndjson")).unwrap());
    common::write_nested_ndjson(&mut out, NESTED_PARENTS);
    drop(out);
    for rows in [CELLS_ROWS, CELLS_FEW_ROWS] {
        let file = scratch.0.join(format!("cells-{rows}.csv"));
        let mut out = std::io::BufWriter::new(std::fs::File::create(file).unwrap());
        common::write_csv_with_json(&mut out, rows);
        drop(out);
    }
    let mut out = std::io::BufWriter::new(std::fs::File::create(scratch.0.join("locale.csv")).unwrap());
    common::write_locale_csv(&mut out, LOCALE_ROWS);
    drop(out);
    let mb = std::fs::metadata(&csv).unwrap().len() as f64 / 1048576.0;
    bench("import_export_mb", mb, "MB", None);
    let text = child(scratch, "import_child");
    let value = |name: &str| value_of(&text, name);
    bench("import_s", value("IMPORT_S").unwrap(), "s", None);
    let cpu = value("IMPORT_CPU_S").unwrap();
    bench("import_cpu_s", cpu, "s", Some(IMPORT_CPU_S));
    bench("import_reuse_ms", value("REUSE_MS").unwrap(), "ms", None);
    bench("import_ndjson_100k_s", value("NDJSON_S").unwrap(), "s", None);
    let peak = value("PEAK_MB");
    match peak {
        Some(mb) => bench("import_peak_rss_mb", mb, "MB", Some(IMPORT_PEAK_MB)),
        None => println!("BENCH import_peak_rss_mb: not measured (no /proc)"),
    }
    assert!(
        cpu <= IMPORT_CPU_S,
        "the import took {cpu} s of CPU, past {IMPORT_CPU_S} s"
    );
    if let Some(mb) = peak {
        assert!(
            mb <= IMPORT_PEAK_MB,
            "the import's peak was {mb} MB, past {IMPORT_PEAK_MB} MB"
        );
    }

    timed_import(
        scratch,
        "nested",
        "nested.ndjson",
        "NESTED",
        (NESTED_CPU_S, NESTED_PEAK_MB),
    );
    let cells = format!("cells-{CELLS_ROWS}.csv");
    timed_import(scratch, "cells", &cells, "CELLS", (CELLS_CPU_S, CELLS_PEAK_MB));
    cells_growth(scratch);
    timed_import(
        scratch,
        "locale",
        "locale.csv",
        "LOCALE",
        (LOCALE_CPU_S, LOCALE_PEAK_MB),
    );
    query_bench(scratch);
    million_bench(scratch);
}

/// The import of the export `file` by the child `<name>_child`, which prints its wall and
/// CPU time as `<key>_S` and `<key>_CPU_S`: its CPU time and peak memory against `limits`
/// (seconds, MB).
fn timed_import(scratch: &Scratch, name: &str, file: &str, key: &str, limits: (f64, f64)) {
    let (limit_s, limit_mb) = limits;
    let mb = std::fs::metadata(scratch.0.join(file)).unwrap().len() as f64 / 1048576.0;
    bench(&format!("{name}_export_mb"), mb, "MB", None);
    let text = child(scratch, &format!("{name}_child"));
    bench(
        &format!("{name}_import_s"),
        value_of(&text, &format!("{key}_S")).unwrap(),
        "s",
        None,
    );
    let cpu = value_of(&text, &format!("{key}_CPU_S")).unwrap();
    bench(&format!("{name}_import_cpu_s"), cpu, "s", Some(limit_s));
    for table in text.lines().filter_map(|l| l.strip_prefix("TABLE ")) {
        println!("BENCH {name} table {table}");
    }
    let peak = value_of(&text, "PEAK_MB");
    match peak {
        Some(mb) => bench(&format!("{name}_peak_rss_mb"), mb, "MB", Some(limit_mb)),
        None => println!("BENCH {name}_peak_rss_mb: not measured (no /proc)"),
    }
    assert!(
        cpu <= limit_s,
        "the {name} import took {cpu} s of CPU, past {limit_s} s"
    );
    if let Some(mb) = peak {
        assert!(
            mb <= limit_mb,
            "the {name} import's peak was {mb} MB, past {limit_mb} MB"
        );
    }
}

/// The output of the ignored test `name` run as a fresh process on `scratch`.
fn child(scratch: &Scratch, name: &str) -> String {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--ignored", "--nocapture", "--test-threads=1"])
        .env(IMPORT_CHILD, scratch.0.as_os_str())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// The peak of the CSV export with a JSON column does not grow with its rows: 50,000 rows'
/// against 200,000's, each in a fresh process (where /proc tells).
fn cells_growth(scratch: &Scratch) {
    let peak = |rows: usize| {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "cells_child", "--ignored", "--nocapture", "--test-threads=1"])
            .env(IMPORT_CHILD, scratch.0.as_os_str())
            .env(CELLS_ROWS_VAR, rows.to_string())
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        value_of(&String::from_utf8(out.stdout).unwrap(), "PEAK_MB")
    };
    let (Some(few), Some(many)) = (peak(CELLS_FEW_ROWS), peak(CELLS_ROWS)) else {
        println!("BENCH cells_peak_growth_mb: not measured (no /proc)");
        return;
    };
    bench("cells_peak_growth_mb", many - few, "MB", Some(CELLS_GROWTH_MB));
    assert!(few > 0.0 && many > 0.0);
    assert!(
        many - few <= CELLS_GROWTH_MB,
        "the cells import's peak grew from {few} MB at {CELLS_FEW_ROWS} rows to {many} MB at {CELLS_ROWS}"
    );
}

/// The number a child printed as `name value`.
fn value_of(text: &str, name: &str) -> Option<f64> {
    text.lines()
        .find_map(|l| l.split_once(&format!("{name} ")).map(|(_, v)| v.trim().to_owned()))
        .and_then(|v| v.parse::<f64>().ok())
}

/// The process's peak resident memory, MB (where /proc tells).
fn peak_mb() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024.0)
}

/// The process's CPU time so far, in seconds, every thread's: /proc's ticks on Linux,
/// `ps` elsewhere.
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
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .split(':')
        .fold(0.0, |acc, part| acc * 60.0 + part.parse::<f64>().unwrap_or(0.0))
}

/// `import`'s child process: imports the export, then again (a reuse), then the NDJSON,
/// and prints the times and its peak memory. Does nothing unless `OOXML_DATA_BENCH_IMPORT`
/// names a scratch directory.
#[test]
#[ignore = "run by the benchmark as its own process"]
fn import_child() {
    let Some(dir) = std::env::var_os(IMPORT_CHILD) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let cache = ooxml_data::CacheDir::new(dir.join("imports"), Limits::default()).unwrap();
    let csv = ooxml_data::Import::new(ooxml_data::Format::Csv);
    let (start, cpu) = (Instant::now(), cpu_s());
    let imported = cache.import_path(&dir.join("export.csv"), &csv).unwrap();
    let (seconds, cpu) = (start.elapsed().as_secs_f64(), cpu_s() - cpu);
    let peak = peak_mb();
    assert_eq!(
        (imported.origin, imported.store.root().rows()),
        (ooxml_data::Origin::Built, ROWS as u64)
    );
    assert_eq!(imported.store.root().schema().fields().len(), 12);
    let start = Instant::now();
    let again = cache.import_path(&dir.join("export.csv"), &csv).unwrap();
    assert_eq!(again.origin, ooxml_data::Origin::Reused);
    let reuse = ms(start.elapsed());
    let start = Instant::now();
    let json = ooxml_data::Import::new(ooxml_data::Format::Json);
    let lines = cache.import_path(&dir.join("export.ndjson"), &json).unwrap();
    assert_eq!(lines.store.root().rows(), 100_000);
    let ndjson = start.elapsed().as_secs_f64();
    println!("\nIMPORT_S {seconds}\nIMPORT_CPU_S {cpu}\nREUSE_MS {reuse}\nNDJSON_S {ndjson}");
    if let Some(peak) = peak {
        println!("PEAK_MB {peak}");
    }
}

/// `import`'s second child process: imports the nested NDJSON export, and prints its time,
/// its tables and its peak memory. Does nothing unless `OOXML_DATA_BENCH_IMPORT` names a
/// scratch directory.
#[test]
#[ignore = "run by the benchmark as its own process"]
fn nested_child() {
    let Some(dir) = std::env::var_os(IMPORT_CHILD) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let cache = ooxml_data::CacheDir::new(dir.join("nested"), Limits::default()).unwrap();
    let json = ooxml_data::Import::new(ooxml_data::Format::Json);
    let (start, cpu) = (Instant::now(), cpu_s());
    let imported = cache.import_path(&dir.join("nested.ndjson"), &json).unwrap();
    let (seconds, cpu) = (start.elapsed().as_secs_f64(), cpu_s() - cpu);
    let peak = peak_mb();
    assert_eq!(imported.store.root().rows(), NESTED_PARENTS as u64);
    let names: Vec<&str> = imported.store.tables().map(ooxml_data::Table::name).collect();
    assert_eq!(
        names,
        [
            "root",
            "root.properties.rules",
            "root.properties.rules.ports",
            "root.tags"
        ]
    );
    println!();
    for table in imported.store.tables() {
        println!(
            "TABLE {} = {} rows, {} chunks",
            table.name(),
            table.rows(),
            table.chunk_rows().len()
        );
    }
    println!("NESTED_S {seconds}\nNESTED_CPU_S {cpu}");
    if let Some(peak) = peak {
        println!("PEAK_MB {peak}");
    }
}

/// `import`'s third child process: imports the CSV export with a JSON column, and prints its
/// time, its tables and its peak memory. Does nothing unless `OOXML_DATA_BENCH_IMPORT` names
/// a scratch directory.
#[test]
#[ignore = "run by the benchmark as its own process"]
fn cells_child() {
    let Some(dir) = std::env::var_os(IMPORT_CHILD) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let rows = std::env::var(CELLS_ROWS_VAR).map_or(CELLS_ROWS, |r| r.parse().unwrap());
    // A cache of its own: each run builds, never reuses another run's store.
    let cache = ooxml_data::CacheDir::new(
        dir.join(format!("cells-{rows}-{}", std::process::id())),
        Limits::default(),
    )
    .unwrap();
    let csv = ooxml_data::Import::new(ooxml_data::Format::Csv);
    let (start, cpu) = (Instant::now(), cpu_s());
    let imported = cache.import_path(&dir.join(format!("cells-{rows}.csv")), &csv).unwrap();
    let (seconds, cpu) = (start.elapsed().as_secs_f64(), cpu_s() - cpu);
    let peak = peak_mb();
    assert_eq!(imported.store.root().rows(), rows as u64);
    assert_eq!(imported.report.expanded, [(4, "properties".to_owned())]);
    let mut names: Vec<&str> = imported.store.tables().map(ooxml_data::Table::name).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "root",
            "root.properties",
            "root.properties.rules",
            "root.properties.rules.ports",
            "root.properties.tags"
        ]
    );
    println!();
    for table in imported.store.tables() {
        println!(
            "TABLE {} = {} rows, {} chunks",
            table.name(),
            table.rows(),
            table.chunk_rows().len()
        );
    }
    println!("CELLS_S {seconds}\nCELLS_CPU_S {cpu}");
    if let Some(peak) = peak {
        println!("PEAK_MB {peak}");
    }
}

/// `import`'s fourth child process: imports the export written for a locale (read for
/// en-US: its columns read one way only), checks each column's type and reading, and prints
/// its time and peak memory. Does nothing unless `OOXML_DATA_BENCH_IMPORT` names a scratch
/// directory.
#[test]
#[ignore = "run by the benchmark as its own process"]
fn locale_child() {
    use arrow_schema::{DataType, TimeUnit};
    let Some(dir) = std::env::var_os(IMPORT_CHILD) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let cache = ooxml_data::CacheDir::new(dir.join("locale"), Limits::default()).unwrap();
    let csv = ooxml_data::Import::new(ooxml_data::Format::Csv);
    let (start, cpu) = (Instant::now(), cpu_s());
    let imported = cache.import_path(&dir.join("locale.csv"), &csv).unwrap();
    let (seconds, cpu) = (start.elapsed().as_secs_f64(), cpu_s() - cpu);
    let peak = peak_mb();
    assert_eq!(imported.store.root().rows(), LOCALE_ROWS as u64);
    assert_eq!(imported.report.delimiter, Some(';'));
    let types: Vec<DataType> = imported
        .store
        .root()
        .schema()
        .fields()
        .iter()
        .map(|f| f.data_type().clone())
        .collect();
    let stamp = |zone: Option<&str>| DataType::Timestamp(TimeUnit::Microsecond, zone.map(Into::into));
    assert_eq!(
        types[2..],
        [
            DataType::Float64,
            DataType::Float64,
            DataType::Date32,
            stamp(None),
            DataType::Int64,
            stamp(Some("UTC"))
        ]
    );
    let readings: Vec<(&str, Option<char>, Option<ooxml_data::DateOrder>)> = imported
        .report
        .readings
        .iter()
        .map(|r| (r.column.as_str(), r.decimal, r.date_order))
        .collect();
    assert!(readings.contains(&("amount", Some(','), None)), "{readings:?}");
    assert!(
        readings.contains(&("day", None, Some(ooxml_data::DateOrder::Dmy))),
        "{readings:?}"
    );
    println!("\nLOCALE_S {seconds}\nLOCALE_CPU_S {cpu}");
    if let Some(peak) = peak {
        println!("PEAK_MB {peak}");
    }
}

/// The query cases on the 224,000-row export written for a locale: each one's name, its
/// time limit (ms) and its peak-memory limit (MB, the process's peak while it runs, the
/// store already open). The time is the median of 7 runs after one warm-up, with the chunk
/// cache warm, as a session's queries of one export run. Each time limit is 2.5x the slower
/// of two CI runs, and at least 5 ms: a busy shared runner slowed whole runs 1.3-1.6x and
/// failed limits of 1.5x (main, 2026-12-11). The runs: 48789654926 on 739086368 and
/// 48793358891 (attempt 2) on 8c5aadb29; the memory limits stay 1.5x of their first runs.
const QUERY_CASES: [(&str, f64, f64); 13] = [
    ("query_eq_limit", 5.0, 15.4),       // 0.43 ms
    ("query_date_range", 5.6, 16.3),     // 2.24 ms
    ("query_contains", 5.0, 16.3),       // 0.48 ms
    ("query_regex", 5.0, 17.0),          // 0.42 ms
    ("query_top_k", 11.2, 28.0),         // 4.49 ms
    ("query_top_k_filtered", 7.0, 28.0), // 2.82 ms
    ("query_distinct", 5.0, 28.3),       // 0.93 ms
    ("query_profile", 74.9, 31.3),       // 29.97 ms
    ("query_search_text", 5.0, 31.1),    // 0.33 ms
    ("query_search_number", 5.2, 31.1),  // 2.06 ms
    ("query_group", 19.9, 32.2),         // 7.95 ms
    ("query_join_child", 18.6, 50.2),    // 7.46 ms
    ("query_join_keys", 7.4, 50.2),      // 2.97 ms
];

/// The rows of the made-up lookup export joined with the 224,000-row export.
const LOOKUP_ROWS: usize = 5_000;

/// The query benchmark: `query_child` in a fresh process, each case against its limits.
fn query_bench(scratch: &Scratch) {
    let text = child(scratch, "query_child");
    for (name, limit_ms, limit_mb) in QUERY_CASES {
        let line = text
            .lines()
            .find_map(|l| l.strip_prefix(&format!("QUERY {name} ")))
            .unwrap_or_else(|| panic!("{name} was not measured"));
        let mut parts = line.split_whitespace().map(|v| v.parse::<f64>().ok());
        let (ms, peak) = (parts.next().flatten().unwrap(), parts.next().flatten());
        bench(&format!("{name}_ms"), ms, "ms", Some(limit_ms));
        match peak {
            Some(mb) => bench(&format!("{name}_peak_rss_mb"), mb, "MB", Some(limit_mb)),
            None => println!("BENCH {name}_peak_rss_mb: not measured (no /proc)"),
        }
        assert!(ms <= limit_ms, "{name} took {ms} ms, past {limit_ms} ms");
        if let Some(mb) = peak {
            assert!(mb <= limit_mb, "{name}'s peak was {mb} MB, past {limit_mb} MB");
        }
    }
}

/// Resets the process's peak resident memory, where Linux allows (`clear_refs` 5).
fn reset_peak() -> bool {
    std::fs::write("/proc/self/clear_refs", "5").is_ok()
}

/// `query_bench`'s child process: opens the 224,000-row export (imported by `locale_child`)
/// and runs each query case, printing `QUERY <name> <median ms> [<peak MB>]`. Does nothing
/// unless `OOXML_DATA_BENCH_IMPORT` names a scratch directory.
#[test]
#[ignore = "run by the benchmark as its own process"]
fn query_child() {
    use ooxml_data::query::Scan;
    let Some(dir) = std::env::var_os(IMPORT_CHILD) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let cache = ooxml_data::CacheDir::new(dir.join("locale"), Limits::default()).unwrap();
    let csv = ooxml_data::Import::new(ooxml_data::Format::Csv);
    let store = cache.import_path(&dir.join("locale.csv"), &csv).unwrap().store;
    let store = &store;
    let mut lookup = String::from("name,region,score\n");
    for i in 0..LOOKUP_ROWS {
        lookup.push_str(&format!("item {i},region {},{}\n", i % 7, i * 3));
    }
    let lookup = cache
        .import_reader(lookup.as_bytes(), &ooxml_data::Import::new(ooxml_data::Format::Csv))
        .unwrap()
        .store;
    let nested = ooxml_data::CacheDir::new(dir.join("nested"), Limits::default()).unwrap();
    let json = ooxml_data::Import::new(ooxml_data::Format::Json);
    let nested = nested.import_path(&dir.join("nested.ndjson"), &json).unwrap().store;
    let chunks = ChunkCache::from_limits(&Limits::default());
    let scan = Scan::new(&chunks);
    let mut cases = query_cases(store, scan);
    cases.extend(group_join_cases(store, &lookup, &nested, scan));
    println!();
    for (name, run) in &cases {
        run();
        let reset = reset_peak();
        let times = (0..7)
            .map(|_| {
                let start = Instant::now();
                run();
                start.elapsed()
            })
            .collect();
        let peak = if reset {
            peak_mb().map(|mb| format!(" {mb}")).unwrap_or_default()
        } else {
            String::new()
        };
        println!("QUERY {name} {}{peak}", ms(median(times)));
    }
}

/// One query case: its name and its run.
type Case<'a> = (&'static str, Box<dyn Fn() + 'a>);

/// `query_child`'s cases (`QUERY_CASES`), on `store`.
#[allow(clippy::too_many_lines)] // one table of cases
fn query_cases<'a>(store: &'a Store, scan: ooxml_data::query::Scan<'a>) -> Vec<Case<'a>> {
    use ooxml_data::query::{self, Condition, Matcher, Op, Query, SortKey};
    let page = |filter: Vec<Condition>, sort: Vec<SortKey>| Query {
        columns: Vec::new(),
        filter,
        sort,
        offset: 0,
        limit: 50,
    };
    let desc = |c: &str| {
        vec![SortKey {
            column: c.into(),
            desc: true,
        }]
    };
    let select = |q: Query, at_least: u64| {
        move || {
            let found = query::select(store, "root", &q, scan).unwrap();
            assert!(found.total >= at_least && found.rows.len() == 50, "{}", found.total);
        }
    };
    vec![
        (
            "query_eq_limit",
            Box::new(select(
                page(vec![Condition::new("name", Op::Eq, &["item 42"])], vec![]),
                200,
            )),
        ),
        (
            "query_date_range",
            Box::new(select(
                page(
                    vec![
                        Condition::new("day", Op::Gte, &["2010-01-01"]),
                        Condition::new("day", Op::Lte, &["2015-12-31"]),
                    ],
                    vec![],
                ),
                40_000,
            )),
        ),
        (
            "query_contains",
            Box::new(select(
                page(vec![Condition::new("name", Op::Contains, &["M 9"])], vec![]),
                20_000,
            )),
        ),
        (
            "query_regex",
            Box::new(select(
                page(vec![Condition::new("name", Op::Regex, &["^item [0-9]{2}7$"])], vec![]),
                10_000,
            )),
        ),
        ("query_top_k", Box::new(select(page(vec![], desc("amount")), 224_000))),
        (
            "query_top_k_filtered",
            Box::new(select(
                page(vec![Condition::new("seen", Op::Gte, &["2020-01-01"])], desc("at")),
                50_000,
            )),
        ),
        (
            "query_distinct",
            Box::new(move || {
                let found = query::distinct(store, "root", "name", &[], (20, 100_000), scan).unwrap();
                assert_eq!(found.distinct, 977);
            }),
        ),
        (
            "query_profile",
            Box::new(move || {
                let found = query::profile(store, "root", &[], 100_000, scan).unwrap();
                assert_eq!(found.columns.len(), 8);
            }),
        ),
        (
            "query_search_text",
            Box::new(move || {
                let found = query::search(store, &Matcher::contains(&["item 97".into()], false), 50, scan).unwrap();
                assert!(found.total > 1000);
            }),
        ),
        (
            "query_search_number",
            Box::new(move || {
                let found = query::search(store, &Matcher::contains(&["12345".into()], false), 50, scan).unwrap();
                assert!(found.total > 0);
            }),
        ),
    ]
}

/// `query_child`'s group and join cases: the 224,000 rows grouped by name (977 groups, the
/// export's department-like column) with a sum and a mean; joined with the 5,000-row lookup
/// export by name (its smaller side hashed); and the nested export's 100,000 parents joined
/// with their rules (`#parent`).
fn group_join_cases<'a>(
    store: &'a Store,
    lookup: &'a Store,
    nested: &'a Store,
    scan: ooxml_data::query::Scan<'a>,
) -> Vec<Case<'a>> {
    use ooxml_data::query::{self, Aggregate, Grouping, Join, Measure, Side};
    let side = |store: &'a Store, table: &'a str| Side { store, table };
    vec![
        (
            "query_group",
            Box::new(move || {
                let grouping = Grouping {
                    by: vec!["name".into()],
                    measures: vec![
                        Aggregate::Rows,
                        Aggregate::Of(Measure::Sum, "amount".into()),
                        Aggregate::Of(Measure::Mean, "amount".into()),
                    ],
                    limit: 50,
                    ..Grouping::default()
                };
                let found = query::group(store, "root", &grouping, scan).unwrap();
                assert_eq!((found.total, found.groups.len()), (977, 50));
            }),
        ),
        (
            "query_join_child",
            Box::new(move || {
                let j = Join {
                    limit: 50,
                    ..Join::default()
                };
                let rules = nested.table("root.properties.rules").unwrap().rows();
                let found = query::join(side(nested, "root"), side(nested, "root.properties.rules"), &j, scan).unwrap();
                assert_eq!((found.total, found.rows.len()), (rules, 50));
            }),
        ),
        (
            "query_join_keys",
            Box::new(move || {
                let j = Join {
                    on: vec![("name".into(), "name".into())],
                    limit: 50,
                    ..Join::default()
                };
                let found = query::join(side(store, "root"), side(lookup, "root"), &j, scan).unwrap();
                assert_eq!((found.total, found.rows.len()), (LOCALE_ROWS as u64, 50));
            }),
        ),
    ]
}

/// The query cases on the imported 1M x 12 export (the team's size, round 62): each one's
/// name, its time limit (ms) and its peak-memory limit (MB), measured as `QUERY_CASES`'.
/// The team's targets on their machine: a top-10 sort within 50 ms, a profile within 100 ms
/// (one thread). Each time limit is 2.5x the slower of two CI runs, and at least 5 ms; each
/// memory limit 1.5x the larger peak. The runs: 48898445540 on 1b1da737d and 48902039759 on
/// ce3cfee17 (the comments give the slower median).
const MILLION_CASES: [(&str, f64, f64); 5] = [
    ("million_top10_amount", 6.0, 126.9),    // 2.39 ms
    ("million_top10_id_desc", 20.3, 135.7),  // 8.09 ms
    ("million_top10_customer", 28.9, 166.9), // 11.52 ms
    ("million_profile", 144.4, 183.0),       // 57.76 ms
    ("million_distinct_note", 653.8, 250.6), // 261.51 ms
];

/// The 1M x 12 query benchmark: `million_child` in a fresh process, each case against its
/// limits.
fn million_bench(scratch: &Scratch) {
    let text = child(scratch, "million_child");
    for (name, limit_ms, limit_mb) in MILLION_CASES {
        let line = text
            .lines()
            .find_map(|l| l.strip_prefix(&format!("QUERY {name} ")))
            .unwrap_or_else(|| panic!("{name} was not measured"));
        let mut parts = line.split_whitespace().map(|v| v.parse::<f64>().ok());
        let (ms, peak) = (parts.next().flatten().unwrap(), parts.next().flatten());
        bench(&format!("{name}_ms"), ms, "ms", Some(limit_ms));
        match peak {
            Some(mb) => bench(&format!("{name}_peak_rss_mb"), mb, "MB", Some(limit_mb)),
            None => println!("BENCH {name}_peak_rss_mb: not measured (no /proc)"),
        }
        assert!(ms <= limit_ms, "{name} took {ms} ms, past {limit_ms} ms");
        if let Some(mb) = peak {
            assert!(mb <= limit_mb, "{name}'s peak was {mb} MB, past {limit_mb} MB");
        }
    }
}

/// `million_bench`'s child process: opens the 1M x 12 export (imported by `import_child`),
/// and runs each case of `MILLION_CASES`, printing `QUERY <name> <median ms> [<peak MB>]`
/// (the median of 7 after one warm-up, the chunk cache warm). Does nothing unless
/// `OOXML_DATA_BENCH_IMPORT` names a scratch directory.
#[test]
#[ignore = "run by the benchmark as its own process"]
fn million_child() {
    use ooxml_data::query::{self, Query, Scan, SortKey};
    let Some(dir) = std::env::var_os(IMPORT_CHILD) else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let cache = ooxml_data::CacheDir::new(dir.join("imports"), Limits::default()).unwrap();
    let csv = ooxml_data::Import::new(ooxml_data::Format::Csv);
    let store = cache.import_path(&dir.join("export.csv"), &csv).unwrap().store;
    let store = &store;
    let chunks = ChunkCache::from_limits(&Limits::default());
    let scan = Scan::new(&chunks);
    let top10 = |column: &'static str, desc: bool| {
        move || {
            let q = Query {
                columns: Vec::new(),
                filter: Vec::new(),
                sort: vec![SortKey {
                    column: column.into(),
                    desc,
                }],
                offset: 0,
                limit: 10,
            };
            let found = query::select(store, "root", &q, scan).unwrap();
            assert_eq!((found.total, found.rows.len()), (ROWS as u64, 10));
        }
    };
    let cases: Vec<Case<'_>> = vec![
        ("million_top10_amount", Box::new(top10("amount", true))),
        ("million_top10_id_desc", Box::new(top10("id", true))),
        ("million_top10_customer", Box::new(top10("customer", false))),
        (
            "million_profile",
            Box::new(move || {
                let found = query::profile(store, "root", &[], 10_000, scan).unwrap();
                assert_eq!(found.columns.len(), 12);
            }),
        ),
        (
            "million_distinct_note",
            Box::new(move || {
                let found = query::distinct(store, "root", "note", &[], (50, 100_000), scan).unwrap();
                assert!(found.at_least && found.values.len() == 50);
            }),
        ),
    ];
    println!();
    for (name, run) in &cases {
        run();
        let reset = reset_peak();
        let times = (0..7)
            .map(|_| {
                let start = Instant::now();
                run();
                start.elapsed()
            })
            .collect();
        let peak = if reset {
            peak_mb().map(|mb| format!(" {mb}")).unwrap_or_default()
        } else {
            String::new()
        };
        println!("QUERY {name} {}{peak}", ms(median(times)));
    }
}
