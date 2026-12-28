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

use crate::budget::{Charges, Format, Header, Ledger, Noted, Outcome, PictureNote, Refusal, Verdict, PIXEL_BYTES};
use crate::fonts::FontSet;
use crate::pictures::Held;
use crate::scaling::Levels;
use crate::RasterError;
use resvg::tiny_skia::{IntSize, Pixmap, Transform};
use std::borrow::Cow;
use std::sync::Arc;
use std::time::{Duration, Instant};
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

/// A drawing's pixels, and the notes its pictures left.
#[derive(Debug, Clone)]
pub struct Raster {
    pixmap: Pixmap,
    notes: Vec<PictureNote>,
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
                let straight = self.straight();
                let mut out = Vec::new();
                let mut encoder = png::Encoder::new(&mut out, self.width(), self.height());
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                encoder.set_deflate_compression(png::DeflateCompression::Level(FAST_LEVEL));
                encoder.set_filter(png::Filter::Up);
                let mut writer = encoder.write_header().map_err(error)?;
                writer.write_image_data(&straight).map_err(error)?;
                writer.finish().map_err(error)?;
                Ok(out)
            }
        }
    }

    /// The pixels with their colour not premultiplied, as a PNG holds them: the pixmap's own
    /// bytes when every pixel is opaque (an opaque pixel demultiplies to itself, so nothing
    /// is copied), else tiny-skia's demultiplied copy. The alpha decides, not what was drawn.
    fn straight(&self) -> Cow<'_, [u8]> {
        let data = self.pixmap.data();
        if data.as_chunks::<4>().0.iter().all(|&[.., alpha]| alpha == u8::MAX) {
            Cow::Borrowed(data)
        } else {
            Cow::Owned(self.pixmap.clone().take_demultiplied())
        }
    }
}

/// The zlib level [`PngEncoding::Fast`] writes at, its rows filtered by the row above
/// (`Up`). Measured on 60 BetterOffice slides at 1280 px wide (CPU per slide): adaptive
/// filtering at level 2 takes 16.2 ms for 129 KB; `Up` at level 1 takes 5.3 ms for 175 KB
/// (36 % larger); fdeflate's fastest takes 2.3 ms but makes them 134 % larger.
const FAST_LEVEL: u8 = 1;

/// How a drawing's PNG is written. The pixels are the same either way; only the
/// compression differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PngEncoding {
    /// tiny-skia's encoder, as resvg-py writes it: zlib at its default level, the bytes
    /// docx2svg's and pptx2svg 0.3.10's PNGs are.
    Small,
    /// zlib at a low level ([`FAST_LEVEL`]), each row filtered by the row above: about
    /// three times quicker to write, a larger file.
    Fast,
}

/// The options every SVG is read with here, but for what a drawing states itself: usvg's own,
/// and a picture linked outside the document is not followed -- no file is opened, whatever the
/// link names. A `data:` picture is read as usvg reads it.
#[must_use]
pub fn reading_options() -> usvg::Options<'static> {
    usvg::Options {
        resources_dir: None,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    }
}

fn usvg_options<'a>(
    fonts: &FontSet,
    options: &RasterOptions,
    held: Option<&'a Held>,
    ledger: &'a Ledger,
) -> Result<usvg::Options<'a>, RasterError> {
    let fit = options.fit;
    let database = fonts.database();
    let font_resolver = usvg::FontResolver {
        select_font: options
            .withheld
            .as_ref()
            .map_or_else(usvg::FontResolver::default_font_selector, |w| {
                w.font_selector(&database)
            }),
        select_fallback: fonts.fallback().boxed(),
    };
    Ok(usvg::Options {
        dpi: 0.0,
        font_family: fonts.default_family().to_owned(),
        font_size: 16.0,
        languages: Vec::new(),
        shape_rendering: ShapeRendering::GeometricPrecision,
        text_rendering: TextRendering::OptimizeLegibility,
        image_rendering: ImageRendering::OptimizeQuality,
        default_size: fit.default_size()?,
        image_href_resolver: resolver(held, ledger),
        font_resolver,
        fontdb: database,
        style_sheet: Some(String::new()),
        ..reading_options()
    })
}

/// usvg's resolver: a picture `held` names (`ooxml-picture:N`) read as the same bytes in a
/// `data:` URI are, each raster picture charged to `ledger` first ([`admitted`]); any other
/// link is not followed ([`reading_options`]).
fn resolver<'a>(held: Option<&'a Held>, ledger: &'a Ledger) -> usvg::ImageHrefResolver<'a> {
    let data = usvg::ImageHrefResolver::default_data_resolver();
    let held_data = usvg::ImageHrefResolver::default_data_resolver();
    usvg::ImageHrefResolver {
        resolve_data: Box::new(move |mime, bytes, opts| {
            admitted(mime, &bytes, &bytes, 0, None, ledger, || {
                data(mime, Arc::clone(&bytes), opts)
            })
        }),
        resolve_string: Box::new(move |href, opts| match held.and_then(|h| h.get(href)) {
            Some(image) => admitted(
                &image.mime,
                image.data,
                image.source,
                image.level,
                Some(image.levels),
                ledger,
                || held_data(&image.mime, Arc::clone(image.data), opts),
            ),
            None => None,
        }),
    }
}

/// Where a picture of `header` drawn whole and halved `level` times is decoded here rather
/// than by resvg, the halvings its reduced decode takes first (its level then made by
/// [`Levels::reduced`]); `None` where resvg decodes its bytes. A held picture is decoded here
/// at every level, its pixels kept with it from drawing to drawing; a CMYK or YCCK JPEG at
/// every level too, so its inks become colours the same way whole and reduced (decision
/// cmyk-jpeg-2026-12-05, observations/cmyk-jpeg.json); a JPEG's level by its scaled IDCT, as
/// close to PowerPoint as box halvings (decision jpeg-idct-levels-2026-12-05,
/// observations/jpeg-scaling.json).
fn decoded_here(header: &Header, level: u8, held: bool) -> Option<u8> {
    let inks = matches!(header.format, Format::Jpeg { inks: true, .. });
    (level > 0 || inks || held).then_some(if matches!(header.format, Format::Jpeg { .. }) {
        level
    } else {
        0
    })
}

/// The levels of `held`'s pictures that `svg` names, made before usvg asks for them, several
/// at once ([`AHEAD`] threads at most): each as [`admitted`] would make it, judged in the
/// order `svg` names them against what `ledger` has left, so a drawing makes no more than its
/// budgets allow; usvg then finds each made ([`Levels::reduced`] keeps them).
fn made_ahead(svg: &str, held: &Held, ledger: &Ledger) {
    let scratch = ledger.scratch();
    let most = usize::try_from(ledger.budgets().picture_pixels * PIXEL_BYTES).unwrap_or(usize::MAX);
    let mut seen = std::collections::HashSet::new();
    let mut work = Vec::new();
    for href in held_hrefs(svg) {
        let Some(image) = held.get(href) else { continue };
        let Some(header) = Header::read(image.data) else {
            continue;
        };
        let (level, first) = match scratch.judge(&header, image.level) {
            Verdict::Whole => match decoded_here(&header, image.level, true) {
                Some(first) => (image.level, first),
                None => {
                    scratch.charge(header.pixels(), None);
                    continue;
                }
            },
            Verdict::Reduced { halvings, first } => (halvings, first),
            Verdict::Refused(_) => continue,
        };
        let (w, h) = crate::budget::reduced_size(header.width, header.height, level);
        scratch.charge(u64::from(w) * u64::from(h), None);
        if seen.insert((std::ptr::from_ref(image.levels), level)) {
            work.push((image.levels, image.data, level, first));
        }
    }
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(AHEAD)
        .min(work.len());
    if threads < 2 {
        return;
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(&(levels, data, level, first)) =
                    work.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    levels.made_ahead(data, level, first, most);
                }
            });
        }
    });
}

/// The threads [`made_ahead`] makes a drawing's levels on, at most.
const AHEAD: usize = 4;

/// The `href`s naming a held picture (`ooxml-picture:N` or `ooxml-picture:N.L`) in `svg`, in
/// the order it names them.
fn held_hrefs(svg: &str) -> impl Iterator<Item = &str> {
    svg.match_indices(ooxml_scene::markup::PICTURE_SCHEME)
        .filter_map(move |(at, _)| {
            let rest = &svg[at..];
            let end = rest.find(['"', '\'', ')', ' '])?;
            Some(&rest[..end])
        })
}

/// What usvg is handed for the picture `data` of `mime` (held as `source`, which a note names
/// it by) its drawing asks for halved `level` times (its `levels` where it is held), as its
/// budgets allow ([`crate::budget`]): `encoded`
/// (usvg reads the bytes and resvg decodes them, as always) or its level's pixels within
/// them; its pixels decoded reduced where it is over them; nothing where it cannot be drawn
/// within them. Each is charged to `ledger`, a note left for each reduced or not drawn.
fn admitted(
    mime: &str,
    data: &Arc<Vec<u8>>,
    source: &[u8],
    level: u8,
    levels: Option<&Levels>,
    ledger: &Ledger,
    encoded: impl FnOnce() -> Option<usvg::ImageKind>,
) -> Option<usvg::ImageKind> {
    let Some(header) = Header::read(data) else {
        return encoded();
    };
    let pixels = |image: &usvg::DecodedImage| u64::from(image.width()) * u64::from(image.height());
    let unheld = Levels::default();
    let held = levels.is_some();
    let levels = levels.unwrap_or(&unheld);
    let most = usize::try_from(ledger.budgets().picture_pixels * PIXEL_BYTES).unwrap_or(usize::MAX);
    match ledger.judge(&header, level) {
        Verdict::Whole => {
            if let Some(first) = decoded_here(&header, level, held) {
                if let Some(image) = levels.reduced(data, level, first, most) {
                    ledger.charge(pixels(&image), None);
                    return Some(usvg::ImageKind::Decoded(image));
                }
            }
            ledger.charge(header.pixels(), None);
            encoded()
        }
        Verdict::Reduced { halvings, first } => {
            // the time its reduced decode took, wherever it was made ([`Levels::timed`])
            let started = Instant::now();
            let made = levels.timed(data, halvings, first, most);
            let took = made.as_ref().map_or_else(|| started.elapsed(), |&(_, took)| took);
            let noted = |outcome| Noted {
                mime,
                source,
                header: &header,
                outcome,
                took,
            };
            match made.map(|(image, _)| image) {
                Some(image) => {
                    let outcome = Outcome::Reduced {
                        width: image.width(),
                        height: image.height(),
                    };
                    ledger.charge(pixels(&image), Some(noted(outcome)));
                    Some(usvg::ImageKind::Decoded(image))
                }
                None => {
                    ledger.charge(0, Some(noted(Outcome::Refused(Refusal::Unreadable))));
                    None
                }
            }
        }
        Verdict::Refused(refusal) => {
            let noted = Noted {
                mime,
                source,
                header: &header,
                outcome: Outcome::Refused(refusal),
                took: Duration::ZERO,
            };
            ledger.charge(0, Some(noted));
            None
        }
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
    let ledger = Ledger::default();
    let tree = parse(svg, held, &ledger, fonts, options)?;
    let mut pixmap = canvas(&tree, options)?;
    draw(&tree, options, &mut pixmap);
    Ok(Raster::of(pixmap, ledger.charges()))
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
/// `held`, each charged to `ledger`.
pub(crate) fn parse(
    svg: &str,
    held: Option<&Held>,
    ledger: &Ledger,
    fonts: &FontSet,
    options: &RasterOptions,
) -> Result<usvg::Tree, RasterError> {
    let parsing = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..roxmltree::ParsingOptions::default()
    };
    let document =
        roxmltree::Document::parse_with_options(svg.trim(), parsing).map_err(|e| RasterError::Xml(e.to_string()))?;
    if let Some(held) = held {
        made_ahead(svg, held, ledger);
    }
    usvg::Tree::from_xmltree(&document, &usvg_options(fonts, options, held, ledger)?)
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
    /// The pixels of `pixmap`, its pictures' notes from `charges`.
    pub(crate) fn of(pixmap: Pixmap, charges: Charges) -> Raster {
        Raster {
            pixmap,
            notes: charges.notes,
        }
    }

    /// The pictures it reduced or did not draw, as their decode budgets ruled
    /// ([`crate::budget`]), in the order its document names them.
    pub fn notes(&self) -> &[PictureNote] {
        &self.notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budget::Budgets;

    /// `svg` drawn with its pictures charged against `budgets`.
    fn drawn_against(svg: &str, budgets: Budgets) -> Raster {
        let ledger = Ledger::against(budgets);
        let options = RasterOptions::default();
        let tree = parse(svg, None, &ledger, &FontSet::empty(), &options).unwrap_or_else(|e| panic!("{e}"));
        let mut pixmap = canvas(&tree, &options).unwrap_or_else(|e| panic!("{e}"));
        draw(&tree, &options, &mut pixmap);
        Raster::of(pixmap, ledger.charges())
    }

    /// An SVG drawing `pictures` (media type, bytes), each 8 x 8 px.
    fn with_pictures(pictures: &[(&str, &[u8])]) -> String {
        let images: String = pictures
            .iter()
            .enumerate()
            .map(|(i, (mime, data))| {
                format!(
                    r#"<image x="{}" width="8" height="8" preserveAspectRatio="none" href="data:{mime};base64,{}"/>"#,
                    i * 8,
                    ooxml_base::base64::encode(data)
                )
            })
            .collect();
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="8">{images}</svg>"#,
            8 * pictures.len()
        )
    }

    const BASELINE: &[u8] = include_bytes!("../tests/data/gradient-40x24.jpg");
    const PROGRESSIVE: &[u8] = include_bytes!("../tests/data/gradient-40x24-progressive.jpg");

    /// Within budget a picture draws as it always has, with no note; over the budget per
    /// picture it is decoded reduced (a JPEG by its scaled IDCT) and noted; over what the
    /// drawing has left, likewise; over the coefficient cap a progressive JPEG is not drawn.
    #[test]
    fn pictures_draw_within_their_budgets() {
        let roomy = Budgets {
            picture_pixels: 1 << 20,
            drawing_pixels: 1 << 21,
            ..crate::BUDGETS
        };
        let svg = with_pictures(&[("image/jpeg", BASELINE), ("image/jpeg", PROGRESSIVE)]);
        let whole = drawn_against(&svg, roomy);
        assert!(whole.notes().is_empty());
        assert_eq!(
            whole.premultiplied(),
            rasterise(&svg, &FontSet::empty(), &RasterOptions::default())
                .unwrap_or_else(|e| panic!("{e}"))
                .premultiplied()
        );

        let tight = Budgets {
            picture_pixels: 300,
            ..roomy
        };
        let reduced = drawn_against(&svg, tight);
        let notes = reduced.notes();
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].outcome, Outcome::Reduced { width: 20, height: 12 });
        assert_eq!(notes[0].digest, crate::picture_digest(BASELINE));
        assert!(
            notes[0].message.starts_with("a 40 x 24 picture"),
            "{}",
            notes[0].message
        );
        assert_ne!(reduced.premultiplied(), whole.premultiplied());
        // its colour is the picture's, reduced: the top left block of the gradient is dark
        assert!(reduced.premultiplied()[3] == 255 && reduced.premultiplied()[0] < 40);

        let spent = Budgets {
            drawing_pixels: 40 * 24 + 100,
            ..roomy
        };
        let notes = drawn_against(&svg, spent).notes().to_vec();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].outcome, Outcome::Reduced { width: 10, height: 6 });
        assert_eq!(notes[0].digest, crate::picture_digest(PROGRESSIVE));

        let capped = Budgets {
            coefficient_bytes: 1000,
            ..roomy
        };
        let capped = drawn_against(&svg, capped);
        assert_eq!(capped.notes().len(), 1);
        assert!(matches!(
            capped.notes()[0].outcome,
            Outcome::Refused(Refusal::Coefficients(_))
        ));
        // the refused picture draws nothing
        assert!(capped
            .premultiplied()
            .as_chunks::<4>()
            .0
            .iter()
            .skip(8)
            .take(8)
            .all(|p| *p == [0, 0, 0, 0]));
    }

    /// A JPEG's EXIF orientation is not applied: PowerPoint and Word draw its stored pixels
    /// (decision exif-orientation-2026-12-05; `observations/exif-orientation.json`,
    /// `word/observations/exif-orientation-word.json`), whole or at a halving level. The
    /// picture's quadrants are red, green, blue and yellow as stored; its EXIF says turn 90°.
    #[test]
    fn a_jpeg_draws_its_stored_pixels_whatever_its_exif_orientation() {
        const TURNED: &[u8] = include_bytes!("../tests/data/quadrants-exif6.jpg");
        let quadrants = |pixels: &[u8], width: usize, height: usize| -> Vec<[u8; 3]> {
            [(1, 1), (3, 1), (1, 3), (3, 3)]
                .iter()
                .map(|&(x, y)| {
                    let at = 4 * (y * height / 4 * width + x * width / 4);
                    let p = pixels.get(at..at + 3).unwrap_or_default();
                    [p[0], p[1], p[2]]
                })
                .collect()
        };
        let is = |rgb: [u8; 3], want: [u8; 3]| rgb.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 40);
        let stored = [[220, 30, 30], [30, 180, 30], [30, 30, 220], [230, 210, 20]];
        let encoded = ooxml_base::base64::encode(TURNED);
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="240" height="160"><image width="240" height="160" preserveAspectRatio="none" href="data:image/jpeg;base64,{encoded}"/></svg>"#
        );
        let whole = rasterise(&svg, &FontSet::empty(), &RasterOptions::default()).unwrap_or_else(|e| panic!("{e}"));
        let seen = quadrants(whole.premultiplied(), 240, 160);
        assert!(seen.iter().zip(stored).all(|(a, b)| is(*a, b)), "{seen:?}");
        let data = Arc::new(TURNED.to_vec());
        let ledger = Ledger::from(Charges::default());
        let Some(usvg::ImageKind::Decoded(level)) = admitted(
            "image/jpeg",
            &data,
            TURNED,
            1,
            Some(&Levels::default()),
            &ledger,
            || None,
        ) else {
            panic!("a decoded level");
        };
        assert_eq!((level.width(), level.height()), (120, 80));
        let seen = quadrants(level.data(), 120, 80);
        assert!(seen.iter().zip(stored).all(|(a, b)| is(*a, b)), "{seen:?}");
    }

    /// A JPEG drawn at a halving level is decoded at that level by its scaled IDCT (decision
    /// jpeg-idct-levels-2026-12-05), not decoded whole and halved; a PNG still halves its whole
    /// decode. A level is made one way whatever asks for it.
    /// A CMYK JPEG drawn whole is decoded here, opaque in its inks' colours: resvg's own decode
    /// left one nearly transparent (pptarena-005's logo).
    #[test]
    fn a_cmyk_jpeg_drawn_whole_is_decoded_here() {
        const CMYK: &[u8] = include_bytes!("../tests/data/cmyk-patches-adobe.jpg");
        let data = Arc::new(CMYK.to_vec());
        let ledger = Ledger::from(Charges::default());
        let made = admitted("image/jpeg", &data, CMYK, 0, Some(&Levels::default()), &ledger, || None);
        let Some(usvg::ImageKind::Decoded(image)) = made else {
            panic!("decoded here");
        };
        assert_eq!((image.width(), image.height()), (256, 128));
        assert!(image.data().as_chunks::<4>().0.iter().all(|p| p[3] == 255), "opaque");
        // the cyan patch (second in the top row)
        let at = (32 * 256 + 96) * 4;
        assert_eq!(&image.data()[at..at + 4], &[0, 255, 255, 255]);
        // and an RGB JPEG drawn whole and not held (a `data:` URI) is still resvg's to decode
        let rgb = Arc::new(BASELINE.to_vec());
        let encoded = admitted("image/jpeg", &rgb, BASELINE, 0, None, &ledger, || None);
        assert!(encoded.is_none());
    }

    /// A drawing's held pictures are made before usvg asks for them, each level once, and
    /// only as many as its budget allows: here two pictures, one at two levels.
    #[test]
    fn a_drawings_levels_are_made_ahead_within_its_budget() {
        let png = |shade: u8| {
            let mut pixmap = Pixmap::new(64, 64).unwrap_or_else(|| panic!("a pixmap"));
            pixmap.fill(resvg::tiny_skia::Color::from_rgba8(shade, 20, 30, 255));
            pixmap.encode_png().unwrap_or_else(|e| panic!("{e}"))
        };
        let refs = ooxml_scene::markup::PictureRefs {
            pictures: vec![
                ("image/png".into(), Arc::from(&png(10)[..])),
                ("image/png".into(), Arc::from(&png(90)[..])),
            ],
        };
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="ooxml-picture:0"/><image href="ooxml-picture:1"/></svg>"#;
        let hold = || {
            crate::HeldPictures::default().hold(svg, &refs, |mime, bytes| crate::Prepared {
                mime: mime.to_owned(),
                data: Arc::new(bytes.to_vec()),
                metafile: None,
            })
        };
        let sizes = |held: &Held| -> Vec<usize> {
            ["ooxml-picture:1", "ooxml-picture:2"]
                .iter()
                .map(|href| held.get(href).map_or(0, |image| image.levels.size()))
                .collect()
        };
        // the second picture whole and halved once
        let held = hold();
        let named = held.svg.replacen(
            "\"ooxml-picture:2\"",
            "\"ooxml-picture:2.1\"/><image href=\"ooxml-picture:2\"",
            1,
        );
        assert_eq!(
            held_hrefs(&named).collect::<Vec<_>>(),
            ["ooxml-picture:1", "ooxml-picture:2.1", "ooxml-picture:2"]
        );
        made_ahead(&named, &held, &Ledger::default());
        assert_eq!(sizes(&held), [64 * 64 * 4, (64 * 64 + 32 * 32) * 4]);
        // a drawing whose budget takes one picture makes one ahead
        let held = hold();
        let budgets = Budgets {
            drawing_pixels: 64 * 64,
            ..crate::budget::BUDGETS
        };
        made_ahead(&held.svg, &held, &Ledger::against(budgets));
        assert!(sizes(&held).iter().sum::<usize>() <= 64 * 64 * 4, "{:?}", sizes(&held));
    }

    /// A held picture drawn whole is decoded here, its pixels kept with it: drawn again, it is
    /// the same pixels, not decoded again.
    #[test]
    fn a_held_picture_drawn_whole_is_kept_decoded() {
        let data = Arc::new(BASELINE.to_vec());
        let levels = Levels::default();
        let ledger = Ledger::from(Charges::default());
        let draw = || match admitted("image/jpeg", &data, BASELINE, 0, Some(&levels), &ledger, || None) {
            Some(usvg::ImageKind::Decoded(image)) => image,
            _ => panic!("decoded here"),
        };
        let (first, again) = (draw(), draw());
        assert!(Arc::ptr_eq(&first, &again));
        assert_eq!(levels.size(), first.data().len());
    }

    #[test]
    fn a_jpeg_level_is_its_scaled_decode() {
        let data = Arc::new(BASELINE.to_vec());
        let ledger = Ledger::from(Charges::default());
        let levels = Levels::default();
        let made = admitted("image/jpeg", &data, BASELINE, 1, Some(&levels), &ledger, || None);
        let Some(usvg::ImageKind::Decoded(image)) = made else {
            panic!("a decoded level");
        };
        let scaled = crate::reduce::jpeg(BASELINE, 1, usize::MAX).unwrap_or_else(|| panic!("scaled"));
        assert_eq!((image.width(), image.height()), (20, 12));
        assert_eq!(image.data(), scaled.data());
        // asked again, as a budget's reduction, the same level
        let again = levels
            .reduced(&data, 1, 1, usize::MAX)
            .unwrap_or_else(|| panic!("kept"));
        assert!(Arc::ptr_eq(&image, &again));
        assert_eq!(
            crate::budget::judge(
                &Header::read(BASELINE).unwrap_or_else(|| panic!("header")),
                0,
                0,
                &Budgets {
                    picture_pixels: 300,
                    ..crate::BUDGETS
                }
            ),
            Verdict::Reduced { halvings: 1, first: 1 }
        );
    }

    /// A WebP over its budget is decoded whole within the ceiling and halved (it has no
    /// reduced decode); over the ceiling it is not drawn.
    #[test]
    fn a_webp_over_its_budget_is_halved_within_the_ceiling() {
        let pixels: Vec<u8> = (0..40 * 24).flat_map(|i| [200, (i % 40 * 6) as u8, 40]).collect();
        let mut webp = Vec::new();
        image_webp::WebPEncoder::new(&mut webp)
            .encode(&pixels, 40, 24, image_webp::ColorType::Rgb8)
            .unwrap_or_else(|e| panic!("{e}"));
        let svg = with_pictures(&[("image/webp", &webp)]);
        let tight = Budgets {
            picture_pixels: 300,
            drawing_pixels: 1 << 21,
            ..crate::BUDGETS
        };
        let reduced = drawn_against(&svg, tight);
        assert_eq!(reduced.notes().len(), 1);
        assert_eq!(reduced.notes()[0].outcome, Outcome::Reduced { width: 20, height: 12 });
        // its colour is the picture's (resvg draws the 20 x 12 pixels at 8 x 8)
        let first = reduced.premultiplied().get(..4).map(<[u8]>::to_vec);
        assert!(matches!(first.as_deref(), Some([200, _, 40, 255])), "{first:?}");
        let ceiling = Budgets {
            whole_pixels: 500,
            ..tight
        };
        let refused = drawn_against(&svg, ceiling);
        assert_eq!(refused.notes()[0].outcome, Outcome::Refused(Refusal::OverWhole));
        assert!(refused.notes()[0].message.contains("a WebP cannot be decoded reduced"));
    }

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
        assert!(matches!(raster.straight(), Cow::Owned(_)));
    }

    #[test]
    fn an_opaque_drawing_is_written_from_its_own_pixels() {
        // a translucent picture over an opaque background: the drawing ends opaque
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="5"><rect width="9" height="5" fill="#ffffff"/><rect width="6" height="4" fill="#3080c0" fill-opacity="0.4"/><circle cx="6" cy="3" r="2" fill="#e02020" opacity="0.7"/></svg>"##;
        let raster = rasterise(svg, &FontSet::empty(), &RasterOptions::default()).unwrap();
        assert!(matches!(raster.straight(), Cow::Borrowed(_)));
        let decoded = |png: Vec<u8>| Pixmap::decode_png(&png).unwrap().data().to_vec();
        let small = decoded(raster.png_as(PngEncoding::Small).unwrap());
        assert_eq!(small, decoded(raster.png_as(PngEncoding::Fast).unwrap()));
        assert_eq!(small, raster.premultiplied());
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
