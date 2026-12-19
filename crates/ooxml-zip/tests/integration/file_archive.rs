//! `Archive::open_source` over a file, the archive read where it lies: the same entries, bytes and errors as
//! `Archive::read` for the same bytes (every fixture, made-up ZIP64 archives, damaged
//! ones), and each entry streamed within its stated size, its CRC-32 checked. All the data
//! is made up.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_zip::{Archive, Limits, Method, NewEntry, Writer, ZipError};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

/// `bytes` in a file of their own.
fn file_of(bytes: &[u8]) -> File {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("file-archive-{}-{n}.zip", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let file = File::open(&path).unwrap();
    std::fs::remove_file(&path).ok();
    file
}

fn new_entry(name: &str, method: Method) -> NewEntry {
    NewEntry {
        name: name.into(),
        method,
        dos_time: 0,
        dos_date: 33,
        external_attr: 0,
        create_system: 3,
    }
}

fn archive(parts: &[(&str, &[u8], Method)]) -> Vec<u8> {
    let mut w = Writer::new();
    for (name, data, method) in parts {
        w.add(&new_entry(name, *method), data).unwrap();
    }
    w.finish(b"").unwrap()
}

/// The `ZipError` an entry reader's error holds.
fn zip_error(e: &std::io::Error) -> ZipError {
    e.get_ref()
        .and_then(|e| e.downcast_ref::<ZipError>())
        .cloned()
        .unwrap_or_else(|| ZipError::Io(e.to_string()))
}

/// Read an entry with buffers of `chunk` bytes: what was read before any error, and the
/// error.
fn stream(archive: &Arc<Archive>, index: usize, chunk: usize) -> (Vec<u8>, Option<ZipError>) {
    let entry = &archive.entries()[index];
    let mut reader = match archive.owned_reader(entry) {
        Ok(r) => r,
        Err(e) => return (Vec::new(), Some(e)),
    };
    let (mut out, mut buf) = (Vec::new(), vec![0u8; chunk]);
    loop {
        match reader.read(&mut buf) {
            Ok(0) => return (out, None),
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(e) => return (out, Some(zip_error(&e))),
        }
    }
}

/// `bytes` read both ways agree: the same structure or the same error, each entry the same
/// bytes or the same error. Returns the number of entries.
fn same_both_ways(bytes: &[u8], limits: &Limits) -> usize {
    let memory = Archive::read(Arc::from(bytes), limits);
    let file = Archive::open_source(file_of(bytes), limits);
    let (memory, file) = match (memory, file) {
        (Ok(m), Ok(f)) => (m, Arc::new(f)),
        (Err(m), Err(f)) => {
            assert_eq!(m, f);
            return 0;
        }
        (m, f) => panic!("in memory {:?}, from the file {:?}", m.err(), f.err()),
    };
    assert_eq!(format!("{:?}", memory.entries()), format!("{:?}", file.entries()));
    assert_eq!(memory.comment(), file.comment());
    for (i, entry) in memory.entries().iter().enumerate() {
        let (streamed, error) = stream(&file, i, 4096);
        match memory.read_entry(entry) {
            Ok(bytes) => {
                assert_eq!(error, None, "{}", entry.meta().name);
                assert_eq!(bytes, streamed, "{}", entry.meta().name);
            }
            Err(e) => assert_eq!(Some(e), error, "{}", entry.meta().name),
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
            .is_some_and(|e| e == "docx" || e == "pptx" || e == "xlsx" || e == "zip")
        {
            out.push(path);
        }
    }
}

#[test]
fn every_fixture_reads_the_same_from_its_file() {
    let mut paths = Vec::new();
    for dir in [
        "crates/ooxml-zip/tests/vectors",
        "crates/ooxml-oracle/fixtures",
        "python/pptx-agent/tests/fixtures",
    ] {
        packages(&Path::new(ROOT).join(dir), &mut paths);
    }
    assert!(paths.len() >= 40, "{} fixtures", paths.len());
    let entries: usize = paths
        .iter()
        .map(|p| same_both_ways(&std::fs::read(p).unwrap(), &Limits::default()))
        .sum();
    assert!(entries > 400, "{entries} entries");
}

#[test]
fn stored_and_deflated_entries_stream() {
    let text = b"made-up row,42\n".repeat(20_000);
    let bytes = archive(&[
        ("rows.csv", &text, Method::Deflated),
        ("raw.bin", &[7u8; 70_000], Method::Stored),
        ("empty.json", b"", Method::Deflated),
        ("dir/", b"", Method::Stored),
    ]);
    assert_eq!(same_both_ways(&bytes, &Limits::default()), 4);
    let file = Arc::new(Archive::open_source(file_of(&bytes), &Limits::default()).unwrap());
    // any buffer size gives the same bytes
    for chunk in [1, 7, 65_536, 1 << 20] {
        assert_eq!(stream(&file, 0, chunk), (text.clone(), None));
        assert_eq!(stream(&file, 1, chunk), (vec![7u8; 70_000], None));
    }
    // a reader is done after its end
    let mut reader = file.owned_reader(&file.entries()[2]).unwrap();
    let mut out = Vec::new();
    reader.read_to_end(&mut out).unwrap();
    assert_eq!(reader.read(&mut [0u8; 8]).unwrap(), 0);
}

fn put(v: &mut Vec<u8>, bytes: &[u8]) {
    v.extend_from_slice(bytes);
}

/// A made-up archive of one entry written with ZIP64 records throughout: sizes and offset
/// in the ZIP64 extra fields, the ZIP64 end of central directory record and locator.
fn zip64(name: &str, data: &[u8], method: Method) -> Vec<u8> {
    // the entry's stored data and CRC-32, as the crate's writer makes them
    let plain = Archive::read(Arc::from(archive(&[(name, data, method)])), &Limits::default()).unwrap();
    let e = &plain.entries()[0];
    let (stored, crc) = (plain.stored_data(e).unwrap().to_vec(), e.meta().crc32);
    let (size, compressed) = (data.len() as u64, stored.len() as u64);
    let n = name.len() as u16;
    let mut z = Vec::new();
    put(&mut z, &0x0403_4b50u32.to_le_bytes());
    for x in [45u16, 0, method.code(), 0, 33] {
        put(&mut z, &x.to_le_bytes());
    }
    for x in [crc, u32::MAX, u32::MAX] {
        put(&mut z, &x.to_le_bytes());
    }
    for x in [n, 20, 1, 16] {
        put(&mut z, &x.to_le_bytes());
    }
    // (the name comes before the extra field)
    z.splice(30..30, name.bytes());
    put(&mut z, &size.to_le_bytes());
    put(&mut z, &compressed.to_le_bytes());
    put(&mut z, &stored);
    let central = z.len() as u64;
    put(&mut z, &0x0201_4b50u32.to_le_bytes());
    for x in [45u16, 45, 0, method.code(), 0, 33] {
        put(&mut z, &x.to_le_bytes());
    }
    for x in [crc, u32::MAX, u32::MAX] {
        put(&mut z, &x.to_le_bytes());
    }
    for x in [n, 28, 0, 0, 0] {
        put(&mut z, &x.to_le_bytes());
    }
    for x in [0u32, u32::MAX] {
        put(&mut z, &x.to_le_bytes());
    }
    put(&mut z, name.as_bytes());
    for x in [1u16, 24] {
        put(&mut z, &x.to_le_bytes());
    }
    for x in [size, compressed, 0] {
        put(&mut z, &x.to_le_bytes());
    }
    let end64 = z.len() as u64;
    let dir_size = end64 - central;
    put(&mut z, &0x0606_4b50u32.to_le_bytes());
    put(&mut z, &44u64.to_le_bytes());
    for x in [45u16, 45] {
        put(&mut z, &x.to_le_bytes());
    }
    for x in [0u32, 0] {
        put(&mut z, &x.to_le_bytes());
    }
    for x in [1u64, 1, dir_size, central] {
        put(&mut z, &x.to_le_bytes());
    }
    put(&mut z, &0x0706_4b50u32.to_le_bytes());
    put(&mut z, &0u32.to_le_bytes());
    put(&mut z, &end64.to_le_bytes());
    put(&mut z, &1u32.to_le_bytes());
    put(&mut z, &0x0605_4b50u32.to_le_bytes());
    for x in [0u16, 0, u16::MAX, u16::MAX] {
        put(&mut z, &x.to_le_bytes());
    }
    for x in [u32::MAX, u32::MAX] {
        put(&mut z, &x.to_le_bytes());
    }
    put(&mut z, &0u16.to_le_bytes());
    z
}

#[test]
fn zip64_entries_stream() {
    let data = b"{\"made_up\": [1, 2, 3]}\n".repeat(5_000);
    for method in [Method::Stored, Method::Deflated] {
        let bytes = zip64("export.json", &data, method);
        assert_eq!(same_both_ways(&bytes, &Limits::default()), 1);
        let file = Arc::new(Archive::open_source(file_of(&bytes), &Limits::default()).unwrap());
        assert_eq!(file.entries()[0].meta().size, data.len() as u64);
        assert_eq!(stream(&file, 0, 1000), (data.clone(), None));
    }
}

#[test]
fn bombs_are_refused_before_reading() {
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
            max_entries: 0,
            ..Limits::default()
        },
    ] {
        let refused = Archive::open_source(file_of(&bytes), &limits).unwrap_err();
        assert!(matches!(refused, ZipError::Limit { .. }), "{refused:?}");
        same_both_ways(&bytes, &limits);
    }
    let not_zip = Archive::open_source(file_of(b"not a zip"), &Limits::default()).unwrap_err();
    assert_eq!(not_zip, ZipError::NotZip);
    assert_eq!(
        Archive::open_source(file_of(b""), &Limits::default()).unwrap_err(),
        ZipError::NotZip
    );
}

/// `bytes` with a field of the first central record (at `at` within it) set to `value`.
fn central_field(mut bytes: Vec<u8>, at: usize, value: u32) -> Vec<u8> {
    let end = bytes.len() - 22;
    let central = u32::from_le_bytes(bytes[end + 16..end + 20].try_into().unwrap()) as usize;
    bytes[central + at..central + at + 4].copy_from_slice(&value.to_le_bytes());
    bytes
}

#[test]
fn size_lies_stop_at_the_stated_size() {
    let text = b"made-up line\n".repeat(1_000);
    for method in [Method::Deflated, Method::Stored] {
        let honest = archive(&[("lines.txt", &text, method)]);
        for stated in [5_000u32, 20_000] {
            // the uncompressed size, at byte 24 of the central record
            let lying = central_field(honest.clone(), 24, stated);
            same_both_ways(&lying, &Limits::default());
            let file = Arc::new(Archive::open_source(file_of(&lying), &Limits::default()).unwrap());
            let (read, error) = stream(&file, 0, 4096);
            assert!(read.len() <= stated as usize);
            assert!(matches!(error, Some(ZipError::Corrupt { .. })), "{error:?}");
        }
    }
}

#[test]
fn a_crc_mismatch_is_an_error_at_the_end() {
    let text = b"made-up value;".repeat(500);
    for method in [Method::Deflated, Method::Stored] {
        // the CRC-32, at byte 16 of the central record
        let bytes = central_field(archive(&[("values.txt", &text, method)]), 16, 0x1234_5678);
        same_both_ways(&bytes, &Limits::default());
        let file = Arc::new(Archive::open_source(file_of(&bytes), &Limits::default()).unwrap());
        let (read, error) = stream(&file, 0, 4096);
        assert_eq!(read, text, "all the data is read before the check");
        match error {
            Some(ZipError::Corrupt { name, message }) => {
                assert_eq!((name.as_str(), message.as_str()), ("values.txt", "bad CRC-32"));
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn damaged_archives_fail_alike() {
    let bytes = archive(&[
        ("a.xml", b"<a>made up</a>", Method::Deflated),
        ("b.bin", b"0123456789", Method::Stored),
    ]);
    // every truncation and a flipped byte at every position: both readers agree
    for cut in 0..bytes.len() {
        same_both_ways(&bytes[..cut], &Limits::default());
        let mut flipped = bytes.clone();
        flipped[cut] ^= 0x41;
        same_both_ways(&flipped, &Limits::default());
    }
    // other methods and encryption are refused by `reader`, as by `read_entry`
    let other = central_field(bytes.clone(), 8, 0x0000_0063 << 16);
    let encrypted = central_field(bytes, 8, 0x0008_0001);
    for b in [other, encrypted] {
        let file = Arc::new(Archive::open_source(file_of(&b), &Limits::default()).unwrap());
        assert!(matches!(stream(&file, 0, 16).1, Some(ZipError::Unsupported(_))));
        same_both_ways(&b, &Limits::default());
    }
}
