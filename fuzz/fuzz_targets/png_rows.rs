//! Any bytes prepared as a picture (a PNG's rows, a GIF, a BMP, a lossless JPEG decoded
//! whole...) with small sides and tiles, then tiled: an error or a record, never a panic;
//! every tile made lies within the picture.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_prepare::{prepare, Options};

fuzz_target!(|data: &[u8]| {
    let options = Options {
        max_side: 16,
        tile: 24,
        overlap: 4,
        max_tiles: 8,
        min_detail: Some(0.1),
        formats: vec!["png".into()],
        ..Options::default()
    };
    let Ok(prepared) = prepare(data, &options) else {
        return;
    };
    let Ok(tiles) = prepared.tiles(data) else {
        return;
    };
    let (width, height) = prepared.source_pixels;
    for tile in tiles.flatten() {
        let region = tile.image.region;
        assert!(region.x + region.width <= width && region.y + region.height <= height);
    }
});
