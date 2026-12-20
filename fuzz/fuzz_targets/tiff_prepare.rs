//! Any bytes prepared as a TIFF (its tags, strips or tiles, planes, and every compression
//! read: PackBits, LZW, Deflate, CCITT, JPEG) with small sides and tiles, then tiled: an
//! error or a record, never a panic; a record is a TIFF's, and every tile made lies within it.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_prepare::{prepare, Options, PictureFormat};

fuzz_target!(|data: &[u8]| {
    // the seeds are TIFFs; anything else is read as one
    let data = if data.starts_with(b"II*\0") || data.starts_with(b"MM\0*") {
        data.to_vec()
    } else {
        [b"II*\0".as_slice(), data].concat()
    };
    let options = Options {
        max_side: 16,
        tile: 24,
        overlap: 4,
        max_tiles: 8,
        formats: vec!["png".into()],
        ..Options::default()
    };
    let Ok(prepared) = prepare(&data[..], &options) else {
        return;
    };
    assert_eq!(prepared.format, PictureFormat::Tiff);
    let Ok(tiles) = prepared.tiles(&data[..]) else {
        return;
    };
    let (width, height) = prepared.source_pixels;
    for tile in tiles.flatten() {
        let region = tile.image.region;
        assert!(region.x + region.width <= width && region.y + region.height <= height);
    }
});
