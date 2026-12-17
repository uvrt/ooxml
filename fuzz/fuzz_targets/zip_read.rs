//! ZIP reading within limits: no input panics or inflates past an entry's stated size, and
//! an archive copied raw entry by entry reads back with the same entries; the MS-FSSHTTPD
//! chunks of any input cover it in order, without gaps. The input read from a file
//! (`FileArchive`) gives the same structure or error, and each entry streams to the same
//! bytes or error.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_zip::chunks::Chunking;
use ooxml_zip::{Archive, FileArchive, Limits, Writer, ZipError};
use std::io::Read;
use std::sync::Arc;

/// `data` read from a file of this process: the same as in memory.
fn same_from_file(data: &[u8], limits: &Limits, memory: &Result<Archive, ZipError>) {
    let path = std::env::temp_dir().join(format!("ooxml-fuzz-zip-{}", std::process::id()));
    std::fs::write(&path, data).expect("a temporary file");
    let file = FileArchive::open(std::fs::File::open(&path).expect("the temporary file"), limits);
    let (memory, file) = match (memory, file) {
        (Ok(m), Ok(f)) => (m, f),
        (Err(m), Err(f)) => return assert_eq!(*m, f),
        (m, f) => panic!("in memory {:?}, from a file {:?}", m.as_ref().err(), f.err()),
    };
    assert_eq!(format!("{:?}", memory.entries()), format!("{:?}", file.entries()));
    assert_eq!(memory.comment(), file.comment());
    for entry in memory.entries() {
        let streamed = file.reader(entry).map(|mut r| {
            let mut out = Vec::new();
            let read = r.read_to_end(&mut out);
            (
                out,
                read.err().and_then(|e| e.into_inner()?.downcast::<ZipError>().ok()),
            )
        });
        match (memory.read_entry(entry), streamed) {
            (Ok(bytes), Ok((out, None))) => assert_eq!(bytes, out),
            (Err(e), Ok((out, Some(f)))) => {
                assert_eq!(e, *f);
                assert!(out.len() as u64 <= entry.meta().size);
            }
            (Err(e), Err(f)) => assert_eq!(e, f),
            (m, f) => panic!("in memory {:?}, from a file {:?}", m.err(), f.err()),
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
