//! Marked reads against whole reads of made-up entries: the same bytes, the same refusals,
//! and every range read again equal to the whole entry's.

use crate::{Archive, Limits, Method, NewEntry, Writer, MARK_EVERY};
use ooxml_base::held::SHEET_ROWS;
use std::io::Read;
use std::sync::Arc;

fn entry(name: &str, method: Method) -> NewEntry {
    NewEntry {
        name: name.into(),
        method,
        dos_time: 0,
        dos_date: 33,
        external_attr: 0,
        create_system: 3,
    }
}

/// Rows of made-up text, about `len` bytes: varied enough to deflate in many blocks.
fn text(len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len + 64);
    let mut n: u64 = 7;
    while out.len() < len {
        n = n
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        out.extend_from_slice(format!("<row r=\"{}\"><c><v>{}</v></c></row>", out.len(), n >> 40).as_bytes());
    }
    out
}

fn archive(data: &[u8], method: Method) -> Arc<Archive> {
    let mut w = Writer::new();
    w.add(&entry("a.xml", method), data).unwrap();
    Arc::new(Archive::read(Arc::from(w.finish(b"").unwrap()), &Limits::default()).unwrap())
}

/// The archive [`archive`] makes, written to a file and opened over it: read by position.
fn archive_on_file(data: &[u8], method: Method) -> Arc<Archive> {
    let mut w = Writer::new();
    w.add(&entry("a.xml", method), data).unwrap();
    let path = std::env::temp_dir().join(format!("ooxml-zip-marks-{}-{method:?}.zip", std::process::id()));
    std::fs::write(&path, w.finish(b"").unwrap()).unwrap();
    let file = std::fs::File::open(&path).unwrap();
    // (the open file is read on after its name is gone, on unix; elsewhere it is left)
    let _ = std::fs::remove_file(&path);
    let a = Archive::open_source(file, &Limits::default()).unwrap();
    assert!(a.bytes().is_none());
    Arc::new(a)
}

#[test]
fn a_marked_read_is_the_entry_and_its_ranges_read_again_are_its_bytes() {
    let data = text(3 * MARK_EVERY + 12_345);
    for (method, on_file) in [
        (Method::Deflated, false),
        (Method::Stored, false),
        (Method::Deflated, true),
        (Method::Stored, true),
    ] {
        let a = if on_file {
            archive_on_file(&data, method)
        } else {
            archive(&data, method)
        };
        let (mut reader, marks) = a.marked_reader(&a.entries()[0], &SHEET_ROWS).unwrap();
        assert!(!marks.ready());
        assert!(
            marks.ranges().read_into(0..1, &mut Vec::new()).is_err(),
            "not before the end"
        );
        let mut read = Vec::new();
        // small reads, as a scan reads
        let mut buf = [0u8; 1000];
        loop {
            let n = reader.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            read.extend_from_slice(&buf[..n]);
        }
        assert_eq!(read, data);
        assert!(marks.ready());
        let (count, bytes) = marks.held();
        match method {
            Method::Deflated => assert!((3..=4).contains(&count) && bytes > count * 32_768, "{count}"),
            _ => assert_eq!(count, 0),
        }
        let len = data.len() as u64;
        let ranges = [
            len - 10..len,
            0..5,
            MARK_EVERY as u64 - 3..MARK_EVERY as u64 + 40_000,
            700_000..700_100,
            5..5,
            1_400_000..1_400_001,
            100..70_000,
        ];
        let read = marks.read(&ranges).unwrap();
        for (range, got) in ranges.iter().zip(&read) {
            assert_eq!(got[..], data[range.start as usize..range.end as usize], "{range:?}");
        }
        // one reader, ranges in order and out of it
        let mut ranges_reader = marks.ranges();
        for range in [10..20, 30..40, 1_500_000..1_500_010, 15..25u64] {
            let mut got = Vec::new();
            ranges_reader.read_into(range.clone(), &mut got).unwrap();
            assert_eq!(got[..], data[range.start as usize..range.end as usize]);
        }
        assert!(marks.read(&[0..1, len..len + 1]).is_err());
    }
}

#[test]
fn a_damaged_entry_is_refused_as_a_whole_read_refuses_it_and_gets_no_marks() {
    let data = text(200_000);
    let a = archive(&data, Method::Stored);
    let mut bytes = a.bytes().unwrap().to_vec();
    let at = bytes.windows(data.len()).position(|w| w == &data[..]).unwrap() + 1000;
    bytes[at] ^= 1;
    let a = Arc::new(Archive::read(Arc::from(bytes), &Limits::default()).unwrap());
    let entry = &a.entries()[0];
    let (mut reader, marks) = a.marked_reader(entry, &SHEET_ROWS).unwrap();
    let error = reader.read_to_end(&mut Vec::new()).unwrap_err();
    assert_eq!(error.to_string(), a.read_entry(entry).unwrap_err().to_string());
    assert!(!marks.ready());
    // deflated data cut short
    let a = archive(&data, Method::Deflated);
    let entry = &a.entries()[0];
    let mut bytes = a.bytes().unwrap().to_vec();
    let start = entry.data().start;
    for b in &mut bytes[start + 100..start + 400] {
        *b = 0xff;
    }
    let a = Arc::new(Archive::read(Arc::from(bytes), &Limits::default()).unwrap());
    let entry = &a.entries()[0];
    let (mut reader, marks) = a.marked_reader(entry, &SHEET_ROWS).unwrap();
    assert!(reader.read_to_end(&mut Vec::new()).is_err());
    assert!(a.read_entry(entry).is_err());
    assert!(!marks.ready());
}

/// An archive of one deflated entry, "ab", whose data is `block`.
fn archive_of_block(block: &[u8]) -> Arc<Archive> {
    let mut bytes = archive(block, Method::Stored).bytes().unwrap().to_vec();
    let central = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    // (the method, the CRC-32 and the size, in the entry's header and in the directory)
    for (method, crc, size) in [(8, 14, 22), (central + 10, central + 16, central + 24)] {
        bytes[method] = 8;
        bytes[crc..crc + 4].copy_from_slice(&0x9e83_486d_u32.to_le_bytes());
        bytes[size..size + 4].copy_from_slice(&2_u32.to_le_bytes());
    }
    Arc::new(Archive::read(Arc::from(bytes), &Limits::default()).unwrap())
}

#[test]
fn an_incomplete_code_is_refused_as_a_whole_read_refuses_it() {
    // a block that writes "ab" and names one distance code it never uses, one bit long (which
    // the format allows) and two bits long (an incomplete code, which zlib refuses)
    let block = |last| [5, 192, 1, 9, 0, 0, 0, 128, 160, 173, 213, 255, 15, last, 3];
    for (last, reads) in [(137, true), (133, false)] {
        let a = archive_of_block(&block(last));
        let entry = &a.entries()[0];
        let mut read = Vec::new();
        let (mut reader, marks) = a.marked_reader(entry, &SHEET_ROWS).unwrap();
        let marked = reader.read_to_end(&mut read).map(|_| read).map_err(|e| e.to_string());
        assert_eq!(marked, a.read_entry(entry).map_err(|e| e.to_string()));
        assert_eq!((marked.is_ok(), marks.ready()), (reads, reads));
    }
}
