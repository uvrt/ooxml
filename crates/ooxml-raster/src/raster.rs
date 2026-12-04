//! Owns: one drawing -- an SVG document parsed by usvg in memory and drawn by resvg onto a
//! pixmap ([`rasterise`]) at a size ([`Fit`]) over a background, under the options
//! resvg-py 0.5's `svg_to_bytes` parses with ([`RasterOptions`]) -- and its pixels and PNG
//! ([`Raster`]).
//!
//! resvg-py's options, read from its source (`src/rust/lib.rs`, 0.5.0) and kept so the
//! pixels are its own: XML parsed with DTDs allowed, the document trimmed first; `dpi` 0
//! (usvg's absolute units -- `pt`, `in`, `mm` -- come out as zero, as in Python), font size
//! 16, no languages, an empty style sheet, shapes at geometric precision,
//! optimize-legibility text and optimize-quality images; a document without a size is
//! 100 by 100 (or the size asked for); fonts from the [`FontSet`] the caller keeps.
//!
//! Must not: write or change the SVG, or keep anything between drawings.

use crate::fonts::FontSet;
use crate::pictures::{Held, HeldImage};
use crate::RasterError;
use resvg::tiny_skia::{IntSize, Pixmap, Transform};
use usvg::{roxmltree, ImageRendering, ShapeRendering, TextRendering};

/// A colour with alpha, 8 bits a channel, not premultiplied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    /// Red.
    pub red: u8,
    /// Green.
    pub green: u8,
    /// Blue.
    pub blue: u8,
    /// Alpha: 255 is opaque.
    pub alpha: u8,
}

/// The size a drawing is drawn at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fit {
    /// The document's own size, in px.
    Original,
    /// This many pixels wide, the height in proportion.
    Width(u32),
    /// This many pixels high, the width in proportion.
    Height(u32),
    /// The document scaled to fit inside this box, keeping its proportions.
    Size(u32, u32),
    /// The document's own size times this.
    Zoom(f32),
}

impl Fit {
    pub(crate) fn size(self, size: IntSize) -> Option<IntSize> {
        match self {
            Fit::Original => Some(size),
            Fit::Width(w) => size.scale_to_width(w),
            Fit::Height(h) => size.scale_to_height(h),
            Fit::Size(w, h) => IntSize::from_wh(w, h).map(|s| size.scale_to(s)),
            Fit::Zoom(z) => size.scale_by(z),
        }
    }

    fn transform(self, size: IntSize) -> Transform {
        let from = size.to_size();
        let Some(to) = self.size(size).map(|s| s.to_size()) else {
            return Transform::default();
        };
        Transform::from_scale(to.width() / from.width(), to.height() / from.height())
    }

    /// The size a document without one is given (usvg's `default_size`), as resvg-py
    /// gives it for this fit.
    fn default_size(self) -> Result<usvg::Size, RasterError> {
        let positive = |value: u32, name: &'static str| {
            if value == 0 {
                Err(RasterError::Size(name))
            } else {
                Ok(value as f32)
            }
        };
        let (w, h) = match self {
            Fit::Size(w, h) => (positive(w, "width is zero")?, positive(h, "height is zero")?),
            Fit::Width(w) => (positive(w, "width is zero")?, 100.0),
            Fit::Height(h) => (100.0, positive(h, "height is zero")?),
            Fit::Zoom(z) if !z.is_finite() || z <= 0.0 => return Err(RasterError::Size("zoom is not positive")),
            Fit::Zoom(_) | Fit::Original => (100.0, 100.0),
        };
        usvg::Size::from_wh(w, h).ok_or(RasterError::Size("not a size"))
    }
}

/// How a drawing is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct RasterOptions {
    /// The size.
    pub fit: Fit,
    /// Painted behind the drawing; transparent where `None`.
    pub background: Option<Rgba>,
    /// The texts whose faces are chosen with some files left out.
    pub withheld: Option<crate::Withheld>,
    /// How pictures drawn much smaller than their pixels are sampled.
    pub pictures: PictureScaling,
}

/// How a picture drawn smaller than its pixels is sampled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PictureScaling {
    /// resvg samples the whole picture straight onto the drawing (resvg-py's pixels).
    #[default]
    Direct,
    /// A held picture (`crate::HeldPictures`) drawn at least
    /// [`crate::scaling::PICTURE_SCALING_2026_12_04`] times smaller than a halving of it is
    /// halved by 2 x 2 box averages first, as often as that holds, and resvg draws the rest:
    /// PowerPoint's drawing (decision picture-scaling-2026-12-04, [`crate::scaling`]).
    Halved,
}

impl Default for RasterOptions {
    fn default() -> RasterOptions {
        RasterOptions {
            fit: Fit::Original,
            background: None,
            withheld: None,
            pictures: PictureScaling::Direct,
        }
    }
}

/// A drawing's pixels.
#[derive(Debug, Clone)]
pub struct Raster {
    pixmap: Pixmap,
}

impl Raster {
    /// Pixels across.
    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    /// Pixels down.
    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    /// The pixels, row by row, RGBA with the colour premultiplied by alpha (resvg's own).
    pub fn premultiplied(&self) -> &[u8] {
        self.pixmap.data()
    }

    /// The drawing as PNG: resvg-py's bytes' pixels (tiny-skia's encoder, as resvg-py's).
    ///
    /// # Errors
    /// The encoder fails.
    pub fn png(&self) -> Result<Vec<u8>, RasterError> {
        self.png_as(PngEncoding::Small)
    }

    /// The drawing as PNG, written as `encoding` says: the same pixels either way.
    ///
    /// # Errors
    /// The encoder fails.
    pub fn png_as(&self, encoding: PngEncoding) -> Result<Vec<u8>, RasterError> {
        let error = |e: png::EncodingError| RasterError::Png(e.to_string());
        match encoding {
            PngEncoding::Small => self.pixmap.encode_png().map_err(error),
            PngEncoding::Fast => {
                // tiny-skia's own writing (its colour demultiplied, 8-bit RGBA), compressed fast
                let demultiplied = self.pixmap.clone().take_demultiplied();
                let mut out = Vec::new();
                let mut encoder = png::Encoder::new(&mut out, self.width(), self.height());
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                encoder.set_deflate_compression(png::DeflateCompression::Level(FAST_LEVEL));
                encoder.set_filter(png::Filter::Adaptive);
                let mut writer = encoder.write_header().map_err(error)?;
                writer.write_image_data(&demultiplied).map_err(error)?;
                writer.finish().map_err(error)?;
                Ok(out)
            }
        }
    }
}

/// The zlib level [`PngEncoding::Fast`] writes at. Measured on 236 BetterOffice slides at
/// 1280 px wide: level 2 writes in 6.7 ms a slide where tiny-skia's default level takes
/// 19.3 ms, for files 9 % larger; fdeflate's fastest (3.2 ms) makes them 87 % larger.
const FAST_LEVEL: u8 = 2;

/// How a drawing's PNG is written. The pixels are the same either way; only the
/// compression differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PngEncoding {
    /// tiny-skia's encoder, as resvg-py writes it: zlib at its default level, the bytes
    /// docx2svg's and pptx2svg 0.3.10's PNGs are.
    Small,
    /// zlib at a low level ([`FAST_LEVEL`]), rows filtered adaptively: about three times
    /// quicker to write, a slightly larger file.
    Fast,
}

fn usvg_options<'a>(
    fonts: &FontSet,
    options: &RasterOptions,
    held: Option<&'a Held>,
) -> Result<usvg::Options<'a>, RasterError> {
    let fit = options.fit;
    let database = fonts.database();
    let font_resolver = options
        .withheld
        .as_ref()
        .map_or_else(usvg::FontResolver::default, |w| w.resolver(&database));
    Ok(usvg::Options {
        resources_dir: None,
        dpi: 0.0,
        font_family: fonts.default_family().to_owned(),
        font_size: 16.0,
        languages: Vec::new(),
        shape_rendering: ShapeRendering::GeometricPrecision,
        text_rendering: TextRendering::OptimizeLegibility,
        image_rendering: ImageRendering::OptimizeQuality,
        default_size: fit.default_size()?,
        image_href_resolver: held.map_or_else(usvg::ImageHrefResolver::default, resolver),
        font_resolver,
        fontdb: database,
        style_sheet: Some(String::new()),
    })
}

/// usvg's resolver, a picture `held` names (`ooxml-picture:N`) read as the same bytes in a
/// `data:` URI are.
fn resolver(held: &Held) -> usvg::ImageHrefResolver<'_> {
    let data = usvg::ImageHrefResolver::default_data_resolver();
    let string = usvg::ImageHrefResolver::default_string_resolver();
    usvg::ImageHrefResolver {
        resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
        resolve_string: Box::new(move |href, opts| match held.get(href) {
            Some(HeldImage::Encoded(mime, bytes)) => data(&mime, bytes, opts),
            Some(HeldImage::Decoded(pixels)) => Some(usvg::ImageKind::Decoded(pixels)),
            None => string(href, opts),
        }),
    }
}

/// `svg` drawn with `fonts` as `options` ask: resvg-py's `svg_to_bytes`, pixel for pixel,
/// with the database built once instead of per call.
///
/// # Errors
/// The document is not XML, usvg cannot read it, or the size is zero.
pub fn rasterise(svg: &str, fonts: &FontSet, options: &RasterOptions) -> Result<Raster, RasterError> {
    rasterise_held(svg, None, fonts, options)
}

/// [`rasterise`], the pictures `svg` names by reference read from `held`.
pub(crate) fn rasterise_held(
    svg: &str,
    held: Option<&Held>,
    fonts: &FontSet,
    options: &RasterOptions,
) -> Result<Raster, RasterError> {
    let tree = parse(svg, held, fonts, options)?;
    let mut pixmap = canvas(&tree, options)?;
    draw(&tree, options, &mut pixmap);
    Ok(Raster { pixmap })
}

/// `held` as `options` draw it: its pictures halved where they ask for that
/// ([`PictureScaling::Halved`]).
pub(crate) fn prepared<'h>(held: &'h Held, options: &RasterOptions) -> std::borrow::Cow<'h, Held> {
    match options.pictures {
        PictureScaling::Direct => std::borrow::Cow::Borrowed(held),
        PictureScaling::Halved => crate::scaling::halved(held, options.fit),
    }
}

/// `svg` parsed as [`rasterise`] parses it, the pictures it names by reference read from
/// `held`.
pub(crate) fn parse(
    svg: &str,
    held: Option<&Held>,
    fonts: &FontSet,
    options: &RasterOptions,
) -> Result<usvg::Tree, RasterError> {
    let parsing = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let document =
        roxmltree::Document::parse_with_options(svg.trim(), parsing).map_err(|e| RasterError::Xml(e.to_string()))?;
    usvg::Tree::from_xmltree(&document, &usvg_options(fonts, options, held)?)
        .map_err(|e| RasterError::Svg(e.to_string()))
}

/// The pixmap `tree` is drawn on at `options`' size, filled with its background.
pub(crate) fn canvas(tree: &usvg::Tree, options: &RasterOptions) -> Result<Pixmap, RasterError> {
    let drawn = options
        .fit
        .size(tree.size().to_int_size())
        .ok_or(RasterError::Size("cannot scale"))?;
    let mut pixmap = Pixmap::new(drawn.width(), drawn.height()).ok_or(RasterError::Size("no pixmap"))?;
    if let Some(Rgba {
        red,
        green,
        blue,
        alpha,
    }) = options.background
    {
        pixmap.fill(resvg::tiny_skia::Color::from_rgba8(red, green, blue, alpha));
    }
    Ok(pixmap)
}

/// `tree` drawn onto `pixmap` at `options`' size, over what it holds.
pub(crate) fn draw(tree: &usvg::Tree, options: &RasterOptions, pixmap: &mut Pixmap) {
    resvg::render(
        tree,
        options.fit.transform(tree.size().to_int_size()),
        &mut pixmap.as_mut(),
    );
}

impl Raster {
    /// The pixels of `pixmap`.
    pub(crate) fn of(pixmap: Pixmap) -> Raster {
        Raster { pixmap }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"><rect width="2" height="2" fill="#ff0000"/></svg>"##;

    #[test]
    fn a_drawing_is_its_own_size_and_colours() {
        let raster = rasterise(SQUARE, &FontSet::empty(), &RasterOptions::default()).unwrap();
        assert_eq!((raster.width(), raster.height()), (4, 2));
        assert_eq!(&raster.premultiplied()[..4], &[255, 0, 0, 255]);
        assert_eq!(&raster.premultiplied()[8..12], &[0, 0, 0, 0]);
        assert!(raster.png().unwrap().starts_with(b"\x89PNG"));
    }

    #[test]
    fn both_encodings_hold_the_same_pixels() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="5"><rect width="6" height="4" fill="#3080c0" fill-opacity="0.4"/><circle cx="6" cy="3" r="2" fill="#e02020"/></svg>"##;
        let raster = rasterise(svg, &FontSet::empty(), &RasterOptions::default()).unwrap();
        let decoded = |png: Vec<u8>| {
            let pixmap = Pixmap::decode_png(&png).unwrap();
            (pixmap.width(), pixmap.height(), pixmap.data().to_vec())
        };
        let small = decoded(raster.png_as(PngEncoding::Small).unwrap());
        assert_eq!(small, decoded(raster.png_as(PngEncoding::Fast).unwrap()));
        assert_eq!(raster.png().unwrap(), raster.png_as(PngEncoding::Small).unwrap());
    }

    #[test]
    fn a_fit_scales_and_a_background_fills() {
        let options = RasterOptions {
            fit: Fit::Width(8),
            withheld: None,
            pictures: PictureScaling::Direct,
            background: Some(Rgba {
                red: 0,
                green: 0,
                blue: 255,
                alpha: 255,
            }),
        };
        let raster = rasterise(SQUARE, &FontSet::empty(), &options).unwrap();
        assert_eq!((raster.width(), raster.height()), (8, 4));
        assert_eq!(&raster.premultiplied()[28..32], &[0, 0, 255, 255]);
    }

    #[test]
    fn a_font_set_and_a_raster_cross_threads() {
        fn shared<T: Send + Sync>() {}
        shared::<FontSet>();
        shared::<Raster>();
        shared::<RasterOptions>();
        let fonts = FontSet::empty();
        let drawn = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..2)
                .map(|_| scope.spawn(|| rasterise(SQUARE, &fonts, &RasterOptions::default()).unwrap()))
                .collect();
            workers.into_iter().map(|w| w.join().unwrap()).collect::<Vec<_>>()
        });
        assert_eq!(drawn[0].premultiplied(), drawn[1].premultiplied());
    }

    #[test]
    fn what_cannot_be_drawn_is_an_error() {
        let fonts = FontSet::empty();
        assert!(matches!(
            rasterise("<svg", &fonts, &RasterOptions::default()),
            Err(RasterError::Xml(_))
        ));
        assert!(matches!(
            rasterise("<html/>", &fonts, &RasterOptions::default()),
            Err(RasterError::Svg(_))
        ));
        let zero = RasterOptions {
            fit: Fit::Zoom(0.0),
            ..RasterOptions::default()
        };
        assert!(matches!(rasterise(SQUARE, &fonts, &zero), Err(RasterError::Size(_))));
    }
}
