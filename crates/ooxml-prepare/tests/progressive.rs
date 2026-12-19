//! The JPEG reader on JPEGs whose image comes in several scans (progressive, and sequential
//! with separate scans), read in passes: each made-up fixture is a lossless transcode
//! (jpegtran, libjpeg-turbo 3.1, with the scan scripts in data/progressive) of a baseline one,
//! so its rows must equal the baseline's bit for bit, at every scale and in any number of
//! passes; pinned decodes (equal to libjpeg-turbo 3.2's through Pillow at 1/1, measured
//! locally with tools/jpeg_vs_pillow.py, and to djpeg's at every scale); bounds against jpeg-decoder and zune-jpeg; memory and
//! refusals; and prepare's tiles for a progressive JPEG.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation
)]

use ooxml_prepare::{prepare, JpegDecodeError, JpegReader, Options, PrepareError, Reopen};
use sha2::Digest;
use std::io::Cursor;

/// (name, transcode, its baseline source).
const FIXTURES: [(&str, &[u8], &[u8]); 15] = [
    (
        "420 libjpeg's script",
        include_bytes!("data/progressive/420_37x23_prog.jpg"),
        include_bytes!("data/420_37x23.jpg"),
    ),
    (
        "420 spectral only",
        include_bytes!("data/progressive/420_37x23_spec.jpg"),
        include_bytes!("data/420_37x23.jpg"),
    ),
    (
        "420 approximation",
        include_bytes!("data/progressive/420_37x23_sa.jpg"),
        include_bytes!("data/420_37x23.jpg"),
    ),
    (
        "420 restarts",
        include_bytes!("data/progressive/420_37x23_progrst.jpg"),
        include_bytes!("data/420_37x23.jpg"),
    ),
    (
        "420 sequential scans",
        include_bytes!("data/progressive/420_37x23_seq.jpg"),
        include_bytes!("data/420_37x23.jpg"),
    ),
    (
        "422",
        include_bytes!("data/progressive/422_37x23_prog.jpg"),
        include_bytes!("data/422_37x23.jpg"),
    ),
    (
        "440 approximation",
        include_bytes!("data/progressive/440_37x23_sa.jpg"),
        include_bytes!("data/440_37x23.jpg"),
    ),
    (
        "411 spectral",
        include_bytes!("data/progressive/411_37x23_rst_spec.jpg"),
        include_bytes!("data/411_37x23_rst.jpg"),
    ),
    (
        "420 1 x 33",
        include_bytes!("data/progressive/420_1x33_sa.jpg"),
        include_bytes!("data/420_1x33.jpg"),
    ),
    (
        "grey approximation",
        include_bytes!("data/progressive/grey_37x23_sa.jpg"),
        include_bytes!("data/grey_37x23.jpg"),
    ),
    (
        "grey spectral",
        include_bytes!("data/progressive/grey_37x23_spec.jpg"),
        include_bytes!("data/grey_37x23.jpg"),
    ),
    (
        "rgb",
        include_bytes!("data/progressive/rgb_37x23_sa.jpg"),
        include_bytes!("data/rgb_37x23.jpg"),
    ),
    (
        "cmyk",
        include_bytes!("data/progressive/cmyk_37x23_prog.jpg"),
        include_bytes!("data/cmyk_37x23.jpg"),
    ),
    (
        "ycck approximation",
        include_bytes!("data/progressive/ycck_37x23_sa.jpg"),
        include_bytes!("data/ycck_37x23.jpg"),
    ),
    (
        "ycck sequential scans",
        include_bytes!("data/progressive/ycck_37x23_seq.jpg"),
        include_bytes!("data/ycck_37x23.jpg"),
    ),
];

/// A made-up 301 x 203 photo (4:2:0), and its transcode with successive approximation and a
/// restart every 3 MCUs.
const PHOTO: &[u8] = include_bytes!("data/progressive/photo_301x203.jpg");
const PHOTO_SA: &[u8] = include_bytes!("data/progressive/photo_301x203_sa_rst.jpg");

/// Every row of `part` at 1/`denominator`, a pass keeping `pass_bytes`, and the passes made.
fn rows<P: Reopen>(part: P, denominator: u32, pass_bytes: usize) -> Result<(Vec<u8>, u32), JpegDecodeError> {
    let mut reader = JpegReader::open(part, denominator)?;
    reader.set_pass_bytes(pass_bytes);
    let (mut out, mut row) = (Vec::new(), Vec::new());
    while reader.next_row(&mut row)? {
        out.extend_from_slice(&row);
    }
    Ok((out, reader.passes()))
}

fn hex(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Each transcode reads as its baseline source does, bit for bit, at 1/1 to 1/8, in one pass
/// and in a pass an MCU row.
#[test]
fn transcodes_equal_their_baseline() {
    for (name, data, baseline) in FIXTURES {
        for denominator in [1, 2, 4, 8] {
            let (want, one) = rows(baseline, denominator, usize::MAX).unwrap();
            assert_eq!(one, 1);
            let (got, passes) = rows(data, denominator, usize::MAX).unwrap();
            assert_eq!(passes, 1, "{name}");
            assert!(got == want, "{name} at 1/{denominator}");
            let (got, passes) = rows(data, denominator, 1).unwrap();
            assert!(passes > 1, "{name}");
            assert!(got == want, "{name} at 1/{denominator}, {passes} passes");
        }
    }
}

/// The photo's transcode: equal to its source in any number of passes, each pass reading the
/// part afresh; its decodes pinned (the same bytes on every platform; libjpeg-turbo 3.2.0's
/// through Pillow at 1/1, and djpeg's, libjpeg-turbo 3.1.2, at 1/8).
#[test]
fn photo_in_passes_is_pinned() {
    let pins = [
        (1, "8f2e4588d0632a676c32bc8e5993954d75430cc35131bd3a2dd15a7e11c1b52a"),
        (8, "509feb78c83a855737f236ca91930216aeb79e2d7734080895081dedbb1292a4"),
    ];
    for (denominator, pinned) in pins {
        let (want, _) = rows(PHOTO, denominator, usize::MAX).unwrap();
        for pass_bytes in [usize::MAX, 64 << 10, 9000, 1] {
            let mut opened = 0;
            let open = || {
                opened += 1;
                Ok::<_, std::io::Error>(PHOTO_SA)
            };
            let (got, passes) = rows(open, denominator, pass_bytes).unwrap();
            assert!(got == want, "1/{denominator}, {passes} passes");
            assert_eq!(opened, passes, "a read a pass");
        }
        assert_eq!(hex(&want), pinned, "1/{denominator}");
    }
}

/// The passes: as many as the budget needs, each holding about the budget, and the history.
#[test]
fn passes_hold_one_band() {
    let mut reader = JpegReader::open(PHOTO_SA, 1).unwrap();
    // 301 x 203 at 4:2:0: 19 x 13 MCUs of 6 blocks of 64 coefficients
    assert_eq!(reader.coefficient_bytes(), 19 * 13 * 6 * 64 * 2);
    reader.set_pass_bytes(19 * 6 * 64 * 2 * 4);
    assert_eq!(reader.passes(), 4);
    let mut row = Vec::new();
    let mut most = 0;
    while reader.next_row(&mut row).unwrap() {
        most = most.max(reader.held_bytes());
    }
    // a band of 4 MCU rows, the history (8 bytes a block) and the rows
    assert!(most < 19 * 6 * 64 * 2 * 4 + 19 * 13 * 6 * 8 + 40_000, "{most}");
    // at 1/8 the DC alone is kept, one pass
    let reader = JpegReader::open(PHOTO_SA, 8).unwrap();
    assert_eq!(reader.coefficient_bytes(), 19 * 13 * (4 + 2 * 25) * 2);
}

/// Close to jpeg-decoder and zune-jpeg (their own IDCTs and upsampling): bounds pinned.
#[test]
fn close_to_jpeg_decoder_and_zune() {
    let (ours, _) = rows(PHOTO_SA, 1, 40_000).unwrap();
    let ours: Vec<u8> = ours
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(PHOTO_SA));
    let theirs = decoder.decode().unwrap();
    let zune = zune_jpeg::JpegDecoder::new(Cursor::new(PHOTO_SA)).decode().unwrap();
    for (who, other, bound) in [("jpeg-decoder", theirs, 8), ("zune", zune, 8)] {
        assert_eq!(other.len(), ours.len(), "{who}");
        let worst = ours.iter().zip(&other).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        let mean = ours
            .iter()
            .zip(&other)
            .map(|(a, b)| f64::from(a.abs_diff(*b)))
            .sum::<f64>()
            / ours.len() as f64;
        assert!(worst <= bound && mean < 1.0, "{who}: {worst} {mean}");
    }
}

fn error<T>(result: Result<T, JpegDecodeError>) -> JpegDecodeError {
    match result {
        Ok(_) => panic!("decoded"),
        Err(error) => error,
    }
}

/// Data cut short or corrupt is an error naming the scan and row, never a panic; a scan
/// script libjpeg refuses is refused; a progressive JPEG over the history kept is refused
/// with the way out; a part that reads differently the second time is refused.
#[test]
fn refusals() {
    let JpegDecodeError::Corrupt(why) = error(rows(&PHOTO_SA[..PHOTO_SA.len() / 2], 1, usize::MAX)) else {
        panic!("not corrupt")
    };
    assert!(why.contains("ends early: scan") && why.contains("of 203"), "{why}");
    for cut in [100, PHOTO_SA.len() - 2] {
        let _ = error(rows(&PHOTO_SA[..cut], 8, usize::MAX));
    }
    // an approximation that does not follow the one before (Ah != Al + 1)
    let mut changed = PHOTO_SA.to_vec();
    let sos = changed.windows(2).rposition(|w| w == [0xFF, 0xDA]).unwrap();
    let count = usize::from(changed[sos + 4]);
    changed[sos + 5 + 2 * count + 2] = 0x31;
    let JpegDecodeError::Corrupt(why) = error(rows(&changed[..], 1, usize::MAX)) else {
        panic!("not corrupt")
    };
    assert!(why.contains("approximation"), "{why}");
    // flipped bytes in the data: an error or other pixels, never a panic
    let start = PHOTO_SA.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap() + 20;
    for (i, at) in (start..PHOTO_SA.len() - 2).step_by(53).enumerate() {
        let mut changed = PHOTO_SA.to_vec();
        changed[at] ^= 1 << (i % 8);
        for denominator in [1, 8] {
            let _ = rows(&changed[..], denominator, 20_000);
        }
    }
    // 65,535 pixels square: its history would be over MAX_HISTORY_BYTES
    let mut huge = PHOTO_SA.to_vec();
    let sof = huge.windows(2).position(|w| w == [0xFF, 0xC2]).unwrap();
    huge[sof + 5..sof + 9].copy_from_slice(&[0xFF; 4]);
    let JpegDecodeError::Unsupported(why) = error(JpegReader::open(&huge[..], 1)) else {
        panic!("not unsupported")
    };
    assert!(why.contains("65535 x 65535") && why.contains("baseline JPEG"), "{why}");
    // the part changes between passes
    let mut opened = 0;
    let open = || {
        opened += 1;
        Ok::<_, std::io::Error>(if opened == 1 { PHOTO_SA } else { FIXTURES[2].1 })
    };
    let JpegDecodeError::Corrupt(why) = error(rows(open, 1, 1)) else {
        panic!("not corrupt")
    };
    assert!(why.contains("not the same JPEG"), "{why}");
}

fn options() -> Options {
    Options {
        max_side: 60,
        tile: 128,
        formats: vec!["png".into()],
        ..Options::default()
    }
}

fn png_pixels(data: &[u8]) -> Vec<u8> {
    let mut reader = png::Decoder::new(Cursor::new(data)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut pixels).unwrap();
    pixels
}

/// prepare on a progressive JPEG: its tiles and overview are those of its baseline source,
/// the passes noted; the tiles read the part once a pass.
#[test]
fn prepare_tiles_a_progressive_jpeg() {
    let baseline = prepare(PHOTO, &options()).unwrap();
    let options = Options {
        pass_bytes: 19 * 6 * 64 * 2 * 4,
        ..options()
    };
    let prepared = prepare(PHOTO_SA, &options).unwrap();
    assert_eq!(prepared.grid, baseline.grid);
    assert_eq!(prepared.overview.data, baseline.overview.data);
    assert!(
        prepared
            .notes
            .iter()
            .any(|n| n.contains("read 4 times for its overview, and is read 4 times more for its tiles")),
        "{:?}",
        prepared.notes
    );
    let mut opened = 0;
    let open = || {
        opened += 1;
        Ok::<_, std::io::Error>(PHOTO_SA)
    };
    let tiles: Vec<_> = prepared.tiles(open).unwrap().map(Result::unwrap).collect();
    let want: Vec<_> = baseline.tiles(PHOTO).unwrap().map(Result::unwrap).collect();
    assert_eq!(tiles.len(), baseline.grid.len());
    for (got, want) in tiles.iter().zip(&want) {
        assert_eq!(
            png_pixels(&got.image.data),
            png_pixels(&want.image.data),
            "{} {}",
            got.row,
            got.col
        );
    }
    assert_eq!(opened, 4);
}

/// A progressive JPEG's overview alone has the size its baseline source's has, at a scale
/// whose IDCT reads fewer coefficients where that gives the same size; one pass here.
#[test]
fn progressive_overview_has_the_baseline_size() {
    for max_side in [301, 200, 150, 100, 76, 60, 38, 20] {
        let options = Options {
            max_side,
            min_shrink: 100.0,
            ..options()
        };
        let baseline = prepare(PHOTO, &options).unwrap();
        let prepared = prepare(PHOTO_SA, &options).unwrap();
        assert!(prepared.grid.is_empty());
        assert_eq!(prepared.overview.pixels, baseline.overview.pixels, "{max_side}");
        assert!(prepared.notes.is_empty(), "{:?}", prepared.notes);
    }
    // an arithmetic-coded JPEG is refused with the way out
    let mut changed = PHOTO.to_vec();
    let at = changed.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    changed[at + 1] = 0xC9;
    let Err(PrepareError::Refused(why)) = prepare(&changed[..], &Options::default()) else {
        panic!("not refused")
    };
    assert!(
        why.contains("arithmetic") && why.contains("baseline JPEG or a PNG"),
        "{why}"
    );
}
