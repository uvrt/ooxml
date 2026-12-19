//! `Archive::open_source` over any `ReadAt`: bytes in memory (`InMemory`) and a file read the
//! same as `Archive::read` (every fixture, damaged archives, limits), through the entry
//! reader, `read_entry`, the stored data and a raw copy alike; an owned reader outlives the archive's other handles on
//! another thread; reading one entry reads that entry's data and no other. All the data is
//! made up.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_zip::{Archive, InMemory, Limits, Method, NewEntry, ReadAt, Writer, ZipError};
use std::io::{self, Read};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn archive(parts: &[(&str, &[u8], Method)]) -> Vec<u8> {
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
    w.finish(b"made-up comment").unwrap()
}

/// What was read before any error, and the `ZipError` the error holds.
fn drain(mut reader: impl Read, chunk: usize) -> (Vec<u8>, Option<ZipError>) {
    let (mut out, mut buf) = (Vec::new(), vec![0u8; chunk]);
    loop {
        match reader.read(&mut buf) {
            Ok(0) => return (out, None),
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(e) => {
                let held = e.get_ref().and_then(|e| e.downcast_ref::<ZipError>()).cloned();
                return (out, Some(held.unwrap_or_else(|| ZipError::Io(e.to_string()))));
            }
        }
    }
}

/// `source` (holding `bytes`) reads as `Archive::read` reads `bytes`: the same structure or
/// error, and each entry the same bytes or error through both readers. Returns the number of
/// entries.
fn same_as_memory<R: ReadAt + 'static>(bytes: &[u8], source: R, limits: &Limits) -> usize {
    let memory = Archive::read(Arc::from(bytes), limits);
    let (memory, source) = match (memory, Archive::open_source(source, limits)) {
        (Ok(m), Ok(s)) => (m, Arc::new(s)),
        (Err(m), Err(s)) => {
            assert_eq!(m, s);
            return 0;
        }
        (m, s) => panic!("in memory {:?}, from the source {:?}", m.err(), s.err()),
    };
    assert_eq!(format!("{:?}", memory.entries()), format!("{:?}", source.entries()));
    assert_eq!(memory.comment(), source.comment());
    for entry in memory.entries() {
        let name = &entry.meta().name;
        let owned = source.owned_reader(entry).map(|r| drain(r, 4096));
        let small = source.owned_reader(entry).map(|r| drain(r, 1000));
        assert_eq!(owned, small, "{name}");
        assert_eq!(memory.read_entry(entry), source.read_entry(entry), "{name}");
        assert_eq!(memory.stored_data(entry), source.stored_data(entry), "{name}");
        assert!(memory.same_stored(entry, &source, entry), "{name}");
        let copied = |archive: &Archive| {
            let mut w = Writer::new();
            w.copy(archive, entry).and_then(|()| w.finish(archive.comment()))
        };
        assert_eq!(copied(&memory), copied(&source), "{name}");
        assert_eq!(memory.header_copyable(entry), source.header_copyable(entry), "{name}");
        match (memory.read_entry(entry), owned) {
            (Ok(bytes), Ok((out, None))) => assert_eq!(bytes, out, "{name}"),
            (Err(e), Ok((out, Some(s)))) => {
                assert_eq!(e, s, "{name}");
                assert!(out.len() as u64 <= entry.meta().size, "{name}");
            }
            (Err(e), Err(s)) => assert_eq!(e, s, "{name}"),
            (m, s) => panic!("{name}: in memory {:?}, from the source {:?}", m.err(), s.err()),
        }
    }
    memory.entries().len()
}

fn packages(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            packages(&path, out);
        } else if path
            .extension()
            .is_some_and(|e| e == "docx" || e == "xlsx" || e == "zip")
        {
            out.push(path);
        }
    }
}

#[test]
fn every_fixture_reads_the_same_from_bytes() {
    let mut paths = Vec::new();
    for dir in ["crates/ooxml-zip/tests/vectors", "crates/ooxml-oracle/fixtures"] {
        packages(&Path::new(ROOT).join(dir), &mut paths);
    }
    assert!(paths.len() >= 20, "{} fixtures", paths.len());
    let mut entries = 0;
    for path in &paths {
        let bytes = std::fs::read(path).unwrap();
        // (from a file: file_archive.rs; the archive's code is the same for any source)
        entries += same_as_memory(&bytes, InMemory(bytes.clone()), &Limits::default());
    }
    assert!(entries > 200, "{entries} entries");
}

#[test]
fn damaged_archives_fail_alike() {
    let bytes = archive(&[
        ("a.xml", b"<a>made up</a>", Method::Deflated),
        ("b.bin", b"0123456789", Method::Stored),
    ]);
    let shared: Arc<[u8]> = Arc::from(&bytes[..]);
    assert_eq!(same_as_memory(&bytes, InMemory(shared), &Limits::default()), 2);
    // every truncation and a flipped byte at every position
    for cut in 0..bytes.len() {
        same_as_memory(&bytes[..cut], InMemory(bytes[..cut].to_vec()), &Limits::default());
        let mut flipped = bytes.clone();
        flipped[cut] ^= 0x41;
        same_as_memory(&flipped, InMemory(flipped.clone()), &Limits::default());
    }
    let refused = Archive::open_source(InMemory(&b"not a zip"[..]), &Limits::default()).unwrap_err();
    assert_eq!(refused, ZipError::NotZip);
}

/// `bytes` with a field of the first central record (at `at` within it) set to `value`.
fn central_field(mut bytes: Vec<u8>, at: usize, value: u32) -> Vec<u8> {
    let end = bytes.len() - 22 - b"made-up comment".len();
    let central = u32::from_le_bytes(bytes[end + 16..end + 20].try_into().unwrap()) as usize;
    bytes[central + at..central + at + 4].copy_from_slice(&value.to_le_bytes());
    bytes
}

#[test]
fn a_crc_mismatch_and_a_size_lie_are_errors() {
    let text = b"made-up value;".repeat(500);
    for method in [Method::Deflated, Method::Stored] {
        let honest = archive(&[("values.txt", &text, method)]);
        // the CRC-32, at byte 16 of the central record: all the data, then the error
        let bad_crc = central_field(honest.clone(), 16, 0x1234_5678);
        same_as_memory(&bad_crc, InMemory(bad_crc.clone()), &Limits::default());
        let a = Arc::new(Archive::open_source(InMemory(bad_crc), &Limits::default()).unwrap());
        let (read, error) = drain(a.owned_reader(&a.entries()[0]).unwrap(), 4096);
        assert_eq!(read, text);
        assert_eq!(
            error,
            Some(ZipError::Corrupt {
                name: "values.txt".into(),
                message: "bad CRC-32".into()
            })
        );
        // the uncompressed size, at byte 24: never more than the stated size is read
        let short = central_field(honest, 24, 3_000);
        same_as_memory(&short, InMemory(short.clone()), &Limits::default());
        let a = Arc::new(Archive::open_source(InMemory(short), &Limits::default()).unwrap());
        let (read, error) = drain(a.owned_reader(&a.entries()[0]).unwrap(), 4096);
        assert!(read.len() <= 3_000);
        assert!(matches!(error, Some(ZipError::Corrupt { .. })), "{error:?}");
    }
}

#[test]
fn bombs_are_refused_at_open() {
    let bytes = archive(&[("zeros", &vec![0u8; 3 << 20], Method::Deflated)]);
    for limits in [
        Limits {
            max_ratio: 100,
            ..Limits::default()
        },
        Limits {
            max_entry_size: 1 << 20,
            ..Limits::default()
        },
        Limits {
            max_total_size: 1 << 20,
            ..Limits::default()
        },
        Limits {
            max_entries: 0,
            ..Limits::default()
        },
    ] {
        let refused = Archive::open_source(InMemory(bytes.clone()), &limits).unwrap_err();
        assert!(matches!(refused, ZipError::Limit { .. }), "{refused:?}");
        same_as_memory(&bytes, InMemory(bytes.clone()), &limits);
    }
}

/// Bytes in memory that log every positioned read.
struct Logged {
    bytes: Vec<u8>,
    reads: Arc<Mutex<Vec<Range<u64>>>>,
}

impl ReadAt for Logged {
    fn len(&self) -> io::Result<u64> {
        Ok(self.bytes.len() as u64)
    }
    fn read_at(&self, buf: &mut [u8], at: u64) -> io::Result<usize> {
        let n = InMemory(&self.bytes[..]).read_at(buf, at)?;
        self.reads.lock().unwrap().push(at..at + n as u64);
        Ok(n)
    }
}

/// Where `entry`'s stored data lies in `memory`'s bytes.
fn data_range(memory: &Archive, index: usize) -> Range<u64> {
    let stored = memory.stored_data(&memory.entries()[index]).unwrap();
    let start = (stored.as_ptr() as usize - memory.bytes().unwrap().as_ptr() as usize) as u64;
    start..start + stored.len() as u64
}

#[test]
fn reading_one_entry_reads_no_other() {
    // made-up data that deflate cannot shrink past the ratio limit
    let mut x = 0x2545_f491_u32;
    let noise: Vec<u8> = (0..1 << 20)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            b'a' + (x % 26) as u8
        })
        .collect();
    let rows: Vec<u8> = (0..30_000)
        .flat_map(|i| format!("made-up row,{i}\n").into_bytes())
        .collect();
    let bytes = archive(&[
        ("noise.txt", &noise, Method::Deflated),
        ("rows.csv", &rows, Method::Deflated),
        ("raw.bin", &[9u8; 100_000], Method::Stored),
    ]);
    let memory = Archive::read(Arc::from(&bytes[..]), &Limits::default()).unwrap();
    let reads = Arc::new(Mutex::new(Vec::new()));
    let logged = Logged {
        bytes: bytes.clone(),
        reads: Arc::clone(&reads),
    };
    let source = Arc::new(Archive::open_source(logged, &Limits::default()).unwrap());
    assert!(source.bytes().is_none());
    let log = || std::mem::take(&mut *reads.lock().unwrap());
    let expected: [&[u8]; 3] = [&noise, &rows, &[9u8; 100_000]];
    for index in [1, 2, 0] {
        log();
        let (out, error) = drain(source.owned_reader(&source.entries()[index]).unwrap(), 8192);
        assert_eq!((out.as_slice(), error), (expected[index], None));
        let data = data_range(&memory, index);
        let entry_reads = log();
        assert!(!entry_reads.is_empty());
        for read in entry_reads {
            assert!(
                read.is_empty() || (data.start <= read.start && read.end <= data.end),
                "entry {index}: a read at {read:?}, its data at {data:?}"
            );
        }
    }
}

#[test]
fn an_owned_reader_outlives_the_archive_on_another_thread() {
    fn sendable<T: Send + 'static>(_: &T) {}
    let text = b"made-up paragraph text. ".repeat(10_000);
    let bytes = archive(&[("word/document.xml", &text, Method::Deflated)]);
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("source-archive-{}.zip", std::process::id()));
    std::fs::write(&path, &bytes).unwrap();
    let file = std::fs::File::open(&path).unwrap();
    std::fs::remove_file(&path).ok();
    let from_file = Arc::new(Archive::open_source(file, &Limits::default()).unwrap());
    let from_bytes = Arc::new(Archive::open_source(InMemory(Arc::<[u8]>::from(bytes)), &Limits::default()).unwrap());
    let readers = (
        from_file.owned_reader(&from_file.entries()[0]).unwrap(),
        from_bytes.owned_reader(&from_bytes.entries()[0]).unwrap(),
    );
    sendable(&readers);
    drop((from_file, from_bytes));
    let (a, b) = std::thread::spawn(move || (drain(readers.0, 777), drain(readers.1, 65_536)))
        .join()
        .unwrap();
    assert_eq!(a, (text.clone(), None));
    assert_eq!(b, (text, None));
}

/// A source that cannot say its length, or whose reads fail once it is opened.
struct Failing {
    bytes: Vec<u8>,
    len_fails: bool,
    reads_fail: Arc<AtomicBool>,
}

impl ReadAt for Failing {
    fn len(&self) -> io::Result<u64> {
        if self.len_fails {
            return Err(io::Error::other("made-up metadata failure"));
        }
        Ok(self.bytes.len() as u64)
    }
    fn read_at(&self, buf: &mut [u8], at: u64) -> io::Result<usize> {
        if self.reads_fail.load(Ordering::Relaxed) {
            return Err(io::Error::other("made-up read failure"));
        }
        InMemory(&self.bytes[..]).read_at(buf, at)
    }
}

#[test]
fn source_errors_pass_through() {
    let bytes = archive(&[("a.txt", &b"made-up text ".repeat(100), Method::Stored)]);
    let reads_fail = Arc::new(AtomicBool::new(false));
    let failing = |len_fails| Failing {
        bytes: bytes.clone(),
        len_fails,
        reads_fail: Arc::clone(&reads_fail),
    };
    let no_len = Archive::open_source(failing(true), &Limits::default()).unwrap_err();
    assert!(
        matches!(no_len, ZipError::Io(ref m) if m.contains("made-up metadata failure")),
        "{no_len:?}"
    );
    let a = Arc::new(Archive::open_source(failing(false), &Limits::default()).unwrap());
    reads_fail.store(true, Ordering::Relaxed);
    let mut reader = a.owned_reader(&a.entries()[0]).unwrap();
    let error = reader.read(&mut [0u8; 64]).unwrap_err();
    assert_eq!(error.to_string(), "made-up read failure");
}
