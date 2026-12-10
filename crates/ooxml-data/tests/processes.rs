//! Builds in separate processes: a race for one export, and a build whose process dies.
//!
//! The test binary runs itself again as the child processes: `child` does nothing unless
//! `OOXML_DATA_CHILD` names its part.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{fill, key, write_csv, Scratch};
use ooxml_data::{CacheDir, Format, Import, Limits, Origin};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const ROLE: &str = "OOXML_DATA_CHILD";

fn limits() -> Limits {
    Limits {
        build_wait: Duration::from_secs(60),
        ..Limits::default()
    }
}

/// A child process running `child` as `role` (`build` or `crash`) on the cache at `dir`.
fn spawn(role: &str, dir: &Path, name: &str) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child", "--nocapture", "--test-threads=1"])
        .env(ROLE, format!("{role}\n{}\n{name}", dir.display()))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

/// The child's part: `build` builds (slowly) or reuses the export and prints which; `crash`
/// starts building, says so with a `ready` file, and dies holding the lock.
#[test]
fn child() {
    let Ok(role) = std::env::var(ROLE) else { return };
    let mut parts = role.split('\n');
    let (role, dir, name) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap());
    let cache = CacheDir::new(dir, limits()).unwrap();
    if role == "import" {
        // The same made-up export, streamed.
        let mut export = Vec::new();
        write_csv(&mut export, 30_000);
        let imported = cache
            .import_reader(export.as_slice(), &Import::new(Format::Csv))
            .unwrap();
        println!("ORIGIN {:?} ROWS {}", imported.origin, imported.store.root().rows());
        return;
    }
    let built = cache
        .get_or_build(&key(name), "csv", |w| {
            if role == "crash" {
                fill(w, 3000, 1000)?;
                std::fs::write(Path::new(dir).join("ready"), b"").unwrap();
                std::thread::sleep(Duration::from_millis(500));
                std::process::abort();
            }
            std::thread::sleep(Duration::from_millis(200));
            fill(w, 5000, 1000)
        })
        .unwrap();
    println!("ORIGIN {:?} ROWS {}", built.origin, built.store.root().rows());
}

fn report(child: Child) -> String {
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    // libtest may print its "test child ... " on the same line.
    let line = text.lines().find_map(|l| l.find("ORIGIN").map(|at| &l[at..])).unwrap();
    line.to_owned()
}

fn temps(dir: &Path) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".tmp"))
        .count()
}

#[test]
fn one_process_builds_and_the_others_wait_and_reuse() {
    let scratch = Scratch::new("race");
    let dir = scratch.0.join("cache");
    let children: Vec<Child> = (0..6).map(|_| spawn("build", &dir, "race")).collect();
    let mut reports: Vec<String> = children.into_iter().map(report).collect();
    reports.sort();
    assert_eq!(
        reports
            .iter()
            .filter(|r| r.as_str() == "ORIGIN Built ROWS 5000")
            .count(),
        1,
        "{reports:?}"
    );
    assert_eq!(
        reports
            .iter()
            .filter(|r| r.as_str() == "ORIGIN Reused ROWS 5000")
            .count(),
        5,
        "{reports:?}"
    );
    assert_eq!(temps(&dir), 0);
    let stem = key("race").stem();
    assert_eq!(scratch.files(), [format!("{stem}.lock"), format!("{stem}.oxd")]);
}

#[test]
fn two_processes_importing_one_stream_build_it_once() {
    let scratch = Scratch::new("import-race");
    let dir = scratch.0.join("cache");
    let children: Vec<Child> = (0..2).map(|_| spawn("import", &dir, "import")).collect();
    let mut reports: Vec<String> = children.into_iter().map(report).collect();
    reports.sort();
    assert_eq!(reports, ["ORIGIN Built ROWS 30000", "ORIGIN Reused ROWS 30000"]);
    assert_eq!(temps(&dir), 0, "no store temp and no spool is left");
    let names = scratch.files();
    assert_eq!(names.iter().filter(|n| n.ends_with(".oxd")).count(), 1, "{names:?}");
}

#[test]
fn a_build_whose_process_dies_is_recovered_from() {
    let scratch = Scratch::new("crash");
    let dir = scratch.0.join("cache");
    let mut crashing = spawn("crash", &dir, "crash");
    let start = Instant::now();
    while !dir.join("ready").exists() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the crashing child never started"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    // A process that comes while the first holds the lock waits, then builds itself.
    let waiting = spawn("build", &dir, "crash");
    assert!(!crashing.wait().unwrap().success());
    assert_eq!(report(waiting), "ORIGIN Built ROWS 5000");
    assert_eq!(temps(&dir), 0, "the dead process's temporary file is swept");

    // Left behind with no one waiting: the next call sweeps it and builds.
    std::fs::remove_file(dir.join("ready")).unwrap();
    let mut again = spawn("crash", &dir, "crash-alone");
    assert!(!again.wait().unwrap().success());
    assert_eq!(temps(&dir), 1);
    let cache = scratch.cache(limits());
    let built = cache
        .get_or_build(&key("crash-alone"), "csv", |w| fill(w, 10, 10))
        .unwrap();
    assert_eq!((built.origin, built.store.root().rows()), (Origin::Built, 10));
    assert_eq!(temps(&dir), 0);
}

#[test]
fn a_wait_past_build_wait_is_refused_by_name() {
    let scratch = Scratch::new("wait");
    let dir = scratch.0.join("cache");
    let mut crashing = spawn("crash", &dir, "wait");
    let start = Instant::now();
    while !dir.join("ready").exists() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the crashing child never started"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let cache = scratch.cache(Limits {
        build_wait: Duration::from_millis(50),
        ..Limits::default()
    });
    let err = cache
        .get_or_build(&key("wait"), "csv", |w| fill(w, 10, 10))
        .unwrap_err();
    assert!(
        matches!(
            err,
            ooxml_data::DataError::Limit {
                limit: "build_wait",
                max: 50,
                ..
            }
        ),
        "{err}"
    );
    assert!(!crashing.wait().unwrap().success());
}
