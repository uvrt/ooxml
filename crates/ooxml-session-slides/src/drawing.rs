//! Owns: what draws a deck's slides for `render` ([`SlideDrawing`], the session's side of
//! `ooxml_tools_slides::DeckDrawing`): each slide's SVG (`render_slide`, its pictures by
//! reference; a layout's or master's template view by `render_template`), its key in the deck's store of images ([`SlideImages`]: the SVG without its
//! `data-pptx-*` attributes, the width and a digest of the pictures it names), and the PNG
//! the host's raster draws of it (`SlideRaster::drawn`) where the store does not hold it,
//! kept with what the drawing noted of its pictures; a sheet of them tiled and drawn by the
//! same faces, kept whole (`ImageStore::sheet`).
//!
//! Must not: choose a width or what to draw (the tool does), or change the deck.

use ooxml_base::{DigestKey, Digester};
use ooxml_raster::{rasterise, Fit, PngEncoding, RasterOptions};
use ooxml_slides::{Deck, SlideEntry, Template};
use ooxml_slides_render::{
    render_slide, render_template, RenderOptions, SlideFonts, SlidePictureNote, SlideRaster, SlideSvg,
};
use ooxml_tools::tiles::{Tile, Tiling};
use ooxml_tools::ImageBudget;
use ooxml_tools_shared::images::{page_key, ImageKey, ImageStore, PictureNotes};
use ooxml_tools_slides::{DeckDrawing, DrawnSlide, SlideAsk};
use std::sync::{Arc, OnceLock};

/// What a deck keeps of its drawn slides (the shared store; its rasters are not used: a deck's
/// slides are drawn by the host's one raster).
pub(crate) type SlideImages = ImageStore<SlideRaster>;

/// What a slide's key leaves out of its SVG: the `data-pptx-*` attributes the rasteriser never
/// reads.
const DATA_ATTRIBUTES: &str = " data-pptx-";
/// What the digest of a slide's pictures is made with.
const PICTURES: DigestKey = DigestKey::new(0x6f6f_786d_6c2d_736c, 0x6964_652d_7069_6373);

/// One call's drawing of a deck's slides.
pub(crate) struct SlideDrawing<'a> {
    /// The host's raster.
    pub raster: &'a SlideRaster,
    /// The deck's store of images.
    pub images: &'a SlideImages,
    /// The host's budgets of images, as they stand when the call starts.
    pub budgets: &'a [ImageBudget],
    /// The deck's faces, read once per call at its first slide.
    pub fonts: OnceLock<SlideFonts>,
}

impl DeckDrawing for SlideDrawing<'_> {
    fn budgets(&self) -> &[ImageBudget] {
        self.budgets
    }

    fn slide(&self, deck: &Deck, entry: &SlideEntry, ask: &SlideAsk<'_>) -> Result<DrawnSlide, String> {
        let fonts = self.fonts.get_or_init(|| SlideFonts::of_deck(deck));
        let svg = render_slide(deck, entry, fonts, &options(ask)).map_err(|e| e.to_string())?;
        self.kept(deck, svg.ok_or("its part reads as nothing")?, ask)
    }

    fn template(&self, deck: &Deck, template: &Template, ask: &SlideAsk<'_>) -> Result<DrawnSlide, String> {
        let fonts = self.fonts.get_or_init(|| SlideFonts::of_deck(deck));
        let svg = render_template(deck, template, fonts, &options(ask)).map_err(|e| e.to_string())?;
        self.kept(deck, svg.ok_or("its part reads as nothing")?, ask)
    }

    fn sheet(&self, key: ImageKey, tiles: &[Tile<'_>], tiling: &Tiling) -> Result<(Arc<[u8]>, bool), String> {
        // the tiles at their own pixels, the labels in the bundle's faces
        let draw = |svg: &str| {
            rasterise(svg, self.raster.fonts(), &RasterOptions::default())
                .and_then(|raster| raster.png_as(PngEncoding::Fast))
                .map_err(|e| e.to_string())
        };
        self.images
            .sheet(key, (tiles, tiling), ooxml_scene::base64::encode_into, draw)
    }
}

/// How a view is drawn for `ask`: its width and language, its pictures by reference.
fn options(ask: &SlideAsk<'_>) -> RenderOptions {
    RenderOptions {
        width: Some(f64::from(ask.width)),
        language: Some(ask.language.to_owned()),
        pictures_by_reference: true,
        ..RenderOptions::at(ask.clock)
    }
}

impl SlideDrawing<'_> {
    /// The PNG of `svg`, a view of `deck` drawn as `ask` says: the store's where it holds the
    /// same drawing (its SVG content, width and pictures), else rasterised and kept.
    fn kept(&self, deck: &Deck, svg: SlideSvg, ask: &SlideAsk<'_>) -> Result<DrawnSlide, String> {
        let mut pictures = Digester::new(PICTURES);
        for (mime, bytes) in &svg.pictures.pictures {
            pictures.update(mime.as_bytes());
            pictures.update(&bytes.len().to_le_bytes());
            pictures.update(bytes);
        }
        let key = page_key(&svg.svg, DATA_ATTRIBUTES, i64::from(ask.width), pictures.finish());
        if let Some((png, notes)) = self.images.get_noted(&key) {
            return Ok(DrawnSlide {
                png,
                cached: true,
                notes,
                key,
            });
        }
        let drawn = self
            .raster
            .drawn(&svg, deck.package(), Fit::Width(ask.width))
            .map_err(|e| e.to_string())?;
        let png: Arc<[u8]> = Arc::from(drawn.png);
        let notes: PictureNotes = drawn.notes.iter().map(said).collect();
        self.images.put_noted(key, Arc::clone(&png), Arc::clone(&notes));
        Ok(DrawnSlide {
            png,
            cached: false,
            notes,
            key,
        })
    }
}

/// A picture's note as the reply says it: its code (`picture-reduced`, `picture-refused`) and
/// its media parts (or "a picture") with what happened, as Word's pages say theirs.
fn said(note: &SlidePictureNote) -> (String, String) {
    let code = match note.note.outcome {
        ooxml_raster::Outcome::Reduced { .. } => "picture-reduced",
        ooxml_raster::Outcome::Refused(_) => "picture-refused",
    };
    let named = if note.parts.is_empty() {
        "a picture".to_owned()
    } else {
        note.parts.join(", ")
    };
    (code.to_owned(), format!("{named}: {}", note.note.message))
}
