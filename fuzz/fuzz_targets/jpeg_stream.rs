//! Any bytes read by the streaming JPEG reader at a scale from the first byte, row by row: an
//! error or rows of its size, never a panic; it holds no more than about two MCU rows of
//! component samples, whatever the header says.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_prepare::JpegReader;

fuzz_target!(|data: &[u8]| {
    let Some((&scale, jpeg)) = data.split_first() else {
        return;
    };
    let Ok(mut reader) = JpegReader::open(jpeg, 1 << (scale % 4)) else {
        return;
    };
    let (width, height) = reader.size();
    let source = reader.source_size().0 as usize;
    // 4 components x 66 rows (two MCU rows of up to 32, and one above) of the padded width,
    // and the output lines; twice that for the vectors' growth
    let most = 2 * (4 * 66 * (source + 32) + 4 * (source + 16));
    let mut row = Vec::new();
    let mut rows = 0;
    while let Ok(true) = reader.next_row(&mut row) {
        assert_eq!(row.len(), width as usize * 4);
        assert!(reader.held_bytes() <= most, "{} > {most}", reader.held_bytes());
        rows += 1;
    }
    assert!(rows <= height);
});
