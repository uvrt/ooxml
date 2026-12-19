//! Decodes a JPEG with [`JpegReader`] to raw RGB rows, for tools/jpeg_vs_pillow.py (a local
//! comparison with libjpeg-turbo through Pillow; never run in CI):
//!
//!     cargo run --release -p ooxml-prepare --example jpeg_decode -- IN.jpg 1|2|4|8 OUT.rgb
//!
//! Prints its size and the decode's seconds as JSON.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ooxml_prepare::JpegReader;
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, input, denominator, output] = args.as_slice() else {
        eprintln!("usage: jpeg_decode IN.jpg 1|2|4|8 OUT.rgb");
        std::process::exit(2);
    };
    let start = std::time::Instant::now();
    let file = std::fs::File::open(input).unwrap();
    let mut reader = JpegReader::open(file, denominator.parse().unwrap()).unwrap();
    let mut out = std::io::BufWriter::new(std::fs::File::create(output).unwrap());
    let mut row = Vec::new();
    while reader.next_row(&mut row).unwrap() {
        let rgb: Vec<u8> = row
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[r, g, b, _]| [r, g, b])
            .collect();
        out.write_all(&rgb).unwrap();
    }
    out.flush().unwrap();
    let (width, height) = reader.size();
    println!(
        "{{\"width\": {width}, \"height\": {height}, \"seconds\": {:.4}}}",
        start.elapsed().as_secs_f64()
    );
}
