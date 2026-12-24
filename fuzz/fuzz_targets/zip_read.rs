//! ZIP reading within limits: no input panics or inflates past an entry's stated size, and
//! an archive copied raw entry by entry reads back with the same entries; the MS-FSSHTTPD
//! chunks of any input cover it in order, without gaps. The input read where it lies
//! (`Archive::open_source` over a file, or over bytes in memory) gives the same structure or
//! error, and each entry streams to the same bytes or error, reads whole to the same bytes or
//! error, and copies raw to the same bytes.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_zip::chunks::Chunking;
use ooxml_zip::{Archive, InMemory, Limits, Writer, ZipError};
use std::io::Read;
use std::sync::Arc;

/// `data` read from a file of this process: the same as in memory.
fn same_from_file(data: &[u8], limits: &Limits, memory: &Result<Archive, ZipError>) {
    let path = std::env::temp_dir().join(format!("ooxml-fuzz-zip-{}", std::process::id()));
    std::fs::write(&path, data).expect("a temporary file");
    let file = Archive::open_source(std::fs::File::open(&path).expect("the temporary file"), limits);
    same_from_source(memory, file);
}

/// `data` read where it lies in memory: the same as `Archive::read`.
fn same_from_bytes(data: &[u8], limits: &Limits, memory: &Result<Archive, ZipError>) {
    same_from_source(memory, Archive::open_source(InMemory(data.to_vec()), limits));
}

/// What a reader gives: its bytes, and the `ZipError` its error holds.
fn drain(mut r: impl Read) -> (Vec<u8>, Option<ZipError>) {
    let mut out = Vec::new();
    let read = r.read_to_end(&mut out);
    (
        out,
        read.err()
            .and_then(|e| e.into_inner()?.downcast::<ZipError>().ok().map(|e| *e)),
    )
}

fn same_from_source(memory: &Result<Archive, ZipError>, source: Result<Archive, ZipError>) {
    let (memory, source) = match (memory, source) {
        (Ok(m), Ok(s)) => (m, Arc::new(s)),
        (Err(m), Err(s)) => return assert_eq!(*m, s),
        (m, s) => panic!("in memory {:?}, from the source {:?}", m.as_ref().err(), s.err()),
    };
    assert_eq!(format!("{:?}", memory.entries()), format!("{:?}", source.entries()));
    assert_eq!(memory.comment(), source.comment());
    for entry in memory.entries() {
        let streamed = source.owned_reader(entry).map(drain);
        assert_eq!(memory.read_entry(entry), source.read_entry(entry));
        assert_eq!(memory.stored_data(entry), source.stored_data(entry));
        assert_eq!(memory.header_copyable(entry), source.header_copyable(entry));
        let copied = |archive: &Archive| {
            let mut w = Writer::new();
            w.copy(archive, entry).and_then(|()| w.finish(archive.comment()))
        };
        assert_eq!(copied(memory), copied(&source));
        match (memory.read_entry(entry), streamed) {
            (Ok(bytes), Ok((out, None))) => assert_eq!(bytes, out),
            (Err(e), Ok((out, Some(s)))) => {
                assert_eq!(e, s);
                assert!(out.len() as u64 <= entry.meta().size);
            }
            (Err(e), Err(s)) => assert_eq!(e, s),
            (m, s) => panic!("in memory {:?}, from the source {:?}", m.err(), s.err()),
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let chunking = Chunking::of(data, &mut |out: &mut [u8]| out.fill(0));
    let mut at = 0;
    for chunk in chunking.chunks() {
        assert_eq!(chunk.range.start, at);
        at = chunk.range.end;
    }
    assert_eq!(at, data.len());
    let limits = Limits {
        max_total_size: 1 << 24,
        max_entry_size: 1 << 22,
        ..Limits::default()
    };
    let read = Archive::read(Arc::from(data), &limits);
    same_from_file(data, &limits, &read);
    same_from_bytes(data, &limits, &read);
    let Ok(archive) = read else { return };
    let mut copy = Writer::new();
    for entry in archive.entries() {
        if let Ok(bytes) = archive.read_entry(entry) {
            assert_eq!(bytes.len() as u64, entry.meta().size);
        }
        if copy.copy(&archive, entry).is_err() {
            return;
        }
    }
    let Ok(copied) = copy.finish(archive.comment()) else {
        return;
    };
    let again = Archive::read(Arc::from(copied), &limits).expect("a raw copy reads back");
    assert_eq!(again.entries().len(), archive.entries().len());
});
