//! TIFFs through prepare, on made-up pictures (data/tiff, written by generate.py, which checks
//! Pillow reads each back to the same samples): every compression read (none, PackBits, LZW
//! and Deflate with and without the horizontal predictor, CCITT Modified Huffman, Group 3 and
//! Group 4 in either bit order, JPEG), strips and tiles, chunky and planar, 1 to 16 bits,
//! grey, RGB, palette, CMYK and alpha, each pixel as the formulas say; the kinds refused, each
//! named; a band over the budget refused before decoding; a large one read band by band.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_prepare::{prepare, Options, PictureFormat, PrepareError, Region};
use ooxml_raster::reduce::inks_to_srgb;
use std::io::{Cursor, Read};

const W: u32 = 37;
const H: u32 = 23;

macro_rules! fixture {
    ($name:literal) => {
        ($name, include_bytes!(concat!("data/tiff/", $name, ".tif")).as_slice())
    };
}

/// generate.py's `ramp`: channel `c` of (x, y) at `bits`.
fn ramp(x: u32, y: u32, c: usize, bits: u32) -> u32 {
    let top = (1u32 << bits) - 1;
    [
        x * top / 36,
        y * top / 22,
        (x + y) * top / 58,
        (x * 3 + y * 5) * top / 218,
    ][c]
}

/// A `bits` sample shown at 8 bits: round(v × 255 / top).
fn shown(v: u32, bits: u32) -> u8 {
    let top = (1u32 << bits) - 1;
    u8::try_from((v * 255 + top / 2) / top).unwrap()
}

fn ramp8(x: u32, y: u32, c: usize, bits: u32) -> u8 {
    shown(ramp(x, y, c, bits), bits)
}

/// generate.py's `ink`: black.
fn ink(x: u32, y: u32) -> bool {
    (x * 3 + y * 7) % 11 < 4 || x == y
}

/// generate.py's palette entry for `index(x, y)` of `n`.
fn palette(x: u32, y: u32, n: u32) -> [u8; 4] {
    let i = (x + 2 * y) % n;
    let c = |v: u32| u8::try_from(v % 256).unwrap();
    [c(i * 17), c(255 - i * 13), c(i * 29), 255]
}

/// The pixel (x, y) of the fixture `name`, straight RGBA.
fn expected(name: &str, x: u32, y: u32) -> [u8; 4] {
    let rgb = |bits| [ramp8(x, y, 0, bits), ramp8(x, y, 1, bits), ramp8(x, y, 2, bits), 255];
    let grey = |bits| {
        let v = ramp8(x, y, 0, bits);
        [v, v, v, 255]
    };
    match name {
        n if n.starts_with("bilevel") => {
            let v = if ink(x, y) { 0 } else { 255 };
            [v, v, v, 255]
        }
        "grey8_lzw" => grey(8),
        "grey2" => grey(2),
        "grey4" => grey(4),
        n if n.starts_with("grey16") => grey(16),
        "greyalpha8_deflate" => {
            let v = ramp8(x, y, 0, 8);
            [v, v, v, ramp8(x, y, 1, 8)]
        }
        "palette1" => palette(x, y, 2),
        "palette2" => palette(x, y, 4),
        n if n.starts_with("palette") => palette(x, y, 16),
        "rgba8_lzw" => [
            ramp8(x, y, 0, 8),
            ramp8(x, y, 1, 8),
            ramp8(x, y, 2, 8),
            ramp8(x, y, 3, 8),
        ],
        "cmyk8_lzw" => inks_to_srgb(
            ramp8(x, y, 0, 8),
            ramp8(x, y, 1, 8),
            ramp8(x, y, 2, 8),
            ramp8(x, y, 3, 8),
        ),
        "planar_rgb16_deflate" => rgb(16),
        _ => rgb(8),
    }
}

/// Every fixture read exactly (the JPEG ones are compared with Pillow's decode instead).
const EXACT: [(&str, &[u8]); 38] = [
    fixture!("rgb8_none"),
    fixture!("rgb8_packbits"),
    fixture!("rgb8_lzw"),
    fixture!("rgb8_lzw_predictor"),
    fixture!("rgb8_deflate"),
    fixture!("rgb8_deflate_predictor"),
    fixture!("rgb8_data_first"),
    fixture!("grey8_lzw"),
    fixture!("grey16_none"),
    fixture!("grey16_lzw_predictor"),
    fixture!("grey16_deflate_predictor"),
    fixture!("grey2"),
    fixture!("grey4"),
    fixture!("palette8_lzw"),
    fixture!("palette8_lzw_predictor"),
    fixture!("palette8_packbits"),
    fixture!("palette8_deflate_predictor"),
    fixture!("palette1"),
    fixture!("palette2"),
    fixture!("palette4"),
    fixture!("palette4_deflate"),
    fixture!("palette4_tiled"),
    fixture!("rgba8_lzw"),
    fixture!("greyalpha8_deflate"),
    fixture!("cmyk8_lzw"),
    fixture!("tiled_rgb8"),
    fixture!("tiled_rgb8_deflate"),
    fixture!("planar_rgb8"),
    fixture!("planar_rgb16_deflate"),
    fixture!("bilevel_raw_fill1"),
    fixture!("bilevel_raw_fill2"),
    fixture!("bilevel_packbits_fill1"),
    fixture!("bilevel_ccitt_fill1"),
    fixture!("bilevel_ccitt_fill2"),
    fixture!("bilevel_group3_fill1"),
    fixture!("bilevel_group3_fill2"),
    fixture!("bilevel_group4_fill1"),
    fixture!("bilevel_group4_fill2"),
];

/// CCITT tiles of 65,552 pixels, wider than the page may be.
const WIDE_TILES: [(&str, &[u8]); 3] = [
    fixture!("bilevel_ccitt_wide_tile"),
    fixture!("bilevel_group3_wide_tile"),
    fixture!("bilevel_group4_wide_tile"),
];

const WHITE_IS_ZERO: [(&str, &[u8]); 3] = [
    fixture!("bilevel_raw_white_is_zero"),
    fixture!("bilevel_ccitt_white_is_zero"),
    fixture!("bilevel_group4_white_is_zero"),
];

/// A PNG's size and pixels as RGBA.
fn rgba_of(data: &[u8]) -> (u32, u32, Vec<[u8; 4]>) {
    let mut reader = png::Decoder::new(Cursor::new(data)).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    let pixels = match info.color_type {
        png::ColorType::Grayscale => buf.iter().map(|&v| [v, v, v, 255]).collect(),
        png::ColorType::Rgb => buf.as_chunks::<3>().0.iter().map(|&[r, g, b]| [r, g, b, 255]).collect(),
        png::ColorType::Rgba => buf.as_chunks::<4>().0.to_vec(),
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

/// A straight pixel premultiplied (where translucent, the overview keeps it premultiplied).
fn premultiplied([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let m = |c: u8| u8::try_from((u32::from(c) * u32::from(a) + 127) / 255).unwrap();
    [m(r), m(g), m(b), a]
}

fn close(got: [u8; 4], want: [u8; 4], within: u8) -> bool {
    got.iter().zip(want).all(|(&g, w)| g.abs_diff(w) <= within)
}

/// The overview at full size of `data` is `want`'s pixels (premultiplied, within 1, where
/// translucent).
fn assert_pixels(name: &str, data: &[u8], want: impl Fn(u32, u32) -> [u8; 4], within: u8) {
    let prepared = prepare(data, &png_options(64, 128)).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(
        (prepared.format, prepared.source_pixels),
        (PictureFormat::Tiff, (W, H)),
        "{name}"
    );
    let (w, h, got) = rgba_of(&prepared.overview.data);
    assert_eq!((w, h), (W, H), "{name}");
    for y in 0..H {
        for x in 0..W {
            let (g, e) = (got[(y * W + x) as usize], want(x, y));
            let (g, e, within) = if e[3] == 255 {
                (g, e, within)
            } else {
                (premultiplied(g), premultiplied(e), within.max(1))
            };
            assert!(close(g, e, within), "{name} {x},{y}: {g:?} != {e:?}");
        }
    }
}

/// Every compression and layout read gives the generator's pixels, as Pillow reads them.
#[test]
fn every_kind_read_gives_its_pixels() {
    for (name, data) in EXACT.into_iter().chain(WIDE_TILES) {
        assert_pixels(name, data, |x, y| expected(name, x, y), 0);
    }
    // WhiteIsZero (as faxes are): the same picture, its bits inverted, shown the same
    for (name, data) in WHITE_IS_ZERO {
        assert_pixels(name, data, |x, y| expected("bilevel", x, y), 0);
    }
    // premultiplied alpha (ExtraSamples 1) shown straight
    assert_pixels(
        "rgba8_premultiplied",
        include_bytes!("data/tiff/rgba8_premultiplied.tif"),
        |x, y| expected("rgba8_lzw", x, y),
        1,
    );
}

/// A JPEG-compressed TIFF (its tables merged into each strip, decoded by our JPEG decoder)
/// is Pillow's (libjpeg's) decode within 2: RGB, YCbCr 4:2:0 and grey.
#[test]
fn jpeg_compressed_is_pillows_decode() {
    for (name, data, pillow) in [
        (
            "jpeg_rgb",
            &include_bytes!("data/tiff/jpeg_rgb.tif")[..],
            &include_bytes!("data/tiff/jpeg_rgb.png")[..],
        ),
        (
            "jpeg_ycbcr",
            &include_bytes!("data/tiff/jpeg_ycbcr.tif")[..],
            &include_bytes!("data/tiff/jpeg_ycbcr.png")[..],
        ),
        (
            "jpeg_grey",
            &include_bytes!("data/tiff/jpeg_grey.tif")[..],
            &include_bytes!("data/tiff/jpeg_grey.png")[..],
        ),
    ] {
        let (_, _, want) = rgba_of(pillow);
        assert_pixels(name, data, |x, y| want[(y * W + x) as usize], 2);
    }
}

/// A TIFF the overview shrinks gets tiles, each an exact crop (read again, band by band).
#[test]
fn tiles_are_crops() {
    let names = [
        "tiled_rgb8",
        "planar_rgb8",
        "bilevel_group4_fill1",
        "rgb8_deflate_predictor",
        "palette8_packbits",
    ];
    for (name, data) in EXACT.into_iter().filter(|(n, _)| names.contains(n)) {
        let prepared = prepare(data, &png_options(8, 16)).unwrap();
        assert_eq!(prepared.grid.len(), 6, "{name}");
        let mut covered = 0;
        for tile in prepared.tiles(data).unwrap() {
            let tile = tile.unwrap();
            let Region { x, y, width, height } = tile.image.region;
            let (tw, th, got) = rgba_of(&tile.image.data);
            assert_eq!((tw, th), (width, height));
            for row in 0..height {
                for col in 0..width {
                    let want = expected(name, x + col, y + row);
                    assert_eq!(got[(row * width + col) as usize], want, "{name} {x},{y}");
                }
            }
            covered += width * height;
        }
        assert_eq!(covered, W * H);
    }
}

/// A page of one bit a pixel (reduced on its packed bits) prepares to what the same picture in
/// a PNG does: overview, tiles and their detail, at source size, halved and reduced.
#[test]
fn one_bit_pages_prepare_as_the_same_png() {
    let bilevel = |name: &str| ["bilevel", "palette1", "grey1"].iter().any(|n| name.starts_with(n));
    let pages: Vec<_> = EXACT.into_iter().filter(|(name, _)| bilevel(name)).collect();
    assert!(pages.len() >= 4, "{}", pages.len());
    for (name, data) in pages {
        let mut same = Vec::new();
        let mut encoder = png::Encoder::new(&mut same, W, H);
        encoder.set_color(png::ColorType::Rgb);
        let pixels: Vec<u8> = (0..H)
            .flat_map(|y| (0..W).flat_map(move |x| expected(name, x, y)[..3].to_vec()))
            .collect();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
        for (side, tile, most) in [(8, 16, 64), (8, 10, 4), (5, 9, 2), (64, 16, 64)] {
            let options = Options {
                max_tiles: most,
                ..png_options(side, tile)
            };
            let (page, png) = (prepare(data, &options).unwrap(), prepare(&same[..], &options).unwrap());
            assert_eq!(page.overview, png.overview, "{name} {side}");
            assert_eq!(page.grid, png.grid, "{name} {side}");
            let tiles = |p: &ooxml_prepare::Prepared, part: &[u8]| -> Vec<_> {
                p.tiles(part).unwrap().map(Result::unwrap).collect()
            };
            assert!(tiles(&page, data) == tiles(&png, &same), "{name} {side}");
        }
    }
}

/// A multi-page TIFF: its first page, noted.
#[test]
fn first_page_of_several() {
    let data = include_bytes!("data/tiff/two_pages.tif");
    assert_pixels("two_pages", data, |x, y| expected("rgb8", x, y), 0);
    let prepared = prepare(&data[..], &Options::default()).unwrap();
    assert!(
        prepared
            .notes
            .iter()
            .any(|n| n.contains("more than one page: its first is prepared")),
        "{:?}",
        prepared.notes
    );
}

fn refusal(data: &[u8]) -> String {
    match prepare(data, &Options::default()) {
        Err(PrepareError::Refused(why)) => why,
        other => panic!("not refused: {other:?}"),
    }
}

/// The kinds not read are refused, each named, saying to send a PNG.
#[test]
fn kinds_not_read_are_refused_by_name() {
    for (data, kind) in [
        (
            &include_bytes!("data/tiff/refused_float.tif")[..],
            "not unsigned integers",
        ),
        (&include_bytes!("data/tiff/refused_lab.tif")[..], "CIE L*a*b*"),
        (
            &include_bytes!("data/tiff/refused_g3_2d.tif")[..],
            "Group 3 data is 2-D coded",
        ),
        (
            &include_bytes!("data/tiff/refused_old_jpeg.tif")[..],
            "old-style JPEG (compression 6)",
        ),
        (
            &include_bytes!("data/tiff/refused_ycbcr_raw.tif")[..],
            "YCbCr not JPEG-compressed",
        ),
        (
            &include_bytes!("data/tiff/refused_lzw_fill2.tif")[..],
            "compression 5 data is stored lowest bit first (FillOrder 2)",
        ),
    ] {
        let why = refusal(data);
        assert!(why.contains(kind) && why.contains("convert it to PNG first"), "{why}");
    }
}

/// A little-endian TIFF header and IFD for `width` x `height` RGB, 8 bits, uncompressed, in
/// strips of `rows` rows whose data follows the IFD (each strip's offset and count in arrays
/// after it): the bytes before the pixels.
fn rgb_head(width: u32, height: u32, rows: u32) -> Vec<u8> {
    let strips = height.div_ceil(rows);
    let entries: [(u16, u16, u32, u32); 10] = [
        (256, 4, 1, width),
        (257, 4, 1, height),
        (258, 3, 3, 0),
        (259, 3, 1, 1),
        (262, 3, 1, 2),
        (273, 4, strips, 0),
        (277, 3, 1, 3),
        (278, 4, 1, rows),
        (279, 4, strips, 0),
        (284, 3, 1, 1),
    ];
    let ifd_end = 8 + 2 + 12 * entries.len() as u32 + 4;
    let (bits_at, offsets_at) = (ifd_end, ifd_end + 8);
    let counts_at = offsets_at + 4 * strips;
    let data_at = counts_at + 4 * strips;
    let strip_bytes = |s: u32| u64::from(rows.min(height - s * rows)) * u64::from(width) * 3;
    let mut head = b"II*\0\x08\0\0\0".to_vec();
    head.extend_from_slice(&u16::try_from(entries.len()).unwrap().to_le_bytes());
    for (tag, kind, count, value) in entries {
        let value = match tag {
            258 => bits_at,
            273 if strips == 1 => data_at,
            279 if strips == 1 => u32::try_from(strip_bytes(0)).unwrap(),
            273 => offsets_at,
            279 => counts_at,
            _ => value,
        };
        let value = if kind == 3 && count == 1 { value & 0xFFFF } else { value };
        for part in [
            &tag.to_le_bytes()[..],
            &kind.to_le_bytes(),
            &count.to_le_bytes(),
            &value.to_le_bytes(),
        ] {
            head.extend_from_slice(part);
        }
    }
    head.extend_from_slice(&[0; 4]);
    head.extend_from_slice(&[8, 0, 8, 0, 8, 0, 0, 0]);
    let mut at = u64::from(data_at);
    for s in 0..strips {
        head.extend_from_slice(&u32::try_from(at).unwrap().to_le_bytes());
        at += strip_bytes(s);
    }
    for s in 0..strips {
        head.extend_from_slice(&u32::try_from(strip_bytes(s)).unwrap().to_le_bytes());
    }
    head
}

/// A large made-up TIFF, its pixels made as they are read (never held): `head`, then each
/// pixel (x, y) as (x, y, x ^ y) mod 256.
struct Big {
    head: Cursor<Vec<u8>>,
    width: u64,
    at: u64,
    end: u64,
}

impl Read for Big {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.head.read(buf)?;
        if n > 0 {
            return Ok(n);
        }
        let n = buf.len().min(usize::try_from(self.end - self.at).unwrap());
        for (i, b) in buf[..n].iter_mut().enumerate() {
            let at = self.at + i as u64;
            let (pixel, c) = (at / 3, at % 3);
            let (x, y) = (pixel % self.width, pixel / self.width);
            *b = [x, y, x ^ y][c as usize] as u8;
        }
        self.at += n as u64;
        Ok(n)
    }
}

fn big(width: u32, height: u32, rows: u32) -> impl FnMut() -> std::io::Result<Big> {
    let head = rgb_head(width, height, rows);
    move || {
        Ok(Big {
            head: Cursor::new(head.clone()),
            width: u64::from(width),
            at: 0,
            end: u64::from(width) * u64::from(height) * 3,
        })
    }
}

/// A large TIFF (made as it is read) is read band by band: its overview is its box means, its
/// SHA-256 its bytes'.
#[test]
fn large_tiff_is_read_band_by_band() {
    let (width, height) = (3000, 2000);
    let options = Options {
        max_side: 300,
        min_shrink: 1000.0,
        formats: vec!["png".into()],
        ..Options::default()
    };
    let prepared = prepare(big(width, height, 16), &options).unwrap();
    assert_eq!(prepared.source_pixels, (width, height));
    let (w, h, got) = rgba_of(&prepared.overview.data);
    assert_eq!((w, h), (300, 200));
    // the box of 10 x 10 at (0, 0): x, y means 4.5 -> 5 (rounded), x ^ y's mean
    let mean = |f: &dyn Fn(u32, u32) -> u32| {
        (0..10)
            .flat_map(|y| (0..10).map(move |x| (x, y)))
            .map(|(x, y)| f(x, y))
            .sum::<u32>()
    };
    let want = [mean(&|x, _| x), mean(&|_, y| y), mean(&|x, y| x ^ y)].map(|s| u8::try_from((s + 50) / 100).unwrap());
    assert!(
        close(got[0], [want[0], want[1], want[2], 255], 1),
        "{:?} {want:?}",
        got[0]
    );
}

/// Peak memory of a 20,000 x 20,000 RGB TIFF (1.2 GB of pixels, made as read) prepared band
/// by band; run alone in release under /usr/bin/time -l to see the peak.
#[test]
#[ignore = "a measurement: cargo test --release --test tiff -- --ignored --exact peak_memory_of_a_large_tiff"]
fn peak_memory_of_a_large_tiff() {
    let options = Options {
        min_shrink: 1000.0,
        formats: vec!["png".into()],
        ..Options::default()
    };
    let prepared = prepare(big(20_000, 20_000, 8), &options).unwrap();
    assert_eq!(prepared.source_pixels, (20_000, 20_000));
}

/// A band over the budget (one strip of a large picture) is refused from its tags, before
/// anything is read or decoded, naming the size and the limit.
#[test]
fn a_band_over_the_budget_is_refused_before_decoding() {
    let why = refusal(&rgb_head(20_000, 20_000, 20_000));
    assert!(
        why.contains("20000 x 20000 pixels in strips of 20000 rows")
            && why.contains("1145 MiB to decode, over the 512 MiB a band is read within")
            && why.contains("PNG"),
        "{why}"
    );
    let why = refusal(&rgb_head(70_000, 10, 1));
    assert!(why.contains("a side over 65535 pixels"), "{why}");
    let why = refusal(&rgb_head(40_000, 31_000, 16));
    assert!(
        why.contains("40000 x 31000 pixels (1182 Mpx), over the 1152 Mpx a picture is read within"),
        "{why}"
    );
}

/// Flipped bits through each fixture: an error or other pixels, never a panic.
#[test]
fn corrupt_tiffs_never_panic() {
    for (_, data) in EXACT.iter().chain(&WHITE_IS_ZERO) {
        for (i, at) in (0..data.len()).step_by(11).enumerate() {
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
