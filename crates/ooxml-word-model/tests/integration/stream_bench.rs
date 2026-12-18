//! The streamed reading's memory and time (`markdown::stream`): the made-up big document
//! (`big_doc`) with 20 and 200 MB of main part, each read as Markdown (comments listed) in a
//! process of its own, by the Rust reading (`WordStream`) and, where
//! `OOXML_STREAM_BENCH_PYTHON` names a Python with docx-agent installed, by
//! `docx_agent.convert` (python/docx-agent/tools/convert_memory.py). Its bounds fail a
//! regression: the peak resident memory grows by at most [`GROWTH_MIB`] from 20 to 200 MB
//! (where /proc tells it: Linux), the Rust reading's peak stays under [`RUST_PEAK_MIB`], and
//! the time is linear (200 MB in at most [`TIME_RATIO`] times 20 MB's). The nightly workflow
//! runs it (rust.yml, `stream-bench`), released:
//!
//! ```text
//! cargo test --release -p ooxml-word-model --test integration -- --ignored --nocapture --exact stream_bench::stream_memory_bench
//! ```
//!
//! The documents are generated once under the target's temporary directory. They have no
//! huge table yet: a table past 1 MiB is read in windows, but its Markdown is still written
//! whole by one call, which grows with the table (round 67 lane r67-tblmem fixes that, and
//! turns [`WITH_HUGE_TABLE`] on with its fix; the bounds stay as they are).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::big_doc::big_doc;
use ooxml_base::Limits;
use ooxml_opc::StreamedPackage;
use ooxml_word_model::markdown::stream::WordStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

/// The main part's sizes read, in MB.
const SIZES_MB: [usize; 2] = [20, 200];
/// The most the peak resident memory may grow from the smaller document to the larger, MiB.
const GROWTH_MIB: f64 = 16.0;
/// The most the Rust reading's peak resident memory may be, MiB (the process's: the test
/// program, the side parts and stories, the scanner's window, a table window).
const RUST_PEAK_MIB: f64 = 96.0;
/// The most the larger document's reading may take, in times the smaller's (linear: 10).
const TIME_RATIO: f64 = 13.0;

/// Whether the documents read have the huge table (`big_doc`): not until a huge table's
/// Markdown is written a window at a time (see the module's docs).
const WITH_HUGE_TABLE: bool = false;

/// The environment variable naming the document `stream_bench_child` reads.
const DOC: &str = "OOXML_STREAM_BENCH_DOC";
/// The environment variable naming the Python that reads them through docx-agent.
const PYTHON: &str = "OOXML_STREAM_BENCH_PYTHON";

/// What one reading took.
#[derive(Debug)]
struct Run {
    seconds: f64,
    chars: usize,
    peak_mib: Option<f64>,
}

/// A child's report: `SECONDS s`, `CHARS n` and, where known, `PEAK_KIB n`.
fn report(out: &std::process::Output) -> Run {
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}\n{}", String::from_utf8_lossy(&out.stderr));
    let value = |key: &str| {
        // anywhere in a line: the test harness prints the test's name before its output
        text.lines()
            .find_map(|l| l.split_once(key).map(|(_, v)| v.trim().to_owned()))
    };
    Run {
        seconds: value("SECONDS ").and_then(|v| v.parse().ok()).expect("SECONDS"),
        chars: value("CHARS ").and_then(|v| v.parse().ok()).expect("CHARS"),
        peak_mib: value("PEAK_KIB ")
            .and_then(|v| v.parse::<f64>().ok())
            .map(|kib| kib / 1024.0),
    }
}

/// The made-up document of `mb` MB of main part, generated once.
fn document(mb: usize) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("stream-bench");
    std::fs::create_dir_all(&dir).unwrap();
    let table = if WITH_HUGE_TABLE { "-table" } else { "" };
    let path = dir.join(format!("made-up-{mb}mb{table}.docx"));
    if !path.exists() {
        let start = Instant::now();
        let bytes = big_doc(mb << 20, WITH_HUGE_TABLE).bytes();
        let partial = path.with_extension("partial");
        std::fs::write(&partial, &bytes).unwrap();
        std::fs::rename(&partial, &path).unwrap();
        println!(
            "BENCH generated {mb} MB: {:.1} MB file in {:.1} s",
            bytes.len() as f64 / 1e6,
            start.elapsed().as_secs_f64()
        );
    }
    path
}

/// The bounds checked on the readings of each size by `name`.
fn bounded(name: &str, runs: &[Run], peak_bound: Option<f64>) {
    for (mb, run) in SIZES_MB.iter().zip(runs) {
        let peak = run
            .peak_mib
            .map_or("not measured (no /proc)".to_owned(), |p| format!("{p:.1} MiB"));
        println!(
            "BENCH {name} {mb} MB: {:.2} s, {} chars, peak {peak}",
            run.seconds, run.chars
        );
    }
    let ratio = runs[1].seconds / runs[0].seconds;
    println!("BENCH {name} time 200/20 MB: {ratio:.2}x (at most {TIME_RATIO}x)");
    assert!(ratio <= TIME_RATIO, "{name}: {runs:?}");
    if let (Some(small), Some(large)) = (runs[0].peak_mib, runs[1].peak_mib) {
        let growth = large - small;
        println!("BENCH {name} peak growth 20 -> 200 MB: {growth:.1} MiB (at most {GROWTH_MIB})");
        assert!(growth <= GROWTH_MIB, "{name}: {runs:?}");
        if let Some(bound) = peak_bound {
            assert!(large <= bound, "{name}: peak {large:.1} MiB over {bound} MiB");
        }
    }
}

#[test]
#[ignore = "the nightly benchmark: run released with --ignored --exact"]
fn stream_memory_bench() {
    let docs = SIZES_MB.map(document);
    let rust: Vec<Run> = docs
        .iter()
        .map(|doc| {
            let out = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "stream_bench::stream_bench_child",
                    "--ignored",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(DOC, doc)
                .output()
                .unwrap();
            report(&out)
        })
        .collect();
    assert!(rust[1].chars > 8 * rust[0].chars, "{rust:?}");
    bounded("rust", &rust, Some(RUST_PEAK_MIB));
    let Some(python) = std::env::var_os(PYTHON) else {
        println!("BENCH python: not measured ({PYTHON} unset)");
        return;
    };
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../python/docx-agent/tools/convert_memory.py");
    let python: Vec<Run> = docs
        .iter()
        .map(|doc| report(&Command::new(&python).arg(&script).arg(doc).output().unwrap()))
        .collect();
    for (r, p) in rust.iter().zip(&python) {
        assert_eq!(r.chars, p.chars, "the same Markdown through Python");
    }
    bounded("python", &python, None);
}

/// The peak resident memory of this process, KiB (Linux: /proc).
fn peak_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

/// Counts the characters written to it (UTF-8 bytes that start one).
struct Chars(usize);

impl std::io::Write for Chars {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.iter().filter(|b| **b & 0xC0 != 0x80).count();
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `stream_memory_bench`'s child process: reads the document `OOXML_STREAM_BENCH_DOC` names
/// and prints what it took. Does nothing unless it names one.
#[test]
#[ignore = "run by stream_memory_bench as its own process"]
fn stream_bench_child() {
    let Some(path) = std::env::var_os(DOC) else {
        return;
    };
    let start = Instant::now();
    let file = std::fs::File::open(path).unwrap();
    let reading = WordStream::open(StreamedPackage::open(file, &Limits::default()).unwrap())
        .unwrap()
        .with_comments(true);
    let mut chars = Chars(0);
    reading.write_markdown(&mut chars).unwrap();
    println!("SECONDS {:.3}", start.elapsed().as_secs_f64());
    println!("CHARS {}", chars.0);
    if let Some(kib) = peak_kib() {
        println!("PEAK_KIB {kib}");
    }
}
