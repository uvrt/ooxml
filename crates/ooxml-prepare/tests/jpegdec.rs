//! The streaming JPEG reader on made-up pictures: every sampling, restart markers, RGB, CMYK
//! and YCCK, at full size and scaled; its decodes pinned (each equal to libjpeg-turbo 3.2's,
//! measured locally with tools/jpeg_vs_pillow.py); against jpeg-decoder and zune-jpeg on the
//! writer's own JPEGs; bounded memory; refusals for JPEGs it does not stream and for data that
//! is cut or corrupt; and prepare's JPEG tiles, crops of the whole decode.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation
)]

use ooxml_prepare::{
    prepare, JpegColour, JpegDecodeError, JpegReader, JpegSettings, JpegWriter, Options, PictureFormat, Sampling,
};
use sha2::Digest;
use std::io::Cursor;

/// The fixtures: made-up pixels, written by libjpeg-turbo 3.2 (cjpeg, or Pillow for CMYK and
/// 4:2:0); the YCCK one is the CMYK one with Adobe's transform byte set to 2.
const FIXTURES: [(&str, &[u8], JpegColour); 8] = [
    ("420", include_bytes!("data/420_37x23.jpg"), JpegColour::YCbCr),
    ("422", include_bytes!("data/422_37x23.jpg"), JpegColour::YCbCr),
    ("440", include_bytes!("data/440_37x23.jpg"), JpegColour::YCbCr),
    (
        "411 restarts",
        include_bytes!("data/411_37x23_rst.jpg"),
        JpegColour::YCbCr,
    ),
    ("grey", include_bytes!("data/grey_37x23.jpg"), JpegColour::Grey),
    ("rgb", include_bytes!("data/rgb_37x23.jpg"), JpegColour::Rgb),
    ("cmyk", include_bytes!("data/cmyk_37x23.jpg"), JpegColour::Cmyk),
    ("ycck", include_bytes!("data/ycck_37x23.jpg"), JpegColour::Ycck),
];

/// Every row of `data` at 1/`denominator`, straight RGBA, and the size.
fn rows(data: &[u8], denominator: u32) -> Result<((u32, u32), Vec<u8>), JpegDecodeError> {
    let mut reader = JpegReader::open(data, denominator)?;
    let (mut out, mut row) = (Vec::new(), Vec::new());
    while reader.next_row(&mut row)? {
        out.extend_from_slice(&row);
    }
    Ok((reader.size(), out))
}

fn rgb_of(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, _]| [r, g, b])
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The decodes of each fixture at 1/1 and 1/4, pinned: the same bytes on every platform
/// (integer only), and each equal to libjpeg-turbo's (Pillow 13, libjpeg-turbo 3.2.0, at
/// 1/1, 1/2, 1/4 and 1/8, measured with tools/jpeg_vs_pillow.py).
#[test]
fn decodes_are_pinned() {
    let pins = [
        (
            "420",
            "501f2ef0883d97312fd3cab5375b6fe85df3b3215318fa0eefc1f209808147d6",
            "e3052e876a1f1ec4aea635652ad1025bd9ba83c38656721c001f8a1baa4b62d5",
        ),
        (
            "422",
            "86db162f0863a4e6af85198a15d3b611b5142e0370cbbe77d495e1a338f367bd",
            "532e6b99a451ee25c6958fc01ac010b5a751d4dde92d19fe8c5c1919b1056252",
        ),
        (
            "440",
            "23caaf19b27e86f1ca0abbcc66fa47946b98dad4666ac780d9a8f1deaeb78c23",
            "0a1f7154acb1c3f3a3822a9cb80db97fb64df4c5beac351d3939ba31aa9dec12",
        ),
        (
            "411 restarts",
            "7da72b86f3b69a5849e67f671c8340e02f9462ac6507499809cebe61d1a1c00e",
            "49031f67ac545794e73d42000d0ea5f46a0fe190dacd7b8c92c9fa0fc0914b65",
        ),
        (
            "grey",
            "840490400bd18c873d39e891fa125feedae9e1281dc755a812742085d6b9d112",
            "fb71580e4f3973c664d6b9b48ed3cf560afae1f3aa25e794f51c8b07f6f6d067",
        ),
        (
            "rgb",
            "1d61fc9aae9626b1d70f15800f44c7ff413c5cfc3972e5650737cce997d04fa2",
            "2d9e3c7dabc83513972d6077a77647980baf65ab1184dc9efaabdab3e1962f74",
        ),
        (
            "cmyk",
            "1d61fc9aae9626b1d70f15800f44c7ff413c5cfc3972e5650737cce997d04fa2",
            "2d9e3c7dabc83513972d6077a77647980baf65ab1184dc9efaabdab3e1962f74",
        ),
        (
            "ycck",
            "ec7a6b4178b6c50d6d8b2233f8059aab8f27712c5c6d8f4fb94b21df4249718e",
            "92170b92bcd8b79ba71dd46a1b886343a39a0550bec0a079251035b97c8b77b7",
        ),
    ];
    for ((name, data, colour), (pinned, full, quarter)) in FIXTURES.iter().zip(pins) {
        assert_eq!(*name, pinned);
        let reader = JpegReader::open(&data[..], 1).unwrap();
        assert_eq!((reader.colour(), reader.source_size()), (*colour, (37, 23)), "{name}");
        let ((w, h), one) = rows(data, 1).unwrap();
        assert_eq!((w, h, one.len()), (37, 23, 37 * 23 * 4), "{name}");
        let ((w, h), four) = rows(data, 4).unwrap();
        assert_eq!((w, h), (10, 6), "{name}");
        assert_eq!(rows(data, 2).unwrap().0, (19, 12), "{name}");
        assert_eq!(rows(data, 8).unwrap().0, (5, 3), "{name}");
        assert_eq!((hex(&one).as_str(), hex(&four).as_str()), (full, quarter), "{name}");
    }
}

/// A made-up photo, straight RGBA.
fn photo(width: u32, height: u32, seed: u32) -> Vec<u8> {
    let mut state = seed | 1;
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let (fx, fy) = (f64::from(x), f64::from(y));
            let light = 128.0 + 80.0 * (fx / 37.0).sin() * (fy / 23.0).cos();
            let edge = if (x + 2 * y) % 97 < 40 { 40.0 } else { -30.0 };
            let grain = f64::from(state % 17) - 8.0;
            let v = |k: f64| (light + edge * k + grain).clamp(0.0, 255.0) as u8;
            out.extend_from_slice(&[v(1.0), v(0.4), v(-0.6), 255]);
        }
    }
    out
}

fn encode(width: u32, height: u32, sampling: Sampling, restart: Option<u16>) -> Vec<u8> {
    let rgba = photo(width, height, width ^ height);
    let settings = JpegSettings {
        quality: 85,
        sampling,
        restart,
    };
    let mut writer = JpegWriter::new(width, height, settings).unwrap();
    for row in rgba.chunks_exact(width as usize * 4) {
        writer.push(row).unwrap();
    }
    writer.finish().unwrap()
}

/// The largest and mean difference per channel of two RGB buffers.
fn difference(a: &[u8], b: &[u8]) -> (u8, f64) {
    assert_eq!(a.len(), b.len());
    let most = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0);
    let sum: u64 = a.iter().zip(b).map(|(x, y)| u64::from(x.abs_diff(*y))).sum();
    #[allow(clippy::cast_precision_loss)]
    (most, sum as f64 / a.len().max(1) as f64)
}

/// A picture one pixel wide, 4:2:0: its chroma, two samples or fewer across, is replicated,
/// not interpolated (as libjpeg-turbo does; jpeg-decoder differs here).
#[test]
fn a_narrow_picture_is_pinned() {
    let ((w, h), one) = rows(include_bytes!("data/420_1x33.jpg"), 1).unwrap();
    assert_eq!((w, h), (1, 33));
    assert_eq!(
        hex(&one),
        "175be0be38c740218d220399a19ea111292488ac7dd44e4290337dd94b73eba7"
    );
}

/// Against jpeg-decoder and zune-jpeg on the writer's JPEGs (every sampling it writes, odd
/// sizes, restarts): the same size, and pixels within their own IDCT's and upsampling's
/// difference (measured: at most 3, mean 0.10, and 5, mean 0.33).
#[test]
fn close_to_jpeg_decoder_and_zune() {
    for (w, h) in [(5, 5), (17, 9), (33, 5), (61, 47), (300, 37)] {
        for sampling in [Sampling::S420, Sampling::S444, Sampling::Grey] {
            for restart in [None, Some(3)] {
                let data = encode(w, h, sampling, restart);
                let (size, ours) = rows(&data, 1).unwrap();
                assert_eq!(size, (w, h));
                let ours = rgb_of(&ours);
                let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(&data));
                let theirs = decoder.decode().unwrap();
                let theirs = match sampling {
                    Sampling::Grey => theirs.iter().flat_map(|&v| [v, v, v]).collect(),
                    _ => theirs,
                };
                let (most, mean) = difference(&ours, &theirs);
                let case = format!("{w}x{h} {sampling:?} {restart:?}");
                assert!(most <= 3 && mean < 0.12, "jpeg-decoder {case}: {most} {mean}");
                let options = zune_jpeg::zune_core::options::DecoderOptions::default()
                    .jpeg_set_out_colorspace(zune_jpeg::zune_core::colorspace::ColorSpace::RGB);
                let zune = zune_jpeg::JpegDecoder::new_with_options(Cursor::new(&data[..]), options)
                    .decode()
                    .unwrap();
                let zune = match sampling {
                    Sampling::Grey if zune.len() == ours.len() / 3 => zune.iter().flat_map(|&v| [v, v, v]).collect(),
                    _ => zune,
                };
                let (most, mean) = difference(&ours, &zune);
                assert!(most <= 5 && mean < 0.35, "zune {case}: {most} {mean}");
            }
        }
    }
}

/// It holds component rows of about two MCU rows and one output line, however tall.
#[test]
fn holds_two_mcu_rows() {
    let (w, h) = (1_000u32, 300u32);
    for (sampling, mcu) in [(Sampling::S420, 16usize), (Sampling::S444, 8), (Sampling::Grey, 8)] {
        let data = encode(w, h, sampling, None);
        let mut reader = JpegReader::open(&data[..], 1).unwrap();
        let planes = if sampling == Sampling::Grey { 1 } else { 3 };
        let padded = (w as usize).div_ceil(mcu) * mcu;
        let most = planes * (2 * mcu + 2) * padded + planes * (w as usize + 16) + 16 * padded;
        let mut row = Vec::new();
        let mut n = 0;
        while reader.next_row(&mut row).unwrap() {
            assert!(
                reader.held_bytes() <= most,
                "{sampling:?}: {} > {most}",
                reader.held_bytes()
            );
            n += 1;
        }
        assert_eq!(n, h);
    }
}

/// `data` with one `marker` segment of `body` put after the start-of-image marker.
fn with_segment(data: &[u8], marker: u8, body: &[u8]) -> Vec<u8> {
    let len = u16::try_from(body.len() + 2).unwrap().to_be_bytes();
    [&data[..2], &[0xFF, marker], &len[..], body, &data[2..]].concat()
}

/// An embedded ICC profile is gathered from its APP2 chunks; one over the cap is left out.
#[test]
fn icc_profile_chunks() {
    let data = encode(16, 16, Sampling::S420, None);
    let chunk = |seq: u8, bytes: &[u8]| [&b"ICC_PROFILE\0"[..], &[seq, 2], bytes].concat();
    let two = with_segment(
        &with_segment(&data, 0xE2, &chunk(2, b"world")),
        0xE2,
        &chunk(1, b"hello "),
    );
    let reader = JpegReader::open(&two[..], 1).unwrap();
    assert_eq!(reader.icc(), Some(&b"hello world"[..]));
    let mut big = data.clone();
    for seq in 0..20u8 {
        big = with_segment(&big, 0xE2, &chunk(seq, &vec![7; 60_000]));
    }
    let reader = JpegReader::open(&big[..], 1).unwrap();
    assert_eq!(reader.icc(), None);
    assert_eq!(rows(&big, 1).unwrap().1, rows(&data, 1).unwrap().1);
}

fn error(result: Result<((u32, u32), Vec<u8>), JpegDecodeError>) -> JpegDecodeError {
    match result {
        Ok(_) => panic!("decoded"),
        Err(error) => error,
    }
}

/// A progressive JPEG (and other kinds) is unsupported, with its kind named; data cut short
/// or corrupt is an error naming where, never a panic; a header is found in a part's first
/// bytes.
#[test]
fn refusals() {
    let data = encode(200, 120, Sampling::S420, None);
    for kind in [0xC3, 0xC9] {
        let mut changed = data.clone();
        let at = changed.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
        changed[at + 1] = kind;
        assert!(matches!(error(rows(&changed, 1)), JpegDecodeError::Unsupported(_)));
    }
    let JpegDecodeError::Corrupt(why) = error(rows(&data[..data.len() / 2], 1)) else {
        panic!("not corrupt")
    };
    assert!(why.contains("ends early") && why.contains("of 120"), "{why}");
    assert!(matches!(error(rows(b"not a jpeg", 1)), JpegDecodeError::Corrupt(_)));
    assert!(matches!(error(rows(&data[..40], 1)), JpegDecodeError::Corrupt(_)));
    // flipped bytes in the data: an error or other pixels, never a panic
    let start = data.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap() + 20;
    for (i, at) in (start..data.len() - 2).step_by(37).enumerate() {
        let mut changed = data.clone();
        changed[at] ^= 1 << (i % 8);
        for denominator in [1, 8] {
            let _ = rows(&changed, denominator);
        }
    }
    // a restart marker missing
    let restarted = encode(64, 64, Sampling::S444, Some(2));
    let at = restarted.windows(2).position(|w| w == [0xFF, 0xD1]).unwrap();
    let mut changed = restarted.clone();
    changed[at + 1] = 0xD5;
    let JpegDecodeError::Corrupt(why) = error(rows(&changed, 1)) else {
        panic!("not corrupt")
    };
    assert!(why.contains("RST1"), "{why}");
}

/// prepare on a JPEG it tiles: the tiles (PNG) are exact crops of the whole decode, the
/// overview its box means.
#[test]
fn jpeg_tiles_are_crops_of_the_whole_decode() {
    let (w, h) = (700u32, 500u32);
    let data = encode(w, h, Sampling::S420, Some(5));
    let (_, whole) = rows(&data, 1).unwrap();
    let options = Options {
        max_side: 100,
        tile: 256,
        overlap: 8,
        formats: vec!["png".into()],
        ..Options::default()
    };
    let prepared = prepare(&data[..], &options).unwrap();
    assert_eq!((prepared.format, prepared.source_pixels), (PictureFormat::Jpeg, (w, h)));
    assert!(prepared.notes.is_empty(), "{:?}", prepared.notes);
    assert!(prepared.grid.len() > 1);
    let mut overview = png::Decoder::new(Cursor::new(&prepared.overview.data[..]))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; overview.output_buffer_size().unwrap()];
    overview.next_frame(&mut pixels).unwrap();
    let (ow, oh) = prepared.overview.pixels;
    assert_eq!((ow, oh), (100, 72));
    for (i, got) in pixels.as_chunks::<3>().0.iter().enumerate().step_by(97) {
        let (ox, oy) = ((i as u32 % ow) * 7, (i as u32 / ow) * 7);
        let mut sums = [0u32; 3];
        let mut n = 0;
        for y in oy..(oy + 7).min(h) {
            for x in ox..(ox + 7).min(w) {
                let at = ((y * w + x) * 4) as usize;
                (0..3).for_each(|c| sums[c] += u32::from(whole[at + c]));
                n += 1;
            }
        }
        let mean = sums.map(|s| ((s + n / 2) / n) as u8);
        assert!(
            got.iter().zip(mean).all(|(g, m)| g.abs_diff(m) <= 1),
            "{i}: {got:?} {mean:?}"
        );
    }
    let mut n = 0;
    for tile in prepared.tiles(&data[..]).unwrap() {
        let tile = tile.unwrap();
        let r = tile.image.region;
        let mut reader = png::Decoder::new(Cursor::new(&tile.image.data[..]))
            .read_info()
            .unwrap();
        let mut got = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut got).unwrap();
        let crop: Vec<u8> = (r.y..r.y + r.height)
            .flat_map(|y| {
                let at = ((y * w + r.x) * 4) as usize;
                rgb_of(&whole[at..at + r.width as usize * 4])
            })
            .collect();
        assert!(got == crop, "tile {},{}", tile.row, tile.col);
        n += 1;
    }
    assert_eq!(n, prepared.grid.len());
}

/// With the default formats a JPEG's tiles are JPEG; one that gets no tiles has its overview
/// through the scaled IDCT; a progressive one gets its tiles.
#[test]
fn jpeg_tile_formats_scaled_overview_and_progressive() {
    let data = encode(700, 500, Sampling::S420, None);
    let options = Options {
        formats: vec!["png".into()],
        ..Options::default()
    };
    let prepared = prepare(
        &data[..],
        &Options {
            max_side: 100,
            tile: 256,
            ..Options::default()
        },
    )
    .unwrap();
    let tiles: Vec<_> = prepared.tiles(&data[..]).unwrap().map(Result::unwrap).collect();
    assert_eq!(tiles.len(), prepared.grid.len());
    assert!(tiles
        .iter()
        .all(|t| t.image.format == "jpeg" && t.image.data.starts_with(&[0xFF, 0xD8])));
    // a picture that gets no tiles: its overview through the scaled IDCT (1/2 here), exact
    let prepared = prepare(
        &data[..],
        &Options {
            max_side: 350,
            ..options.clone()
        },
    )
    .unwrap();
    assert!(
        prepared.grid.is_empty() && prepared.notes.is_empty(),
        "{:?}",
        prepared.notes
    );
    assert_eq!(prepared.overview.pixels, (350, 250));
    // a progressive one gets tiles too
    let progressive = include_bytes!("../../ooxml-raster/tests/data/gradient-40x24-progressive.jpg");
    let prepared = prepare(&progressive[..], &Options { max_side: 8, ..options }).unwrap();
    assert!(!prepared.grid.is_empty());
    assert!(prepared.notes.is_empty(), "{:?}", prepared.notes);
    assert_eq!(prepared.tiles(&progressive[..]).unwrap().count(), prepared.grid.len());
}

/// A reader that gives at most a few bytes a read, as an inflating part reader may.
struct Trickle<'a> {
    data: &'a [u8],
    step: usize,
}

impl std::io::Read for Trickle<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.step = self.step % 7 + 1;
        let n = self.step.min(buf.len()).min(self.data.len());
        buf[..n].copy_from_slice(&self.data[..n]);
        self.data = &self.data[n..];
        Ok(n)
    }
}

/// Short reads give the same rows as one read (the bit reader's fast refill once looked past
/// the bytes read, at stale ones), and data cut short through them is an error, not a panic.
#[test]
fn short_reads_give_the_same_rows() {
    let data = encode(203, 77, Sampling::S420, Some(3));
    let trickle = |data: &'static [u8]| move || Ok::<_, std::io::Error>(Trickle { data, step: 0 });
    let data: &'static [u8] = Box::leak(data.into_boxed_slice());
    for denominator in [1, 8] {
        let mut reader = JpegReader::open(trickle(data), denominator).unwrap();
        let (mut got, mut row) = (Vec::new(), Vec::new());
        while reader.next_row(&mut row).unwrap() {
            got.extend_from_slice(&row);
        }
        assert!(got == rows(data, denominator).unwrap().1, "1/{denominator}");
    }
    let cut: &'static [u8] = &data[..data.len() / 2];
    let mut reader = JpegReader::open(trickle(cut), 1).unwrap();
    let mut row = Vec::new();
    let error = loop {
        match reader.next_row(&mut row) {
            Ok(true) => {}
            Ok(false) => panic!("read to the end"),
            Err(error) => break error,
        }
    };
    assert!(matches!(error, JpegDecodeError::Corrupt(_)), "{error}");
}
