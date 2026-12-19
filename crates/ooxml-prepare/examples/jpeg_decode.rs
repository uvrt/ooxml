//! Decodes a JPEG with [`JpegReader`] to raw RGB rows, for tools/jpeg_vs_pillow.py (a local
//! comparison with libjpeg-turbo through Pillow; never run in CI):
//!
//!     cargo run --release -p ooxml-prepare --example jpeg_decode -- IN.jpg 1|2|4|8 OUT.rgb
//!
//! (`PASS_BYTES=n` sets the coefficient bytes a pass of a progressive JPEG keeps.)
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
    // the file opened afresh for each pass a progressive JPEG needs
    let open = || std::fs::File::open(input);
    let mut reader = JpegReader::open(open, denominator.parse().unwrap()).unwrap();
    if let Some(bytes) = std::env::var("PASS_BYTES").ok().and_then(|b| b.parse().ok()) {
        reader.set_pass_bytes(bytes);
    }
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
        "{{\"width\": {width}, \"height\": {height}, \"passes\": {}, \"seconds\": {:.4}}}",
        reader.passes(),
        start.elapsed().as_secs_f64()
    );
}
