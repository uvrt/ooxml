//! Pictures prepared, on made-up pictures: tiles are crops of the whole decode and cover it,
//! the overview is exact box means, detail and skipped tiles, refusals, each format's path.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use ooxml_prepare::{prepare, Options, PictureFormat, PrepareError, Prepared, Region, Tile};
use sha2::Digest;
use std::io::Cursor;

/// Made-up pixels (xorshift).
fn noise(len: usize, seed: u32) -> Vec<u8> {
    let mut state = seed;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        })
        .collect()
}

fn png_of(width: u32, height: u32, colour: png::ColorType, pixels: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(colour);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    writer.finish().unwrap();
    out
}

/// A PNG's pixels as RGBA (or RGB) and its size.
fn decoded(data: &[u8]) -> (u32, u32, png::ColorType, Vec<u8>) {
    let mut reader = png::Decoder::new(Cursor::new(data)).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    (info.width, info.height, info.color_type, buf)
}

fn options(max_side: u32, tile: u32, overlap: u32) -> Options {
    let formats = vec!["png".into()];
    Options {
        max_side,
        tile,
        overlap,
        formats,
        ..Options::default()
    }
}

/// `options` changed by `edit`.
fn with(mut options: Options, edit: impl FnOnce(&mut Options)) -> Options {
    edit(&mut options);
    options
}

/// Every tile of `prepared`, made from a fresh reader of `data`.
fn tiles(prepared: &Prepared, data: &[u8]) -> Vec<Tile> {
    prepared.tiles(data).unwrap().map(Result::unwrap).collect()
}

fn noted(prepared: &Prepared, words: &str) -> bool {
    prepared.notes.iter().any(|n| n.contains(words))
}

/// A GIF of one frame on a `width` x `height` screen.
fn gif_of(width: u16, height: u16, palette: &[u8], frame: (u16, u16, Vec<u8>)) -> Vec<u8> {
    let mut gif = Vec::new();
    let mut encoder = gif::Encoder::new(&mut gif, width, height, palette).unwrap();
    let (width, height, buffer) = (frame.0, frame.1, frame.2.into());
    encoder
        .write_frame(&gif::Frame {
            width,
            height,
            buffer,
            ..gif::Frame::default()
        })
        .unwrap();
    drop(encoder);
    gif
}

/// Every tile is the crop of the whole decode its region names (straight RGBA, alpha kept),
/// and the regions cover the picture exactly.
#[test]
fn tiles_are_crops_and_cover() {
    let (w, h) = (301u32, 203u32);
    let pixels = noise((w * h * 4) as usize, 7);
    let data = png_of(w, h, png::ColorType::Rgba, &pixels);
    let prepared = prepare(&data[..], &options(64, 128, 16)).unwrap();
    assert_eq!(prepared.format, PictureFormat::Png);
    assert_eq!(prepared.sha256, <[u8; 32]>::from(sha2::Sha256::digest(&data)));
    assert_eq!((prepared.grid.len(), prepared.tile_scale), (6, 1.0));
    let mut covered = vec![0u8; (w * h) as usize];
    let made = tiles(&prepared, &data);
    assert_eq!(made.len(), 6);
    for tile in &made {
        let Region { x, y, width, height } = tile.image.region;
        let (tw, th, colour, got) = decoded(&tile.image.data);
        assert_eq!((tw, th, colour), (width, height, png::ColorType::Rgba));
        for row in 0..height {
            let at = ((y + row) * w + x) as usize * 4;
            let want = &pixels[at..at + width as usize * 4];
            assert_eq!(
                &got[(row * width) as usize * 4..][..width as usize * 4],
                want,
                "{},{}",
                tile.row,
                tile.col
            );
            for col in 0..width {
                covered[((y + row) * w + x + col) as usize] += 1;
            }
        }
    }
    assert!(covered.iter().all(|c| *c >= 1));
}

/// The overview's pixels are the exact means of their step x step source blocks (odd edges
/// over the pixels there are).
#[test]
fn overview_is_exact_box_means() {
    let (w, h) = (103u32, 61u32);
    let pixels = noise((w * h * 3) as usize, 11);
    let data = png_of(w, h, png::ColorType::Rgb, &pixels);
    let prepared = prepare(&data[..], &options(20, 1536, 0)).unwrap();
    let step = 6u32; // ceil(103 / 20)
    let (ow, oh, colour, got) = decoded(&prepared.overview.data);
    assert_eq!((ow, oh, colour), (18, 11, png::ColorType::Rgb));
    assert_eq!(prepared.overview.scale, 1.0 / 6.0);
    // 103 / 20 is over min_shrink 2: one tile holds it, at source resolution
    assert_eq!(prepared.grid.len(), 1);
    for oy in 0..oh {
        for ox in 0..ow {
            for c in 0..3 {
                let (mut sum, mut count) = (0u32, 0u32);
                for y in oy * step..((oy + 1) * step).min(h) {
                    for x in ox * step..((ox + 1) * step).min(w) {
                        sum += u32::from(pixels[((y * w + x) * 3 + c) as usize]);
                        count += 1;
                    }
                }
                assert_eq!(
                    u32::from(got[((oy * ow + ox) * 3 + c) as usize]),
                    (sum + count / 2) / count
                );
            }
        }
    }
}

/// Past max_tiles, tiles are made halved, each pixel the mean of its 2^k x 2^k block, and the
/// record says so.
#[test]
fn tiles_past_max_tiles_are_halved() {
    let (w, h) = (300u32, 200u32);
    let pixels = noise((w * h * 3) as usize, 3);
    let data = png_of(w, h, png::ColorType::Rgb, &pixels);
    let prepared = prepare(&data[..], &with(options(64, 128, 0), |o| o.max_tiles = 1)).unwrap();
    assert_eq!((prepared.tile_scale, prepared.grid.len()), (0.25, 1));
    assert!(
        noted(&prepared, "tiles are at 1/4 of the source's size"),
        "{:?}",
        prepared.notes
    );
    let tile = &tiles(&prepared, &data)[0];
    assert_eq!(
        tile.image.region,
        Region {
            x: 0,
            y: 0,
            width: 300,
            height: 200
        }
    );
    let (tw, th, _, got) = decoded(&tile.image.data);
    assert_eq!((tw, th), (75, 50));
    let mean = |ox: u32, oy: u32, c: u32| {
        let sum: u32 = (0..16)
            .map(|i| u32::from(pixels[(((oy * 4 + i / 4) * w + ox * 4 + i % 4) * 3 + c) as usize]))
            .sum();
        u8::try_from((sum + 8) / 16).unwrap()
    };
    assert_eq!(got[((10 * 75 + 33) * 3 + 1) as usize], mean(33, 10, 1));
}

/// Tiles whose detail is below min_detail are listed, not made; detail is measured per tile.
#[test]
fn flat_tiles_are_skipped() {
    let (w, h) = (256u32, 64u32);
    let noisy = noise((w * h) as usize, 5);
    let pixels: Vec<u8> = (0..w * h)
        .map(|i| if i % w < 128 { noisy[i as usize] } else { 200 })
        .collect();
    let data = png_of(w, h, png::ColorType::Grayscale, &pixels);
    let prepared = prepare(&data[..], &with(options(32, 128, 0), |o| o.min_detail = Some(0.5))).unwrap();
    let detail: Vec<f64> = prepared.grid.iter().map(|t| t.detail).collect();
    assert_eq!(detail, [1.0, 0.0]);
    assert_eq!(prepared.skipped.len(), 1);
    assert_eq!(prepared.skipped[0].col, 1);
    let made = tiles(&prepared, &data);
    assert_eq!(made.iter().map(|t| (t.row, t.col)).collect::<Vec<_>>(), [(0, 0)]);
    assert_eq!(made[0].detail, 1.0);
}

fn refusal(result: Result<ooxml_prepare::Prepared, PrepareError>) -> String {
    match result {
        Err(PrepareError::Refused(why)) => why,
        other => panic!("not refused: {other:?}"),
    }
}

#[test]
fn refusals_say_what_to_send() {
    let data = png_of(2, 2, png::ColorType::Grayscale, &[0; 4]);
    let why = refusal(prepare(
        &data[..],
        &with(Options::default(), |o| o.formats = Vec::new()),
    ));
    assert!(why.contains("empty") && why.contains("[\"jpeg\", \"png\"]"), "{why}");
    let why = refusal(prepare(&data[..], &with(Options::default(), |o| o.quality = 0)));
    assert!(why.contains("1 to 100") && why.contains("85"), "{why}");
    let why = refusal(prepare(
        &data[..],
        &with(Options::default(), |o| o.formats = vec!["webp".into()]),
    ));
    assert!(why.contains("\"jpeg\" and \"png\""), "{why}");
    let why = refusal(prepare(&data[..], &options(64, 128, 128)));
    assert!(why.contains("below 128"), "{why}");
    let why = refusal(prepare(&b"RIFF\0\0\0\0AVI \0\0\0\0"[..], &Options::default()));
    assert!(
        why.contains("a format not prepared") && why.contains("PNG, JPEG, GIF, WebP, BMP, TIFF, EMF, WMF and SVG"),
        "{why}"
    );
    // a GIF whose screen is 65,535 x 65,535 is refused before anything is allocated
    let gif = gif_of(65_535, 65_535, &[0, 0, 0, 255, 255, 255], (1, 1, vec![0]));
    let why = refusal(prepare(&gif[..], &Options::default()));
    assert!(why.contains("decoded whole") && why.contains("Mpx budget"), "{why}");
    // JPEG alone makes a grey PNG a grey JPEG, without a note; with both, this flat one is
    // smaller as PNG, and a note says so
    let prepared = prepare(
        &data[..],
        &with(Options::default(), |o| o.formats = vec!["jpeg".into()]),
    )
    .unwrap();
    assert_eq!(prepared.overview.format, "jpeg");
    assert!(prepared.notes.is_empty(), "{:?}", prepared.notes);
    let prepared = prepare(&data[..], &Options::default()).unwrap();
    assert_eq!(prepared.overview.format, "png");
    assert!(prepared.notes[0].starts_with("png chosen: "), "{:?}", prepared.notes);
}

/// A CMYK JPEG over the shrink gets its overview (CMYK inks to sRGB) and its tiles.
#[test]
fn a_cmyk_jpeg_gets_its_overview_and_tiles() {
    let data = include_bytes!("../../ooxml-raster/tests/data/cmyk-patches-adobe.jpg");
    let prepared = prepare(&data[..], &options(32, 1536, 0)).unwrap();
    assert_eq!(
        (prepared.format, prepared.source_pixels),
        (PictureFormat::Jpeg, (256, 128))
    );
    let (w, h, _, got) = decoded(&prepared.overview.data);
    assert_eq!((w, h, prepared.overview.scale), (32, 16, 1.0 / 8.0));
    // the first patch is no ink: white
    assert!(got[..3].iter().all(|v| *v >= 250), "{:?}", &got[..3]);
    assert!(prepared.notes.is_empty(), "{:?}", prepared.notes);
    assert_eq!(prepared.grid.len(), 1);
    let tile = prepared.tiles(&data[..]).unwrap().next().unwrap().unwrap();
    let (w, h, _, got) = decoded(&tile.image.data);
    assert_eq!((w, h), (256, 128));
    assert!(got[..3].iter().all(|v| *v >= 250), "{:?}", &got[..3]);
}

/// A GIF's and a WebP's frames are decoded whole (and say so), then reduced and tiled as rows.
#[test]
fn gif_and_webp_decode_whole() {
    let pixels: Vec<u8> = (0..40 * 20).flat_map(|i| [(i % 40 * 6) as u8, 50, 90, 255]).collect();
    let mut webp = Vec::new();
    image_webp::WebPEncoder::new(&mut webp)
        .encode(&pixels, 40, 20, image_webp::ColorType::Rgba8)
        .unwrap();
    let prepared = prepare(&webp[..], &options(10, 16, 0)).unwrap();
    assert_eq!(
        (prepared.format, prepared.overview.pixels),
        (PictureFormat::Webp, (10, 5))
    );
    assert!(noted(&prepared, "WebP was decoded whole"));
    let made = tiles(&prepared, &webp);
    assert_eq!(made.len(), 6);
    let (_, _, colour, first) = decoded(&made[0].image.data);
    assert_eq!(colour, png::ColorType::Rgb);
    assert_eq!(&first[..6], &[0, 50, 90, 6, 50, 90]);
    // a 2 x 1 GIF, red then blue
    let gif = gif_of(2, 1, &[255, 0, 0, 0, 0, 255], (2, 1, vec![0, 1]));
    let prepared = prepare(&gif[..], &options(8, 16, 0)).unwrap();
    assert!(noted(&prepared, "GIF was decoded whole"));
    let (_, _, _, got) = decoded(&prepared.overview.data);
    assert_eq!(got, [255, 0, 0, 0, 0, 255]);
}

/// An uncompressed BMP (24-bit, bottom-up) reads as its pixels.
#[test]
fn a_bmp_reads() {
    // file header (size 70, pixels at 54), BITMAPINFOHEADER 2 x 2, one plane, 24 bits
    let mut bmp = [&b"BM"[..], &70u32.to_le_bytes(), &[0; 4], &54u32.to_le_bytes()].concat();
    [40u32, 2, 2, 1 | 24 << 16]
        .iter()
        .for_each(|v| bmp.extend(v.to_le_bytes()));
    bmp.extend([0; 24]);
    // bottom row: blue, green; top row: red, white (BGR, rows padded to 4 bytes)
    bmp.extend([255, 0, 0, 0, 255, 0, 0, 0, 0, 0, 255, 255, 255, 255, 0, 0]);
    let prepared = prepare(&bmp[..], &options(8, 16, 0)).unwrap();
    assert_eq!(prepared.format, PictureFormat::Bmp);
    let (_, _, colour, got) = decoded(&prepared.overview.data);
    assert_eq!(colour, png::ColorType::Rgb);
    assert_eq!(got, [255, 0, 0, 255, 255, 255, 0, 0, 255, 0, 255, 0]);
}

/// An SVG and an EMF are drawn with their long side at max_side, no tiles; an EMF without
/// the font tables is refused.
#[test]
fn vectors_are_drawn_at_the_overview_size() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="red"/></svg>"#;
    let prepared = prepare(&svg[..], &options(64, 1536, 0)).unwrap();
    let found = (prepared.format, prepared.source_pixels, prepared.overview.pixels);
    assert_eq!(found, (PictureFormat::Svg, (40, 20), (64, 32)));
    assert!(noted(&prepared, "no tiles"));
    let hex = "0100000058000000000000000000000063000000310000000000000000000000560a00002b05000020454d460000\
0100a800000005000000010000000000000000000000000000006000000060000000190000001900000027000000180000000100000000000000ff0\
0000000000000250000000c000000010000002b000000180000000a0000000a0000003c000000280000000e0000001400000000000000000000001\
4000000";
    let emf: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    let why = refusal(prepare(&emf[..], &Options::default()));
    assert!(why.contains("Options::metafile"), "{why}");
    let metafile = std::sync::Arc::new(ooxml_metafile::Options::new(ooxml_fonts::testing::repo_office_tables()));
    let prepared = prepare(&emf[..], &with(options(64, 1536, 0), |o| o.metafile = Some(metafile))).unwrap();
    assert_eq!((prepared.format, prepared.overview.pixels.0), (PictureFormat::Emf, 64));
}

/// A 4 x 4 px green PNG.
const GREEN: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAYAAACp8Z5+AAAAEUlEQVR4nGNgaGD4j4JJFwAAGmkX8QJJHLYAAAAASUVORK5CYII=";

/// A picture an SVG links to outside itself is not drawn, and a note says so without naming
/// it; one held in the SVG draws, with no such note.
#[test]
fn an_svg_links_to_no_file() {
    let folder = std::env::temp_dir().join(format!("ooxml-prepare-links-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("made%20up.png");
    let picture = png_of(4, 4, png::ColorType::Rgba, &[0, 128, 0, 255].repeat(16));
    std::fs::write(&file, &picture).unwrap();
    let drawn = |href: &str| {
        [
            format!(r#"<image width="8" height="8" href="{href}"/>"#),
            format!(
                r#"<filter id="f" x="0" y="0" width="1" height="1"><feImage href="{href}"/></filter><rect width="8" height="8" filter="url(#f)"/>"#
            ),
        ]
        .map(|content| {
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">{content}</svg>"#);
            let prepared = prepare(svg.as_bytes(), &options(8, 8, 0)).unwrap();
            let (.., pixels) = decoded(&prepared.overview.data);
            assert!(!noted(&prepared, "made"), "{:?}", prepared.notes);
            (pixels.iter().any(|b| *b != 0), noted(&prepared, "links to"))
        })
    };
    let linked = drawn(&file.display().to_string());
    let scheme = drawn(&format!("file://{}", file.display()));
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!((linked, scheme), ([(false, true); 2], [(false, true); 2]));
    assert_eq!(drawn(&format!("data:image/png;base64,{GREEN}")), [(true, false); 2]);
}
