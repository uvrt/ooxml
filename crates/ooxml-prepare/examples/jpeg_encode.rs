//! Encodes raw RGB rows with [`JpegWriter`], for tools/jpeg_vs_pillow.py (a local comparison
//! with libjpeg through Pillow; never run in CI):
//!
//!     cargo run --release -p ooxml-prepare --example jpeg_encode -- IN.rgb WIDTH HEIGHT QUALITY 420|444|grey OUT.jpg
//!
//! Prints the encode's seconds and megapixels per second as JSON.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::cast_precision_loss)]

use ooxml_prepare::{JpegSettings, JpegWriter, Sampling};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, input, width, height, quality, sampling, output] = args.as_slice() else {
        eprintln!("usage: jpeg_encode IN.rgb WIDTH HEIGHT QUALITY 420|444|grey OUT.jpg");
        std::process::exit(2);
    };
    let (width, height): (u32, u32) = (width.parse().unwrap(), height.parse().unwrap());
    let rgb = std::fs::read(input).unwrap();
    let sampling = match sampling.as_str() {
        "444" => Sampling::S444,
        "grey" => Sampling::Grey,
        _ => Sampling::S420,
    };
    let settings = JpegSettings {
        quality: quality.parse().unwrap(),
        sampling,
        restart: None,
    };
    let start = std::time::Instant::now();
    let mut writer = JpegWriter::new(width, height, settings).unwrap();
    let mut row = Vec::with_capacity(width as usize * 4);
    for line in rgb.chunks_exact(width as usize * 3) {
        row.clear();
        row.extend(line.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, 255]));
        writer.push(&row).unwrap();
    }
    let jpeg = writer.finish().unwrap();
    let seconds = start.elapsed().as_secs_f64();
    std::fs::write(output, &jpeg).unwrap();
    let mpx = f64::from(width) * f64::from(height) / 1e6;
    println!(
        "{{\"seconds\": {seconds:.4}, \"mpx_per_s\": {:.2}, \"bytes\": {}}}",
        mpx / seconds,
        jpeg.len()
    );
}
