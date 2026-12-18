//! A picture's tile grid: for any size and options, a planned grid covers the picture
//! exactly (spans from 0 to the side, no gaps, each within the tile), its count within
//! `max_tiles`, and its source regions end at the source's sides.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_prepare::Grid;

fuzz_target!(|data: &[u8]| {
    let number = |at: usize| {
        data.get(at..at + 4)
            .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (width, height) = (number(0), number(4));
    let (tile, overlap, max_tiles) = (number(8) % 4096, number(12) % 4096, number(16) % 10_000);
    let Some(grid) = Grid::plan(width, height, tile, overlap, max_tiles) else {
        return;
    };
    assert!(grid.len() <= max_tiles as usize);
    for (spans, side) in [(&grid.columns, grid.scaled.0), (&grid.rows, grid.scaled.1)] {
        assert_eq!(spans.first().map(|s| s.start), Some(0));
        assert_eq!(spans.last().map(|s| s.end()), Some(side));
        assert!(spans
            .windows(2)
            .all(|p| p[1].start <= p[0].end() && p[1].start > p[0].start));
        assert!(spans.iter().all(|s| s.len > 0 && s.len <= tile));
    }
    let last = grid.source_region(grid.rows.len() - 1, grid.columns.len() - 1);
    assert_eq!(last.map(|r| (r.x + r.width, r.y + r.height)), Some((width, height)));
});
