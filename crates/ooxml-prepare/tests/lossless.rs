//! Lossless JPEGs (SOF3) through prepare, on made-up gradients (data/lossless, written by
//! libjpeg-turbo's cjpeg: generate.py): grey and RGB at 4, 8, 12 and 16 bits decoded whole,
//! each sample shown at 8 bits as round(v × 255 / (2^bits − 1)) (libjpeg's maxval, as Pillow
//! reads it), in the overview and in every tile; the whole-decode budget checked before any
//! decode; and the JPEGs still refused, each named: arithmetic-coded, 12-bit DCT,
//! hierarchical, a lossless one in YCbCr.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_prepare::{prepare, JpegDecodeError, JpegReader, Options, PictureFormat, PrepareError, Region};
use sha2::Digest;
use std::io::Cursor;

const W: u32 = 37;
const H: u32 = 23;

/// (bits, grey, file).
const LOSSLESS: [(u32, bool, &[u8]); 8] = [
    (4, true, include_bytes!("data/lossless/grey_4.jpg")),
    (8, true, include_bytes!("data/lossless/grey_8.jpg")),
    (12, true, include_bytes!("data/lossless/grey_12.jpg")),
    (16, true, include_bytes!("data/lossless/grey_16.jpg")),
    (4, false, include_bytes!("data/lossless/rgb_4.jpg")),
    (8, false, include_bytes!("data/lossless/rgb_8.jpg")),
    (12, false, include_bytes!("data/lossless/rgb_12.jpg")),
    (16, false, include_bytes!("data/lossless/rgb_16.jpg")),
];

/// The generator's pixel (x, y) at `bits`, shown at 8 bits.
fn expected(x: u32, y: u32, bits: u32, grey: bool) -> [u8; 3] {
    let top = (1u32 << bits) - 1;
    let shown = |v: u32| u8::try_from((v * 255 + top / 2) / top).unwrap();
    let r = shown(x * top / (W - 1));
    if grey {
        return [r; 3];
    }
    [r, shown(y * top / (H - 1)), shown((x + y) * top / (W + H - 2))]
}

/// A PNG's size and pixels as RGB.
fn rgb_of(data: &[u8]) -> (u32, u32, Vec<[u8; 3]>) {
    let mut reader = png::Decoder::new(Cursor::new(data)).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    let pixels = match info.color_type {
        png::ColorType::Grayscale => buf.iter().map(|&v| [v; 3]).collect(),
        png::ColorType::Rgb => buf.as_chunks::<3>().0.to_vec(),
        png::ColorType::Rgba => buf.as_chunks::<4>().0.iter().map(|p| [p[0], p[1], p[2]]).collect(),
        other => panic!("{other:?}"),
    };
    (info.width, info.height, pixels)
}

fn png_options(max_side: u32, tile: u32) -> Options {
    Options {
        max_side,
        tile,
        overlap: 0,
        formats: vec!["png".into()],
        ..Options::default()
    }
}

fn refusal(data: &[u8]) -> String {
    match prepare(data, &Options::default()) {
        Err(PrepareError::Refused(why)) => why,
        other => panic!("not refused: {other:?}"),
    }
}

/// `data` with its first `marker` segment's frame sides set to `width` x `height`.
fn resized(data: &[u8], marker: u8, width: u16, height: u16) -> Vec<u8> {
    let mut changed = data.to_vec();
    let at = changed.windows(2).position(|w| w == [0xFF, marker]).unwrap();
    changed[at + 5..at + 7].copy_from_slice(&height.to_be_bytes());
    changed[at + 7..at + 9].copy_from_slice(&width.to_be_bytes());
    changed
}

/// Each lossless JPEG's overview at full size is its pixels shown at 8 bits; its record says
/// it was decoded whole (and scaled, where deeper than 8 bits); its digest is its bytes'.
#[test]
fn lossless_overview_is_its_pixels_at_8_bits() {
    for (bits, grey, data) in LOSSLESS {
        let prepared = prepare(data, &png_options(64, 128)).unwrap();
        assert_eq!((prepared.format, prepared.source_pixels), (PictureFormat::Jpeg, (W, H)));
        assert_eq!(prepared.sha256, <[u8; 32]>::from(sha2::Sha256::digest(data)));
        assert!(prepared.grid.is_empty());
        let (w, h, got) = rgb_of(&prepared.overview.data);
        assert_eq!((w, h), (W, H));
        for y in 0..H {
            for x in 0..W {
                assert_eq!(
                    got[(y * W + x) as usize],
                    expected(x, y, bits, grey),
                    "{bits} {grey} {x},{y}"
                );
            }
        }
        assert!(
            prepared
                .notes
                .iter()
                .any(|n| n.contains("lossless JPEG was decoded whole")),
            "{:?}",
            prepared.notes
        );
        let scaled = format!("its {bits}-bit samples scaled to 8 bits");
        assert_eq!(
            prepared.notes.iter().any(|n| n.contains(&scaled)),
            bits != 8,
            "{:?}",
            prepared.notes
        );
        // with JPEG allowed, a JPEG picture's overview stays JPEG
        let prepared = prepare(data, &Options::default()).unwrap();
        assert_eq!(prepared.overview.format, "jpeg");
    }
}

/// A lossless JPEG the overview shrinks gets tiles, each an exact crop of its pixels, and its
/// overview the box means of them.
#[test]
fn lossless_tiles_are_crops() {
    for (bits, grey, data) in LOSSLESS {
        let prepared = prepare(data, &png_options(8, 16)).unwrap();
        assert_eq!(prepared.grid.len(), 6, "{bits} {grey}");
        let (w, h, _) = rgb_of(&prepared.overview.data);
        assert_eq!((w, h), (8, 5));
        let mut covered = 0;
        for tile in prepared.tiles(data).unwrap() {
            let tile = tile.unwrap();
            let Region { x, y, width, height } = tile.image.region;
            let (tw, th, got) = rgb_of(&tile.image.data);
            assert_eq!((tw, th), (width, height));
            for row in 0..height {
                for col in 0..width {
                    let want = expected(x + col, y + row, bits, grey);
                    assert_eq!(got[(row * width + col) as usize], want, "{bits} {grey} {x},{y}");
                }
            }
            covered += width * height;
        }
        assert_eq!(covered, W * H);
    }
}

/// The whole-decode budget is checked from the frame before anything is decoded: sides over
/// the pixels a picture is decoded whole at, or samples whose decode takes more bytes than
/// the budget (16-bit RGB at 8,000 x 8,000), are refused naming the limit.
#[test]
fn lossless_over_the_budget_is_refused() {
    let rgb16 = LOSSLESS[7].2;
    let why = refusal(&resized(rgb16, 0xC3, 8000, 8000));
    assert!(
        why.contains("lossless JPEG is 8000 x 8000 pixels, RGB of 16 bits")
            && why.contains("over the 512 MiB budget")
            && why.contains("PNG"),
        "{why}"
    );
    let why = refusal(&resized(LOSSLESS[1].2, 0xC3, 30_000, 30_000));
    assert!(why.contains("decoded whole") && why.contains("Mpx budget"), "{why}");
    // within the budget, a frame larger than its data is decoded: jpeg-decoder fills the rows
    // past the data's end, as libjpeg does (with a warning)
    let prepared = prepare(&resized(LOSSLESS[1].2, 0xC3, 300, 200)[..], &Options::default()).unwrap();
    assert_eq!(prepared.source_pixels, (300, 200));
}

/// The JPEGs not read are refused, each naming its kind, with the way out.
#[test]
fn other_jpegs_are_refused_by_name() {
    let way_out = "convert it to a baseline JPEG or a PNG first";
    for (data, kind) in [
        (
            &include_bytes!("data/lossless/arithmetic.jpg")[..],
            "an arithmetic-coded JPEG",
        ),
        (
            &include_bytes!("data/lossless/arithmetic_progressive.jpg")[..],
            "an arithmetic-coded JPEG",
        ),
        (&include_bytes!("data/lossless/dct_12.jpg")[..], "a 12-bit JPEG"),
    ] {
        let why = refusal(data);
        assert!(why.contains(kind) && why.contains(way_out), "{why}");
    }
    let marked = |marker: u8| {
        let mut changed = LOSSLESS[5].2.to_vec();
        let at = changed.windows(2).position(|w| w == [0xFF, 0xC3]).unwrap();
        changed[at + 1] = marker;
        changed
    };
    let why = refusal(&marked(0xCB));
    assert!(why.contains("an arithmetic-coded JPEG"), "{why}");
    let why = refusal(&marked(0xC7));
    assert!(why.contains("a hierarchical JPEG"), "{why}");
    // a JFIF marker says YCbCr, which libjpeg does not read in a lossless JPEG either
    let jfif = b"\xFF\xE0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00";
    let mut changed = LOSSLESS[5].2[..2].to_vec();
    changed.extend_from_slice(jfif);
    changed.extend_from_slice(&LOSSLESS[5].2[2..]);
    let why = refusal(&changed);
    assert!(
        why.contains("lossless JPEG whose JFIF or Adobe marker says YCbCr"),
        "{why}"
    );
    // a grey one with JFIF is grey
    assert!(prepare(LOSSLESS[1].2, &Options::default()).is_ok());
    // the row reader does not stream a lossless JPEG; prepare decodes it whole
    let Err(JpegDecodeError::Unsupported(why)) = JpegReader::open(LOSSLESS[0].2, 1) else {
        panic!("not unsupported")
    };
    assert!(why.contains("lossless JPEG"), "{why}");
}

/// Flipped bytes in a lossless JPEG's data: an error or other pixels, never a panic.
#[test]
fn corrupt_lossless_never_panics() {
    for (_, _, data) in [LOSSLESS[3], LOSSLESS[6]] {
        let start = data.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
        for (i, at) in (start..data.len() - 2).step_by(7).enumerate() {
            let mut changed = data.to_vec();
            changed[at] ^= 1 << (i % 8);
            if let Ok(prepared) = prepare(&changed[..], &png_options(8, 16)) {
                for tile in prepared.tiles(&changed[..]).unwrap() {
                    let _ = tile;
                }
            }
        }
    }
}
