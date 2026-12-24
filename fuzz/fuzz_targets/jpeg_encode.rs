//! The JPEG writer on any sides, quality, sampling, restart interval and pixels (all from the
//! bytes): it writes a JPEG of the sides asked, which prepare reads back (jpeg-decoder) at
//! those sides, and holds no more than one MCU row; never a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;
use ooxml_prepare::{prepare, JpegSettings, JpegWriter, Options, Sampling};

fuzz_target!(|data: &[u8]| {
    let byte = |at: usize| data.get(at).copied().unwrap_or(0);
    let (width, height) = (1 + u32::from(byte(0)) % 96, 1 + u32::from(byte(1)) % 64);
    let sampling = [Sampling::S420, Sampling::S444, Sampling::Grey][usize::from(byte(2) % 3)];
    let restart = (byte(3) % 4 > 0).then_some(u16::from(byte(3) % 4));
    let settings = JpegSettings {
        quality: 1 + byte(4) % 100,
        sampling,
        restart,
    };
    let pixels = data.get(5..).unwrap_or_default();
    let mut writer = JpegWriter::new(width, height, settings).expect("sides and quality in range");
    let mcu = if sampling == Sampling::S420 { 16 } else { 8 };
    let most = mcu * (width as usize).div_ceil(mcu) * mcu * 3;
    let mut row = vec![0u8; width as usize * 4];
    for y in 0..height as usize {
        for (i, v) in row.iter_mut().enumerate() {
            *v = pixels
                .get((y * width as usize * 4 + i) % pixels.len().max(1))
                .copied()
                .unwrap_or(0);
        }
        writer.push(&row).expect("a row of the width");
        assert!(writer.held_bytes() <= most);
    }
    let jpeg = writer.finish().expect("every row pushed");
    let options = Options {
        formats: vec!["png".into()],
        ..Options::default()
    };
    let prepared = prepare(&jpeg[..], &options).expect("its own JPEG reads");
    assert_eq!(prepared.source_pixels, (width, height));
});
