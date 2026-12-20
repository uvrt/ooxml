//! Any bytes read by the JPEG reader at a scale from the first byte, row by row, a pass of a
//! JPEG read in passes (progressive) keeping a budget from the second: an error or rows of its
//! size, never a panic; it holds no more than about two MCU rows of component samples, plus
//! for one read in passes its band of coefficients (the budget, one MCU row's, or a 64th of
//! them), its nonzero history (within MAX_HISTORY_BYTES) and its index of where each band is,
//! whatever the header says. A lossless JPEG is refused here (prepare decodes it whole:
//! png_rows).
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_prepare::{JpegReader, MAX_HISTORY_BYTES};

fuzz_target!(|data: &[u8]| {
    let Some((&[scale, budget], jpeg)) = data.split_first_chunk::<2>() else {
        return;
    };
    let Ok(mut reader) = JpegReader::open(jpeg, 1 << (scale % 4)) else {
        return;
    };
    let pass_bytes = 1usize << (budget % 24);
    reader.set_pass_bytes(pass_bytes);
    let (width, height) = reader.size();
    let source = reader.source_size().0 as usize;
    // 4 components x 66 rows (two MCU rows of up to 32, and one above) of the padded width,
    // and the output lines; twice that for the vectors' growth
    let rows = 2 * (4 * 66 * (source + 32) + 4 * (source + 16));
    // an MCU row's coefficients: at most 10 blocks of 64 an MCU, an MCU at least 8 pixels across
    let mcu_row = (source + 32).div_ceil(8) * 10 * 64 * 2;
    // a band: the budget or an MCU row, or 1/64 of the coefficients (at most 128 bytes a block,
    // the blocks within MAX_HISTORY_BYTES / 8); the history; the index (1000 scans x 64 bands)
    let band = pass_bytes.max(mcu_row) + MAX_HISTORY_BYTES / 8 * 128 / 64;
    let most = rows + 2 * band + MAX_HISTORY_BYTES + (4 << 20);
    let mut row = Vec::new();
    let mut made = 0;
    while let Ok(true) = reader.next_row(&mut row) {
        assert_eq!(row.len(), width as usize * 4);
        assert!(reader.held_bytes() <= most, "{} > {most}", reader.held_bytes());
        made += 1;
    }
    assert!(made <= height);
});
