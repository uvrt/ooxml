//! Owns: a slide's PNG as pptx2svg 0.3.10 draws it with resvg ([`SlideRaster`]): the faces it
//! is handed -- the pptx2svg-fonts bundle's files read where they are installed, in order of
//! file name, no system font, the generic families pointed at the bundle (ooxml-common's
//! `GENERIC_FAMILY_DEFAULTS`) -- read once for a deck or a process; the passes its SVG takes on
//! the way in, in 0.3.10's order: pictures converted to sRGB through the profile they carry
//! (`ooxml_raster::SrgbPictures`), metafile pictures written inline (`ooxml_raster::inline`),
//! SVG pictures sized in pixels (`ooxml_raster::PixelSizedPictures`); and the drawing itself
//! (`ooxml-raster`), the leading members slides share (their background picture, master and
//! layout shapes) drawn once and drawn over (`ooxml_raster::Backdrops`).
//!
//! Must not: paint (the slide's SVG is given), change the SVG handed out, or read a system
//! font: a slide draws the same on every host.

use ooxml_raster::{
    inline::inline_metafile_images, Backdrops, Families, Fit, FontLoader, FontSet, PixelSizedPictures, RasterError,
    RasterOptions, SrgbPictures,
};
use std::path::{Path, PathBuf};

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

/// What a deck's slides are drawn as PNG with, read once and shared (`Send + Sync`).
#[derive(Debug)]
pub struct SlideRaster {
    fonts: FontSet,
    srgb: SrgbPictures,
    sized: PixelSizedPictures,
    backdrops: Backdrops,
}

impl SlideRaster {
    /// The faces of the font bundle at `folder` (pptx2svg-fonts' files, read where they
    /// are), and nothing else.
    #[must_use]
    pub fn bundle(folder: &Path) -> SlideRaster {
        let mut loader = FontLoader::new(bundle_families());
        for file in font_files(folder) {
            // a file that cannot be read is left out, as resvg-py leaves it out
            let _ = loader.file(&file);
        }
        SlideRaster {
            fonts: loader.build(),
            srgb: SrgbPictures::default(),
            sized: PixelSizedPictures::default(),
            backdrops: Backdrops::default(),
        }
    }

    /// The faces it draws with.
    #[must_use]
    pub fn fonts(&self) -> &FontSet {
        &self.fonts
    }

    /// A slide's SVG drawn as PNG at `fit`.
    ///
    /// # Errors
    /// The document cannot be read or drawn, or the PNG cannot be written.
    pub fn png(&self, svg: &str, fit: Fit) -> Result<Vec<u8>, RasterError> {
        let svg = self.srgb.convert(svg);
        let svg = inline_metafile_images(&svg);
        let svg = self.sized.convert(&svg);
        let options = RasterOptions {
            fit,
            ..RasterOptions::default()
        };
        self.backdrops.rasterise(&svg, &self.fonts, &options)?.png()
    }
}
