//! Owns: pictures drawn much smaller than their pixels, halved before resvg draws them
//! ([`crate::PictureScaling::Halved`]): each `<image>` naming a held picture
//! (`ooxml-picture:N`) has its drawn size in device pixels read from the document (its
//! `width` and `height`, the `transform`s above it, the root's `viewBox` and the fit), and
//! where the picture stays at least [`PICTURE_SCALING_2026_12_04`] times that size after a
//! halving, it names the picture's level halved as often as that holds (`ooxml-picture:N.L`)
//! instead ([`halved`]); the levels themselves, made by 2 x 2 box averages of the picture as
//! resvg decodes it, kept with the picture as decoded pixels and handed to resvg as they are
//! (`usvg::ImageKind::Decoded`, third_party/PATCHES.md) ([`Levels`]).
//!
//! Must not: halve a picture drawn inside a `pattern`, `mask`, `clipPath`, `filter`,
//! `marker`, `symbol` or `defs`, or a nested `svg` (its drawn size is not read here; it stays
//! drawn directly), decode a picture but a PNG or JPEG (or a WebP over its decode budget,
//! [`crate::budget`]), or change anything but the `href` of a picture it halves.

use crate::pictures::Held;
use crate::raster::Fit;
use ooxml_base::held::{Charge, DECK_PICTURES};
use resvg::tiny_skia::{IntSize, Pixmap, Transform};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use usvg::{roxmltree, DecodedImage};

/// Decision picture-scaling-2026-12-04 (`crates/ooxml-oracle/powerpoint/observations/
/// picture-scaling.json`): PowerPoint draws a picture much smaller than its pixels as if it
/// were area-averaged first. Halving by 2 x 2 box averages while the picture stays at least
/// this many times its drawn size after a halving, resvg drawing the rest, is within a
/// quarter level of the closest threshold at every ratio measured (8x to 1.5x down, zone
/// plate, line art, photo-like, grey-scale filtered).
pub const PICTURE_SCALING_2026_12_04: f64 = 1.5;

/// The halvings at most (a picture 65,536 times its drawn size).
const MOST: u8 = 16;

/// The halvings a picture of `source` pixels drawn at `drawn` device pixels takes.
#[must_use]
pub fn halvings(source: (u32, u32), drawn: (f64, f64)) -> u8 {
    let keep = PICTURE_SCALING_2026_12_04;
    let (mut w, mut h) = source;
    let mut count = 0;
    while count < MOST && f64::from(w) / 2.0 >= keep * drawn.0 && f64::from(h) / 2.0 >= keep * drawn.1 {
        w = w.div_ceil(2);
        h = h.div_ceil(2);
        count += 1;
    }
    count
}

/// A picture's halved levels, made when first asked for and kept (`Send + Sync`).
#[derive(Debug, Default)]
pub(crate) struct Levels {
    /// Its pixel size from its header; `None` where it is not a PNG or JPEG resvg decodes.
    size: OnceLock<Option<(u32, u32)>>,
    /// Each level made, by its halvings.
    made: Mutex<BTreeMap<u8, Made>>,
}

/// A level made: its pixels, and how long making it took where it was made ahead of the draw
/// that first asks for it and that draw has not had it yet ([`Levels::made_ahead`]).
#[derive(Debug)]
struct Made {
    pixels: Arc<DecodedImage>,
    unreported: Option<Duration>,
    /// Its pixels, charged while it lives (`ooxml_base::held::DECK_PICTURES`).
    _charge: Charge,
}

impl Made {
    fn new(pixels: Arc<DecodedImage>, unreported: Option<Duration>) -> Made {
        let charge = Charge::new(&DECK_PICTURES, pixels.data().len());
        Made {
            pixels,
            unreported,
            _charge: charge,
        }
    }
}

impl Levels {
    /// The bytes its levels hold.
    pub(crate) fn size(&self) -> usize {
        let made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        made.values().map(|level| level.pixels.data().len()).sum()
    }

    /// The pixel size of `data`, a PNG's or JPEG's, read from its header once.
    pub(crate) fn pixels(&self, data: &[u8]) -> Option<(u32, u32)> {
        *self.size.get_or_init(|| header_size(data))
    }

    /// `data` halved `level` times, the first `first` of them in a reduced decode
    /// ([`crate::reduce`], its decoded planes within `most_bytes`) and the rest by halving (a
    /// picture's `first` is fixed by its size, so a level is one picture's whatever asks);
    /// `None` where it cannot be decoded.
    pub(crate) fn reduced(&self, data: &[u8], level: u8, first: u8, most_bytes: usize) -> Option<Arc<DecodedImage>> {
        self.timed(data, level, first, most_bytes).map(|(pixels, _)| pixels)
    }

    /// [`Levels::reduced`], with how long making it took for this ask: the time it took where
    /// this ask made it, or where it was made ahead and this is the first ask since; else none
    /// (it was kept), as a draw that made it itself would have found.
    pub(crate) fn timed(
        &self,
        data: &[u8],
        level: u8,
        first: u8,
        most_bytes: usize,
    ) -> Option<(Arc<DecodedImage>, Duration)> {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(kept) = made.get_mut(&level) {
            return Some((Arc::clone(&kept.pixels), kept.unreported.take().unwrap_or_default()));
        }
        let started = Instant::now();
        let pixels = Arc::new(make(data, level, first, most_bytes)?);
        let took = started.elapsed();
        made.insert(level, Made::new(Arc::clone(&pixels), None));
        Some((pixels, took))
    }

    /// [`Levels::reduced`] ahead of the draw that will ask for it, the time it takes kept for
    /// that draw ([`Levels::timed`]).
    pub(crate) fn made_ahead(&self, data: &[u8], level: u8, first: u8, most_bytes: usize) {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        if made.contains_key(&level) {
            return;
        }
        let started = Instant::now();
        if let Some(pixels) = make(data, level, first, most_bytes) {
            let unreported = Some(started.elapsed());
            made.insert(level, Made::new(Arc::new(pixels), unreported));
        }
    }
}

/// `data` halved `level` times, as [`Levels::reduced`] makes it.
fn make(data: &[u8], level: u8, first: u8, most_bytes: usize) -> Option<DecodedImage> {
    if first == 0 {
        let mut pixmap = decode(data)?;
        for _ in 0..level {
            pixmap = halve(&pixmap)?;
        }
        return straight_8_bit(pixmap);
    }
    let start = if kind(data)? {
        crate::reduce::png(data, first)?
    } else {
        crate::reduce::jpeg(data, first, most_bytes)?
    };
    let (w, h) = (start.width(), start.height());
    let mut pixmap = Pixmap::from_vec(start.data().to_vec(), IntSize::from_wh(w, h)?)?;
    for _ in first..level {
        pixmap = halve(&pixmap)?;
    }
    let (w, h) = (pixmap.width(), pixmap.height());
    DecodedImage::new(w, h, pixmap.take())
}

/// Whether `data` is a PNG, and else whether a JPEG.
fn kind(data: &[u8]) -> Option<bool> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(true)
    } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(false)
    } else {
        None
    }
}

/// A PNG's or JPEG's pixel size, from its header.
fn header_size(data: &[u8]) -> Option<(u32, u32)> {
    if kind(data)? {
        let info = png::Decoder::new(std::io::Cursor::new(data)).read_info().ok()?;
        let (w, h) = info.info().size();
        Some((w, h))
    } else {
        let mut decoder = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(data));
        decoder.decode_headers().ok()?;
        let info = decoder.info()?;
        // no height where a DNL marker after its data gives it ([`crate::budget`] refuses it)
        (info.height > 0).then(|| (u32::from(info.width), u32::from(info.height)))
    }
}

/// `data` decoded as resvg decodes it (`resvg::image`, 0.48.1): a PNG by tiny-skia, a JPEG by
/// zune-jpeg as RGBA; but a CMYK or YCCK JPEG by [`crate::reduce::jpeg`]'s conversion, its inks
/// to sRGB, as at every other level.
fn decode(data: &[u8]) -> Option<Pixmap> {
    if data.get(..4) == Some(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        return webp(data);
    }
    if kind(data)? {
        Pixmap::decode_png(data).ok()
    } else {
        use zune_jpeg::zune_core::colorspace::ColorSpace;
        use zune_jpeg::zune_core::options::DecoderOptions;
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut decoder = zune_jpeg::JpegDecoder::new_with_options(std::io::Cursor::new(data), options);
        decoder.decode_headers().ok()?;
        if matches!(decoder.input_colorspace()?, ColorSpace::CMYK | ColorSpace::YCCK) {
            // opaque: its premultiplied pixels are its straight ones
            let image = crate::reduce::jpeg(data, 0, usize::MAX)?;
            let size = IntSize::from_wh(image.width(), image.height())?;
            return Pixmap::from_vec(image.data().to_vec(), size);
        }
        if decoder.output_colorspace()? != ColorSpace::RGBA {
            return None;
        }
        let pixels = decoder.decode().ok()?;
        let info = decoder.info()?;
        Pixmap::from_vec(pixels, IntSize::from_wh(u32::from(info.width), u32::from(info.height))?)
    }
}

/// A WebP decoded whole, premultiplied as resvg premultiplies a decoded picture (only for one
/// over its decode budget, [`crate::budget`], to be halved: resvg decodes the rest itself).
fn webp(data: &[u8]) -> Option<Pixmap> {
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(data)).ok()?;
    let (width, height) = decoder.dimensions();
    let alpha = decoder.has_alpha();
    let mut pixels = vec![0; decoder.output_buffer_size()?];
    decoder.read_image(&mut pixels).ok()?;
    let rgba: Vec<u8> = if alpha {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[r, g, b, a]| {
                let p = resvg::tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
                [p.red(), p.green(), p.blue(), p.alpha()]
            })
            .collect()
    } else {
        pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect()
    };
    Pixmap::from_vec(rgba, IntSize::from_wh(width, height)?)
}

/// `pixmap` halved: each pixel the rounded mean of the 2 x 2 block it covers, premultiplied
/// (an odd last row or column over the pixels there are, as Pillow's `reduce` makes it).
fn halve(pixmap: &Pixmap) -> Option<Pixmap> {
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let (hw, hh) = (w.div_ceil(2), h.div_ceil(2));
    let stride = w * 4;
    let mut out = vec![0u8; hw * hh * 4];
    for (rows, line) in pixmap.data().chunks(2 * stride).zip(out.chunks_exact_mut(hw * 4)) {
        let (top, bottom) = rows.split_at(stride.min(rows.len()));
        // an odd last row is averaged with itself: the same mean as over its pixels alone
        let bottom = if bottom.is_empty() { top } else { bottom };
        let (top_pairs, top_last) = top.as_chunks::<8>();
        let (bottom_pairs, bottom_last) = bottom.as_chunks::<8>();
        let pixels = line.as_chunks_mut::<4>().0;
        for ((t, b), pixel) in top_pairs.iter().zip(bottom_pairs).zip(pixels.iter_mut()) {
            let (t0, t1) = t.split_at(4);
            let (b0, b1) = b.split_at(4);
            for ((((value, a), c), d), e) in pixel.iter_mut().zip(t0).zip(t1).zip(b0).zip(b1) {
                *value = ((u16::from(*a) + u16::from(*c) + u16::from(*d) + u16::from(*e) + 2) / 4) as u8;
            }
        }
        // an odd last column: its two pixels (or one, twice)
        if let Some(pixel) = pixels.get_mut(top_pairs.len()).filter(|_| !top_last.is_empty()) {
            for ((value, a), b) in pixel.iter_mut().zip(top_last).zip(bottom_last) {
                *value = (u16::from(*a) + u16::from(*b)).div_ceil(2) as u8;
            }
        }
    }
    Pixmap::from_vec(out, IntSize::from_wh(u32::try_from(hw).ok()?, u32::try_from(hh).ok()?)?)
}

/// `pixmap`'s pixels as a decoded 8-bit picture with straight alpha holds them, premultiplied
/// again as resvg premultiplies a decoded PNG (tiny-skia's `demultiply`, then `premultiply`): a
/// level is a picture like any other, its colour where alpha is partial rounded to 8 bits.
fn straight_8_bit(mut pixmap: Pixmap) -> Option<DecodedImage> {
    for pixel in pixmap.pixels_mut() {
        *pixel = pixel.demultiply().premultiply();
    }
    let (w, h) = (pixmap.width(), pixmap.height());
    DecodedImage::new(w, h, pixmap.take())
}

/// Elements whose `<image>`s are not drawn where they stand, or not at a size read here.
const APART: &[&str] = &[
    "pattern", "mask", "clipPath", "filter", "marker", "symbol", "defs", "svg",
];

/// A length as usvg reads a root's `width`: a number, in `px` or none.
fn length(text: &str) -> Option<f64> {
    let text = text.trim();
    let number = text.strip_suffix("px").unwrap_or(text).trim();
    number.parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0)
}

/// `held` with each picture drawn at least [`PICTURE_SCALING_2026_12_04`] times smaller than a
/// halving of it named by its level halved as often as that holds, drawn at `fit`; `held`
/// itself where none is.
pub(crate) fn halved(held: &Held, fit: Fit) -> Cow<'_, Held> {
    match renamed(held, fit) {
        Some(svg) => Cow::Owned(Held {
            svg,
            pictures: held.pictures.clone(),
        }),
        None => Cow::Borrowed(held),
    }
}

/// The document's text with the halved pictures renamed; `None` where none is.
fn renamed(held: &Held, fit: Fit) -> Option<String> {
    use ooxml_scene::markup::PICTURE_SCHEME;
    if !held.svg.contains(PICTURE_SCHEME) {
        return None;
    }
    let parsing = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let document = roxmltree::Document::parse_with_options(&held.svg, parsing).ok()?;
    let root = document.root_element();
    let (width, height) = (length(root.attribute("width")?)?, length(root.attribute("height")?)?);
    // the fit's scale (usvg's tree size, rounded as `to_int_size` rounds it)
    let size = IntSize::from_wh(width.round().max(1.0) as u32, height.round().max(1.0) as u32)?;
    let drawn = fit.size(size)?;
    let mut base = Transform::from_scale(
        drawn.width() as f32 / size.width() as f32,
        drawn.height() as f32 / size.height() as f32,
    );
    if let Some(view) = root
        .attribute("viewBox")
        .and_then(|v| v.parse::<svgtypes::ViewBox>().ok())
        .filter(|v| v.w > 0.0 && v.h > 0.0)
    {
        // usvg's default xMidYMid meet: one scale, the smaller
        let scale = (width / view.w).min(height / view.h) as f32;
        base = base.pre_scale(scale, scale);
    }
    let mut renames: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for image in root.descendants().filter(|n| n.has_tag_name("image")) {
        let Some(href) = image
            .attributes()
            .find(|a| a.name() == "href" && a.value().starts_with(PICTURE_SCHEME))
        else {
            continue;
        };
        let Ok(id) = href
            .value()
            .get(PICTURE_SCHEME.len()..)
            .unwrap_or_default()
            .parse::<u64>()
        else {
            continue;
        };
        let Some(picture) = held.pictures.get(&id) else {
            continue;
        };
        let Some(source) = picture.levels.pixels(&picture.prepared.data) else {
            continue;
        };
        let Some(ctm) = placed(image, root, base) else { continue };
        let (Some(w), Some(h)) = (
            image.attribute("width").and_then(length),
            image.attribute("height").and_then(length),
        ) else {
            continue;
        };
        let device = (w * f64::from(ctm.sx.hypot(ctm.ky)), h * f64::from(ctm.kx.hypot(ctm.sy)));
        let level = halvings(source, device);
        if level > 0 {
            renames.push((href.range_value(), format!("{PICTURE_SCHEME}{id}.{level}")));
        }
    }
    if renames.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(held.svg.len() + renames.len() * 2);
    let mut at = 0;
    for (range, name) in renames {
        out.push_str(held.svg.get(at..range.start)?);
        out.push_str(&name);
        at = range.end;
    }
    out.push_str(held.svg.get(at..)?);
    Some(out)
}

/// `image`'s transform to device pixels: `base` (the root's), then each element's from the
/// root down to it; `None` where an element above it draws it apart or a transform cannot
/// be read.
fn placed(image: roxmltree::Node<'_, '_>, root: roxmltree::Node<'_, '_>, base: Transform) -> Option<Transform> {
    let mut chain = Vec::new();
    for node in image.ancestors().filter(roxmltree::Node::is_element) {
        if node == root {
            break;
        }
        if node != image && APART.contains(&node.tag_name().name()) {
            return None;
        }
        chain.push(node);
    }
    let mut ctm = base;
    for node in chain.into_iter().rev() {
        if let Some(text) = node.attribute("transform") {
            let t = text.parse::<svgtypes::Transform>().ok()?;
            ctm = ctm.pre_concat(Transform::from_row(
                t.a as f32, t.b as f32, t.c as f32, t.d as f32, t.e as f32, t.f as f32,
            ));
        }
    }
    Some(ctm)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The probe's frames: halved while the picture stays at least 1.5 times the drawn size.
    #[test]
    fn halvings_follow_the_decision() {
        assert_eq!(halvings((2400, 2400), (300.0, 300.0)), 2); // 8x: 1200, 600, then 300 < 450
        assert_eq!(halvings((2400, 2400), (600.0, 600.0)), 1); // 4x
        assert_eq!(halvings((1200, 1200), (400.0, 400.0)), 1); // 3x
        assert_eq!(halvings((400, 400), (200.0, 200.0)), 0); // 2x
        assert_eq!(halvings((300, 300), (200.0, 200.0)), 0); // 1.5x
        assert_eq!(halvings((40, 40), (200.0, 200.0)), 0); // up
        assert_eq!(halvings((4000, 100), (100.0, 100.0)), 0); // one side too small
    }

    /// A 2 x 2 block averages, rounded; an odd edge averages the pixels it has.
    #[test]
    fn a_halving_averages_blocks() {
        let mut pixmap = Pixmap::new(3, 2).unwrap_or_else(|| panic!("a pixmap"));
        let data = pixmap.data_mut();
        for (k, px) in data.chunks_mut(4).enumerate() {
            let v = [10u8, 20, 30, 41, 50, 61][k];
            px.copy_from_slice(&[v, v, v, 255]);
        }
        let half = halve(&pixmap).unwrap_or_else(|| panic!("halved"));
        assert_eq!((half.width(), half.height()), (2, 1));
        // (10 + 20 + 41 + 50) / 4 = 30.25; (30 + 61) / 2 = 45.5
        assert_eq!(&half.data()[..4], &[30, 30, 30, 255]);
        assert_eq!(&half.data()[4..8], &[46, 46, 46, 255]);
    }

    /// A picture's drawn size is read through the transforms above it, the root's view box and
    /// the fit; one inside a pattern stays drawn directly.
    #[test]
    fn a_picture_is_halved_for_its_drawn_size() {
        let mut pixmap = Pixmap::new(64, 64).unwrap_or_else(|| panic!("a pixmap"));
        pixmap.fill(resvg::tiny_skia::Color::from_rgba8(10, 20, 30, 255));
        let png = pixmap.encode_png().unwrap_or_else(|e| panic!("{e}"));
        let refs = ooxml_scene::markup::PictureRefs {
            pictures: vec![("image/png".into(), Arc::from(&png[..]))],
        };
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100" width="100" height="50"><g transform="translate(5 5) scale(0.5)"><image href="ooxml-picture:0" width="16" height="16"/></g><defs><pattern id="p"><image href="ooxml-picture:0" width="1" height="1"/></pattern></defs><image href="ooxml-picture:0" width="200" height="200"/></svg>"#;
        let held = crate::HeldPictures::default().hold(svg, &refs, |mime, bytes| crate::Prepared {
            mime: mime.to_owned(),
            data: Arc::new(bytes.to_vec()),
            metafile: None,
        });
        // 16 x 0.5 x 0.5 (view box) x 2 (fit) = 8 device px: 64 -> 32 -> 16 (16 / 2 < 12)
        let halved = halved(&held, Fit::Width(200));
        assert_eq!(
            halved.svg,
            svg.replacen("ooxml-picture:0", "ooxml-picture:1.2", 1)
                .replace("ooxml-picture:0", "ooxml-picture:1")
        );
        assert!(matches!(halved, Cow::Owned(_)));
        assert!(matches!(
            crate::scaling::halved(&held, Fit::Width(2000)),
            Cow::Borrowed(_)
        ));
        let image = halved.get("ooxml-picture:1.2").unwrap_or_else(|| panic!("the picture"));
        assert_eq!(image.level, 2);
        let level = image
            .levels
            .reduced(image.data, image.level, 0, 0)
            .unwrap_or_else(|| panic!("the level"));
        assert_eq!((level.width(), level.height()), (16, 16));
    }

    /// The halving is the rounded mean over each block's pixels, odd sizes included, against a
    /// plain reading of that rule.
    #[test]
    fn a_halving_is_the_block_mean_at_every_size() {
        let mut state = 0x2545_f491_u32;
        for (w, h) in [(1, 1), (2, 1), (1, 2), (3, 3), (5, 2), (8, 7), (13, 9)] {
            let mut pixmap = Pixmap::new(w, h).unwrap_or_else(|| panic!("a pixmap"));
            for value in pixmap.data_mut() {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                *value = state.to_le_bytes()[0];
            }
            let (w, h) = (w as usize, h as usize);
            let data = pixmap.data();
            let mut want = Vec::new();
            for y in (0..h).step_by(2) {
                for x in (0..w).step_by(2) {
                    let block: Vec<usize> = [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)]
                        .into_iter()
                        .filter(|&(i, j)| i < w && j < h)
                        .map(|(i, j)| (j * w + i) * 4)
                        .collect();
                    for k in 0..4 {
                        let total: usize = block.iter().map(|at| usize::from(data[at + k])).sum();
                        want.push(((total + block.len() / 2) / block.len()) as u8);
                    }
                }
            }
            let half = halve(&pixmap).unwrap_or_else(|| panic!("halved"));
            assert_eq!(half.data(), &want[..], "{w} x {h}");
        }
    }

    /// A level's pixels are those its PNG gave when stored as straight 8-bit RGBA and decoded
    /// as resvg decodes a PNG, translucent ones included.
    #[test]
    fn a_level_is_its_pixels_as_a_decoded_png_holds_them() {
        let mut pixmap = Pixmap::new(16, 16).unwrap_or_else(|| panic!("a pixmap"));
        let mut state = 0x9e37_79b9_u32;
        for pixel in pixmap.pixels_mut() {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let [r, g, b, a] = state.to_le_bytes();
            *pixel = resvg::tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
        }
        let png = {
            let straight = pixmap.clone().take_demultiplied();
            let mut out = Vec::new();
            let mut encoder = png::Encoder::new(&mut out, 16, 16);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap_or_else(|e| panic!("{e}"));
            writer.write_image_data(&straight).unwrap_or_else(|e| panic!("{e}"));
            writer.finish().unwrap_or_else(|e| panic!("{e}"));
            out
        };
        let read = Pixmap::decode_png(&png).unwrap_or_else(|e| panic!("{e}"));
        let level = straight_8_bit(pixmap).unwrap_or_else(|| panic!("pixels"));
        assert_eq!(level.data(), read.data());
    }

    /// A level is the halved pixels, kept.
    /// A level made ahead hands the time making it took to the first ask, as a draw that made
    /// it would have measured, and none to the asks after (it was kept).
    #[test]
    fn a_level_made_ahead_reports_its_time_once() {
        let mut pixmap = Pixmap::new(256, 256).unwrap_or_else(|| panic!("a pixmap"));
        pixmap.fill(resvg::tiny_skia::Color::from_rgba8(10, 20, 30, 255));
        let png = pixmap.encode_png().unwrap_or_else(|e| panic!("{e}"));
        let levels = Levels::default();
        levels.made_ahead(&png, 1, 0, 0);
        let (first, took) = levels.timed(&png, 1, 0, 0).unwrap_or_else(|| panic!("made"));
        let (again, none) = levels.timed(&png, 1, 0, 0).unwrap_or_else(|| panic!("kept"));
        assert!(Arc::ptr_eq(&first, &again));
        assert!(took > Duration::ZERO);
        assert_eq!(none, Duration::ZERO);
    }

    #[test]
    fn a_level_reads_back_as_its_pixels() {
        let mut pixmap = Pixmap::new(8, 6).unwrap_or_else(|| panic!("a pixmap"));
        pixmap.fill(resvg::tiny_skia::Color::from_rgba8(200, 100, 50, 255));
        let png = pixmap.encode_png().unwrap_or_else(|e| panic!("{e}"));
        let levels = Levels::default();
        assert_eq!(levels.pixels(&png), Some((8, 6)));
        let two = levels.reduced(&png, 2, 0, 0).unwrap_or_else(|| panic!("a level"));
        assert_eq!((two.width(), two.height()), (2, 2));
        assert_eq!(&two.data()[..4], &[200, 100, 50, 255]);
        assert_eq!(levels.size(), two.data().len());
        assert_eq!(Levels::default().pixels(b"GIF89a"), None);
    }
}
