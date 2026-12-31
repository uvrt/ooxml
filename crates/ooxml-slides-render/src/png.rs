//! Owns: a slide's PNG as pptx2svg 0.3.10 draws it with resvg ([`SlideRaster`]): the faces it
//! is handed -- the ooxml-fonts bundle's files read where they are installed, in order of
//! file name, no system font, the generic families pointed at the bundle (ooxml-common's
//! `GENERIC_FAMILY_DEFAULTS`) -- read once and shared while a raster draws with them, and a
//! deck's embedded faces ahead of them ([`SlideRaster::with_faces`]); the passes its SVG takes on
//! the way in, in 0.3.10's order: pictures converted to sRGB through the profile they carry
//! (`ooxml_raster::SrgbPictures`), metafile pictures written inline (`ooxml_raster::inline`),
//! SVG pictures sized in pixels (`ooxml_raster::PixelSizedPictures`); and the drawing itself
//! (`ooxml-raster`) on opaque white ([`BASE`]), the leading members slides share (their background picture, master and
//! layout shapes) drawn once and drawn over (`ooxml_raster::Backdrops`). The faces are read
//! once and shared ([`RasterFonts`]); each [`SlideRaster`] made of them keeps its own picture
//! caches, which go with it (round 70, A1: a host's raster, owned by the host). A slide's pictures
//! are held across slides and renders (`ooxml_raster::HeldPictures`), each put through the
//! same passes once, as its bytes, and handed to resvg as bytes: no base64 is read where the
//! slide names them by reference ([`SlideRaster::png_slide`]). A picture drawn much smaller
//! than its pixels is halved first, as PowerPoint draws it ([`PICTURES`]).
//!
//! Must not: paint (the slide's SVG is given), change the SVG handed out, or read a system
//! font unless told to (a host with no font bundle): with the bundle, a slide draws the same
//! on every host.

use crate::SlideSvg;
use ooxml_base::held::{Charge, DECK_FONTS};
use ooxml_fonts::FolderTables;
use ooxml_opc::Package;
use ooxml_raster::inline::Metafile;
use ooxml_raster::srgb::srgb_picture;
use ooxml_raster::{
    parts_of, Backdrops, Families, Fit, FontLoader, FontSet, Held, HeldPictures, PictureNote, PictureScaling,
    PixelSizedPictures, PngEncoding, Prepared, Raster, RasterError, RasterOptions, Rgba, SrgbPictures,
    PICTURE_CACHE_BYTES,
};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How a slide's pictures are sampled: PowerPoint's rule, a picture drawn much smaller than
/// its pixels halved by 2 x 2 box averages first (decision picture-scaling-2026-12-04,
/// `ooxml_raster::scaling`; pptx2svg 0.3.10 drew them directly). It lives here, not in
/// `ooxml_render::POWERPOINT`, because the drawing rules cannot see the raster crate beside
/// them. A picture drawn inside a pattern, mask, clip or filter stays drawn directly.
pub const PICTURES: PictureScaling = PictureScaling::Halved;

/// What a slide is drawn on: opaque white, as PowerPoint composites a slide (decision
/// slide-base-white-2026-12-09; `crate::document::SLIDE_BASE`, which the SVG draws beneath a
/// background that is not opaque). The PNG holds no transparent pixel, which a viewer would
/// show black (pptarena-033's master background, alpha 0; 0.3.10 kept the transparency).
pub const BASE: Rgba = Rgba {
    red: 255,
    green: 255,
    blue: 255,
    alpha: 255,
};

/// The faces the generic families name: ooxml-common's `GENERIC_FAMILY_DEFAULTS`, the
/// bundle's own.
fn bundle_families() -> Families {
    Families {
        default: "Arimo".into(),
        serif: "Tinos".into(),
        sans_serif: "Arimo".into(),
        cursive: "Tinos".into(),
        fantasy: "Arimo".into(),
        monospace: "Cousine".into(),
        fallback: ooxml_fonts::fallback::POWERPOINT,
    }
}

/// The font files under `folder`, at any depth, sorted by file name (resvg keeps the first
/// face loaded of two alike, so the order is fixed, not the one a file system lists).
fn font_files(folder: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for path in entries.filter_map(Result::ok).map(|e| e.path()) {
            if path.is_dir() {
                walk(&path, out);
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "ttf" | "ttc" | "otf" | "otc"))
            {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    walk(folder, &mut out);
    out.sort_by(|a, b| a.file_name().cmp(&b.file_name()).then_with(|| a.cmp(b)));
    out
}

/// The faces a deck's slides are drawn with, read once and shared by every [`SlideRaster`] made
/// of them (`Send + Sync`); the bytes of the files it read are charged to
/// `ooxml_base::held::DECK_FONTS` while it lives.
#[derive(Debug)]
pub struct RasterFonts {
    fonts: FontSet,
    sources: FontSources,
    _held: Charge,
}

impl RasterFonts {
    /// The faces of the font files under each of `folders`, in their order (each folder's
    /// files in order of file name: the ooxml-fonts bundle's read where they are), and
    /// nothing else unless `system`. pptx2svg 0.3.10's `svg_to_png` with a bundle: the
    /// generic families pointed at the bundle, no system font. Without one (`system`): the
    /// system's fonts loaded first, as resvg-py loads them, and resvg-py's own generic
    /// families.
    #[must_use]
    pub fn folders(folders: &[PathBuf], system: bool) -> RasterFonts {
        let families = if system {
            Families::platform_default()
        } else {
            bundle_families()
        };
        let system = system.then(|| {
            let mut loader = FontLoader::new(families.clone());
            loader.system();
            loader.build()
        });
        let mut loader = FontLoader::new(families.clone());
        for file in folders.iter().flat_map(|folder| font_files(folder)) {
            // a file that cannot be read is left out, as resvg-py leaves it out
            let _ = loader.file(&file);
        }
        RasterFonts::of(FontSources {
            system,
            folders: loader.build(),
            families,
            laid_out_by: None,
        })
    }

    /// The faces of an application's font folders merged with the ooxml-fonts bundle
    /// (`folders`: each text drawn in the face they measure it in, [`FontSet::laid_out_by`]), no
    /// system font, the generic families pointed at the bundle.
    #[must_use]
    pub fn merged(folders: &Arc<FolderTables>) -> RasterFonts {
        let mut loader = FontLoader::new(bundle_families());
        for file in &folders.drawn() {
            // a file that cannot be read is left out, as resvg-py leaves it out
            let _ = loader.filed(file);
        }
        RasterFonts::of(FontSources {
            system: None,
            folders: loader.build(),
            families: bundle_families(),
            laid_out_by: Some(Arc::clone(folders)),
        })
    }

    fn of(sources: FontSources) -> RasterFonts {
        let fonts = sources.set(&[]);
        let held = Charge::new(&DECK_FONTS, fonts.held_bytes());
        RasterFonts {
            fonts,
            sources,
            _held: held,
        }
    }

    /// The bytes of the font files it holds in memory (its folders' files, each read once;
    /// the system's faces are read from where they are installed and hold none).
    #[must_use]
    pub fn font_bytes(&self) -> usize {
        self.fonts.held_bytes()
    }
}

/// What a deck's slides are drawn as PNG with: shared faces ([`RasterFonts`]) and its own
/// picture caches, which go with it (`Send + Sync`).
#[derive(Debug)]
pub struct SlideRaster {
    fonts: FontSet,
    /// Where `fonts` came from, for a deck's own set ([`SlideRaster::with_faces`]).
    sources: Arc<RasterFonts>,
    srgb: Arc<SrgbPictures>,
    sized: Arc<PixelSizedPictures>,
    backdrops: Backdrops,
    pictures: Arc<HeldPictures>,
    scaling: PictureScaling,
}

/// The faces a host's [`SlideRaster`] was handed, by source: the system's (none with a
/// bundle) and the files of its folders, each read once.
#[derive(Debug)]
struct FontSources {
    system: Option<FontSet>,
    folders: FontSet,
    families: Families,
    /// What the texts are laid out by, where the folders are an application's.
    laid_out_by: Option<Arc<FolderTables>>,
}

impl FontSources {
    /// The set drawn with: the system's faces, then `faces` (a deck's own, as bytes), then
    /// the folders' (resvg-py's order: the system's, the files handed over, the folders).
    fn set(&self, faces: &[Arc<[u8]>]) -> FontSet {
        let mut loader = match &self.system {
            Some(system) => FontLoader::extending(system, self.families.clone()),
            None => FontLoader::new(self.families.clone()),
        };
        for face in faces {
            loader.bytes(Arc::clone(face));
        }
        loader.set(&self.folders);
        let set = loader.build();
        match &self.laid_out_by {
            Some(tables) => set.laid_out_by(tables),
            None => set,
        }
    }
}

impl SlideRaster {
    /// A raster of the faces [`RasterFonts::folders`] reads, its pictures held within
    /// [`PICTURE_CACHE_BYTES`].
    #[must_use]
    pub fn folders(folders: &[PathBuf], system: bool) -> SlideRaster {
        SlideRaster::with_fonts(Arc::new(RasterFonts::folders(folders, system)), PICTURE_CACHE_BYTES)
    }

    /// A raster drawing with `fonts` (shared), its own caches empty, its pictures held within
    /// `picture_bytes` (as read, as prepared and their halved levels).
    #[must_use]
    pub fn with_fonts(fonts: Arc<RasterFonts>, picture_bytes: usize) -> SlideRaster {
        SlideRaster {
            fonts: fonts.fonts.clone(),
            sources: fonts,
            srgb: Arc::default(),
            sized: Arc::default(),
            backdrops: Backdrops::default(),
            pictures: Arc::new(HeldPictures::new(picture_bytes)),
            scaling: PICTURES,
        }
    }

    /// The shared faces it draws with, a deck's own aside.
    #[must_use]
    pub fn raster_fonts(&self) -> &Arc<RasterFonts> {
        &self.sources
    }

    /// The pictures it holds, and their bytes ([`HeldPictures::held`]).
    #[must_use]
    pub fn pictures_held(&self) -> (usize, usize) {
        self.pictures.held()
    }

    /// This raster for a deck that embeds `faces` (its usable cuts, decoded:
    /// `ooxml_slides_layout::faces::DeckFaces::drawn`): the same faces with the deck's ahead
    /// of the folders', as pptx2svg 0.3.10 handed a deck's embedded faces to resvg (the
    /// system's faces still first, so a family the host installs draws from the host: decision
    /// embedded-not-on-host-2026-12-02). Its pictures are held with this raster's; its
    /// backdrops are its own, drawn with its faces. With no face, this raster's faces.
    #[must_use]
    pub fn with_faces(&self, faces: &[Arc<[u8]>]) -> SlideRaster {
        SlideRaster {
            fonts: if faces.is_empty() {
                self.fonts.clone()
            } else {
                self.sources.sources.set(faces)
            },
            sources: Arc::clone(&self.sources),
            srgb: Arc::clone(&self.srgb),
            sized: Arc::clone(&self.sized),
            backdrops: Backdrops::default(),
            pictures: Arc::clone(&self.pictures),
            scaling: self.scaling,
        }
    }

    /// The same, its pictures sampled as `scaling` says instead of as PowerPoint does
    /// ([`PICTURES`]): `PictureScaling::Direct` draws them as pptx2svg 0.3.10 drew them, which
    /// the frozen reference is compared with.
    #[must_use]
    pub fn sampling(mut self, scaling: PictureScaling) -> SlideRaster {
        self.scaling = scaling;
        self
    }

    /// The faces it draws with.
    #[must_use]
    pub fn fonts(&self) -> &FontSet {
        &self.fonts
    }

    /// The bytes of the font files it holds in memory (its folders' files, each read once;
    /// the system's faces are read from where they are installed and hold none).
    #[must_use]
    pub fn font_bytes(&self) -> usize {
        self.fonts.held_bytes()
    }

    /// A slide's SVG drawn as PNG at `fit`, written with fast compression (0.3.10's pixels, not
    /// its bytes: [`PngEncoding::Fast`]), its pictures halved as PowerPoint draws them
    /// ([`PICTURES`]): [`SlideRaster::png_slide`], each picture written as a `data:` URI held
    /// as if named by reference.
    ///
    /// # Errors
    /// The document cannot be read or drawn, or the PNG cannot be written.
    pub fn png(&self, svg: &str, fit: Fit) -> Result<Vec<u8>, RasterError> {
        self.png_held(self.pictures.hold_written(svg, prepared), fit)
    }

    /// A slide drawn as PNG at `fit`: [`SlideRaster::png`] of its SVG, the same pixels, the
    /// pictures it names by reference (drawn with
    /// [`crate::RenderOptions::pictures_by_reference`]) read from its own list.
    ///
    /// # Errors
    /// As [`SlideRaster::png`].
    pub fn png_slide(&self, slide: &SlideSvg, fit: Fit) -> Result<Vec<u8>, RasterError> {
        self.png_held(self.pictures.hold(&slide.svg, &slide.pictures, prepared), fit)
    }

    /// A slide of the deck `package` holds drawn as PNG at `fit` ([`SlideRaster::png_slide`],
    /// the same pixels), with a note for each picture its decode budgets reduced or left out
    /// (`ooxml_raster::budget`), naming the picture's media parts.
    ///
    /// # Errors
    /// As [`SlideRaster::png`].
    pub fn drawn(&self, slide: &SlideSvg, package: &Package, fit: Fit) -> Result<SlidePng, RasterError> {
        let raster = self.raster_held(self.pictures.hold(&slide.svg, &slide.pictures, prepared), fit)?;
        let notes = named(raster.notes(), package);
        Ok(SlidePng {
            png: raster.png_as(PngEncoding::Fast)?,
            notes,
        })
    }

    /// A slide with its pictures held drawn as PNG at `fit`.
    fn png_held(&self, held: Held, fit: Fit) -> Result<Vec<u8>, RasterError> {
        self.raster_held(held, fit)?.png_as(PngEncoding::Fast)
    }

    /// A slide with its pictures held drawn at `fit`: a width or height asked is written on
    /// the root first, the other in the page's proportions, as the document drawn at that size
    /// says it ([`crate::document::resized`]), so the pixels are the size the SVG states, not
    /// the rasteriser's scaling of its rounded own size (1240 px wide, a 1754.2 px tall A4 page
    /// at 150 dpi was 1757 px).
    fn raster_held(&self, mut held: Held, fit: Fit) -> Result<Raster, RasterError> {
        let asked = match fit {
            Fit::Width(w) => Some((Some(f64::from(w)), None)),
            Fit::Height(h) => Some((None, Some(f64::from(h)))),
            Fit::Original | Fit::Size(..) | Fit::Zoom(_) => None,
        };
        let fit = match asked.and_then(|(width, height)| crate::document::resized(&held.svg, width, height)) {
            Some(Cow::Owned(svg)) => {
                held.svg = svg;
                Fit::Original
            }
            Some(Cow::Borrowed(_)) => Fit::Original,
            // no size in pixels on its root: the rasteriser's own scaling
            None => fit,
        };
        // the pictures still written as `data:` URIs (a metafile's own) take the passes too
        if let Cow::Owned(svg) = self.srgb.convert(&held.svg) {
            held.svg = svg;
        }
        held.inline_metafiles();
        if let Cow::Owned(svg) = self.sized.convert(&held.svg) {
            held.svg = svg;
        }
        let options = RasterOptions {
            fit,
            background: Some(BASE),
            pictures: self.scaling,
            ..RasterOptions::default()
        };
        self.backdrops.rasterise_held(&held, &self.fonts, &options)
    }
}

/// A slide drawn as PNG ([`SlideRaster::drawn`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlidePng {
    /// The PNG.
    pub png: Vec<u8>,
    /// The pictures its decode budgets reduced or left out, in the order the slide names them.
    pub notes: Vec<SlidePictureNote>,
}

/// A picture a slide's decode budgets reduced or left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlidePictureNote {
    /// The media parts holding its bytes (several where equal pictures are; none where it was
    /// made from another, a metafile's picture say).
    pub parts: Vec<String>,
    /// What happened to it, and why.
    pub note: PictureNote,
}

/// `notes` with the media parts of `package` their pictures' bytes are (read only where there
/// is a note).
fn named(notes: &[PictureNote], package: &Package) -> Vec<SlidePictureNote> {
    let parts = parts_of(notes, media(package));
    notes
        .iter()
        .zip(parts)
        .map(|(note, parts)| SlidePictureNote {
            parts,
            note: note.clone(),
        })
        .collect()
}

/// The media parts of `package` (`/media/` in their names) with their bytes, read lazily.
pub(crate) fn media(package: &Package) -> impl Iterator<Item = (String, std::sync::Arc<[u8]>)> + '_ {
    package
        .part_names()
        .into_iter()
        .filter(|name| name.contains("/media/"))
        .filter_map(|name| {
            let data = package.read(&name).ok()??;
            Some((name, data))
        })
}

/// A picture of `mime` put through [`SlideRaster::png`]'s passes as its bytes: a PNG or
/// JPEG converted to sRGB, an SVG's metafile parts read and its root sized in pixels.
fn prepared(mime: &str, bytes: &[u8]) -> Prepared {
    let plain = |mime: &str, data: Vec<u8>| Prepared {
        mime: mime.to_owned(),
        data: Arc::new(data),
        metafile: None,
    };
    match mime {
        "image/png" | "image/jpeg" | "image/jpg" => match srgb_picture(bytes) {
            Some(png) => plain("image/png", png),
            None => plain(mime, bytes.to_vec()),
        },
        "image/svg+xml" => Prepared {
            metafile: Metafile::of(bytes),
            ..plain(
                mime,
                ooxml_drawingml::svg_picture::with_pixel_size(bytes).unwrap_or_else(|| bytes.to_vec()),
            )
        },
        _ => plain(mime, bytes.to_vec()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod symbol_tests;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// A slide whose drawing leaves every pixel transparent (a background of alpha 0, as
    /// pptarena-033's master has) is drawn on opaque white, not kept transparent, which a PNG
    /// viewer shows black (decision slide-base-white-2026-12-09).
    #[test]
    fn a_transparent_slide_is_drawn_on_white() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="4"><rect width="8" height="4" fill="#D9D9D9" fill-opacity="0"/><rect width="4" height="4" fill="#336699" fill-opacity="0.5"/></svg>"##;
        let raster = SlideRaster::folders(&[], false);
        let held = raster.pictures.hold_written(svg, prepared);
        let drawn = raster.raster_held(held, Fit::Original).unwrap();
        let pixels = drawn.premultiplied();
        // the right half: the base alone; the left: the blue at half over it
        assert_eq!(&pixels[4 * 6..4 * 7], &[255, 255, 255, 255]);
        for (got, want) in pixels[..4].iter().zip([153u8, 179, 204, 255]) {
            assert!(got.abs_diff(want) <= 1, "{:?}", &pixels[..4]);
        }
    }

    /// An SVG picture marked as a metafile's drawing links to a file: nothing of the file is
    /// drawn, in a page handed over as SVG and in a slide of a deck.
    #[test]
    fn a_marked_pictures_linked_file_is_not_drawn() {
        let file = std::env::temp_dir().join(format!("ooxml-slide-link-{}.png", std::process::id()));
        std::fs::write(&file, crate::document::tests::RED).unwrap();
        let marked = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" data-ooxml-metafile="gdi" width="8" height="8" viewBox="0 0 8 8"><image width="8" height="8" href="{}"/></svg>"#,
            file.display()
        );
        let raster = SlideRaster::folders(&[], false);
        let first = |held: Held| raster.raster_held(held, Fit::Original).unwrap().premultiplied()[..4].to_vec();
        let page = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><image width="8" height="8" href="data:image/svg+xml;base64,{}"/></svg>"#,
            ooxml_base::base64::encode(marked.as_bytes())
        );
        let page = first(raster.pictures.hold_written(&page, prepared));
        let slide = crate::document::tests::slide_over_svg(marked.as_bytes());
        // the deck's part is not taken for a metafile's drawing, so it is not written inline
        let mut held = raster.pictures.hold(&slide.svg, &slide.pictures, prepared);
        held.inline_metafiles();
        assert!(held.svg.contains("image/svg+xml") && !held.svg.contains("ooxml-slide-link"));
        let slide = first(raster.pictures.hold(&slide.svg, &slide.pictures, prepared));
        std::fs::remove_file(&file).unwrap();
        assert_eq!((page, slide), (vec![255; 4], vec![255; 4]));
    }

    /// A slide drawn at a width is as tall as its document says at that width, rounded: an A4
    /// slide (595 x 842 pt, 1754.2 px tall at 150 dpi) 1240 px wide is 1240 x 1755, as
    /// PowerPoint's page rasterised at 150 dpi is; scaling its 793 x 1123 px own size made it
    /// 1757. A slide of 595.25 x 841.875 pt is drawn on a 595 x 842 pt page (decision
    /// slide-page-whole-points-2026-12-10), so 1755 px tall at 150 dpi it is 1240 px wide, not 1241.
    #[test]
    fn a_slide_at_a_width_is_its_page_in_proportion() {
        let raster = SlideRaster::folders(&[], false);
        let size = |slide: &SlideSvg, fit: Fit| {
            let held = raster.pictures.hold(&slide.svg, &slide.pictures, prepared);
            let drawn = raster.raster_held(held, fit).unwrap();
            (drawn.width(), drawn.height())
        };
        let natural = crate::document::tests::sized_slide(7_556_500, 10_693_400, None);
        assert_eq!(size(&natural, Fit::Width(1240)), (1240, 1755));
        assert_eq!(size(&natural, Fit::Original), (793, 1123));
        // drawn at the width it was written at: the same size
        let wide = crate::document::tests::sized_slide(7_556_500, 10_693_400, Some(1240.0));
        assert_eq!(size(&wide, Fit::Width(1240)), (1240, 1755));
        assert_eq!(size(&wide, Fit::Original), (1240, 1755));
        let quarters = crate::document::tests::sized_slide(10_691_813, 7_559_675, None);
        assert_eq!(size(&quarters, Fit::Height(1240)), (1755, 1240));
        assert_eq!(size(&quarters, Fit::Width(1755)), (1755, 1240));
    }

    /// A red picture background at `a:alphaModFix` 50 % is drawn half over the white base:
    /// FF8080, as PowerPoint shows it (slide-base-powerpoint-2026-12-09's picture-alpha-50,
    /// F59891 on its screen after the profile shift); it was drawn opaque red.
    #[test]
    fn a_picture_background_at_half_alpha_is_drawn_half_over_white() {
        let background = crate::document::tests::red_background(r#"<a:alphaModFix amt="50000"/>"#);
        let slide =
            crate::document::tests::sample_slide(&background, r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2""#);
        let raster = SlideRaster::folders(&[], false);
        let held = raster.pictures.hold(&slide.svg, &slide.pictures, prepared);
        let drawn = raster.raster_held(held, Fit::Original).unwrap();
        // the top-left pixel: clear of the sample slide's text
        let pixel = &drawn.premultiplied()[..4];
        for (got, want) in pixel.iter().zip([255u8, 128, 128, 255]) {
            assert!(got.abs_diff(want) <= 1, "{pixel:?}");
        }
    }
    /// A tiled picture background repeats across the slide: the 4 px picture, left half red
    /// and right half blue, gives red, blue, red, blue every 2 px along the top row, where stretched over
    /// the slide its left half was red. Drawn again with the same raster, the slide's kept
    /// backdrop (its background, the pattern it names among the defs) gives the same pixels.
    #[test]
    fn a_tiled_picture_background_repeats_across_the_slide() {
        let background = crate::document::tests::striped_background(
            r#"tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl""#,
        );
        let slide =
            crate::document::tests::sample_slide(&background, r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2""#);
        let raster = SlideRaster::folders(&[], false);
        let draw = || {
            let held = raster.pictures.hold(&slide.svg, &slide.pictures, prepared);
            raster
                .raster_held(held, Fit::Original)
                .unwrap()
                .premultiplied()
                .to_vec()
        };
        let pixels = draw();
        let (red, blue) = ([255u8, 0, 0, 255], [0u8, 0, 255, 255]);
        for (x, want) in [
            (0, red),
            (1, red),
            (2, blue),
            (3, blue),
            (4, red),
            (6, blue),
            (640, red),
            (642, blue),
        ] {
            let got = &pixels[4 * x..4 * x + 4];
            assert!(got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1), "x {x}: {got:?}");
        }
        assert_eq!(draw(), pixels);
    }
}
