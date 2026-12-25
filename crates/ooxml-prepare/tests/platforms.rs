//! The same pixels on every platform: made-up pictures of each format, whole and damaged (cut
//! short, bits flipped), read by [`prepare`] and drawn by [`ooxml_raster::rasterise`], their
//! pixels, and which are refused, pinned. The pins were made on x86-64; rust.yml's `test-aarch64` holds
//! aarch64, whose SIMD code is other code, to them; only what jpeg-decoder decodes has a pin
//! per architecture. And zune-jpeg's SIMD code (AVX2, NEON)
//! against its own scalar code.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation
)]

use ooxml_prepare::{prepare, JpegSettings, JpegWriter, Options, Sampling};
use sha2::Digest;
use std::io::Cursor;
use zune_jpeg::zune_core::{colorspace::ColorSpace, options::DecoderOptions};

/// Fixtures of `tests/data` the writers here cannot make, by format. The two lossy WebPs are
/// made-up pixels, written by Pillow 12 (libwebp, quality 75).
const JPEG: &str = "411_37x23_rst.jpg 422_37x23.jpg 440_37x23.jpg cmyk_37x23.jpg rgb_37x23.jpg ycck_37x23.jpg \
    progressive/420_37x23_prog.jpg progressive/420_37x23_progrst.jpg progressive/422_37x23_prog.jpg \
    progressive/440_37x23_sa.jpg progressive/cmyk_37x23_prog.jpg lossless/rgb_8.jpg";
const WEBP: &str = "webp/lossy_64x64.webp webp/lossy_alpha_33x31.webp";
const TIFF: &str =
    "tiff/bilevel_group4_fill1.tif tiff/cmyk8_lzw.tif tiff/grey16_lzw_predictor.tif tiff/jpeg_ycbcr.tif \
    tiff/palette8_lzw.tif tiff/rgb8_deflate_predictor.tif tiff/rgb8_packbits.tif tiff/rgba8_lzw.tif";

/// Around the 8, 16 and 32 samples SIMD code takes at a time.
const SIZES: [(u32, u32); 7] = [(1, 1), (7, 5), (8, 8), (16, 17), (33, 31), (64, 64), (127, 65)];

type Pictures = Vec<(String, Vec<u8>)>;

fn next(state: &mut u32) -> usize {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state as usize
}

/// A made-up photo, straight RGBA: slopes, edges and grain, integers only.
fn photo(width: u32, height: u32) -> Vec<u8> {
    let mut state = 7;
    let wave = |v: u32| (v % 256).abs_diff(128) * 2;
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let grain = next(&mut state) as u32 % 16;
            let edge = if (x + 2 * y) % 41 < 9 { 60 } else { 0 };
            let v = |k: u32| (wave(x * k + y * 5) + grain).saturating_sub(edge).min(255) as u8;
            [v(3), v(7), v(11), wave(x * 9 + y) as u8 | 1]
        })
        .collect()
}

fn fixtures(names: &str) -> Pictures {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let read = |name: &str| (name.to_string(), std::fs::read(folder.join(name)).unwrap());
    names.split_whitespace().map(read).collect()
}

fn jpeg(width: u32, height: u32, sampling: Sampling, quality: u8, restart: Option<u16>) -> Vec<u8> {
    let settings = JpegSettings {
        quality,
        sampling,
        restart,
    };
    let mut writer = JpegWriter::new(width, height, settings).unwrap();
    for row in photo(width, height).chunks_exact(width as usize * 4) {
        writer.push(row).unwrap();
    }
    writer.finish().unwrap()
}

fn jpegs() -> Pictures {
    let mut out = fixtures(JPEG);
    for (w, h) in SIZES {
        for (sampling, quality, restart) in [
            (Sampling::S420, 85, None),
            (Sampling::S420, 30, Some(3)),
            (Sampling::S444, 100, None),
            (Sampling::Grey, 85, None),
        ] {
            let data = jpeg(w, h, sampling, quality, restart);
            out.push((format!("{w}x{h} {sampling:?} {quality}"), data));
        }
    }
    out
}

fn webps() -> Pictures {
    let mut out = fixtures(WEBP);
    for (w, h) in SIZES {
        let mut webp = Vec::new();
        image_webp::WebPEncoder::new(&mut webp)
            .encode(&photo(w, h), w, h, image_webp::ColorType::Rgba8)
            .unwrap();
        out.push((format!("{w}x{h} lossless"), webp));
    }
    out
}

/// A PNG per row filter and pixel size: the filters are what png has SIMD code for.
fn pngs() -> Pictures {
    use png::{ColorType, Filter};
    let mut out = Pictures::new();
    for (w, h) in SIZES {
        for filter in [Filter::NoFilter, Filter::Sub, Filter::Up, Filter::Avg, Filter::Paeth] {
            for colour in [ColorType::Rgb, ColorType::Rgba, ColorType::Grayscale] {
                let mut pixels = photo(w, h);
                pixels.truncate(w as usize * h as usize * colour.samples());
                let mut data = Vec::new();
                let mut encoder = png::Encoder::new(&mut data, w, h);
                encoder.set_color(colour);
                encoder.set_filter(filter);
                encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
                out.push((format!("{w}x{h} {filter:?} {colour:?}"), data));
            }
        }
    }
    out
}

/// `pictures`, and of each fixture and each made here at 33 x 31 four copies cut short and
/// fourteen with one to three bits flipped, every other time in the first 700 bytes, where the
/// headers are.
fn with_damaged(pictures: Pictures) -> Pictures {
    let mut state = 11;
    let mut out = Pictures::new();
    for (name, data) in pictures {
        if !name.contains('.') && !name.starts_with("33x31") {
            out.push((name, data));
            continue;
        }
        for k in 0..4 {
            let end = 4 + next(&mut state) % (data.len() - 4);
            out.push((format!("{name}, cut {k}"), data[..end].to_vec()));
        }
        for k in 0..14 {
            let mut copy = data.clone();
            let end = if k % 2 == 0 { data.len().min(700) } else { data.len() };
            for _ in 0..=k % 3 {
                copy[4 + next(&mut state) % (end - 4)] ^= 1 << (next(&mut state) % 8);
            }
            out.push((format!("{name}, flip {k}"), copy));
        }
        out.push((name, data));
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    sha2::Sha256::digest(bytes)[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The pixels of a PNG as a digest.
fn png_pixels(data: &[u8]) -> String {
    let mut reader = png::Decoder::new(Cursor::new(data)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut pixels).unwrap();
    hex(&pixels)
}

/// What [`prepare`] makes of `data`: its overview and tiles, or why not.
fn prepared(data: &[u8]) -> Result<String, String> {
    let options = Options {
        max_side: 24,
        tile: 48,
        min_shrink: 1.0,
        formats: vec!["png".into()],
        ..Options::default()
    };
    let read = || {
        let prepared = prepare(data, &options)?;
        let mut out = format!("{:?} {}", prepared.source_pixels, png_pixels(&prepared.overview.data));
        for tile in prepared.tiles(data)? {
            out = format!("{out} {}", png_pixels(&tile?.image.data));
        }
        Ok(out)
    };
    read().map_err(|e: ooxml_prepare::PrepareError| e.to_string())
}

/// `data` drawn by resvg, scaled to 127 x 65.
fn drawn(data: &[u8], mime: &str) -> Result<String, String> {
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="127" height="65"><image width="127" height="65" href="data:image/{mime};base64,{}"/></svg>"#,
        ooxml_base::base64::encode(data)
    );
    let raster = ooxml_raster::rasterise(
        &svg,
        &ooxml_raster::FontSet::empty(),
        &ooxml_raster::RasterOptions::default(),
    );
    raster.map(|r| hex(r.premultiplied())).map_err(|e| e.to_string())
}

/// Whether `name` is a CMYK or YCCK JPEG, or a damaged copy of one.
fn has_inks(name: &str) -> bool {
    name.contains("cmyk") || name.contains("ycck")
}

/// Each format's pictures, whole and damaged: how many, and the digest of what every one gave.
/// `cargo test -p ooxml-prepare --test platforms -- --nocapture` lists them one by one, to
/// compare two machines.
#[test]
fn pictures_are_the_same_everywhere() {
    let mut got = Vec::new();
    for (mime, pictures) in [
        ("jpeg", jpegs()),
        ("webp", webps()),
        ("png", pngs()),
        ("tiff", fixtures(TIFF)),
    ] {
        let pictures = with_damaged(pictures);
        let (mut read, mut draw) = (String::new(), String::new());
        for (name, data) in &pictures {
            println!("{mime} {name}");
            let line = prepared(data);
            println!("  prepared {line:?}");
            read.push_str(line.as_deref().unwrap_or("refused"));
            // a TIFF is not drawn from an SVG; a CMYK JPEG drawn has pins of its own, below
            if mime != "tiff" && !has_inks(name) {
                let line = drawn(data, mime);
                println!("  drawn {line:?}");
                draw.push_str(line.as_deref().unwrap_or("refused"));
            }
        }
        got.push(format!(
            "{mime} {} {} {}",
            pictures.len(),
            hex(read.as_bytes()),
            hex(draw.as_bytes())
        ));
    }
    assert_eq!(got, PINNED, "{got:#?}");
}

const PINNED: [&str; 4] = [
    "jpeg 328 a8daf1aa494211cb 53b968b7f6834946",
    "webp 63 c626cf6093c5e906 b36ee1315bad299a",
    "png 375 671db00c49bf86b4 81a64f86b81aaf84",
    "tiff 152 3ce4e706594747be e3b0c44298fc1c14",
];

/// What jpeg-decoder decodes for ooxml-raster -- a CMYK or YCCK JPEG drawn, an ordinary one at
/// half its size -- pinned per architecture: on x86-64 it runs its SSSE3 code, on aarch64 its
/// scalar code (its NEON code needs a nightly compiler), and the two round differently. SSSE3
/// against scalar on 91 made-up JPEGs (jpeg-decoder 0.3.2, 2026-12-25):
///
/// | JPEGs | size | most, of 255 levels | samples that differ |
/// |---|---|---|---|
/// | CMYK, YCCK | full | 2 | 2 % |
/// | CMYK, YCCK | 1/2 to 1/8 | 0 | none |
/// | others | full | 3 | 4.6 % |
/// | others | 1/2 to 1/8 | 1 | 0.7 % |
///
/// Its scalar code everywhere (`platform_independent`) would be slower on x86-64.
#[test]
fn jpeg_decoders_rounding_is_pinned_per_architecture() {
    let mut inks = String::new();
    for (name, data) in with_damaged(jpegs()).iter().filter(|(name, _)| has_inks(name)) {
        let line = drawn(data, "jpeg");
        println!("{name}\n  drawn {line:?}");
        inks.push_str(line.as_deref().unwrap_or("refused"));
    }
    // past SMALL_SIDE, so decoded at 1/2
    let (w, h) = (600u32, 400u32);
    let small = ooxml_raster::small(&jpeg(w, h, Sampling::S420, 85, None)).unwrap();
    let centre = |at: u32, side: u32| f64::from(2 * at + 1) / f64::from(side);
    let half: Vec<u8> = (0..h / 2)
        .flat_map(|y| (0..w / 2).map(move |x| (x, y)))
        .flat_map(|(x, y)| small.at(centre(x, w), centre(y, h)).unwrap())
        .collect();
    let got = [
        format!("CMYK drawn {}", hex(inks.as_bytes())),
        format!("1/2 {}", hex(&half)),
    ];
    assert_eq!(got, JPEG_DECODER, "{got:#?}");
}

/// jpeg-decoder's SSSE3 rounding.
#[cfg(target_arch = "x86_64")]
const JPEG_DECODER: [&str; 2] = ["CMYK drawn 05f0703b035054e4", "1/2 39cca93624daaecc"];
/// jpeg-decoder's scalar rounding.
#[cfg(not(target_arch = "x86_64"))]
const JPEG_DECODER: [&str; 2] = ["CMYK drawn f36515d5a85f006f", "1/2 89e2f3bbaf36a8bc"];

/// zune-jpeg takes its SIMD code where the processor has it (on aarch64 always), and that code
/// gives the scalar code's pixels and refusals.
#[test]
fn zunes_simd_code_is_its_scalar_code() {
    let simd = DecoderOptions::default();
    assert_eq!(simd.use_neon(), cfg!(target_arch = "aarch64"));
    let mut differ = Vec::new();
    for (name, data) in with_damaged(jpegs()) {
        for colour in [ColorSpace::RGB, ColorSpace::RGBA] {
            let decode = |options: DecoderOptions| {
                let options = options.jpeg_set_out_colorspace(colour);
                let mut decoder = zune_jpeg::JpegDecoder::new_with_options(Cursor::new(&data[..]), options);
                decoder.decode().map_err(|e| format!("{e:?}"))
            };
            if decode(simd) != decode(simd.set_use_unsafe(false)) {
                differ.push(format!("{name} {colour:?}"));
            }
        }
    }
    assert!(differ.is_empty(), "{differ:#?}");
}
