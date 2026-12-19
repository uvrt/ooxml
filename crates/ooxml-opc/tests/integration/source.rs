//! `Package::open_source` against `Package::open`: every package of the oracle's inputs and
//! fixtures opened from its bytes and from its file gives the same refusal, or the same part
//! names, bytes, sizes, entries, relationships and save; damaged packages fail alike; one
//! package over a file is read from many threads at once; and a package over a file holds
//! what it reads, not the file (a child process's peak memory). All the data is made up.

use ooxml_opc::{Limits, Package};
use ooxml_zip::{InMemory, Method, NewEntry, Writer};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for entry in read {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, out);
        } else if path.extension().is_some_and(|e| {
            ["docx", "pptx", "xlsx", "docm", "pptm", "xlsm", "zip"]
                .iter()
                .any(|x| e == *x)
        }) {
            out.push(path);
        }
    }
}

/// A temporary file of `bytes`, opened, its name removed.
fn file_of(bytes: &[u8]) -> std::fs::File {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("opc-source-{}-{n}", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let file = std::fs::File::open(&path).unwrap();
    std::fs::remove_file(&path).ok();
    file
}

/// `over` reads as `bytes` reads: the same refusal, or the same parts; `thorough`, also
/// each part streamed and the package saved. Whether it opened.
fn same_package(bytes: &[u8], over: Result<Package, ooxml_opc::OpcError>, limits: &Limits, thorough: bool) -> bool {
    let memory = Package::open(Arc::from(bytes), limits);
    let (memory, over) = match (memory, over) {
        (Ok(m), Ok(o)) => (m, o),
        (Err(m), Err(o)) => {
            assert_eq!(m, o);
            return false;
        }
        (m, o) => panic!("from bytes {:?}, over a source {:?}", m.err(), o.err()),
    };
    let names = memory.part_names();
    assert_eq!(names, over.part_names());
    for name in std::iter::once("").chain(names.iter().map(String::as_str)) {
        assert_eq!(memory.relationships(name).ok(), over.relationships(name).ok(), "{name}");
    }
    for name in &names {
        assert_eq!(memory.read(name), over.read(name), "{name}");
        assert_eq!(memory.size(name), over.size(name), "{name}");
        assert_eq!(memory.stored_entry(name), over.stored_entry(name), "{name}");
        let streamed = |p: &Package| -> Result<Vec<u8>, String> {
            let mut reader = p.reader(name).map_err(|e| e.to_string())?.ok_or("no part")?;
            let mut out = Vec::new();
            reader.read_to_end(&mut out).map_err(|e| e.to_string())?;
            Ok(out)
        };
        if thorough {
            assert_eq!(streamed(&memory), streamed(&over), "{name}");
        }
    }
    assert!(memory.same_content_except(&over, |_| false));
    assert!(memory.changed_parts(&over).is_empty());
    if thorough {
        assert_eq!(memory.save(), over.save());
    }
    true
}

#[test]
fn every_input_opens_over_its_file_as_from_its_bytes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut paths = Vec::new();
    for dir in [
        "crates/ooxml-oracle/cases/inputs",
        "crates/ooxml-oracle/host/inputs",
        "crates/ooxml-oracle/fixtures",
        "crates/ooxml-slides/tests/fixtures",
        "python/pptx-agent/tests/fixtures",
    ] {
        files(&root.join(dir), &mut paths);
    }
    paths.sort();
    assert!(paths.len() > 900, "{} packages", paths.len());
    let limits = Limits::default();
    let mut opened = 0;
    for (i, path) in paths.iter().enumerate() {
        let bytes = std::fs::read(path).unwrap();
        let file = std::fs::File::open(path).unwrap();
        // a save and a stream of every package cost the corpus twice over: every tenth
        if same_package(&bytes, Package::open_source(file, &limits), &limits, i % 10 == 0) {
            opened += 1;
        }
    }
    assert!(opened > 900, "{opened} packages opened");
}

fn zip(parts: &[(&str, &[u8], Method)]) -> Vec<u8> {
    let mut w = Writer::new();
    for (name, data, method) in parts {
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

const TYPES: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="bin" ContentType="application/octet-stream"/></Types>"#;
const RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://example.invalid/made-up" Target="data/notes.xml"/></Relationships>"#;

/// A made-up package: content types, relationships, a deflated part and a stored one.
fn made_up() -> Vec<u8> {
    zip(&[
        ("[Content_Types].xml", TYPES, Method::Deflated),
        ("_rels/.rels", RELS, Method::Deflated),
        (
            "data/notes.xml",
            b"<notes><n>made-up note</n></notes>",
            Method::Deflated,
        ),
        ("data/blob.bin", b"made-up bytes 0123456789", Method::Stored),
    ])
}

#[test]
fn damaged_packages_fail_alike() {
    let bytes = made_up();
    let limits = Limits::default();
    assert!(same_package(
        &bytes,
        Package::open_source(file_of(&bytes), &limits),
        &limits,
        true
    ));
    // every truncation and a flipped byte at every position, over bytes in memory and over
    // a file (every 7th, the file costs a write each)
    for cut in 0..bytes.len() {
        let short = &bytes[..cut];
        same_package(
            short,
            Package::open_source(InMemory(short.to_vec()), &limits),
            &limits,
            true,
        );
        let mut flipped = bytes.clone();
        flipped[cut] ^= 0x41;
        same_package(
            &flipped,
            Package::open_source(InMemory(flipped.clone()), &limits),
            &limits,
            true,
        );
        if cut % 7 == 0 {
            same_package(short, Package::open_source(file_of(short), &limits), &limits, true);
        }
    }
    // the limits refuse alike
    let mut tight = Limits::default();
    tight.zip.max_entries = 2;
    same_package(&bytes, Package::open_source(file_of(&bytes), &tight), &tight, true);
    assert!(Package::open_source(file_of(&bytes), &tight).is_err());
    let duplicate = zip(&[("a.xml", b"<a/>", Method::Stored), ("/a.xml", b"<b/>", Method::Stored)]);
    assert_eq!(
        Package::open_source(file_of(&duplicate), &limits).unwrap_err(),
        ooxml_opc::OpcError::DuplicatePart("a.xml".into())
    );
}

#[test]
fn one_package_over_a_file_reads_from_many_threads() {
    fn shared<T: Send + Sync>(_: &T) {}
    let text: Vec<u8> = (0..20_000)
        .flat_map(|i| format!("<r n=\"{i}\">made up</r>").into_bytes())
        .collect();
    let rows = [b"<rows>".as_slice(), &text, b"</rows>"].concat();
    let bytes = zip(&[
        ("[Content_Types].xml", TYPES, Method::Deflated),
        ("data/rows.xml", &rows, Method::Deflated),
        ("data/raw.bin", &[3u8; 200_000], Method::Stored),
    ]);
    let package = Package::open_source(file_of(&bytes), &Limits::default()).unwrap();
    shared(&package);
    std::thread::scope(|s| {
        for t in 0..8 {
            let (package, rows) = (&package, &rows);
            s.spawn(move || {
                for _ in 0..4 {
                    let part = if t % 2 == 0 { "data/rows.xml" } else { "data/raw.bin" };
                    let read = package.read(part).unwrap().unwrap();
                    if t % 2 == 0 {
                        assert_eq!(&read[..], &rows[..]);
                        assert!(package.tree(part).unwrap().is_some());
                    } else {
                        assert_eq!(&read[..], &[3u8; 200_000][..]);
                    }
                }
            });
        }
    });
}

/// The environment variable naming the package the child opens.
const CHILD: &str = "OOXML_OPC_SOURCE_MEMORY";

/// What the larger package holds beyond the smaller one.
const FILLER: usize = 200 << 20;

/// The most the larger package may add to the peak, MB: a part read, the central
/// directory, buffers -- far below the 200 MB a whole read would.
const MOST_MB: f64 = 16.0;

/// A made-up package on disk: [`made_up`]'s parts, then a stored attachment of `filler`
/// bytes written a piece at a time (its CRC-32 left 0: nothing reads it, and a test build
/// would spend most of its time summing it), then the central directory.
fn package_file(dir: &Path, name: &str, filler: usize) -> PathBuf {
    use std::io::Write;
    let small = ooxml_zip::Archive::read(Arc::from(made_up()), &Default::default()).unwrap();
    let mut w = Writer::new();
    for entry in small.entries() {
        w.copy(&small, entry).unwrap();
    }
    // the copied entries' records, their central records, then the end record (22 bytes,
    // no comment): the attachment's local record goes after the first, its central record
    // after the second
    let copied = w.finish(b"").unwrap();
    let at = copied.len();
    let directory_at = u32::from_le_bytes(copied[at - 6..at - 2].try_into().unwrap()) as usize;
    let count = small.entries().len() as u16;
    let (records, central) = (&copied[..directory_at], &copied[directory_at..at - 22]);
    let attachment = b"media/attachment.bin";
    let size = u32::try_from(filler).unwrap();
    let field = |v: &mut Vec<u8>, x: &[u8]| v.extend_from_slice(x);
    let mut local = Vec::new();
    field(&mut local, &0x0403_4b50u32.to_le_bytes());
    for x in [20u16, 0, 0, 0, 33] {
        field(&mut local, &x.to_le_bytes());
    }
    for x in [0u32, size, size] {
        field(&mut local, &x.to_le_bytes());
    }
    field(&mut local, &(attachment.len() as u16).to_le_bytes());
    field(&mut local, &0u16.to_le_bytes());
    field(&mut local, attachment);
    let mut record = Vec::new();
    field(&mut record, &0x0201_4b50u32.to_le_bytes());
    for x in [20u16, 20, 0, 0, 0, 33] {
        field(&mut record, &x.to_le_bytes());
    }
    for x in [0u32, size, size] {
        field(&mut record, &x.to_le_bytes());
    }
    for x in [attachment.len() as u16, 0, 0, 0, 0] {
        field(&mut record, &x.to_le_bytes());
    }
    field(&mut record, &0u32.to_le_bytes());
    field(&mut record, &(records.len() as u32).to_le_bytes());
    field(&mut record, attachment);
    let directory = records.len() + local.len() + filler;
    let mut end = Vec::new();
    field(&mut end, &0x0605_4b50u32.to_le_bytes());
    for x in [0u16, 0, count + 1, count + 1] {
        field(&mut end, &x.to_le_bytes());
    }
    field(&mut end, &((central.len() + record.len()) as u32).to_le_bytes());
    field(&mut end, &(directory as u32).to_le_bytes());
    field(&mut end, &0u16.to_le_bytes());
    let path = dir.join(name);
    let mut file = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    file.write_all(records).unwrap();
    file.write_all(&local).unwrap();
    let piece = vec![0x5au8; 1 << 20];
    let mut left = filler;
    while left > 0 {
        let n = left.min(piece.len());
        file.write_all(&piece[..n]).unwrap();
        left -= n;
    }
    file.write_all(central).unwrap();
    file.write_all(&record).unwrap();
    file.write_all(&end).unwrap();
    file.flush().unwrap();
    path
}

/// The peak resident memory, MB, of a child opening the package at `path` over its file;
/// `None` where this platform does not tell.
fn peak_of(path: &Path) -> Option<f64> {
    let exe = std::env::current_exe().unwrap();
    let args = [
        "--exact",
        "source::memory_child",
        "--ignored",
        "--nocapture",
        "--test-threads=1",
    ];
    if cfg!(target_os = "linux") {
        let out = Command::new(exe).args(args).env(CHILD, path).output().unwrap();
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
            .env(CHILD, path)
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
fn a_package_over_a_file_holds_what_it_reads_not_the_file() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("opc-source-memory-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let small = package_file(&dir, "small.zip", 1 << 10);
    let peaks = (peak_of(&small), {
        let large = package_file(&dir, "large.zip", FILLER);
        peak_of(&large)
    });
    let _ = std::fs::remove_dir_all(&dir);
    let (Some(small), Some(large)) = peaks else {
        println!("peak memory: not measured on this platform");
        return;
    };
    println!("peak memory: {small:.1} MB with a 1 KB attachment, {large:.1} MB with 200 MB");
    assert!(
        large - small < MOST_MB,
        "the 200 MB package took {:.1} MB more",
        large - small
    );
}

/// The child: opens the package `CHILD` names over its file and reads one small part, then
/// prints its peak resident memory (Linux). Does nothing unless `CHILD` is set.
#[test]
#[ignore = "run by a_package_over_a_file_holds_what_it_reads_not_the_file as its own process"]
fn memory_child() {
    let Ok(path) = std::env::var(CHILD) else {
        return;
    };
    let package = Package::open_source(std::fs::File::open(path).unwrap(), &Limits::default()).unwrap();
    let notes = package.read("data/notes.xml").unwrap().unwrap();
    assert_eq!(&notes[..], b"<notes><n>made-up note</n></notes>");
    assert_eq!(package.size("media/attachment.bin").map(|s| s > 1 << 9), Some(true));
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        if let Some(line) = status.lines().find(|l| l.starts_with("VmHWM:")) {
            println!("peak_kb {}", line.split_whitespace().nth(1).unwrap_or("0"));
        }
    }
}
