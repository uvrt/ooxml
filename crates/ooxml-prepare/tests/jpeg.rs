//! The streaming JPEG writer on made-up pictures: decoded by jpeg-decoder and zune-jpeg, its
//! PSNR against the rows pushed is above a floor per quality and sampling; odd sizes, very
//! wide ones and restart markers decode; it holds one MCU row; its bytes are the same on
//! every platform (pinned SHA-256). Then prepare's output format rules, and JPEG tiles that
//! are crops of the picture.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]

use ooxml_prepare::{prepare, JpegError, JpegSettings, JpegWriter, Options, Sampling};
use sha2::Digest;
use std::io::Cursor;

/// A made-up photo, straight RGBA: smooth light, a hard edge, fine texture and noise.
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

fn settings(quality: u8, sampling: Sampling, restart: Option<u16>) -> JpegSettings {
    JpegSettings {
        quality,
        sampling,
        restart,
    }
}

fn encode(width: u32, height: u32, rgba: &[u8], settings: JpegSettings) -> Vec<u8> {
    let mut writer = JpegWriter::new(width, height, settings).unwrap();
    for row in rgba.chunks_exact(width as usize * 4) {
        writer.push(row).unwrap();
    }
    writer.finish().unwrap()
}

/// jpeg-decoder's pixels as RGB (a grey one's luma repeated) and its size.
fn decode(data: &[u8]) -> (u32, u32, Vec<u8>) {
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(data));
    let pixels = decoder.decode().unwrap();
    let info = decoder.info().unwrap();
    let rgb = match info.pixel_format {
        jpeg_decoder::PixelFormat::L8 => pixels.iter().flat_map(|&v| [v, v, v]).collect(),
        jpeg_decoder::PixelFormat::RGB24 => pixels,
        other => panic!("{other:?}"),
    };
    (u32::from(info.width), u32::from(info.height), rgb)
}

/// zune-jpeg's pixels as RGB.
fn decode_zune(data: &[u8]) -> (u32, u32, Vec<u8>) {
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_max_width(1 << 16)
        .set_max_height(1 << 16);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(Cursor::new(data), options);
    let pixels = decoder.decode().unwrap();
    let (w, h) = decoder.dimensions().unwrap();
    (w as u32, h as u32, pixels)
}

/// `rgba`'s RGB, or its luma as RGB for a grey JPEG.
fn reference(rgba: &[u8], grey: bool) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[r, g, b, _]| {
            if grey {
                let y = ((19_595 * u32::from(r) + 38_470 * u32::from(g) + 7_471 * u32::from(b) + 32_768) >> 16) as u8;
                [y, y, y]
            } else {
                [r, g, b]
            }
        })
        .collect()
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let mse = a
        .iter()
        .zip(b)
        .map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2))
        .sum::<f64>()
        / a.len() as f64;
    if mse == 0.0 {
        return f64::INFINITY;
    }
    10.0 * (255.0 * 255.0 / mse).log10()
}

/// Both decoders read it, at its size, and its PSNR is at least `floor` (each decoder's).
fn round_trip(width: u32, height: u32, rgba: &[u8], settings: JpegSettings, floor: f64) -> Vec<u8> {
    let data = encode(width, height, rgba, settings);
    let want = reference(rgba, settings.sampling == Sampling::Grey);
    for (name, (w, h, got)) in [("jpeg-decoder", decode(&data)), ("zune", decode_zune(&data))] {
        assert_eq!((w, h), (width, height), "{name} {settings:?}");
        let p = psnr(&want, &got);
        assert!(p >= floor, "{name} {width}x{height} {settings:?}: {p:.2} dB < {floor}");
    }
    data
}

/// The PSNR floors per quality and sampling on the made-up photo, pinned 0.3 dB under what
/// it measures. libjpeg (Pillow 13) measures the same on this picture to within 0.05 dB
/// (28.60, 30.45, 33.01 at 4:2:0; 30.27, 32.52, 38.33 at 4:4:4; 33.24, 35.56, 42.32 grey).
#[test]
fn psnr_floors_per_quality() {
    let (w, h) = (257, 163);
    let rgba = photo(w, h, 11);
    for (quality, sampling, floor) in [
        (50, Sampling::S420, 28.3),
        (85, Sampling::S420, 30.1),
        (95, Sampling::S420, 32.7),
        (50, Sampling::S444, 30.0),
        (85, Sampling::S444, 32.2),
        (95, Sampling::S444, 38.0),
        (50, Sampling::Grey, 33.0),
        (85, Sampling::Grey, 35.3),
        (95, Sampling::Grey, 42.0),
        (100, Sampling::S444, 51.0),
    ] {
        round_trip(w, h, &rgba, settings(quality, sampling, None), floor);
    }
    // higher quality is larger
    let size = |q| encode(w, h, &rgba, settings(q, Sampling::S420, None)).len();
    assert!(size(50) < size(85) && size(85) < size(95));
}

/// 1 x 1, odd sides that leave part MCUs (4:2:0's 16 x 16 too), and a very wide strip.
#[test]
fn odd_and_extreme_sizes_decode() {
    for (w, h) in [(1, 1), (17, 9), (15, 17), (33, 1), (1, 33), (31, 31)] {
        let rgba = photo(w, h, w * 31 + h);
        for sampling in [Sampling::S420, Sampling::S444, Sampling::Grey] {
            round_trip(w, h, &rgba, settings(90, sampling, None), 26.0);
        }
    }
    // a flat 1 x 1 comes back within a level or two
    let (_, _, got) = decode(&encode(1, 1, &[200, 100, 50, 255], JpegSettings::default()));
    assert!(
        got.iter().zip([200u8, 100, 50]).all(|(&g, w)| g.abs_diff(w) <= 2),
        "{got:?}"
    );
    let (w, h) = (30_000, 3);
    round_trip(w, h, &photo(w, h, 5), settings(85, Sampling::S420, None), 28.0);
}

/// Restart markers: RST0..RST7 in turn, every `restart` MCUs, and the same pixels.
#[test]
fn restart_markers() {
    let (w, h) = (100, 50);
    let rgba = photo(w, h, 3);
    let plain = encode(w, h, &rgba, settings(85, Sampling::S420, None));
    let data = round_trip(w, h, &rgba, settings(85, Sampling::S420, Some(3)), 30.0);
    let markers: Vec<u8> = data
        .windows(2)
        .filter(|p| p[0] == 0xFF && (0xD0..=0xD7).contains(&p[1]))
        .map(|p| p[1])
        .collect();
    // 7 x 4 MCUs, a marker before each third but the first
    assert_eq!(markers.len(), 28usize.div_ceil(3) - 1);
    assert!(markers.iter().enumerate().all(|(i, &m)| m == 0xD0 + (i % 8) as u8));
    assert!(data.windows(4).any(|p| p == [0xFF, 0xDD, 0, 4]));
    assert_eq!(decode(&plain).2, decode(&data).2);
}

/// It holds one MCU row of planes, whatever the height, besides what it has written.
#[test]
fn holds_one_mcu_row() {
    let (w, h) = (1_000, 200);
    let rgba = photo(w, 1, 9);
    for (sampling, lines, planes) in [(Sampling::S420, 16, 3), (Sampling::S444, 8, 3), (Sampling::Grey, 8, 1)] {
        let mut writer = JpegWriter::new(w, h, settings(85, sampling, None)).unwrap();
        let most = lines * (w as usize).div_ceil(lines) * lines * planes;
        for _ in 0..h {
            writer.push(&rgba).unwrap();
            assert!(
                writer.held_bytes() <= most,
                "{sampling:?}: {} > {most}",
                writer.held_bytes()
            );
        }
        assert!(writer.written() > 0);
        writer.finish().unwrap();
    }
}

/// Alpha is flattened onto white.
#[test]
fn alpha_on_white() {
    let rgba: Vec<u8> = (0..16 * 16).flat_map(|_| [0u8, 0, 0, 0]).collect();
    let (_, _, got) = decode(&encode(16, 16, &rgba, JpegSettings::default()));
    assert!(got.iter().all(|&v| v >= 253), "{:?}", &got[..6]);
}

#[test]
fn refusals() {
    let s = JpegSettings::default();
    assert_eq!(JpegWriter::new(0, 5, s).unwrap_err(), JpegError::Size(0, 5));
    assert_eq!(JpegWriter::new(70_000, 5, s).unwrap_err(), JpegError::Size(70_000, 5));
    assert_eq!(
        JpegWriter::new(5, 5, settings(0, Sampling::S420, None)).unwrap_err(),
        JpegError::Quality(0)
    );
    let mut writer = JpegWriter::new(2, 1, s).unwrap();
    assert!(matches!(writer.push(&[0; 4]), Err(JpegError::Row { expected: 8, .. })));
    writer.push(&[0; 8]).unwrap();
    assert!(matches!(writer.push(&[0; 8]), Err(JpegError::Rows { height: 1, .. })));
    let writer = JpegWriter::new(2, 2, s).unwrap();
    assert!(matches!(writer.finish(), Err(JpegError::Rows { height: 2, pushed: 0 })));
}

/// The same rows give the same bytes on every platform (CI runs this on Linux x86-64 and
/// macOS arm64): no fused multiply-add, no libm in the DCT.
#[test]
fn bytes_are_the_same_everywhere() {
    let hex = |data: &[u8]| {
        sha2::Sha256::digest(data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let rgba = photo(97, 61, 21);
    let got = [
        hex(&encode(97, 61, &rgba, settings(85, Sampling::S420, None))),
        hex(&encode(97, 61, &rgba, settings(50, Sampling::S444, Some(5)))),
        hex(&encode(97, 61, &rgba, settings(95, Sampling::Grey, None))),
    ];
    assert_eq!(got, PINNED, "{got:#?}");
}

const PINNED: [&str; 3] = [
    "1df7a071436bba8b7e24fa915988b033a9e861d4970dbc1345013e1d479aef14",
    "9270efbf2f55f9e02859f7c851d8f18e4e6891b838280f90045ebf0d4f01b2af",
    "6021507787fae3f1d20a6e64306958477f9325697caec26650823bf831de89aa",
];

fn png_of(width: u32, height: u32, colour: png::ColorType, pixels: &[u8], palette: Option<&[u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(colour);
    encoder.set_depth(png::BitDepth::Eight);
    if let Some(palette) = palette {
        encoder.set_palette(palette.to_vec());
    }
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    writer.finish().unwrap();
    out
}

fn rgb_of(rgba: &[u8]) -> Vec<u8> {
    reference(rgba, false)
}

/// An opaque RGB PNG with the default formats: a JPEG overview and JPEG tiles, each tile's
/// pixels the crop of the picture its region names (within JPEG's error).
#[test]
fn png_photo_gets_jpeg_tiles_that_are_crops() {
    let (w, h) = (1_100u32, 700u32);
    let rgba = photo(w, h, 17);
    let data = png_of(w, h, png::ColorType::Rgb, &rgb_of(&rgba), None);
    let options = Options {
        max_side: 200,
        tile: 400,
        overlap: 16,
        ..Options::default()
    };
    let prepared = prepare(Cursor::new(&data), &options).unwrap();
    assert_eq!(prepared.overview.format, "jpeg");
    let (ow, oh, _) = decode(&prepared.overview.data);
    assert_eq!((ow, oh), prepared.overview.pixels);
    assert_eq!(prepared.notes.len(), 1, "{:?}", prepared.notes);
    assert!(prepared.notes[0].starts_with("jpeg chosen: "), "{:?}", prepared.notes);
    let tiles: Vec<_> = prepared
        .tiles(Cursor::new(&data))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(tiles.len(), prepared.grid.len());
    for tile in tiles {
        assert_eq!(tile.image.format, "jpeg");
        let r = tile.image.region;
        let (tw, th, got) = decode(&tile.image.data);
        assert_eq!((tw, th), (r.width, r.height));
        let crop: Vec<u8> = (r.y..r.y + r.height)
            .flat_map(|y| {
                let at = ((y * w + r.x) * 4) as usize;
                rgb_of(&rgba[at..at + r.width as usize * 4])
            })
            .collect();
        let p = psnr(&crop, &got);
        assert!(p >= 30.0, "tile {},{}: {p:.2} dB", tile.row, tile.col);
    }
}

/// The output format rules: alpha or a palette keeps PNG; one format alone is kept; both
/// keep the smaller;
/// JPEG alone flattens alpha onto white and says so; a JPEG source stays JPEG.
#[test]
fn output_format_rules() {
    let (w, h) = (40u32, 30u32);
    let rgba = photo(w, h, 2);
    let format = |data: &[u8], formats: &[&str]| {
        let options = Options {
            formats: formats.iter().map(|f| (*f).to_owned()).collect(),
            ..Options::default()
        };
        let prepared = prepare(Cursor::new(data), &options).unwrap();
        (prepared.overview.format, prepared.notes)
    };
    let with_alpha = png_of(w, h, png::ColorType::Rgba, &rgba, None);
    assert_eq!(format(&with_alpha, &["jpeg", "png"]).0, "png");
    let (got, notes) = format(&with_alpha, &["jpeg"]);
    assert_eq!(got, "jpeg");
    assert!(notes.iter().any(|n| n.contains("flattened onto white")), "{notes:?}");
    let indexed = png_of(
        w,
        h,
        png::ColorType::Indexed,
        &vec![1; (w * h) as usize],
        Some(&[0, 0, 0, 9, 99, 199]),
    );
    assert_eq!(format(&indexed, &["jpeg", "png"]).0, "png");
    // an opaque raster: one format alone is kept, without a note; with both, the smaller
    // (this photo: JPEG, whichever is named first)
    let rgb = png_of(w, h, png::ColorType::Rgb, &rgb_of(&rgba), None);
    assert_eq!(format(&rgb, &["png"]), ("png", Vec::new()));
    assert_eq!(format(&rgb, &["jpeg"]), ("jpeg", Vec::new()));
    for formats in [["png", "jpeg"], ["jpeg", "png"]] {
        let (got, notes) = format(&rgb, &formats);
        assert_eq!(got, "jpeg");
        assert!(notes[0].starts_with("jpeg chosen: "), "{notes:?}");
    }
    let source = encode(w, h, &rgba, JpegSettings::default());
    assert_eq!(format(&source, &["png", "jpeg"]).0, "jpeg");
    assert_eq!(format(&source, &["png"]).0, "png");
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="10" height="10" fill="red"/></svg>"#;
    assert_eq!(format(svg, &["jpeg", "png"]).0, "png");
    let (got, notes) = format(svg, &["jpeg"]);
    assert_eq!(got, "jpeg");
    assert!(
        notes.iter().any(|n| n.contains("vector picture is a JPEG")),
        "{notes:?}"
    );
}

/// A made-up drawing, straight RGBA: flat panels in a few colours, a grid of one-pixel lines
/// and outlined boxes (a plan or a chart).
fn drawing(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let panel = [[236, 240, 248], [255, 255, 255], [250, 236, 214], [222, 242, 226]]
                [((x / 300 + y / 220) % 4) as usize];
            let line = x % 60 == 0 || y % 60 == 0;
            let wall = (x % 300 < 4) || (y % 220 < 4);
            let pixel = if wall {
                [40, 40, 48]
            } else if line {
                [170, 180, 200]
            } else {
                panel
            };
            out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    out
}

/// A made-up screenshot, straight RGBA: a title bar, a side panel, and lines of dark
/// glyph-like strokes on white (text).
fn screenshot(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let pixel = if y < 32 {
                [32, 90, 160]
            } else if x < 180 {
                if (y - 32) % 28 < 18 && (8..150).contains(&x) && (x / 7 + y / 28) % 5 != 0 {
                    [60, 60, 70]
                } else {
                    [242, 242, 246]
                }
            } else {
                let (line, row) = ((y - 32) / 20, (y - 32) % 20);
                let glyph = (x - 180) / 9;
                let (gx, seed) = ((x - 180) % 9, glyph * 31 + line * 17);
                let ink = (5..16).contains(&row)
                    && gx < 6
                    && seed % 7 != 0
                    && match seed % 4 {
                        0 => gx == 0 || row == 5 || row == 15,
                        1 => gx == 2 || row == 10,
                        2 => gx == 0 || gx == 5,
                        _ => (gx + row) % 5 == 0,
                    };
                if ink {
                    [20, 20, 24]
                } else {
                    [255, 255, 255]
                }
            };
            out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
        }
    }
    out
}

/// With both formats allowed, an opaque raster's overview is written both ways and the
/// smaller is kept: a drawing and a screenshot are PNG, a photo is JPEG; the tiles follow the
/// overview's format; a note says which and by how much; one format alone is kept.
#[test]
fn the_smaller_format_at_the_overview_is_kept() {
    let options = Options {
        max_side: 300,
        tile: 512,
        ..Options::default()
    };
    let check = |rgba: &[u8], (w, h): (u32, u32), options: &Options, expected: &str| {
        let data = png_of(w, h, png::ColorType::Rgb, &rgb_of(rgba), None);
        let prepared = prepare(Cursor::new(&data), options).unwrap();
        assert_eq!(prepared.overview.format, expected, "{:?}", prepared.notes);
        let other = if expected == "png" { "jpeg" } else { "png" };
        let note = &prepared.notes[0];
        let head = format!("{expected} chosen: ");
        let rest = note.strip_prefix(&head).unwrap_or_else(|| panic!("{note}"));
        let (times, rest) = rest.split_once('\u{d7}').unwrap();
        let times: f64 = times.parse().unwrap();
        assert!(times >= 1.0, "{note}");
        let kept = prepared.overview.data.len();
        assert!(
            rest.starts_with(&format!(" smaller than {other} at the overview (")),
            "{note}"
        );
        let counts: Vec<usize> = rest
            .split_once('(')
            .unwrap()
            .1
            .split(" bytes")
            .next()
            .unwrap()
            .split(" vs ")
            .map(|n| n.replace(',', "").parse().unwrap())
            .collect();
        assert_eq!(counts[0], kept, "{note}");
        assert!(counts[1] >= kept, "{note}");
        assert!((times - counts[1] as f64 / kept as f64).abs() < 0.051, "{note}");
        assert!(
            note.ends_with(&format!("send formats [\"{other}\"] or [\"{expected}\"] to force one")),
            "{note}"
        );
        let tiles: Vec<_> = prepared
            .tiles(Cursor::new(&data))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(tiles.len(), prepared.grid.len());
        assert!(tiles.iter().all(|t| t.image.format == expected));
        // one format alone: kept, with no note
        for alone in ["png", "jpeg"] {
            let one = Options {
                formats: vec![alone.into()],
                ..options.clone()
            };
            let prepared = prepare(Cursor::new(&data), &one).unwrap();
            assert_eq!(prepared.overview.format, alone);
            assert!(prepared.notes.is_empty(), "{:?}", prepared.notes);
            let tiles = prepared.tiles(Cursor::new(&data)).unwrap().map(Result::unwrap);
            assert!(tiles.into_iter().all(|t| t.image.format == alone));
        }
        prepared.grid.len()
    };
    let (w, h) = (1_200, 800);
    assert!(check(&drawing(w, h), (w, h), &options, "png") > 1);
    let (w, h) = (800, 500);
    assert_eq!(check(&screenshot(w, h), (w, h), &Options::default(), "png"), 0);
    let (w, h) = (900, 600);
    assert!(check(&photo(w, h, 5), (w, h), &options, "jpeg") > 1);
}
