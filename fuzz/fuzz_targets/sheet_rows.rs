//! The plain pass over a sheet part's rows against the token pass (efficiency E3, part 2): for
//! any input, the plain pass declines it or finds what the token pass finds -- the same
//! pieces, keys, spans, skeleton and notes of the cells -- and the facts told from those notes
//! are those the whole pass finds (used range, array blocks, missing strings and the facts
//! outside `sheetData`), a shared-string table of 0 to 7 items (picked by the first byte)
//! ([`ooxml_sheets::probe::plain_rows_agree`]).
//! The first byte picks the form: even, the rest is put between `sheetData`'s tags of a
//! made-up sheet (the rows fuzzed, the part around them plain); odd, the rest is the whole
//! part. Seeded with the repository's XML parts (rust.yml's fuzz job).
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_sheets::probe::plain_rows_agree;
use ooxml_xml::Limits;

const HEAD: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:x14ac="http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac"><dimension ref="A1"/><sheetData>"#;
const TAIL: &[u8] = br#"</sheetData><mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells></worksheet>"#;

fuzz_target!(|data: &[u8]| {
    let [mode, input @ ..] = data else {
        return;
    };
    let part = if mode % 2 == 0 {
        [HEAD, input, TAIL].concat()
    } else {
        input.to_vec()
    };
    // a tight node limit now and then, so the limits are fuzzed too
    let limits = if mode % 7 == 3 {
        Limits {
            max_nodes: 64,
            max_depth: 8,
            ..Limits::default()
        }
    } else {
        Limits::default()
    };
    let strings = usize::from(mode >> 5);
    if let Err(difference) = plain_rows_agree(&part, &limits, strings) {
        panic!("{difference}");
    }
});
