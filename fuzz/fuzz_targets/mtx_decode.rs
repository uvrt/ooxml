//! MicroType Express: no compressed payload panics the decoder (LZCOMP, the three streams,
//! the glyph and CVT transforms, the rebuilt sfnt), and what it decodes to is read into a
//! measure table.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_fonts::{decode_mtx, metrics_from_faces};

fuzz_target!(|data: &[u8]| {
    if let Ok(font) = decode_mtx(data) {
        let _ = metrics_from_faces("fuzz", &[((false, false), &font)]);
    }
});
